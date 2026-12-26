//! Bootloader for the RP2040-Zero ports and the RP2350 parent (`--features rp2040` / `rp2350`).
//!
//! If the running firmware left a checked image in the DFU area, swap it in. If a new firmware
//! restarted without confirming itself, swap the old one back. Both survive losing power half
//! way. Then start whatever is in the ACTIVE area.
#![no_std]
#![no_main]

use core::cell::RefCell;

use earc_common::ota::{vectors_ok, Layout, PAGE, XIP_BASE};
use embassy_boot_rp::{BootLoader, BootLoaderConfig, WatchdogFlash};
use embassy_embedded_hal::flash::partition::BlockingPartition;
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::blocking_mutex::Mutex;
use embassy_time::Duration;

#[cfg(feature = "rp2040")]
const L: Layout = earc_common::ota::PORT_LAYOUT;
#[cfg(feature = "rp2350")]
const L: Layout = earc_common::ota::PARENT_LAYOUT;

const FLASH_SIZE: usize = 2 * 1024 * 1024;

#[cortex_m_rt::entry]
fn main() -> ! {
    let p = embassy_rp::init(Default::default());
    // The watchdog keeps running into the firmware, which must start feeding it within 8 s.
    let flash = WatchdogFlash::<FLASH_SIZE>::start(p.FLASH, p.WATCHDOG, Duration::from_secs(8));
    let flash = Mutex::<NoopRawMutex, _>::new(RefCell::new(flash));
    let boot: BootLoader = BootLoader::prepare(BootLoaderConfig {
        active: BlockingPartition::new(&flash, L.active, L.active_len),
        dfu: BlockingPartition::new(&flash, L.dfu, L.dfu_len),
        state: BlockingPartition::new(&flash, L.state, PAGE as u32),
    });
    let start = XIP_BASE + L.active;
    let first = unsafe { core::ptr::read_volatile(start as *const [u8; 8]) };
    if !vectors_ok(&L, &first) {
        // Nothing to run: offer the USB drive instead of crashing.
        embassy_rp::rom_data::reset_to_usb_boot(0, 0);
    }
    unsafe {
        // The boot ROM may have set a stack limit that does not suit the firmware's stack.
        #[cfg(feature = "rp2350")]
        cortex_m::register::msplim::write(0);
        boot.load(start)
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    cortex_m::peripheral::SCB::sys_reset()
}

#[cortex_m_rt::exception]
unsafe fn HardFault(_: &cortex_m_rt::ExceptionFrame) -> ! {
    cortex_m::peripheral::SCB::sys_reset()
}
