//! The HTTP API on port 80, for home control systems. See `API.md`.

use core::fmt::Write;
use core::sync::atomic::Ordering::Relaxed;

use earc_common::api::{self, json_str, CecRequest, Refusal, Route};
use earc_common::ctl::{flag, reg, CecResult, Source};
use earc_common::ota::Tag;
use embassy_net::tcp::TcpSocket;
use embassy_net::Stack;
use embassy_time::{with_timeout, Duration, Instant, Timer};
use static_cell::ConstStaticCell;

use crate::monitor::{self, Cmd};
use crate::update::SharedFlash;
use crate::{board, cmd, linktx, settings, streams};

type Out = heapless::String<4096>;

struct Bufs {
    rx: [u8; 1024],
    tx: [u8; 2048],
    buf: [u8; 2048],
    out: Out,
}

/// How many requests can be served at the same time.
pub const CONNECTIONS: usize = 2;

fn port_json(i: usize, out: &mut Out) -> core::fmt::Result {
    let (s, p, st) = (settings::get(), monitor::port(i), &streams::STATS[i]);
    let on = |b: u16| p.present && p.status.flags & b != 0;
    let source = if p.present { Source::from_u8(p.status.source).map_or("unknown", |s| s.name()) } else { "none" };
    write!(
        out,
        "{{\"port\":{},\"fitted\":{},\"channel\":{},\"streaming\":{},\"delay_ms\":{},\"source\":\"{}\",\"amp_connected\":{},\"amp_answered\":{},\"arc\":{},\"link_locked\":{},\"underruns\":{},\"volume\":",
        i + 1,
        p.present,
        s.channel[i],
        s.channel[i] != 0 && st.playing.load(Relaxed),
        s.delay_ms[i],
        source,
        on(flag::AMP_5V),
        on(flag::AMP_SEEN),
        on(flag::ARC_ON),
        on(flag::LINK_CLOCK),
        st.underruns.load(Relaxed),
    )?;
    match p.cec.volume.filter(|_| on(flag::AMP_5V)) {
        Some(v) => write!(out, "{},\"muted\":{}}}", v, p.cec.muted),
        None => out.write_str("null,\"muted\":null}"),
    }
}

fn status_json(tag: &Tag, out: &mut Out) -> core::fmt::Result {
    write!(
        out,
        "{{\"id\":\"{}\",\"firmware\":\"{}.{}\",\"build\":{},\"uptime_s\":{},\"audio_load\":{},\"link_underruns\":{},\"ports\":[",
        board::host_name().as_str(),
        tag.version.0,
        tag.version.1,
        tag.build,
        Instant::now().as_secs(),
        linktx::LOAD.load(Relaxed),
        linktx::UNDERRUNS.load(Relaxed),
    )?;
    for i in 0..8 {
        if i > 0 {
            out.write_char(',')?;
        }
        port_json(i, out)?;
    }
    out.write_str("]}")
}

async fn bridges_json(stack: Stack<'static>, out: &mut Out) -> core::fmt::Result {
    out.write_str("{\"bridges\":[")?;
    for (i, (ip, b)) in cmd::discover(stack).await.iter().enumerate() {
        if i > 0 {
            out.write_char(',')?;
        }
        write!(out, "{{\"address\":\"{}\",\"role\":\"{}\",\"name\":", ip, if b.is_transmitter() { "transmitter" } else { "receiver" })?;
        json_str(out, b.hostname())?;
        match b.channel {
            Some(c) => write!(out, ",\"channel\":{}}}", c)?,
            None => out.write_str(",\"channel\":null}")?,
        }
    }
    out.write_str("]}")
}

async fn answer(b: &[u8], h: &api::Head<'_>, stack: Stack<'static>, flash: &'static SharedFlash, tag: &Tag, out: &mut Out) -> Result<(), Refusal> {
    const LONG: Refusal = (500, "answer too long");
    match api::route(h)? {
        Route::Status => status_json(tag, out).map_err(|_| LONG)?,
        Route::Bridges => bridges_json(stack, out).await.map_err(|_| LONG)?,
        Route::Port(i) => port_json(i, out).map_err(|_| LONG)?,
        Route::SetPort(i) => {
            let c = api::parse_change(&b[h.len..]).map_err(|e| (400, e))?;
            if c.source.is_some() && !monitor::port(i).present {
                return Err((409, "no module answers in this port"));
            }
            settings::update(|s| {
                s.channel[i] = c.channel.unwrap_or(s.channel[i]);
                s.delay_ms[i] = c.delay_ms.unwrap_or(s.delay_ms[i]);
            });
            // An empty port gets its delay when a module appears.
            if let Some(ms) = c.delay_ms.filter(|_| monitor::port(i).present) {
                monitor::send(Cmd::new(i as u8, reg::SET_DELAY, &ms.to_le_bytes()));
            }
            if let Some(src) = c.source {
                monitor::send(Cmd::new(i as u8, reg::SET_SOURCE, &[src as u8]));
            }
            port_json(i, out).map_err(|_| LONG)?;
        }
        Route::Replug(i) => {
            if !monitor::port(i).present {
                return Err((409, "no module answers in this port"));
            }
            monitor::send(Cmd::new(i as u8, reg::HOTPLUG, &[2]));
            out.push_str("{\"ok\":true}").map_err(|_| LONG)?;
        }
        Route::Cec(i) => {
            let r = api::parse_cec(&b[h.len..]).map_err(|e| (400, e))?;
            let p = monitor::port(i);
            if !p.present || p.status.flags & flag::AMP_5V == 0 {
                return Err((409, "no amp connected to this port"));
            }
            if monitor::updating() {
                return Err((409, "a port is being updated, try again"));
            }
            match r {
                CecRequest::Arc(on) => {
                    monitor::send(Cmd::new(i as u8, reg::CEC, &[if on { 1 } else { 2 }]));
                    out.push_str("{\"result\":\"requested\",\"reply\":null}").map_err(|_| LONG)?;
                }
                CecRequest::Send(to, msg) => {
                    let s = monitor::cec(i as u8, to, &msg, cmd::cec_wait(&msg)).await.ok_or((504, "the port didn't answer"))?;
                    let result = match s.result {
                        CecResult::Ack => "ack",
                        CecResult::Nack => "no_answer",
                        CecResult::Failed => "failed",
                        CecResult::NoAmp => return Err((409, "no amp connected to this port")),
                        CecResult::Pending => return Err((504, "the CEC line is busy")),
                    };
                    write!(out, "{{\"result\":\"{}\",\"reply\":", result).map_err(|_| LONG)?;
                    if s.reply_len == 0 {
                        out.push_str("null}").map_err(|_| LONG)?;
                    } else {
                        for (k, b) in s.reply[..s.reply_len as usize].iter().enumerate() {
                            write!(out, "{}{:02X}", if k == 0 { "\"" } else { " " }, b).map_err(|_| LONG)?;
                        }
                        out.push_str("\"}").map_err(|_| LONG)?;
                    }
                }
            }
        }
        Route::Save => match cmd::save(flash).await {
            Some(true) => out.push_str("{\"ok\":true}").map_err(|_| LONG)?,
            Some(false) => return Err((500, "save failed")),
            None => return Err((409, "busy with an update, try again")),
        },
    }
    Ok(())
}

/// Read one request and write its answer to `out`. `None` if the other side went away.
async fn serve(sock: &mut TcpSocket<'_>, buf: &mut [u8], stack: Stack<'static>, flash: &'static SharedFlash, tag: &Tag, out: &mut Out) -> Option<u16> {
    let mut n = 0;
    let refused = loop {
        match api::parse_head(&buf[..n]) {
            Err(e) => break e,
            Ok(Some(h)) if n >= h.len + h.body_len => match answer(&buf[..h.len + h.body_len], &h, stack, flash, tag, out).await {
                Ok(()) => return Some(200),
                Err(e) => break e,
            },
            Ok(_) if n == buf.len() => break (431, "request too long"),
            Ok(_) => {}
        }
        match sock.read(&mut buf[n..]).await {
            Ok(k) if k > 0 => n += k,
            _ => return None,
        }
    };
    out.clear();
    let _ = write!(out, "{{\"error\":\"{}\"}}", refused.1);
    Some(refused.0)
}

#[embassy_executor::task(pool_size = CONNECTIONS)]
pub async fn task(stack: Stack<'static>, flash: &'static SharedFlash, tag: Tag) -> ! {
    use embedded_io_async::Write as _;
    // Not in the task itself: that is built on the stack, which has no room for them.
    static BUFS: [ConstStaticCell<Bufs>; CONNECTIONS] = [const { ConstStaticCell::new(Bufs { rx: [0; 1024], tx: [0; 2048], buf: [0; 2048], out: Out::new() }) }; CONNECTIONS];
    let Some(Bufs { rx, tx, buf, out }) = BUFS.iter().find_map(|b| b.try_take()) else { core::future::pending().await };
    loop {
        let mut sock = TcpSocket::new(stack, &mut rx[..], &mut tx[..]);
        sock.set_timeout(Some(Duration::from_secs(5)));
        if sock.accept(api::PORT).await.is_err() {
            Timer::after(Duration::from_millis(200)).await;
            continue;
        }
        out.clear();
        // The limit ends a client that sends its request a byte at a time.
        let _ = with_timeout(Duration::from_secs(10), async {
            let Some(status) = serve(&mut sock, &mut buf[..], stack, flash, &tag, out).await else { return };
            let mut head = heapless::String::<192>::new();
            let _ = write!(
                head,
                "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                status,
                api::reason(status),
                out.len()
            );
            if sock.write_all(head.as_bytes()).await.is_ok() && sock.write_all(out.as_bytes()).await.is_ok() {
                let _ = sock.flush().await;
            }
        })
        .await;
        sock.close();
        // Wait for the other side to close too: resetting now could cost it the answer.
        let _ = with_timeout(Duration::from_secs(1), async { while matches!(sock.read(&mut buf[..]).await, Ok(n) if n > 0) {} }).await;
        sock.abort();
        let _ = with_timeout(Duration::from_millis(200), sock.flush()).await;
    }
}
