//! Firmware for the RP2040-Zero on each HDMI port of the 8-port board.
//!
//! Pins (Zero socket): GP0 DAT, GP1 SYNC, GP2 BCLK (link in); GP3 ATTN; GP4/GP5 control bus
//! (I2C0); GP6/GP7 DDC (I2C1, EDID); GP8/GP29/GP28 slot straps ID2/ID1/ID0; GP14 hot plug gate
//! (high = hot plug low); GP15 amp 5 V sense; GP16 RGB LED; GP26 S/PDIF to ARC; GP27 CEC.

#![no_std]

pub mod app;
pub mod audio;
pub mod cec_phy;
pub mod ringdma;
pub mod shared;
pub mod update;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let line = info.location().map_or(0, |l| l.line()).min(0xF000);
    embassy_rp::pac::WATCHDOG.scratch0().write_value(0xF1A5_0000 | (0x100 + line));
    // Restart. Hot plug drops while the chip resets, so the amp sees the TV go away and return.
    update::full_reset()
}
