//! Announces the board on the local network as `eav-arc-xxxx.local`, service `_eav-arc._udp`.

use core::fmt::Write;

use earc_common::mdns::{Responder, To, GROUP, PORT};
use earc_common::ota::{Tag, UPLOAD_PORT};
use embassy_futures::select::{select, Either};
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, IpEndpoint, Ipv4Address, Stack};
use embassy_time::{Duration, Instant, Timer};
use static_cell::ConstStaticCell;

use crate::{board, say};

#[embassy_executor::task]
pub async fn task(stack: Stack<'static>, control_port: u16, tag: Tag) -> ! {
    static RX: ConstStaticCell<[u8; 4096]> = ConstStaticCell::new([0; 4096]);
    static TX: ConstStaticCell<[u8; 1024]> = ConstStaticCell::new([0; 1024]);
    static RX_META: ConstStaticCell<[PacketMetadata; 16]> = ConstStaticCell::new([PacketMetadata::EMPTY; 16]);
    static TX_META: ConstStaticCell<[PacketMetadata; 4]> = ConstStaticCell::new([PacketMetadata::EMPTY; 4]);
    static BUFS: ConstStaticCell<([u8; 1500], [u8; 512])> = ConstStaticCell::new(([0; 1500], [0; 512]));
    let mut sock = UdpSocket::new(stack, RX_META.take(), RX.take(), TX_META.take(), TX.take());
    sock.set_hop_limit(Some(255));
    sock.bind(PORT).unwrap();
    let (inp, out) = BUFS.take();

    let host = board::host_name();
    let mut fw = heapless::String::<24>::new();
    let _ = write!(fw, "fw={}.{}", tag.version.0, tag.version.1);
    let mut up = heapless::String::<24>::new();
    let _ = write!(up, "update={}", UPLOAD_PORT);
    let mut http = heapless::String::<24>::new();
    let _ = write!(http, "api={}", earc_common::api::PORT);
    let txt = [fw.as_str(), up.as_str(), http.as_str()];
    let group = IpEndpoint::new(IpAddress::Ipv4(Ipv4Address::new(GROUP[0], GROUP[1], GROUP[2], GROUP[3])), PORT);

    let mut ip: Option<Ipv4Address> = None;
    let mut announce_at = Instant::MAX;
    let mut announces_left = 0u8;
    loop {
        let now_ip = stack.config_v4().map(|c| c.address.address());
        if now_ip != ip {
            ip = now_ip;
            if let Some(ip) = ip {
                let _ = stack.join_multicast_group(group.addr);
                say!("on the network as {}.local, {}", host.as_str(), ip);
                announces_left = 3;
                announce_at = Instant::now();
            }
        }
        let Some(addr) = ip else {
            Timer::after(Duration::from_millis(250)).await;
            continue;
        };
        let r = Responder { host: &host, ip: addr.octets(), port: control_port, txt: &txt };
        if Instant::now() >= announce_at {
            let n = r.announce(out);
            let _ = sock.send_to(&out[..n], group).await;
            announces_left = announces_left.saturating_sub(1);
            announce_at = if announces_left > 0 { Instant::now() + Duration::from_secs(1) } else { Instant::MAX };
        }
        match select(sock.recv_from(inp), Timer::after(Duration::from_millis(500))).await {
            Either::First(Ok((n, meta))) => {
                if let Some((len, to)) = r.answer(&inp[..n], meta.endpoint.port, out) {
                    let dest = if to == To::Group { group } else { meta.endpoint };
                    let _ = sock.send_to(&out[..len], dest).await;
                }
            }
            Either::First(Err(_)) | Either::Second(_) => {}
        }
    }
}
