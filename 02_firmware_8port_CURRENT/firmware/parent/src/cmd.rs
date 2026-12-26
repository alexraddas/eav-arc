//! Text commands, typed on the USB console or sent as UDP to port 4210.

use core::fmt::Write;
use core::sync::atomic::Ordering::Relaxed;

use earc_common::api::{cec_command, hex_bytes, CecRequest};
use earc_common::cec;
use earc_common::ctl::{reg, Source};
use earc_common::eav;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, IpEndpoint, Ipv4Address, Stack};
use embassy_time::{with_timeout, Duration, Instant, Timer};

use crate::monitor::{self, Cmd};
use crate::settings;
use crate::update::{self, SharedFlash};
use crate::streams;

pub type Reply = heapless::String<2048>;

pub struct Ctx {
    pub stack: Option<Stack<'static>>,
    pub flash: Option<&'static SharedFlash>,
    pub tag: Option<earc_common::ota::Tag>,
    /// The real parent firmware (streams, saved settings).
    pub full: bool,
    pub link_test: bool,
}

const HELP: &str = "\
status                     every port, and its stream on the real firmware
set <port|all> ch <n|off>  bridge channel for a port
set <port|all> delay <ms>  audio delay for a port (0 to 500)
save                       keep the settings after a restart
bridges                    list the EAV-Bridges on the network
version                    firmware on the parent and every port
log [port]                 the latest console lines, of one port or all
update <port|all>          send the stored port firmware to a port (upload it with earcctl)
tone|link|silence <port|all>   what a port plays
replug|hpon|hpoff|hpauto <port|all>   hot plug control
arc|noarc <port|all>       ask the amp to start or end ARC
cec <port> <name|hex>      send the amp a command (volume_up, ...) or a raw message (71)
check <port|all> on|off    count link test errors on a port (clears its counters)
fast|normal                link test speed: 6.144 or 3.072 MHz
netspeed fast|normal       network chip SPI 76.8 or 38.4 MHz (save, then reboot)
reboot | bootsel           restart the parent, or restart it into its USB bootloader
portreboot <port|all>      restart a port's Zero
";

fn parse_ports(s: Option<&str>) -> Option<(u8, core::ops::Range<usize>)> {
    match s? {
        "all" | "*" => Some((0xFF, 0..8)),
        n => {
            let n: usize = n.parse().ok()?;
            (1..=8).contains(&n).then(|| ((n - 1) as u8, n - 1..n))
        }
    }
}

pub async fn execute(line: &str, ctx: &mut Ctx, out: &mut Reply) {
    let mut w = line.split_whitespace();
    let Some(word) = w.next() else { return };
    let bad = |out: &mut Reply| {
        let _ = out.push_str("?  type help\n");
    };
    match word {
        "help" | "?" => {
            let _ = out.push_str(HELP);
        }
        "status" | "s" => status(ctx, out),
        "log" => match w.next() {
            None => crate::console::history("", out),
            p => {
                let Some((slot @ 0..8, _)) = parse_ports(p) else { return bad(out) };
                let mut n = heapless::String::<8>::new();
                let _ = write!(n, "port {}", slot + 1);
                crate::console::history(&n, out);
            }
        },
        "set" if ctx.full || ctx.link_test == false => {
            let Some((slot, range)) = parse_ports(w.next()) else { return bad(out) };
            match (w.next(), w.next()) {
                (Some("ch"), Some(v)) if ctx.full => {
                    let ch = if v == "off" { Some(0) } else { v.parse::<u16>().ok().filter(|&c| c <= eav::MAX_CHANNEL) };
                    let Some(ch) = ch else { return bad(out) };
                    settings::update(|s| range.clone().for_each(|i| s.channel[i] = ch));
                    let _ = writeln!(out, "ok (save to keep it)");
                }
                (Some("delay"), Some(v)) => {
                    let Ok(ms) = v.parse::<u16>() else { return bad(out) };
                    let ms = ms.min(500);
                    settings::update(|s| range.clone().for_each(|i| s.delay_ms[i] = ms));
                    monitor::send(Cmd::new(slot, reg::SET_DELAY, &ms.to_le_bytes()));
                    let _ = writeln!(out, "ok{}", if ctx.full { " (save to keep it)" } else { "" });
                }
                _ => bad(out),
            }
        }
        "save" if ctx.full => {
            let Some(flash) = ctx.flash else { return bad(out) };
            let _ = writeln!(
                out,
                "{}",
                match save(flash).await {
                    Some(true) => "saved",
                    Some(false) => "save failed",
                    None => "busy with an update, try again",
                }
            );
        }
        "version" if ctx.full => version(ctx, out),
        "update" if ctx.full => {
            let Some((_, range)) = parse_ports(w.next()) else { return bad(out) };
            if update::port_image().is_none() {
                let _ = out.push_str("no port firmware stored: upload it first\n");
                return;
            }
            let all = range.len() == 8;
            let slots = range.filter(|&i| !all || monitor::port(i).present).fold(0u8, |m, i| m | 1 << i);
            monitor::request_update(slots);
            let _ = out.push_str("ok\n");
        }
        "netspeed" if ctx.full => {
            let fast = match w.next() {
                Some("fast") => true,
                Some("normal") => false,
                _ => return bad(out),
            };
            settings::update(|s| s.fast_spi = fast);
            let _ = writeln!(out, "SPI {} MHz after save and reboot", if fast { "76.8" } else { "38.4" });
        }
        "bridges" => match ctx.stack {
            Some(stack) => bridges(stack, out).await,
            None => {
                let _ = out.push_str("no network in this program\n");
            }
        },
        "tone" | "link" | "silence" => {
            let Some((slot, _)) = parse_ports(w.next()) else { return bad(out) };
            let src = match word {
                "tone" => Source::Tone,
                "link" => Source::Link,
                _ => Source::Silence,
            };
            monitor::send(Cmd::new(slot, reg::SET_SOURCE, &[src as u8]));
            let _ = out.push_str("ok\n");
        }
        "replug" | "hpon" | "hpoff" | "hpauto" => {
            let Some((slot, _)) = parse_ports(w.next()) else { return bad(out) };
            let m = match word {
                "hpoff" => 0,
                "hpon" => 1,
                "replug" => 2,
                _ => 3,
            };
            monitor::send(Cmd::new(slot, reg::HOTPLUG, &[m]));
            let _ = out.push_str("ok\n");
        }
        "arc" | "noarc" => {
            let Some((slot, _)) = parse_ports(w.next()) else { return bad(out) };
            monitor::send(Cmd::new(slot, reg::CEC, &[if word == "arc" { 1 } else { 2 }]));
            let _ = out.push_str("ok\n");
        }
        "cec" => {
            let Some((slot @ 0..8, _)) = parse_ports(w.next()) else { return bad(out) };
            let rest = line.splitn(3, ' ').nth(2).unwrap_or("").trim();
            let (to, msg) = match cec_command(rest) {
                Some(CecRequest::Arc(on)) => {
                    monitor::send(Cmd::new(slot, reg::CEC, &[if on { 1 } else { 2 }]));
                    let _ = out.push_str("ok\n");
                    return;
                }
                Some(CecRequest::Send(to, msg)) => (to, msg),
                None => match hex_bytes(rest) {
                    Some(msg) => (cec::AUDIO_SYSTEM, msg),
                    None => return bad(out),
                },
            };
            match monitor::cec(slot, to, &msg, cec_wait(&msg)).await {
                None => {
                    let _ = out.push_str("the port didn't answer\n");
                }
                Some(s) => {
                    let _ = write!(out, "{:?}  ", s.result);
                    if s.reply_len > 0 {
                        let _ = cec::Msg::from_bytes(&s.reply[..s.reply_len as usize]).describe(out);
                    }
                    let _ = out.push('\n');
                }
            }
        }
        "check" => {
            let Some((slot, _)) = parse_ports(w.next()) else { return bad(out) };
            let on = !matches!(w.next(), Some("off"));
            monitor::send(Cmd::new(slot, reg::LINK_CHECK, &[on as u8]));
            let _ = out.push_str("ok\n");
        }
        "fast" | "normal" if ctx.link_test => {
            crate::linktx::FAST.store(word == "fast", Relaxed);
            monitor::send(Cmd::new(0xFF, reg::LINK_CHECK, &[1]));
            let _ = writeln!(out, "link clock {} MHz, counters cleared", if word == "fast" { "6.144" } else { "3.072" });
        }
        "portreboot" => {
            let Some((slot, _)) = parse_ports(w.next()) else { return bad(out) };
            monitor::send(Cmd::new(slot, reg::REBOOT, &[0]));
            let _ = out.push_str("ok\n");
        }
        "reboot" => {
            Timer::after(Duration::from_millis(100)).await;
            update::full_reset();
        }
        "bootsel" => {
            Timer::after(Duration::from_millis(100)).await;
            embassy_rp::rom_data::reset_to_usb_boot(0, 0);
        }
        _ => bad(out),
    }
}

/// One line each, `earcctl` reads this: name, version, state, build time, then remarks.
fn version(ctx: &Ctx, out: &mut Reply) {
    if let Some(t) = ctx.tag {
        let _ = writeln!(out, "parent: {}.{} {} build {}", t.version.0, t.version.1, update::boot().name(), t.build);
    }
    match update::port_image() {
        Some((h, _)) => {
            let t = h.tag;
            let _ = writeln!(out, "stored: {}.{} {} build {}, {} bytes", t.version.0, t.version.1, t.kind.name(), t.build, h.size);
        }
        None => {
            let _ = out.push_str("stored: none\n");
        }
    }
    for i in 0..8 {
        let p = monitor::port(i);
        let _ = write!(out, "port {}: ", i + 1);
        match p.info.filter(|_| p.present) {
            Some(f) => {
                let _ = write!(out, "{}.{} {} build {} {}", f.version.0, f.version.1, f.boot.name(), f.build, if f.kind == 1 { "self-test" } else { "port" });
            }
            None => {
                let _ = out.push_str("absent");
            }
        }
        let pr = monitor::progress(i);
        if !pr.is_empty() {
            let _ = write!(out, " | {}", pr.as_str());
        }
        let _ = out.push('\n');
    }
}

fn status(ctx: &Ctx, out: &mut Reply) {
    // Both lines rest high. Several looks, because a transfer pulls them low for moments.
    let seen = (0..2000).fold(0u32, |a, _| a | embassy_rp::pac::SIO.gpio_in(0).read());
    if seen >> 10 & 3 != 3 {
        let _ = writeln!(out, "control bus stuck: SDA {}, SCL {}", seen >> 10 & 1, seen >> 11 & 1);
    }
    if let Some(stack) = ctx.stack {
        match stack.config_v4() {
            Some(c) => {
                let _ = writeln!(out, "network: {}", c.address.address());
            }
            None => {
                let _ = writeln!(out, "network: link {}, no address yet", if stack.is_link_up() { "up" } else { "down" });
            }
        }
    }
    let _ = writeln!(
        out,
        "link: {} frames sent, {} underruns, audio core {}% busy",
        crate::linktx::FRAMES.load(Relaxed),
        crate::linktx::UNDERRUNS.load(Relaxed),
        crate::linktx::LOAD.load(Relaxed)
    );
    let _ = writeln!(
        out,
        "network chip: {} frames read, at most {} bytes waiting; longest stall {} us; {} transfers given up",
        embassy_net_wiznet::FRAMES_IN.load(Relaxed),
        embassy_net_wiznet::BACKLOG.swap(0, Relaxed),
        streams::STALL.swap(0, Relaxed),
        crate::net::STUCK.load(Relaxed)
    );
    let s = settings::get();
    for i in 0..8 {
        let _ = write!(out, "port {}: ", i + 1);
        if ctx.full {
            let st = &streams::STATS[i];
            let ch = s.channel[i];
            if ch == 0 {
                let _ = out.push_str("off | ");
            } else {
                let ppm = st.ppm_x10.load(Relaxed);
                let _ = write!(
                    out,
                    "ch {} {} delay {} ms, pkts {}, fill {} ({} to {}), {}{}.{} ppm, under {} over {}, gap {} ms | ",
                    ch,
                    if st.playing.load(Relaxed) { "playing" } else { "waiting" },
                    s.delay_ms[i],
                    st.packets.load(Relaxed),
                    st.fill.load(Relaxed),
                    st.low.swap(u32::MAX, Relaxed) as i32,
                    st.high.swap(0, Relaxed),
                    if ppm < 0 { "-" } else { "+" },
                    ppm.abs() / 10,
                    ppm.abs() % 10,
                    st.underruns.load(Relaxed),
                    st.overflows.load(Relaxed),
                    st.gap.swap(0, Relaxed) / 1000,
                );
            }
        }
        let mut line = heapless::String::<128>::new();
        monitor::status_line(i, &mut line);
        let _ = writeln!(out, "{}", line.as_str());
    }
}

/// How long to wait for an answer to a CEC message. A key press is answered by the volume, if at all.
pub fn cec_wait(msg: &[u8]) -> Duration {
    Duration::from_millis(if msg.first() == Some(&cec::op::USER_CONTROL_PRESSED) { 500 } else { 1000 })
}

/// Write the settings to the flash. `None` if an update is using it.
pub async fn save(flash: &SharedFlash) -> Option<bool> {
    let flash = flash.try_lock().ok()?;
    // Fill the link with silence first: core 1 pauses while the flash is written.
    streams::MUTE.store(true, Relaxed);
    Timer::after(Duration::from_millis(20)).await;
    let quiet = crate::net::SPI_QUIET.lock().await;
    let ok = flash.lock(|f| settings::save(&mut f.borrow_mut()));
    drop(quiet);
    streams::MUTE.store(false, Relaxed);
    Some(ok)
}

async fn bridges(stack: Stack<'static>, out: &mut Reply) {
    let all = discover(stack).await;
    for (ip, b) in &all {
        let _ = write!(out, "{}  {}  {}", ip, if b.is_transmitter() { "transmitter" } else { "receiver   " }, b.hostname());
        if let Some(ch) = b.channel {
            let g = eav::group_for_channel(ch);
            let _ = write!(out, "  channel {} -> {}.{}.{}.{}", ch, g[0], g[1], g[2], g[3]);
        }
        let _ = out.push('\n');
    }
    let _ = writeln!(out, "{} bridges answered", all.len());
}

/// Ask the EAV-Bridges on this network to report. Takes 1.5 s.
pub async fn discover(stack: Stack<'static>) -> heapless::Vec<(IpAddress, eav::Bridge), 16> {
    // One search at a time: they share a port.
    static BUFS: embassy_sync::mutex::Mutex<embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex, ([u8; 4096], [u8; 64])> = embassy_sync::mutex::Mutex::new(([0; 4096], [0; 64]));
    let mut bufs = BUFS.lock().await;
    let (rx_buf, tx_buf) = &mut *bufs;
    let mut found: heapless::Vec<(IpAddress, eav::Bridge), 16> = heapless::Vec::new();
    let mut rx_meta = [PacketMetadata::EMPTY; 8];
    let mut tx_meta = [PacketMetadata::EMPTY; 2];
    let mut sock = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf[..], &mut tx_meta, &mut tx_buf[..]);
    if sock.bind(eav::DISCOVERY_REPLY_PORT).is_err() {
        return found;
    }
    let g = eav::DISCOVERY_GROUP;
    let to = IpEndpoint::new(IpAddress::Ipv4(Ipv4Address::new(g[0], g[1], g[2], g[3])), eav::DISCOVERY_PORT);
    for _ in 0..3 {
        let _ = sock.send_to(&eav::DISCOVERY_REQUEST, to).await;
        let round_end = Instant::now() + Duration::from_millis(500);
        loop {
            let left = round_end.saturating_duration_since(Instant::now());
            let mut buf = [0u8; 400];
            let Ok(Ok((n, meta))) = with_timeout(left, sock.recv_from(&mut buf)).await else { break };
            if found.iter().any(|(ip, _)| *ip == meta.endpoint.addr) {
                continue;
            }
            if let Some(b) = eav::parse_discovery_reply(&buf[..n]) {
                let _ = found.push((meta.endpoint.addr, b));
            }
        }
    }
    found
}
