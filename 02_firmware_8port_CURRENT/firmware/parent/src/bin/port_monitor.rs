//! Bench stages 7 and 9: polls each port over the control bus and prints its report on the
//! USB console: firmware, slot, amp 5 V, hot plug, EDID read, CEC messages, ARC.
//! Type `help` for commands (tone, replug, arc, ...).
#![no_std]
#![no_main]

use earc_parent::cmd::{self, Ctx, Reply};
use earc_parent::console::{self, LINES};
use earc_parent::ctlbus::CtlBus;
use earc_parent::{board, monitor, say};
use embassy_executor::Spawner;

#[embassy_executor::task]
async fn monitor_task(bus: CtlBus) -> ! {
    monitor::run(bus, monitor::Options { on_found: None, link_stats_every: None, print_changes: true }).await
}

#[embassy_executor::main(executor = "embassy_rp::executor::Executor", entry = "cortex_m_rt::entry")]
async fn main(spawner: Spawner) {
    let p = board::init();
    console::start(&spawner, p.USB, "EAV ARC port monitor");
    say!("port monitor: watching ports 1-8. Type help for commands.");
    console::report_last_crash();
    let bus = CtlBus::new(p.I2C1, p.PIN_11, p.PIN_10);
    spawner.spawn(monitor_task(bus).unwrap());
    let mut ctx = Ctx { stack: None, flash: None, full: false, link_test: false, tag: None };
    loop {
        let line = LINES.receive().await;
        let mut out = Reply::new();
        cmd::execute(&line, &mut ctx, &mut out).await;
        for l in out.lines() {
            say!("{}", l);
        }
    }
}
