//! Watches the eight ports over the control bus: finds them, prints their log lines and status
//! changes on the console, and passes on commands.

use core::cell::RefCell;

use earc_common::ctl::{self, flag, CecResult, CecStatus, Info, Status};
use earc_common::link::PatternStats;
use earc_common::ota::{self, Receiver, RxError, RxState};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::blocking_mutex::Mutex;
use embassy_futures::select::{select, Either};
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{with_timeout, Duration, Instant, Timer};
use portable_atomic::{AtomicU8, Ordering::Relaxed};

use crate::ctlbus::CtlBus;
use crate::say;

#[derive(Clone, Copy, Default)]
pub struct PortState {
    pub present: bool,
    pub info: Option<Info>,
    pub status: Status,
    pub link: PatternStats,
    pub cec: CecStatus,
}

pub static PORTS: Mutex<CriticalSectionRawMutex, RefCell<[PortState; 8]>> =
    Mutex::new(RefCell::new([PortState { present: false, info: None, status: Status { flags: 0, source: 0, amp_pa: 0, delay_ms: 0, link_rate: 0, link_resyncs: 0, uptime_s: 0 }, link: PatternStats { frames: 0, bit_errors: 0, seq_errors: 0 }, cec: CecStatus { volume: None, muted: false, id: 0, result: CecResult::Pending, reply_len: 0, reply: [0; 16] } }; 8]));

pub fn port(slot: usize) -> PortState {
    PORTS.lock(|p| p.borrow()[slot])
}

/// A register write to send to a port (slot 0..7, or 0xFF for all present ports).
#[derive(Clone, Copy)]
pub struct Cmd {
    pub slot: u8,
    pub reg: u8,
    pub args: [u8; 2],
    pub len: u8,
}

impl Cmd {
    pub fn new(slot: u8, reg: u8, args: &[u8]) -> Self {
        let mut a = [0u8; 2];
        a[..args.len()].copy_from_slice(args);
        Self { slot, reg, args: a, len: args.len() as u8 }
    }
}

pub static CMDS: Channel<CriticalSectionRawMutex, Cmd, 16> = Channel::new();

pub fn send(c: Cmd) {
    if CMDS.try_send(c).is_err() {
        say!("command queue full");
    }
}

// ---- CEC messages ----

#[derive(Clone, Copy)]
struct CecSend {
    slot: u8,
    id: u8,
    /// Register, id, address, opcode and arguments.
    bytes: [u8; 18],
    len: usize,
    /// How long to wait for an answer to it.
    wait: Duration,
}

static CEC_REQ: Channel<CriticalSectionRawMutex, CecSend, 1> = Channel::new();
static CEC_DONE: Signal<CriticalSectionRawMutex, (u8, Option<CecStatus>)> = Signal::new();

/// Send a CEC message (opcode and arguments, up to 15 bytes) from a port, and wait to hear how it
/// went. `None` if the port didn't say.
pub async fn cec(slot: u8, to: u8, msg: &[u8], wait: Duration) -> Option<CecStatus> {
    // One at a time. The id tells an answer to this one from a late one.
    static LAST_ID: embassy_sync::mutex::Mutex<CriticalSectionRawMutex, u8> = embassy_sync::mutex::Mutex::new(0);
    let mut last = LAST_ID.lock().await;
    let id = if *last == 0 { Instant::now().as_millis() as u8 } else { *last };
    let id = id % 255 + 1;
    *last = id;
    let mut bytes = [0u8; 18];
    bytes[..3].copy_from_slice(&[ctl::reg::CEC_SEND, id, to]);
    bytes[3..3 + msg.len()].copy_from_slice(msg);
    CEC_DONE.reset();
    with_timeout(Duration::from_secs(5), async {
        CEC_REQ.send(CecSend { slot, id, bytes, len: 3 + msg.len(), wait }).await;
        loop {
            let (got, st) = CEC_DONE.wait().await;
            if got == id {
                return st;
            }
        }
    })
    .await
    .ok()
    .flatten()
}

async fn cec_exchange(bus: &mut CtlBus, r: &CecSend) -> Option<CecStatus> {
    if !bus.write_long(r.slot, &r.bytes[..r.len]).await {
        return None;
    }
    let mut end = Instant::now() + Duration::from_millis(2000);
    let mut sent = false;
    let mut last = None;
    loop {
        Timer::after(Duration::from_millis(25)).await;
        if let Some(s) = bus.cec_status(r.slot).await.filter(|s| s.id == r.id) {
            PORTS.lock(|p| p.borrow_mut()[r.slot as usize].cec = s);
            match s.result {
                CecResult::Pending => {}
                CecResult::Ack if s.reply_len == 0 => {
                    if !sent {
                        sent = true;
                        end = Instant::now() + r.wait;
                    }
                }
                _ => return Some(s),
            }
            last = Some(s);
        }
        if Instant::now() >= end {
            return last;
        }
    }
}

// ---- port updates ----

/// Slots waiting for the stored firmware, one bit each.
static UPDATE: AtomicU8 = AtomicU8::new(0);
/// Slots being sent to right now.
static SENDING: AtomicU8 = AtomicU8::new(0);
/// Last result per slot, for the `version` command.
static PROGRESS: Mutex<CriticalSectionRawMutex, RefCell<[heapless::String<48>; 8]>> =
    Mutex::new(RefCell::new([const { heapless::String::new() }; 8]));

pub fn request_update(slots: u8) {
    for i in 0..8 {
        if slots & 1 << i != 0 {
            set_progress(i, format_args!("waiting"));
        }
    }
    UPDATE.fetch_or(slots, Relaxed);
}

pub fn updating() -> bool {
    UPDATE.load(Relaxed) != 0 || SENDING.load(Relaxed) != 0
}

pub fn progress(slot: usize) -> heapless::String<48> {
    PROGRESS.lock(|p| p.borrow()[slot].clone())
}

fn set_progress(slot: usize, a: core::fmt::Arguments<'_>) {
    use core::fmt::Write;
    let mut s = heapless::String::new();
    let _ = s.write_fmt(a);
    PROGRESS.lock(|p| p.borrow_mut()[slot] = s);
}

/// Send the stored firmware to one port and restart it. The other ports are not polled
/// meanwhile, but keep playing. About 10 s.
/// Where the port's firmware was when it restarted (see LAST_MARK in port/src/app.rs).
static LAST_MARK: portable_atomic::AtomicU32 = portable_atomic::AtomicU32::new(0);

async fn update_port(bus: &mut CtlBus, slot: u8) -> Result<(), &'static str> {
    let i = slot as usize;
    if crate::update::busy() {
        return Err("an upload is running");
    }
    let Some((h, image)) = crate::update::port_image() else { return Err("no port firmware stored") };
    match bus.info(slot).await {
        None => return Err("not answering"),
        Some(inf) if inf.boot == ctl::Boot::NoOta => return Err("firmware 0.1: load the new one by USB once"),
        Some(inf) if inf.boot == ctl::Boot::Trial => return Err(RxError::text(RxError::OnTrial as u8)),
        _ => {}
    }
    let mut b = [0u8; ota::MAX_WRITE];
    b[0] = ctl::reg::OTA_BEGIN;
    b[1..13].copy_from_slice(&Receiver::encode_begin(h.size, h.crc));
    let mut started = false;
    for _ in 0..5 {
        bus.write_long(slot, &b[..13]).await;
        match bus.ota_status(slot).await {
            Some(s) if s.state == RxState::Receiving as u8 && s.next == 0 => {
                started = true;
                break;
            }
            Some(s) if s.state == RxState::Failed as u8 => return Err(RxError::text(s.error)),
            _ => Timer::after(Duration::from_millis(50)).await,
        }
    }
    if !started {
        return Err("would not start");
    }
    let size = h.size as usize;
    let mut next = 0;
    let mut stuck = 0;
    while next < size {
        set_progress(i, format_args!("sending {}%", next * 100 / size));
        let stop = ((next / ota::PAGE + 1) * ota::PAGE).min(size);
        let mut at = next;
        while at < stop {
            let len = ota::CHUNK.min(stop - at);
            b[0] = ctl::reg::OTA_DATA;
            let n = ota::encode_chunk(at as u32, &image[at..at + len], &mut b[1..]);
            if !bus.write_long(slot, &b[..1 + n]).await {
                break; // ask where to go on from
            }
            at += len;
        }
        // The port now erases and writes a page. It cannot answer for about 50 ms.
        Timer::after(Duration::from_millis(80)).await;
        let was = next;
        match bus.ota_status(slot).await {
            Some(s) if s.state == RxState::Failed as u8 => return Err(RxError::text(s.error)),
            Some(s) if s.state == RxState::Receiving as u8 => next = s.next as usize,
            Some(s) => {
                LAST_MARK.store(s.next, Relaxed);
                return Err("restarted half way");
            }
            None => {}
        }
        stuck = if next > was { 0 } else { stuck + 1 };
        if stuck > 10 {
            return Err("no progress");
        }
    }
    set_progress(i, format_args!("checking"));
    let mut ready = false;
    for _ in 0..10 {
        bus.write_long(slot, &[ctl::reg::OTA_COMMIT]).await;
        Timer::after(Duration::from_millis(200)).await;
        match bus.ota_status(slot).await {
            Some(s) if s.state == RxState::Ready as u8 => {
                ready = true;
                break;
            }
            Some(s) if s.state == RxState::Failed as u8 => return Err(RxError::text(s.error)),
            _ => {}
        }
    }
    if !ready {
        return Err("no answer to the final check");
    }
    bus.write_long(slot, &[ctl::reg::REBOOT, 0]).await;
    Ok(())
}

pub struct Options {
    /// Called when a port appears (or restarts), to give it its settings.
    pub on_found: Option<fn(u8) -> heapless::Vec<Cmd, 4>>,
    /// Print link test counters every this often.
    pub link_stats_every: Option<Duration>,
    /// Print each port's status whenever its flags change.
    pub print_changes: bool,
}

fn describe_flags(s: &Status, out: &mut heapless::String<128>) {
    use core::fmt::Write;
    let f = |b: u16| s.flags & b != 0;
    let _ = write!(
        out,
        "amp5V={} hotplug={} edid={} amp={} arc={} sysaudio={} link={}{} src={}",
        f(flag::AMP_5V) as u8,
        f(flag::HOTPLUG) as u8,
        f(flag::EDID_READ) as u8,
        f(flag::AMP_SEEN) as u8,
        f(flag::ARC_ON) as u8,
        f(flag::SYSTEM_AUDIO) as u8,
        f(flag::LINK) as u8,
        if f(flag::LINK_CLOCK) { "(locked)" } else { "" },
        ctl::Source::from_u8(s.source).map(|s| s.name()).unwrap_or("?"),
    );
    let _ = out.push_str(" pa=");
    let _ = ctl::fmt_pa(s.amp_pa, out);
}

pub fn status_line(slot: usize, out: &mut heapless::String<128>) {
    let p = port(slot);
    if !p.present {
        let _ = out.push_str("not fitted / not answering");
        return;
    }
    describe_flags(&p.status, out);
}

pub async fn run(mut bus: CtlBus, opts: Options) -> ! {
    let mut line_bufs: [heapless::String<120>; 8] = Default::default();
    let mut last_flags = [0xFFFFu16; 8];
    let mut last_uptime = [0u32; 8];
    let mut last_stats_print = Instant::now();
    loop {
        // Commands first.
        while let Ok(c) = CMDS.try_receive() {
            for slot in 0..8u8 {
                if c.slot != 0xFF && c.slot != slot {
                    continue;
                }
                if c.slot == 0xFF && !port(slot as usize).present {
                    continue;
                }
                if !bus.write(slot, c.reg, &c.args[..c.len as usize]).await {
                    say!("port {}: no answer to command {:#04x}", slot + 1, c.reg);
                }
            }
        }

        for slot in 0..8u8 {
            let bit = 1 << slot;
            if UPDATE.load(Relaxed) & bit == 0 {
                continue;
            }
            SENDING.store(bit, Relaxed);
            UPDATE.fetch_and(!bit, Relaxed);
            say!("port {}: sending firmware", slot + 1);
            match update_port(&mut bus, slot).await {
                Ok(()) => {
                    set_progress(slot as usize, format_args!("sent, restarting"));
                    say!("port {}: firmware sent, restarting", slot + 1);
                }
                Err(e) => {
                    bus.write_long(slot, &[ctl::reg::OTA_ABORT]).await;
                    let mark = LAST_MARK.swap(0, Relaxed);
                    if mark != 0 {
                        set_progress(slot as usize, format_args!("failed: {} (mark {:#x})", e, mark));
                    } else {
                        set_progress(slot as usize, format_args!("failed: {}", e));
                    }
                    say!("port {}: update failed: {}", slot + 1, e);
                    // It went silent when the update began: give it its settings again.
                    if let Some(f) = opts.on_found {
                        for c in f(slot) {
                            let _ = bus.write(slot, c.reg, &c.args[..c.len as usize]).await;
                        }
                    }
                }
            }
            SENDING.store(0, Relaxed);
        }

        for slot in 0..8u8 {
            let i = slot as usize;
            let was = port(i).present;
            let st = bus.status(slot).await;
            let Some(st) = st else {
                if was {
                    say!("port {}: gone", slot + 1);
                    PORTS.lock(|p| p.borrow_mut()[i].present = false);
                    last_flags[i] = 0xFFFF;
                }
                continue;
            };
            // New, or restarted (uptime went backwards).
            if !was || st.uptime_s < last_uptime[i] {
                let info = bus.info(slot).await;
                match info {
                    Some(inf) => say!(
                        "port {}: found, {} firmware {}.{}, slot straps say port {}{}",
                        slot + 1,
                        if inf.kind == 1 { "self-test" } else { "port" },
                        inf.version.0,
                        inf.version.1,
                        inf.slot + 1,
                        if inf.slot != slot { "  MISMATCH" } else { "" }
                    ),
                    None => say!("port {}: found, info unreadable", slot + 1),
                }
                if st.flags & flag::CRASHED != 0 {
                    say!("port {}: its last restart was by the watchdog", slot + 1);
                }
                PORTS.lock(|p| p.borrow_mut()[i].info = info);
                if let Some(f) = opts.on_found {
                    for c in f(slot) {
                        let _ = bus.write(slot, c.reg, &c.args[..c.len as usize]).await;
                    }
                }
            }
            // A new firmware confirms itself a while after it starts: notice that.
            if port(i).info.is_some_and(|x| x.boot == ctl::Boot::Trial) {
                if let Some(inf) = bus.info(slot).await {
                    if inf.boot != ctl::Boot::Trial {
                        say!("port {}: firmware {}.{} {}", slot + 1, inf.version.0, inf.version.1, inf.boot.name());
                    }
                    PORTS.lock(|p| p.borrow_mut()[i].info = Some(inf));
                }
            }
            last_uptime[i] = st.uptime_s;
            PORTS.lock(|p| {
                let mut p = p.borrow_mut();
                p[i].present = true;
                p[i].status = st;
            });

            if let Some(c) = bus.cec_status(slot).await {
                PORTS.lock(|p| p.borrow_mut()[i].cec = c);
            }

            // Log text.
            for _ in 0..8 {
                let mut chunk = [0u8; ctl::LOG_CHUNK];
                let n = bus.log(slot, &mut chunk).await;
                if n == 0 {
                    break;
                }
                for &b in &chunk[..n] {
                    if b == b'\n' {
                        say!("[port {}] {}", slot + 1, line_bufs[i].as_str());
                        line_bufs[i].clear();
                    } else {
                        let _ = line_bufs[i].push(b as char);
                    }
                }
            }

            let interesting = st.flags & !(flag::ATTN | flag::LINK_CHECK);
            if opts.print_changes && interesting != last_flags[i] {
                let mut s = heapless::String::<128>::new();
                describe_flags(&st, &mut s);
                say!("port {}: {}", slot + 1, s.as_str());
                last_flags[i] = interesting;
            }
        }

        if let Some(every) = opts.link_stats_every {
            if last_stats_print.elapsed() >= every {
                last_stats_print = Instant::now();
                for slot in 0..8u8 {
                    if !port(slot as usize).present {
                        continue;
                    }
                    if let Some(ls) = bus.link_stats(slot).await {
                        PORTS.lock(|p| p.borrow_mut()[slot as usize].link = ls);
                        let st = port(slot as usize).status;
                        say!(
                            "port {}: link {} Hz, frames {}, bit errors {}, sequence errors {}, resyncs {}",
                            slot + 1,
                            st.link_rate,
                            ls.frames,
                            ls.bit_errors,
                            ls.seq_errors,
                            st.link_resyncs
                        );
                    }
                }
            }
        }
        if let Either::First(r) = select(CEC_REQ.receive(), Timer::after(Duration::from_millis(250))).await {
            let done = cec_exchange(&mut bus, &r).await;
            CEC_DONE.signal((r.id, done));
        }
    }
}
