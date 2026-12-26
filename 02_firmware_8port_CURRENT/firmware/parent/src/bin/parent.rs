//! The real parent firmware: receives up to eight EAV-Bridge streams, matches each one to the
//! link clock and sends it to its port. Settings are changed from the USB console or with UDP
//! text commands to port 4210 (for example `echo status | nc -u -w1 <ip> 4210`).
#![no_std]
#![no_main]

use core::sync::atomic::Ordering::Relaxed;

use earc_common::ctl::{reg, Source};
use earc_common::eav;
use earc_common::ota::{Kind, Tag, TAG_LEN};
use earc_parent::cmd::{self, Ctx, Reply};
use earc_parent::console::{self, LINES};
use earc_parent::ctlbus::CtlBus;
use earc_parent::linktx::{self, LinkPins};
use earc_parent::monitor::{self, Cmd};
use earc_parent::settings;
use earc_parent::update::{self, SharedFlash};
use earc_parent::streams::{self, Mixer, Producers};
use earc_parent::{api, board, mdns, net, say};
use embassy_executor::Spawner;
use embassy_futures::select::{select, Either};
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, Ipv4Address, Stack};
use embassy_rp::flash::Flash;
use embassy_rp::multicore::{spawn_core1, Stack as CoreStack};
use embassy_rp::peripherals::PIO1;
use embassy_rp::pio::Pio;
use embassy_rp::pio_programs::ws2812::{Grb, PioWs2812, PioWs2812Program};
use embassy_rp::watchdog::Watchdog;
use embassy_time::{Duration, Timer};
use smart_leds::RGB8;
use static_cell::{ConstStaticCell, StaticCell};

static TAG: [u8; TAG_LEN] = Tag::this(Kind::Parent).encode();

static mut CORE1_STACK: CoreStack<8192> = CoreStack::new();
pub const CONTROL_PORT: u16 = 4210;

fn on_found(slot: u8) -> heapless::Vec<Cmd, 4> {
    let s = settings::get();
    let mut v = heapless::Vec::new();
    let _ = v.push(Cmd::new(slot, reg::SET_SOURCE, &[Source::Link as u8]));
    let _ = v.push(Cmd::new(slot, reg::SET_DELAY, &s.delay_ms[slot as usize].to_le_bytes()));
    let _ = v.push(Cmd::new(slot, reg::LINK_CHECK, &[0]));
    v
}

#[embassy_executor::task]
async fn monitor_task(bus: CtlBus) -> ! {
    monitor::run(bus, monitor::Options { on_found: Some(on_found), link_stats_every: None, print_changes: true }).await
}

fn group(ch: u16) -> IpAddress {
    let g = eav::group_for_channel(ch);
    IpAddress::Ipv4(Ipv4Address::new(g[0], g[1], g[2], g[3]))
}

#[embassy_executor::task]
async fn audio_rx_task(stack: Stack<'static>, mut prods: Producers) -> ! {
    static RX_META: ConstStaticCell<[PacketMetadata; 64]> = ConstStaticCell::new([PacketMetadata::EMPTY; 64]);
    static RX_BUF: ConstStaticCell<[u8; 40_960]> = ConstStaticCell::new([0; 40_960]);
    static TX_META: ConstStaticCell<[PacketMetadata; 1]> = ConstStaticCell::new([PacketMetadata::EMPTY; 1]);
    static TX_BUF: ConstStaticCell<[u8; 16]> = ConstStaticCell::new([0; 16]);
    let mut sock = UdpSocket::new(
        stack,
        RX_META.take(),
        RX_BUF.take(),
        TX_META.take(),
        TX_BUF.take(),
    );
    sock.bind(eav::AUDIO_PORT).unwrap();
    let mut joined: heapless::Vec<u16, 8> = heapless::Vec::new();
    let mut buf = [0u8; 1600];
    loop {
        // Join and leave groups to match the settings.
        let s = settings::get();
        for (i, &ch) in s.channel.iter().enumerate() {
            streams::CHANNEL[i].store(ch, Relaxed);
        }
        for &ch in joined.clone().iter() {
            if !s.channel.contains(&ch) {
                let _ = stack.leave_multicast_group(group(ch));
                joined.retain(|&c| c != ch);
                say!("left channel {}", ch);
            }
        }
        for &ch in s.channel.iter() {
            if ch != 0 && !joined.contains(&ch) {
                match stack.join_multicast_group(group(ch)) {
                    Ok(_) => {
                        let _ = joined.push(ch);
                        say!("joined channel {}", ch);
                    }
                    Err(_) => say!("could not join channel {}", ch),
                }
            }
        }
        // Then receive for a while.
        let until = embassy_time::Instant::now() + Duration::from_millis(500);
        while embassy_time::Instant::now() < until {
            match select(sock.recv_from(&mut buf), Timer::at(until)).await {
                Either::First(Ok((n, meta))) => {
                    let ch = match meta.local_address {
                        Some(IpAddress::Ipv4(a)) => eav::channel_for_group(a.octets()),
                        _ => None,
                    };
                    if let Some(ch) = ch {
                        prods.push_packet(ch, &buf[..n]);
                    }
                }
                Either::First(Err(_)) => {}
                Either::Second(_) => break,
            }
        }
    }
}

#[embassy_executor::task]
async fn stall_task() -> ! {
    loop {
        let t = embassy_time::Instant::now() + Duration::from_millis(1);
        Timer::at(t).await;
        streams::STALL.fetch_max(t.elapsed().as_micros() as u32, Relaxed);
    }
}

#[embassy_executor::task]
async fn control_task(stack: Stack<'static>, flash: &'static SharedFlash) -> ! {
    static RX_META: ConstStaticCell<[PacketMetadata; 4]> = ConstStaticCell::new([PacketMetadata::EMPTY; 4]);
    static RX_BUF: ConstStaticCell<[u8; 1024]> = ConstStaticCell::new([0; 1024]);
    static TX_META: ConstStaticCell<[PacketMetadata; 4]> = ConstStaticCell::new([PacketMetadata::EMPTY; 4]);
    static TX_BUF: ConstStaticCell<[u8; 4096]> = ConstStaticCell::new([0; 4096]);
    let mut sock = UdpSocket::new(
        stack,
        RX_META.take(),
        RX_BUF.take(),
        TX_META.take(),
        TX_BUF.take(),
    );
    sock.bind(CONTROL_PORT).unwrap();
    let mut ctx = Ctx { stack: Some(stack), flash: Some(flash), full: true, link_test: false, tag: Some(update::tag(&TAG)) };
    let mut buf = [0u8; 256];
    loop {
        match select(LINES.receive(), sock.recv_from(&mut buf)).await {
            Either::First(line) => {
                let mut out = Reply::new();
                cmd::execute(&line, &mut ctx, &mut out).await;
                for l in out.lines() {
                    say!("{}", l);
                }
            }
            Either::Second(Ok((n, meta))) => {
                update::confirm(flash).await;
                let text = core::str::from_utf8(&buf[..n]).unwrap_or("");
                let mut out = Reply::new();
                for line in text.lines() {
                    cmd::execute(line.trim(), &mut ctx, &mut out).await;
                }
                if out.is_empty() {
                    let _ = out.push_str("ok\n");
                }
                for chunk in out.as_bytes().chunks(1400) {
                    let _ = sock.send_to(chunk, meta.endpoint).await;
                }
            }
            Either::Second(Err(_)) => {}
        }
    }
}

#[embassy_executor::task]
async fn led_task(mut led: PioWs2812<'static, PIO1, 0, 1, Grb>, stack: Stack<'static>) -> ! {
    let mut t = 0u32;
    loop {
        let playing = streams::STATS.iter().any(|s| s.playing.load(Relaxed));
        let c = if stack.config_v4().is_none() {
            RGB8::new(0, 0, 20) // blue: no address yet
        } else if playing {
            RGB8::new(0, 20, 0) // green: playing
        } else if t % 10 < 5 {
            RGB8::new(0, 12, 0) // slow green blink: ready, no stream
        } else {
            RGB8::new(0, 0, 0)
        };
        led.write(&[c]).await;
        t = t.wrapping_add(1);
        Timer::after(Duration::from_millis(100)).await;
    }
}

#[embassy_executor::task]
async fn watchdog_task(mut wd: Watchdog) -> ! {
    wd.start(Duration::from_secs(3));
    let mut last = linktx::FRAMES.load(Relaxed);
    loop {
        Timer::after(Duration::from_millis(500)).await;
        let now = linktx::FRAMES.load(Relaxed);
        // Only feed while core 1 keeps the link going.
        if now != last {
            wd.feed(Duration::from_secs(3));
        }
        last = now;
    }
}

#[embassy_executor::main(executor = "embassy_rp::executor::Executor", entry = "cortex_m_rt::entry")]
async fn main(spawner: Spawner) {
    let p = board::init();
    let tag = update::tag(&TAG);
    console::start(&spawner, p.USB, "EAV ARC parent");
    say!(
        "EAV ARC parent {}.{}, clock {} Hz",
        tag.version.0,
        tag.version.1,
        embassy_rp::clocks::clk_sys_freq()
    );
    console::report_last_crash();

    static FLASH: StaticCell<SharedFlash> = StaticCell::new();
    let mut store = Flash::new_blocking(p.FLASH);
    let have_settings = settings::load(&mut store);
    let store = embassy_sync::blocking_mutex::Mutex::new(core::cell::RefCell::new(store));
    update::read_boot_state(&store);
    let flash: &'static SharedFlash = FLASH.init(embassy_sync::mutex::Mutex::new(store));
    spawner.spawn(update::trial_task().unwrap());
    if have_settings {
        say!("settings loaded");
    } else {
        say!("no saved settings: port N plays channel N, no delay");
    }
    let s = settings::get();
    for (i, &ch) in s.channel.iter().enumerate() {
        streams::CHANNEL[i].store(ch, Relaxed);
    }

    // Link to the ports, fed by core 1.
    let ring = linktx::start(LinkPins {
        pio: p.PIO0,
        d: (p.PIN_0, p.PIN_1, p.PIN_2, p.PIN_3, p.PIN_4, p.PIN_5, p.PIN_6, p.PIN_7),
        bclk: p.PIN_8,
        sync: p.PIN_9,
    });
    core::mem::forget((p.DMA_CH0, p.DMA_CH1));
    let (prods, cons) = streams::split();
    spawn_core1(p.CORE1, unsafe { &mut *core::ptr::addr_of_mut!(CORE1_STACK) }, move || {
        linktx::run(ring, Mixer::new(cons))
    });
    spawner.spawn(watchdog_task(Watchdog::new(p.WATCHDOG)).unwrap());
    spawner.spawn(stall_task().unwrap());

    spawner.spawn(monitor_task(CtlBus::new(p.I2C1, p.PIN_11, p.PIN_10)).unwrap());

    let stack = net::start(
        &spawner,
        net::NetPins {
            spi: p.SPI0,
            miso: p.PIN_16,
            cs: p.PIN_17,
            sck: p.PIN_18,
            mosi: p.PIN_19,
            rst: p.PIN_20,
            int: p.PIN_21,
            dma_tx: p.DMA_CH4,
            dma_rx: p.DMA_CH5,
        },
        "parent",
        if settings::get().fast_spi { net::SPI_HZ_FAST } else { net::SPI_HZ },
    )
    .await;

    let Pio { mut common, sm0, .. } = Pio::new(p.PIO1, board::Irqs);
    let prog = PioWs2812Program::new(&mut common);
    let led = PioWs2812::new(&mut common, sm0, p.DMA_CH6, board::Irqs, p.PIN_25, &prog);
    core::mem::forget(common);
    spawner.spawn(led_task(led, stack).unwrap());

    spawner.spawn(control_task(stack, flash).unwrap());
    spawner.spawn(update::upload_task(stack, flash).unwrap());
    spawner.spawn(mdns::task(stack, CONTROL_PORT, tag).unwrap());
    for _ in 0..api::CONNECTIONS {
        spawner.spawn(api::task(stack, flash, tag).unwrap());
    }
    net::wait_ip(stack).await;
    say!("UDP commands on port {}; type help here for the list", CONTROL_PORT);
    spawner.spawn(audio_rx_task(stack, prods).unwrap());
}
