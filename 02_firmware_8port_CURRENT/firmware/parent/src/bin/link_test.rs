//! Bench stages 8 and 9: sends a known pattern to every port at 3.072 MHz (or 6.144 MHz with
//! `fast`), checks the control bus and ATTN, and prints each port's bit error count every 10 s.
//! Run the ports with either Zero firmware; both check the pattern when told to.
#![no_std]
#![no_main]

use earc_common::ctl::reg;
use earc_parent::cmd::{self, Ctx, Reply};
use earc_parent::console::{self, LINES};
use earc_parent::ctlbus::CtlBus;
use earc_parent::linktx::{self, LinkPins, Pattern};
use earc_parent::monitor::{self, Cmd};
use earc_parent::{board, say};
use embassy_executor::Spawner;
use embassy_rp::gpio::{Input, Pull};
use embassy_rp::multicore::{spawn_core1, Stack};
use embassy_time::{Duration, Timer};

static mut CORE1_STACK: Stack<8192> = Stack::new();

#[embassy_executor::task]
async fn monitor_task(bus: CtlBus) -> ! {
    monitor::run(
        bus,
        monitor::Options { on_found: None, link_stats_every: Some(Duration::from_secs(10)), print_changes: true },
    )
    .await
}

#[embassy_executor::main(executor = "embassy_rp::executor::Executor", entry = "cortex_m_rt::entry")]
async fn main(spawner: Spawner) {
    let p = board::init();
    console::start(&spawner, p.USB, "EAV ARC link test");
    say!("link test, clock {} Hz", embassy_rp::clocks::clk_sys_freq());
    console::report_last_crash();

    let ring = linktx::start(LinkPins {
        pio: p.PIO0,
        d: (p.PIN_0, p.PIN_1, p.PIN_2, p.PIN_3, p.PIN_4, p.PIN_5, p.PIN_6, p.PIN_7),
        bclk: p.PIN_8,
        sync: p.PIN_9,
    });
    core::mem::forget((p.DMA_CH0, p.DMA_CH1));
    spawn_core1(p.CORE1, unsafe { &mut *core::ptr::addr_of_mut!(CORE1_STACK) }, move || {
        linktx::run(ring, Pattern::new())
    });

    let bus = CtlBus::new(p.I2C1, p.PIN_11, p.PIN_10);
    spawner.spawn(monitor_task(bus).unwrap());
    let attn = Input::new(p.PIN_12, Pull::None);

    // Give the ports time to be found, then run the bus and ATTN checks.
    Timer::after(Duration::from_secs(3)).await;
    let present: heapless::Vec<u8, 8> = (0..8u8).filter(|&s| monitor::port(s as usize).present).collect();
    say!("control bus: {} ports answer: {:?}", present.len(), present.iter().map(|s| s + 1).collect::<heapless::Vec<u8, 8>>().as_slice());
    say!("ATTN idle: {}", if attn.is_high() { "high (good)" } else { "LOW (stuck)" });
    for &s in &present {
        monitor::send(Cmd::new(s, reg::ATTN, &[1]));
        Timer::after(Duration::from_millis(600)).await;
        let low = attn.is_low();
        monitor::send(Cmd::new(s, reg::ATTN, &[0]));
        Timer::after(Duration::from_millis(600)).await;
        let high = attn.is_high();
        say!("ATTN from port {}: {}", s + 1, if low && high { "seen" } else if !low { "MISSED" } else { "stuck low" });
    }
    monitor::send(Cmd::new(0xFF, reg::LINK_CHECK, &[1]));
    say!("pattern checking on; counters print every 10 s. Type fast for 6.144 MHz, normal for 3.072 MHz.");

    let mut ctx = Ctx { stack: None, flash: None, full: false, link_test: true, tag: None };
    loop {
        let line = LINES.receive().await;
        let mut out = Reply::new();
        cmd::execute(&line, &mut ctx, &mut out).await;
        for l in out.lines() {
            say!("{}", l);
        }
    }
}
