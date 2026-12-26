//! Chip start-up and the interrupt table shared by all the parent programs.
//!
//! RP2350-POE-ETH pins used: GP0-GP7 DAT1-DAT8, GP8 BCLK, GP9 SYNC, GP10/GP11 control bus
//! (I2C1 SDA/SCL), GP12 ATTN, GP16-GP19 W6300 SPI0 (MISO, CS, SCK, MOSI), GP20 W6300 reset,
//! GP21 W6300 interrupt, GP25 RGB LED.

use embassy_rp::block::ImageDef;
use embassy_rp::clocks::{ClockConfig, CoreVoltage};
use embassy_rp::peripherals::{DMA_CH4, DMA_CH5, DMA_CH6, I2C1, PIO1, USB};
use embassy_rp::{bind_interrupts, dma, i2c, pio, usb, Peripherals};

#[link_section = ".start_block"]
#[used]
pub static IMAGE_DEF: ImageDef = ImageDef::secure_exe();

// Shown by `picotool info`.
#[link_section = ".bi_entries"]
#[used]
pub static PICOTOOL_ENTRIES: [embassy_rp::binary_info::EntryAddr; 3] = [
    embassy_rp::binary_info::rp_program_name!(c"earc-parent"),
    embassy_rp::binary_info::rp_program_description!(c"8-port network audio to ARC: parent"),
    embassy_rp::binary_info::rp_program_build_attribute!(),
];

bind_interrupts!(pub struct Irqs {
    USBCTRL_IRQ => usb::InterruptHandler<USB>;
    I2C1_IRQ => i2c::InterruptHandler<I2C1>;
    PIO1_IRQ_0 => pio::InterruptHandler<PIO1>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH4>, dma::InterruptHandler<DMA_CH5>, dma::InterruptHandler<DMA_CH6>;
});

/// System clock. 153.6 MHz = 25 x 6.144 MHz, so the PIO makes the 3.072 MHz link clock with a
/// whole-number divider and no jitter. The RP2350 is rated for 150 MHz; this is 2.4% over.
pub const SYS_HZ: u32 = 153_600_000;

pub fn init() -> Peripherals {
    let mut config = embassy_rp::config::Config::default();
    let mut clocks = ClockConfig::system_freq(SYS_HZ).expect("no PLL setting for 153.6 MHz");
    clocks.core_voltage = CoreVoltage::V1_10;
    config.clocks = clocks;
    embassy_rp::init(config)
}

/// A 64-bit number unique to this chip, used for the network MAC address.
pub fn chip_id() -> u64 {
    embassy_rp::otp::get_chipid().unwrap_or(0x1234_5678)
}

/// Network name, `eav-arc-` and the end of the MAC address.
pub fn host_name() -> heapless::String<16> {
    use core::fmt::Write;
    let m = mac_address();
    let mut s = heapless::String::new();
    let _ = write!(s, "eav-arc-{:02x}{:02x}", m[4], m[5]);
    s
}

/// Locally administered MAC address from the chip ID.
pub fn mac_address() -> [u8; 6] {
    let id = chip_id().to_le_bytes();
    [0x02, id[0] ^ id[5], id[1] ^ id[6], id[2] ^ id[7], id[3], id[4]]
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    crate::console::panic_note(info);
    crate::update::full_reset()
}
