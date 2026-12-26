//! Bench stage 6, parent alone: every link pin gets its own square wave, the control lines are
//! pulled low one at a time, and the network comes up and prints its address.
//!
//! GP0..GP7 (DAT1..DAT8) at 1..8 kHz, GP8 (BCLK) 9 kHz, GP9 (SYNC) 10 kHz.
//! GP10 (CTL_SDA), GP11 (CTL_SCL), GP12 (ATTN): one at a time held low for 2 s.
#![no_std]
#![no_main]

use earc_parent::{board, console, net, say};
use embassy_executor::Spawner;
use embassy_rp::gpio::{Flex, Level, Output};
use embassy_rp::multicore::{spawn_core1, Stack};
use embassy_rp::pac;
use embassy_time::{Duration, Instant, Timer};

static mut CORE1_STACK: Stack<4096> = Stack::new();

fn toggle_forever() -> ! {
    // Half periods in nanoseconds for 1..10 kHz.
    let mut next = [0u64; 10];
    let half: [u64; 10] = core::array::from_fn(|k| 500_000_000 / (k as u64 + 1) / 1000);
    let start = Instant::now().as_micros() * 1000;
    for (n, h) in next.iter_mut().zip(half) {
        *n = start + h;
    }
    loop {
        let now = Instant::now().as_micros() * 1000;
        let mut mask = 0u32;
        for k in 0..10 {
            if now >= next[k] {
                mask |= 1 << k;
                next[k] += half[k];
            }
        }
        if mask != 0 {
            pac::SIO.gpio_out(0).value_xor().write_value(mask);
        }
    }
}

#[embassy_executor::main(executor = "embassy_rp::executor::Executor", entry = "cortex_m_rt::entry")]
async fn main(spawner: Spawner) {
    let p = board::init();
    console::start(&spawner, p.USB, "EAV ARC pin toggle");
    say!("pin toggle test, clock {} Hz", embassy_rp::clocks::clk_sys_freq());
    console::report_last_crash();

    // GP0..GP9 as plain outputs, toggled from core 1.
    core::mem::forget((
        Output::new(p.PIN_0, Level::Low),
        Output::new(p.PIN_1, Level::Low),
        Output::new(p.PIN_2, Level::Low),
        Output::new(p.PIN_3, Level::Low),
        Output::new(p.PIN_4, Level::Low),
        Output::new(p.PIN_5, Level::Low),
        Output::new(p.PIN_6, Level::Low),
        Output::new(p.PIN_7, Level::Low),
        Output::new(p.PIN_8, Level::Low),
        Output::new(p.PIN_9, Level::Low),
    ));
    spawn_core1(p.CORE1, unsafe { &mut *core::ptr::addr_of_mut!(CORE1_STACK) }, || toggle_forever());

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
        "ping it from the Mac",
        net::SPI_HZ,
    )
    .await;

    let mut lines = [Flex::new(p.PIN_10), Flex::new(p.PIN_11), Flex::new(p.PIN_12)];
    let names = ["GP10 (CTL_SDA, GP0-side pin 5)", "GP11 (CTL_SCL, pin 6)", "GP12 (ATTN, pin 4)"];
    for l in lines.iter_mut() {
        l.set_low();
        l.set_as_input();
    }
    let mut which = 0;
    let mut ip_shown = false;
    let mut last_ip_print = Instant::now();
    loop {
        for (i, l) in lines.iter_mut().enumerate() {
            if i == which {
                l.set_as_output();
            } else {
                l.set_as_input();
            }
        }
        say!("{} held low; the other two float high", names[which]);
        which = (which + 1) % 3;
        Timer::after(Duration::from_secs(2)).await;

        if let Some(cfg) = stack.config_v4() {
            if !ip_shown || last_ip_print.elapsed() > Duration::from_secs(20) {
                say!("IP address {}", cfg.address.address());
                ip_shown = true;
                last_ip_print = Instant::now();
            }
        } else if last_ip_print.elapsed() > Duration::from_secs(10) {
            say!("waiting for DHCP (link {})", if stack.is_link_up() { "up" } else { "down" });
            last_ip_print = Instant::now();
        }
    }
}
