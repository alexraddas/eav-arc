//! Control bus master (I2C1: GP10 SDA, GP11 SCL, 100 kHz) and the ATTN line (GP12).

use earc_common::ctl::{self, reg, CecStatus, Info, Status};
use earc_common::link::PatternStats;
use earc_common::ota::RxStatus;
use embassy_rp::gpio::{Flex, Pull};
use embassy_rp::i2c::{self, Async, I2c};
use embassy_rp::peripherals::{I2C1, PIN_10, PIN_11};
use embassy_rp::Peri;
use embassy_time::{with_timeout, Duration};

use crate::board::Irqs;

pub struct CtlBus {
    i2c: I2c<'static, I2C1, Async>,
}

const TIMEOUT: Duration = Duration::from_millis(50);
const LONG_TIMEOUT: Duration = Duration::from_millis(1000);

/// If this board restarted in the middle of a read, a port may still be holding SDA low, waiting
/// for the rest of its clocks. Give it those, then a STOP.
fn free_bus(scl: Peri<'_, PIN_11>, sda: Peri<'_, PIN_10>) {
    let half = || embassy_time::block_for(Duration::from_micros(5));
    // Open drain: output low, or let go. The board has the pull-ups.
    let mut scl = Flex::new(scl);
    let mut sda = Flex::new(sda);
    for p in [&mut scl, &mut sda] {
        p.set_pull(Pull::None);
        p.set_low();
        p.set_as_input();
    }
    half();
    let (c, d) = (scl.is_high(), sda.is_high());
    if c && d {
        return;
    }
    for _ in 0..18 {
        if sda.is_high() {
            break;
        }
        scl.set_as_output();
        half();
        scl.set_as_input();
        half();
    }
    scl.set_as_output();
    half();
    sda.set_as_output();
    half();
    scl.set_as_input();
    half();
    sda.set_as_input();
    half();
    crate::say!(
        "control bus was stuck (SCL {}, SDA {}), now {}",
        c as u8,
        d as u8,
        if scl.is_high() && sda.is_high() { "free" } else { "STILL STUCK" }
    );
}

impl CtlBus {
    pub fn new(i2c: Peri<'static, I2C1>, mut scl: Peri<'static, PIN_11>, mut sda: Peri<'static, PIN_10>) -> Self {
        free_bus(scl.reborrow(), sda.reborrow());
        let mut cfg = i2c::Config::default();
        cfg.frequency = 100_000;
        cfg.sda_pullup = false; // 1.5k on the board
        cfg.scl_pullup = false;
        Self { i2c: I2c::new_async(i2c, scl, sda, Irqs, cfg) }
    }

    async fn read(&mut self, slot: u8, r: u8, buf: &mut [u8]) -> bool {
        let addr = ctl::addr_for_slot(slot);
        matches!(with_timeout(TIMEOUT, self.i2c.write_read_async(addr, [r], buf)).await, Ok(Ok(())))
    }

    pub async fn write(&mut self, slot: u8, r: u8, args: &[u8]) -> bool {
        let addr = ctl::addr_for_slot(slot);
        let mut b = [0u8; 8];
        b[0] = r;
        b[1..1 + args.len()].copy_from_slice(args);
        matches!(with_timeout(TIMEOUT, self.i2c.write_async(addr, b[..1 + args.len()].iter().copied())).await, Ok(Ok(())))
    }

    pub async fn info(&mut self, slot: u8) -> Option<Info> {
        let mut b = [0u8; ctl::INFO_LEN];
        if self.read(slot, reg::INFO, &mut b).await {
            Info::decode(&b)
        } else {
            None
        }
    }

    /// Long write for updates. A port that is busy with its flash holds the clock, so wait longer.
    pub async fn write_long(&mut self, slot: u8, b: &[u8]) -> bool {
        let addr = ctl::addr_for_slot(slot);
        matches!(with_timeout(LONG_TIMEOUT, self.i2c.write_async(addr, b.iter().copied())).await, Ok(Ok(())))
    }

    pub async fn ota_status(&mut self, slot: u8) -> Option<RxStatus> {
        let addr = ctl::addr_for_slot(slot);
        let mut b = [0u8; 8];
        match with_timeout(LONG_TIMEOUT, self.i2c.write_read_async(addr, [reg::OTA_STATUS], &mut b)).await {
            Ok(Ok(())) => RxStatus::decode(&b),
            _ => None,
        }
    }

    pub async fn status(&mut self, slot: u8) -> Option<Status> {
        let mut b = [0u8; 16];
        if self.read(slot, reg::STATUS, &mut b).await {
            Status::decode(&b)
        } else {
            None
        }
    }

    pub async fn cec_status(&mut self, slot: u8) -> Option<CecStatus> {
        let mut b = [0u8; ctl::CEC_STATUS_LEN];
        if self.read(slot, reg::CEC_STATUS, &mut b).await {
            CecStatus::decode(&b)
        } else {
            None
        }
    }

    pub async fn link_stats(&mut self, slot: u8) -> Option<PatternStats> {
        let mut b = [0u8; 12];
        if self.read(slot, reg::LINK_STATS, &mut b).await {
            ctl::decode_link_stats(&b)
        } else {
            None
        }
    }

    /// Read a piece of the port's log. Returns the text length (0 when empty).
    pub async fn log(&mut self, slot: u8, out: &mut [u8; ctl::LOG_CHUNK]) -> usize {
        if self.read(slot, reg::LOG, out).await {
            let n = (out[0] as usize).min(ctl::LOG_CHUNK - 1);
            out.copy_within(1..1 + n, 0);
            n
        } else {
            0
        }
    }
}
