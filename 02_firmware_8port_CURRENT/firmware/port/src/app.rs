//! Port firmware: everything except the audio path, which runs on core 1 (see `audio`).

use core::sync::atomic::Ordering::Relaxed;

use earc_common::cec::{self, Msg, Tv, TxResult};
use earc_common::ctl::{self, flag, reg, Boot, CecResult, Info, Source, Status};
use earc_common::edid::EDID;
use earc_common::ota;
use embassy_executor::Spawner;
use embassy_rp::bind_interrupts;
use embassy_rp::executor::{Executor, InterruptExecutor};
use embassy_rp::gpio::{Drive, Flex, Input, Level, Output, Pull, SlewRate};
use embassy_rp::i2c_slave::{self, Command, I2cSlave, ReadStatus};
use embassy_rp::interrupt::{self, InterruptExt, Priority};
use embassy_rp::multicore::{spawn_core1, Stack};
use embassy_rp::peripherals::{DMA_CH4, I2C0, I2C1, PIO0, PIO1};
use embassy_rp::pio::{self, Direction, FifoJoin, Pio, ShiftConfig, ShiftDirection};
use embassy_rp::pio_programs::ws2812::{PioWs2812, PioWs2812Program, Rgb};
use embassy_rp::watchdog::{ResetReason, Watchdog};
use embassy_rp::{dma, pac};
use embassy_time::{Duration, Instant, Timer};
use fixed::types::U24F8;
use portable_atomic::{AtomicU8, AtomicU32};
use smart_leds::RGB8;
use static_cell::StaticCell;

use crate::audio::{self, Audio, SpdifPrograms};
use crate::cec_phy::{CecPhy, TxOutcome};
use crate::plog;
use crate::ringdma::Ring;
use crate::shared::*;
use crate::update::{self, Updater};

bind_interrupts!(struct Irqs {
    I2C0_IRQ => embassy_rp::i2c::InterruptHandler<I2C0>;
    I2C1_IRQ => embassy_rp::i2c::InterruptHandler<I2C1>;
    PIO0_IRQ_0 => pio::InterruptHandler<PIO0>;
    PIO1_IRQ_0 => pio::InterruptHandler<PIO1>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH4>;
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Normal use: plays the link, silent without one.
    Port = 0,
    /// Bench self-test: plays the test tone until told otherwise.
    SelfTest = 1,
}

static KIND: AtomicU8 = AtomicU8::new(0);
static SLOT: AtomicU8 = AtomicU8::new(0);
/// Hot plug mode: 0 off, 1 on, 2 replug, 3 automatic.
static HP_MODE: AtomicU8 = AtomicU8::new(3);
/// CEC command from the parent: 1 request ARC, 2 terminate ARC.
static CEC_CMD: AtomicU8 = AtomicU8::new(0);
static ATTN_REQ: AtomicU8 = AtomicU8::new(0);
static BOOT_TIME: AtomicU32 = AtomicU32::new(0);

static EXECUTOR_HIGH: InterruptExecutor = InterruptExecutor::new();
static EXECUTOR: StaticCell<Executor> = StaticCell::new();
static LAST_MARK: portable_atomic::AtomicU32 = portable_atomic::AtomicU32::new(0);
static mut CORE1_STACK: Stack<4096> = Stack::new();

#[embassy_rp::pac::interrupt]
unsafe fn SWI_IRQ_1() {
    EXECUTOR_HIGH.on_interrupt()
}

const LINK_RX_PROGRAM_LEN: usize = 15;

pub fn run(kind: Kind, tag: &'static [u8; earc_common::ota::TAG_LEN]) -> ! {
    let p = embassy_rp::init(Default::default());
    let tag = update::tag(tag);
    KIND.store(kind as u8, Relaxed);
    SOURCE.store(if kind == Kind::SelfTest { Source::Tone } else { Source::Link } as u8, Relaxed);

    let watchdog = Watchdog::new(p.WATCHDOG);
    // What the firmware was doing when it last restarted: 1-5 flash steps, 0x100 + line a panic.
    let mark = embassy_rp::pac::WATCHDOG.scratch0().read();
    embassy_rp::pac::WATCHDOG.scratch0().write_value(0);
    LAST_MARK.store(if mark >> 16 == 0xF1A5 { mark & 0xFFFF } else { 0 }, Relaxed);
    if matches!(watchdog.reset_reason(), Some(ResetReason::TimedOut)) {
        set_flag(flag::CRASHED, true);
    }

    // Slot straps: GND = 0, open = 1, read with pull-ups. ID2 GP8, ID1 GP29, ID0 GP28.
    let id0 = Input::new(p.PIN_28, Pull::Up);
    let id1 = Input::new(p.PIN_29, Pull::Up);
    let id2 = Input::new(p.PIN_8, Pull::Up);
    cortex_m::asm::delay(125_000); // 1 ms for the pull-ups
    let slot = (id2.is_high() as u8) << 2 | (id1.is_high() as u8) << 1 | id0.is_high() as u8;
    SLOT.store(slot, Relaxed);
    core::mem::forget((id0, id1, id2)); // keep the pull-ups on

    plog!(
        "port {} starting, {} firmware {}.{}",
        slot + 1,
        if kind == Kind::SelfTest { "self-test" } else { "port" },
        tag.version.0,
        tag.version.1
    );
    if has_flag(flag::CRASHED) {
        plog!("last restart was by the watchdog");
    }

    // ---- PIO0: link in, S/PDIF out ----
    let Pio { mut common, mut sm0, mut sm1, .. } = Pio::new(p.PIO0, Irqs);

    let link_rx = pio::program::pio_asm!(
        ".wrap_target",
        "sync:",
        "    wait 0 pin 2",
        "    wait 1 pin 2",
        "    jmp pin first",
        "    jmp sync",
        "first:",
        "    in pins, 1",
        "    set x, 30",
        "l1:",
        "    wait 0 pin 2",
        "    wait 1 pin 2",
        "    in pins, 1",
        "    jmp x-- l1",
        "    set x, 31",
        "l2:",
        "    wait 0 pin 2",
        "    wait 1 pin 2",
        "    in pins, 1",
        "    jmp x-- l2",
        ".wrap",
    );
    let _ = LINK_RX_PROGRAM_LEN;
    let spdif_follow = pio::program::pio_asm!(
        ".wrap_target",
        "    wait 0 gpio 2",
        "    out pins, 1",
        "    wait 1 gpio 2",
        "    out pins, 1",
        ".wrap",
    );
    let spdif_local = pio::program::pio_asm!(".wrap_target", "    out pins, 1", ".wrap");

    let link_rx = common.load_program(&link_rx.program);
    let follow = common.load_program(&spdif_follow.program);
    let local = common.load_program(&spdif_local.program);

    let dat = common.make_pio_pin(p.PIN_0);
    let sync = common.make_pio_pin(p.PIN_1);
    let bclk = common.make_pio_pin(p.PIN_2);
    let mut spdif_pin = common.make_pio_pin(p.PIN_26);
    spdif_pin.set_drive_strength(Drive::_12mA);
    spdif_pin.set_slew_rate(SlewRate::Fast);

    let mut cfg = pio::Config::default();
    cfg.use_program(&link_rx, &[]);
    cfg.set_in_pins(&[&dat, &sync, &bclk]);
    cfg.set_jmp_pin(&sync);
    cfg.shift_in = ShiftConfig { threshold: 32, direction: ShiftDirection::Left, auto_fill: true };
    cfg.fifo_join = FifoJoin::RxOnly;
    sm0.set_config(&cfg);
    sm0.set_pin_dirs(Direction::In, &[&dat, &sync, &bclk]);

    // Local clock: one cell per PIO cycle at 6.144 MHz.
    let sys = embassy_rp::clocks::clk_sys_freq();
    let local_div = U24F8::from_num(sys as f64 / earc_common::spdif::CELL_RATE_HZ as f64);
    let mut cfg = pio::Config::default();
    cfg.use_program(&local, &[]);
    cfg.set_out_pins(&[&spdif_pin]);
    cfg.shift_out = ShiftConfig { threshold: 32, direction: ShiftDirection::Left, auto_fill: true };
    cfg.fifo_join = FifoJoin::TxOnly;
    cfg.clock_divider = local_div;
    sm1.set_config(&cfg);
    sm1.set_pin_dirs(Direction::Out, &[&spdif_pin]);

    let progs = SpdifPrograms {
        follow: (follow.origin, follow.wrap.target, follow.wrap.source),
        local: (local.origin, local.wrap.target, local.wrap.source),
        local_clkdiv: local_div.to_bits() << 8,
    };

    // DMA rings: channels 0/1 link in, 2/3 S/PDIF out.
    let rx = unsafe {
        Ring::start_rx(
            0,
            1,
            pac::PIO0.rxf(0).as_ptr() as *const u32,
            pac::dma::vals::TreqSel::PIO0_RX0,
            core::ptr::addr_of_mut!(audio::RX_RING.0) as *mut u32,
            audio::RX_WORDS,
        )
    };
    let tx = unsafe {
        Ring::start_tx(
            2,
            3,
            pac::PIO0.txf(1).as_ptr(),
            pac::dma::vals::TreqSel::PIO0_TX1,
            core::ptr::addr_of!(audio::TX_RING.0) as *const u32,
            audio::TX_WORDS,
        )
    };
    core::mem::forget((p.DMA_CH0, p.DMA_CH1, p.DMA_CH2, p.DMA_CH3));
    sm0.set_enable(true);
    sm1.set_enable(true);
    // The state machines keep running; their handles are not needed any more.
    core::mem::forget((sm0, sm1, link_rx, follow, local, dat, sync, bclk, spdif_pin));

    let a = Audio { rx, tx, progs, slot };
    spawn_core1(p.CORE1, unsafe { &mut *core::ptr::addr_of_mut!(CORE1_STACK) }, move || audio::run(a));

    // ---- CEC on a high-priority executor ----
    interrupt::SWI_IRQ_1.set_priority(Priority::P1);
    let high = EXECUTOR_HIGH.start(interrupt::SWI_IRQ_1);
    let mut cec_pin = Flex::new(p.PIN_27);
    cec_pin.set_pull(Pull::None);
    high.spawn(cec_task(CecPhy::new(cec_pin, cec::TV)).unwrap());

    // ---- everything else ----
    let ctl_cfg = {
        let mut c = i2c_slave::Config::default();
        c.addr = ctl::addr_for_slot(slot) as u16;
        c.general_call = false;
        c.sda_pullup = false;
        c.scl_pullup = false;
        c
    };
    let ctl_bus = I2cSlave::new(p.I2C0, p.PIN_5, p.PIN_4, Irqs, ctl_cfg);
    let ddc_cfg = {
        let mut c = i2c_slave::Config::default();
        c.addr = 0x50;
        c.general_call = false;
        c.sda_pullup = false;
        c.scl_pullup = false;
        c
    };
    let ddc = I2cSlave::new(p.I2C1, p.PIN_7, p.PIN_6, Irqs, ddc_cfg);

    let updater = Updater::new(p.FLASH);
    match updater.boot {
        Boot::Trial => plog!("new firmware, on trial"),
        Boot::RolledBack => plog!("the last update failed its trial: old firmware restored"),
        _ => {}
    }

    let sense = Input::new(p.PIN_15, Pull::None);
    let gate = Output::new(p.PIN_14, Level::High); // high = hot plug held low
    let mut attn = Flex::new(p.PIN_3);
    attn.set_low();
    attn.set_as_input();

    let Pio { mut common, sm0, .. } = Pio::new(p.PIO1, Irqs);
    let ws_prog = PioWs2812Program::new(&mut common);
    let led: PioWs2812<'static, PIO1, 0, 1, Rgb> =
        PioWs2812::with_color_order(&mut common, sm0, p.DMA_CH4, Irqs, p.PIN_16, &ws_prog);
    core::mem::forget(common);

    let executor = EXECUTOR.init(Executor::new());
    executor.run(move |spawner: Spawner| {
        spawner.spawn(ctl_task(ctl_bus, attn, updater, tag).unwrap());
        spawner.spawn(ddc_task(ddc).unwrap());
        spawner.spawn(hotplug_task(sense, gate).unwrap());
        spawner.spawn(led_task(led, slot).unwrap());
        spawner.spawn(watchdog_task(watchdog).unwrap());
    })
}

fn now_ms() -> u64 {
    Instant::now().as_millis()
}

fn status() -> Status {
    Status {
        flags: FLAGS.load(Relaxed),
        source: SOURCE.load(Relaxed),
        amp_pa: AMP_PA.load(Relaxed),
        delay_ms: DELAY_MS.load(Relaxed),
        link_rate: LINK_RATE.load(Relaxed),
        link_resyncs: LINK_RESYNCS.load(Relaxed),
        uptime_s: (now_ms() / 1000) as u32 - BOOT_TIME.load(Relaxed),
    }
}

// ---------------------------------------------------------------------------------------------

#[embassy_executor::task]
async fn cec_task(mut phy: CecPhy) {
    let mut tv = Tv::new(earc_common::edid::NAME);
    let mut queue: heapless::Deque<Msg, 8> = heapless::Deque::new();
    // The parent's message, first in line, and what follows it.
    let mut asked: Option<Msg> = None;
    let mut sent_to = cec::BROADCAST;
    let mut then: heapless::Deque<Msg, 2> = heapless::Deque::new();

    let log_msg = |dir: &str, m: &Msg, note: &str| {
        let mut s = Line(heapless::String::new());
        let _ = m.describe(&mut s);
        plog!("CEC {} {}{}", dir, s.0.as_str(), note);
    };

    loop {
        // Follow hot plug.
        let hp = has_flag(flag::HOTPLUG) && has_flag(flag::AMP_5V);
        if hp && !tv.is_started() {
            tv.start(now_ms());
            queue.clear();
        } else if !hp && tv.is_started() {
            tv.stop();
            queue.clear();
            then.clear();
            if asked.take().is_some() {
                CEC_STATUS.lock(|s| s.borrow_mut().result = CecResult::NoAmp);
            }
        }
        if asked.is_none() && then.is_empty() {
            if let Some((id, m)) = CEC_SEND.lock(|c| c.borrow_mut().take()) {
                CEC_STATUS.lock(|s| {
                    let mut s = s.borrow_mut();
                    s.id = id;
                    s.reply_len = 0;
                    s.result = if hp { CecResult::Pending } else { CecResult::NoAmp };
                });
                if hp {
                    asked = Some(m);
                    if m.opcode() == Some(cec::op::USER_CONTROL_PRESSED) {
                        // Never leave a key held down.
                        let _ = then.push_back(Msg::new(cec::TV, m.to(), &[cec::op::USER_CONTROL_RELEASED]));
                        let _ = then.push_back(Msg::new(cec::TV, m.to(), &[cec::op::GIVE_AUDIO_STATUS]));
                    }
                }
            }
        }
        match CEC_CMD.swap(0, Relaxed) {
            1 => {
                plog!("CEC asked to start ARC");
                tv.request_arc(now_ms())
            }
            2 => {
                plog!("CEC asked to end ARC");
                for m in tv.terminate_arc().iter() {
                    let _ = queue.push_back(*m);
                }
            }
            _ => {}
        }
        for m in tv.tick(now_ms()).iter() {
            let _ = queue.push_back(*m);
        }

        let edge = if let Some(m) = asked.or(then.front().copied()).or(queue.front().copied()) {
            match phy.transmit(&m).await {
                TxOutcome::Done(r) => {
                    if asked.take().is_some() {
                        CEC_STATUS.lock(|s| {
                            s.borrow_mut().result = match r {
                                TxResult::Ack => CecResult::Ack,
                                TxResult::Nack => CecResult::Nack,
                                TxResult::Failed => CecResult::Failed,
                            }
                        });
                        sent_to = m.to();
                    } else if then.pop_front().is_none() {
                        queue.pop_front();
                    }
                    let note = match r {
                        TxResult::Ack => "",
                        TxResult::Nack => "  (no answer)",
                        TxResult::Failed => "  (failed)",
                    };
                    log_msg("TX", &m, note);
                    tv.on_tx_result(&m, r);
                    None
                }
                TxOutcome::Busy(t) => Some(t),
            }
        } else {
            match embassy_futures::select::select(phy.wait_fall(), Timer::after(Duration::from_millis(50))).await {
                embassy_futures::select::Either::First(t) => Some(t),
                embassy_futures::select::Either::Second(_) => None,
            }
        };

        if let Some(t0) = edge {
            let got = phy.receive(t0).await;
            if let Err(f) = &got {
                if hp {
                    plog!("CEC RX broke at step {}, {} us, {} glitches", f.step, f.us, phy.glitches);
                }
            }
            if let Ok(rx) = got {
                log_msg("RX", &rx.msg, "");
                // Only act on messages for us or for everyone.
                if rx.acked || rx.msg.is_broadcast() {
                    let answers = sent_to == cec::BROADCAST || rx.msg.from() == sent_to;
                    if answers && rx.msg.opcode().is_some_and(|o| !cec::is_question(o)) {
                        CEC_STATUS.lock(|s| {
                            let mut s = s.borrow_mut();
                            if s.result == CecResult::Ack && s.reply_len == 0 {
                                s.reply_len = rx.msg.len as u8;
                                s.reply = rx.msg.data;
                            }
                        });
                    }
                    for m in tv.on_message(&rx.msg, now_ms()).iter() {
                        let _ = queue.push_back(*m);
                    }
                }
            }
        }

        set_flag(flag::AMP_SEEN, tv.amp_pa.is_some());
        AMP_PA.store(tv.amp_pa.unwrap_or(0xFFFF), Relaxed);
        CEC_STATUS.lock(|s| s.borrow_mut().set_audio(tv.audio_status));
        let arc_was = has_flag(flag::ARC_ON);
        let arc_now = tv.arc == cec::ArcState::On;
        if arc_now != arc_was {
            plog!("ARC {}", if arc_now { "on" } else { "off" });
        }
        set_flag(flag::ARC_ON, arc_now);
        set_flag(flag::SYSTEM_AUDIO, tv.system_audio);
    }
}

#[embassy_executor::task]
async fn hotplug_task(sense: Input<'static>, mut gate: Output<'static>) {
    let mut five_v_since: Option<Instant> = None;
    let mut last_5v = false;
    let mut last_hp = false;
    let mut replug_until: Option<Instant> = None;
    loop {
        let now = Instant::now();
        let five_v = sense.is_high();
        if five_v != last_5v {
            plog!("amp 5 V {}", if five_v { "on" } else { "off" });
            last_5v = five_v;
            if !five_v {
                set_flag(flag::EDID_READ, false);
            }
        }
        five_v_since = if five_v { five_v_since.or(Some(now)) } else { None };
        set_flag(flag::AMP_5V, five_v);

        let mode = HP_MODE.load(Relaxed);
        if mode == 2 {
            replug_until = Some(now + Duration::from_millis(1000));
            HP_MODE.store(3, Relaxed);
            plog!("hot plug: replug");
        }
        let in_replug = replug_until.is_some_and(|t| now < t);
        if !in_replug {
            replug_until = None;
        }
        let want = !in_replug
            && match mode {
                0 => false,
                1 => true,
                _ => five_v_since.is_some_and(|t| now - t >= Duration::from_millis(200)),
            };
        // Gate low lets the hot plug line rise.
        gate.set_level(if want { Level::Low } else { Level::High });
        if want != last_hp {
            plog!("hot plug {}", if want { "on" } else { "off" });
            last_hp = want;
            if !want {
                set_flag(flag::EDID_READ, false);
            }
        }
        set_flag(flag::HOTPLUG, want);
        Timer::after(Duration::from_millis(20)).await;
    }
}

#[embassy_executor::task]
async fn ddc_task(mut ddc: I2cSlave<'static, I2C1>) {
    let mut offset: u8 = 0;
    let mut buf = [0u8; 4];
    loop {
        let cmd = ddc.listen(&mut buf).await;
        let read = match cmd {
            Ok(Command::Write(n)) => {
                if n >= 1 {
                    offset = buf[0];
                }
                false
            }
            Ok(Command::WriteRead(n)) => {
                if n >= 1 {
                    offset = buf[0];
                }
                true
            }
            Ok(Command::Read) => true,
            Ok(Command::GeneralCall(_)) => false,
            Err(_) => {
                ddc.reset();
                false
            }
        };
        if !read {
            continue;
        }
        let start = offset;
        // Serve bytes from the offset, wrapping at 256, until the amp stops reading.
        let mut sent: usize = 0;
        loop {
            let from = offset as usize;
            match ddc.respond_to_read(&EDID[from..]).await {
                Ok(ReadStatus::NeedMoreBytes) => {
                    sent += EDID.len() - from;
                    offset = 0;
                }
                Ok(ReadStatus::Done) => {
                    sent += EDID.len() - from;
                    offset = 0;
                    break;
                }
                Ok(ReadStatus::LeftoverBytes(left)) => {
                    let n = EDID.len() - from - left as usize;
                    sent += n;
                    offset = offset.wrapping_add(n as u8);
                    break;
                }
                Err(_) => {
                    ddc.reset();
                    break;
                }
            }
            if sent > 1024 {
                break;
            }
        }
        if !has_flag(flag::EDID_READ) {
            plog!("EDID read: {} bytes from offset {}", sent, start);
        }
        set_flag(flag::EDID_READ, true);
    }
}

#[embassy_executor::task]
async fn ctl_task(mut bus: I2cSlave<'static, I2C0>, mut attn: Flex<'static>, mut up: Updater, tag: earc_common::ota::Tag) {
    static BUF: StaticCell<[u8; ota::MAX_WRITE + 1]> = StaticCell::new();
    let buf = BUF.init([0; ota::MAX_WRITE + 1]);
    loop {
        // ATTN: open drain, pulled low only when the parent asks (link test).
        if ATTN_REQ.load(Relaxed) != 0 {
            attn.set_as_output();
        } else {
            attn.set_as_input();
        }
        set_flag(flag::ATTN, ATTN_REQ.load(Relaxed) != 0);
        set_flag(flag::LINK_CHECK, LINK_CHECK.load(Relaxed));
        up.poll();

        // The timeout is only there so that a trial ends even if the parent never calls.
        // It could cut a message short, but only when none has come for three seconds.
        let cmd = if up.boot == Boot::Trial && !up.recently_heard() {
            match embassy_time::with_timeout(Duration::from_secs(1), bus.listen(buf)).await {
                Ok(c) => c,
                Err(_) => continue,
            }
        } else {
            bus.listen(buf).await
        };
        match cmd {
            Ok(Command::WriteRead(n)) if n >= 1 => {
                respond(&mut bus, buf[0], &up, &tag).await;
                up.heard_parent();
            }
            Ok(Command::Read) => respond(&mut bus, reg::STATUS, &up, &tag).await,
            Ok(Command::Write(n)) if n >= 1 => match buf[0] {
                reg::OTA_BEGIN => {
                    up.rx.begin(&buf[1..n], up.boot == Boot::Trial);
                    if up.rx.active() {
                        plog!("receiving new firmware");
                        // Core 1 stops for every flash write, so leave silence in its ring.
                        SOURCE.store(Source::Silence as u8, Relaxed);
                    }
                }
                reg::OTA_DATA => up.rx.data(&buf[1..n], &mut up.flash),
                reg::OTA_COMMIT => up.rx.commit(&mut up.flash),
                reg::OTA_ABORT => up.rx.abort(),
                r => handle_write(r, &buf[1..n]),
            },
            Ok(_) => {}
            Err(_) => bus.reset(),
        }
    }
}

async fn respond(bus: &mut I2cSlave<'static, I2C0>, r: u8, up: &Updater, tag: &earc_common::ota::Tag) {
    let mut out = [0u8; ctl::LOG_CHUNK];
    let n = match r {
        reg::INFO => {
            let i = Info {
                slot: SLOT.load(Relaxed),
                kind: KIND.load(Relaxed),
                version: tag.version,
                boot: up.boot,
                build: tag.build,
            };
            out[..ctl::INFO_LEN].copy_from_slice(&i.encode());
            ctl::INFO_LEN
        }
        reg::OTA_STATUS => {
            let mut s = up.rx.status();
            if s.state == ota::RxState::Idle as u8 {
                s.next = LAST_MARK.load(Relaxed);
            }
            out[..8].copy_from_slice(&s.encode());
            8
        }
        reg::STATUS => {
            out[..16].copy_from_slice(&status().encode());
            16
        }
        reg::CEC_STATUS => {
            out[..ctl::CEC_STATUS_LEN].copy_from_slice(&CEC_STATUS.lock(|s| s.borrow().encode()));
            ctl::CEC_STATUS_LEN
        }
        reg::LOG => {
            let n = log_take(&mut out[1..]);
            out[0] = n as u8;
            ctl::LOG_CHUNK
        }
        reg::LINK_STATS => {
            let s = earc_common::link::PatternStats {
                frames: LINK_FRAMES.load(Relaxed),
                bit_errors: LINK_BIT_ERRORS.load(Relaxed),
                seq_errors: LINK_SEQ_ERRORS.load(Relaxed),
            };
            out[..12].copy_from_slice(&ctl::encode_link_stats(&s));
            12
        }
        _ => 1,
    };
    if bus.respond_and_fill(&out[..n], 0).await.is_err() {
        bus.reset();
    }
}

fn handle_write(r: u8, args: &[u8]) {
    let a0 = args.first().copied().unwrap_or(0);
    match r {
        reg::SET_DELAY if args.len() >= 2 => {
            let ms = u16::from_le_bytes([args[0], args[1]]).min(audio::MAX_DELAY_MS);
            if ms != DELAY_MS.load(Relaxed) {
                plog!("delay {} ms", ms);
            }
            DELAY_MS.store(ms, Relaxed);
        }
        reg::CEC_SEND if (3..=2 + cec::MAX_LEN - 1).contains(&args.len()) => {
            let m = Msg::new(cec::TV, args[1], &args[2..]);
            CEC_SEND.lock(|c| *c.borrow_mut() = Some((a0, m)));
        }
        reg::SET_SOURCE => {
            if let Some(s) = Source::from_u8(a0) {
                if s as u8 != SOURCE.load(Relaxed) {
                    plog!("source {}", s.name());
                }
                SOURCE.store(s as u8, Relaxed);
            }
        }
        reg::ATTN => ATTN_REQ.store(a0, Relaxed),
        reg::HOTPLUG => HP_MODE.store(a0.min(3), Relaxed),
        reg::CEC => CEC_CMD.store(a0, Relaxed),
        reg::LINK_CHECK => {
            LINK_CHECK.store(a0 != 0, Relaxed);
            LINK_CLEAR.store(true, Relaxed);
        }
        reg::REBOOT => {
            if a0 == 0xB0 {
                embassy_rp::rom_data::reset_to_usb_boot(0, 0);
            }
            update::full_reset();
        }
        _ => {}
    }
}

#[embassy_executor::task]
async fn led_task(mut led: PioWs2812<'static, PIO1, 0, 1, Rgb>, slot: u8) {
    fn dim(r: u8, g: u8, b: u8) -> [RGB8; 1] {
        [RGB8::new(r / 8, g / 8, b / 8)]
    }
    // Blink white once per slot number, so you can see which port it thinks it is.
    for _ in 0..=slot {
        led.write(&dim(255, 255, 255)).await;
        Timer::after(Duration::from_millis(200)).await;
        led.write(&dim(0, 0, 0)).await;
        Timer::after(Duration::from_millis(250)).await;
    }
    Timer::after(Duration::from_millis(500)).await;
    let mut tick = 0u32;
    loop {
        let f = FLAGS.load(Relaxed);
        let colour = if f & flag::AMP_5V == 0 {
            dim(255, 0, 0) // red: no amp
        } else if f & flag::ARC_ON != 0 {
            dim(0, 255, 0) // green: ARC on
        } else {
            dim(0, 0, 255) // blue: amp there, waiting
        };
        // A short white flash every 2 s while the link is running.
        let flash = f & flag::LINK != 0 && tick % 20 == 0;
        let c = if flash { dim(160, 160, 160) } else { colour };
        led.write(&c).await;
        tick = tick.wrapping_add(1);
        Timer::after(Duration::from_millis(100)).await;
    }
}

#[embassy_executor::task]
async fn watchdog_task(mut wd: Watchdog) {
    wd.start(Duration::from_secs(2));
    loop {
        wd.feed(Duration::from_secs(2));
        Timer::after(Duration::from_millis(500)).await;
    }
}
