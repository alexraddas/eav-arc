//! earcctl: find the 8-port ARC boards, send them commands, update their firmware.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use earc_common::mdns::{self, rtype};
use earc_common::ota::{vectors_ok, Crc32, Header, Tag, UPLOAD_PORT};

const CONTROL_PORT: u16 = 4210;
const USAGE: &str = "\
earcctl find                               list the boards on this network
earcctl <board> <command...>               send a command, for example: status, version, set 1 ch 3
earcctl <board> upgrade <file.bin> [ports] update the firmware and wait until it is confirmed
                                           parent.bin updates the parent; port.bin updates the
                                           ports: all (the default) or a list such as 1,2,5
<board> is a name (eav-arc-xxxx.local), an address, or - for the only board on this network";

type Res<T> = Result<T, String>;

fn main() {
    let a: Vec<String> = env::args().skip(1).collect();
    let a: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
    let r = match a[..] {
        ["find"] => find().map(|b| {
            for (host, ip, txt) in &b {
                println!("{host}.local  {ip}  {txt}");
            }
            if b.is_empty() {
                println!("no boards answered");
            }
        }),
        [board, "upgrade", file] => resolve(board).and_then(|ip| upgrade(ip, file, "all")),
        [board, "upgrade", file, ports] => resolve(board).and_then(|ip| upgrade(ip, file, ports)),
        [board, ref cmd @ ..] if !cmd.is_empty() => resolve(board).and_then(|ip| command(ip, &cmd.join(" "))).map(|s| print!("{s}")),
        _ => {
            eprintln!("{USAGE}");
            process::exit(2)
        }
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        process::exit(1);
    }
}

fn find() -> Res<Vec<(String, Ipv4Addr, String)>> {
    let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    let mut q = [0u8; 128];
    let n = mdns::service_query(&mut q);
    let mut found: Vec<(String, Ipv4Addr, String)> = vec![];
    for _ in 0..3 {
        s.send_to(&q[..n], (Ipv4Addr::from(mdns::GROUP), mdns::PORT)).map_err(|e| format!("mDNS query: {e}"))?;
        let end = Instant::now() + Duration::from_millis(500);
        while let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
            s.set_read_timeout(Some(left)).unwrap();
            let mut b = [0u8; 1500];
            let Ok((n, _)) = s.recv_from(&mut b) else { break };
            let (mut host, mut ip, mut txt) = (None, None, String::new());
            mdns::records(&b[..n], |name, ty, d| match ty {
                rtype::A if d.len() == 4 => {
                    host = name.as_str().strip_suffix(".local").map(str::to_string);
                    ip = Some(Ipv4Addr::new(d[0], d[1], d[2], d[3]));
                }
                rtype::TXT => {
                    let mut d = d;
                    while let Some((&l, rest)) = d.split_first() {
                        let l = (l as usize).min(rest.len());
                        txt += &format!("{} ", String::from_utf8_lossy(&rest[..l]));
                        d = &rest[l..];
                    }
                }
                _ => {}
            });
            if let (Some(h), Some(ip)) = (host, ip) {
                if !found.iter().any(|f| f.0 == h) {
                    found.push((h, ip, txt.trim().to_string()));
                }
            }
        }
    }
    Ok(found)
}

fn resolve(board: &str) -> Res<Ipv4Addr> {
    if board == "-" {
        let f = find()?;
        return match f.len() {
            1 => Ok(f[0].1),
            0 => Err("no boards answered".into()),
            n => Err(format!("{n} boards answered, name one (see: earcctl find)")),
        };
    }
    let all = (board, CONTROL_PORT).to_socket_addrs().map_err(|e| format!("{board}: {e}"))?;
    all.filter_map(|a| if let SocketAddr::V4(a) = a { Some(*a.ip()) } else { None }).next().ok_or(format!("{board}: no IPv4 address"))
}

/// Send one command and collect the reply, which may be several packets.
fn ask(ip: Ipv4Addr, line: &str, wait: Duration) -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect((ip, CONTROL_PORT)).ok()?;
    s.send(line.as_bytes()).ok()?;
    let mut out = Vec::new();
    let mut b = [0u8; 2000];
    s.set_read_timeout(Some(wait)).ok()?;
    while let Ok(n) = s.recv(&mut b) {
        out.extend_from_slice(&b[..n]);
        if n < 1400 {
            break;
        }
        s.set_read_timeout(Some(Duration::from_millis(200))).ok()?;
    }
    (!out.is_empty()).then(|| String::from_utf8_lossy(&out).into_owned())
}

fn command(ip: Ipv4Addr, line: &str) -> Res<String> {
    ask(ip, line, Duration::from_secs(4)).ok_or(format!("{ip} did not answer"))
}

/// One line of the `version` reply.
#[derive(Debug)]
struct Line {
    version: String,
    state: String,
    build: u32,
    progress: String,
}

fn version_line(reply: &str, name: &str) -> Option<Line> {
    let l = reply.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))?;
    let (l, progress) = l.split_once(" | ").unwrap_or((l, ""));
    let w: Vec<&str> = l.split_whitespace().collect();
    let (version, state, build) = match w[..] {
        [v, s, "build", b, ..] => (v, s, b.parse().ok()?),
        _ => (w.first().copied().unwrap_or(""), "", 0),
    };
    Some(Line { version: version.into(), state: state.into(), build, progress: progress.into() })
}

fn upgrade(ip: Ipv4Addr, file: &str, ports: &str) -> Res<()> {
    let image = fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let tag = Tag::find(&image).ok_or(format!("{file} is not an update image (use out/update/*.bin, not a .uf2)"))?;
    if !vectors_ok(tag.kind.layout(), &image[..8]) {
        return Err(format!("{file} is not laid out as an update image"));
    }
    let v = command(ip, "version")?;
    let old = version_line(&v, "parent").ok_or("this board's firmware cannot be updated over the network yet: load parent.uf2 by USB once")?;
    println!("{file}: {} firmware {}.{} build {}, {} bytes", tag.kind.name(), tag.version.0, tag.version.1, tag.build, image.len());

    let slots: Vec<usize> = if !tag.kind.is_port() {
        vec![]
    } else if ports == "all" {
        (1..=8).filter(|i| version_line(&v, &format!("port {i}")).is_some_and(|l| l.version != "absent")).collect()
    } else {
        ports.split(',').map(|p| p.parse().ok().filter(|p| (1..=8).contains(p)).ok_or(format!("bad port {p}"))).collect::<Res<_>>()?
    };
    if tag.kind.is_port() && slots.is_empty() {
        return Err("no ports are answering".into());
    }

    upload(ip, &image, tag)?;
    if tag.kind.is_port() {
        update_ports(ip, tag, &slots)
    } else {
        wait_parent(ip, tag, &old)
    }
}

fn upload(ip: Ipv4Addr, image: &[u8], tag: Tag) -> Res<()> {
    let io = |e: std::io::Error| format!("upload: {e}");
    let mut s = TcpStream::connect_timeout(&(ip, UPLOAD_PORT).into(), Duration::from_secs(5)).map_err(io)?;
    s.set_read_timeout(Some(Duration::from_secs(15))).map_err(io)?;
    s.set_write_timeout(Some(Duration::from_secs(15))).map_err(io)?;
    let h = Header { tag, size: image.len() as u32, crc: Crc32::of(image) };
    s.write_all(&h.encode()).map_err(io)?;
    let r = read_line(&mut s)?;
    if r != "ready" {
        return Err(r.trim_start_matches("error: ").into());
    }
    let mut sent = 0;
    for c in image.chunks(4096) {
        if let Err(e) = s.write_all(c) {
            // The board may have said why.
            return Err(read_line(&mut s).unwrap_or(io(e)));
        }
        sent += c.len();
        progress(&format!("uploading {}%", sent * 100 / image.len()));
    }
    let r = read_line(&mut s)?;
    println!();
    if r.starts_with("ok") {
        Ok(())
    } else {
        Err(r.trim_start_matches("error: ").into())
    }
}

fn read_line(s: &mut TcpStream) -> Res<String> {
    let mut out = Vec::new();
    let mut b = [0u8; 1];
    loop {
        match s.read(&mut b) {
            Ok(0) => return Err("the board closed the connection".into()),
            Ok(_) if b[0] == b'\n' => return Ok(String::from_utf8_lossy(&out).into_owned()),
            Ok(_) => out.push(b[0]),
            Err(e) => return Err(format!("upload: {e}")),
        }
    }
}

fn progress(s: &str) {
    print!("\r{s:<60}");
    let _ = std::io::stdout().flush();
}

fn wait_parent(ip: Ipv4Addr, tag: Tag, old: &Line) -> Res<()> {
    let start = Instant::now();
    // Do not mistake the old firmware's last moments for an answer.
    thread::sleep(Duration::from_secs(2));
    while start.elapsed() < Duration::from_secs(120) {
        progress(&format!("installing and restarting, {} s", start.elapsed().as_secs()));
        // This also confirms the new firmware.
        if let Some(l) = ask(ip, "version", Duration::from_secs(1)).and_then(|r| version_line(&r, "parent")) {
            if l.build == tag.build && l.state == "confirmed" {
                println!("\nparent now runs {} build {} (was {} build {}), confirmed", l.version, l.build, old.version, old.build);
                return Ok(());
            }
            if l.state == "rolled-back" {
                println!();
                return Err(format!("the new firmware did not come up; the board went back to {} build {}", l.version, l.build));
            }
        }
        thread::sleep(Duration::from_millis(500));
    }
    println!();
    Err("the board has not come back at this address after 2 minutes. If its address changed, try: earcctl find. Otherwise it returns to the old firmware by itself after 5 minutes".into())
}

fn update_ports(ip: Ipv4Addr, tag: Tag, slots: &[usize]) -> Res<()> {
    let mut failed = vec![];
    for &p in slots {
        let r = command(ip, &format!("update {p}"))?;
        if r.trim() != "ok" {
            return Err(r.trim().into());
        }
        let start = Instant::now();
        let mut result = Err("no confirmation after 3 minutes".to_string());
        while start.elapsed() < Duration::from_secs(180) {
            thread::sleep(Duration::from_millis(500));
            let Some(l) = ask(ip, "version", Duration::from_secs(1)).and_then(|r| version_line(&r, &format!("port {p}"))) else { continue };
            progress(&format!("port {p}: {}", if l.state == "trial" { "new firmware starting, on trial" } else { &l.progress }));
            if let Some(why) = l.progress.strip_prefix("failed: ") {
                result = Err(why.into());
                break;
            }
            if !l.progress.starts_with("sent") {
                continue; // still sending
            }
            if l.build == tag.build && l.state == "confirmed" && start.elapsed() > Duration::from_secs(12) {
                result = Ok(());
                break;
            }
            if l.state == "rolled-back" && start.elapsed() > Duration::from_secs(30) {
                result = Err("the new firmware failed its trial; the old one is back".into());
                break;
            }
        }
        match result {
            Ok(()) => println!("\rport {p}: {} firmware {}.{} build {}, confirmed{:20}", tag.kind.name(), tag.version.0, tag.version.1, tag.build, ""),
            Err(e) => {
                println!("\rport {p}: {e}{:30}", "");
                failed.push(p.to_string());
            }
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("not updated: port {}", failed.join(", ")))
    }
}
