//! Firmware updates sent by the parent over the control bus, and the trial of a new firmware.
//!
//! New firmware is on trial until the parent has talked to it for a while: that proves the next
//! update can get in. If that does not happen, the port restarts and the bootloader puts the
//! old firmware back.

use core::cell::RefCell;

use earc_common::ctl::Boot;
use earc_common::ota::{DfuFlash, Kind, Receiver, Tag, PAGE, PORT_LAYOUT};
use embassy_boot::BlockingFirmwareState;
use embassy_embedded_hal::flash::partition::BlockingPartition;
use embassy_rp::flash::{Blocking, Flash};
use embassy_rp::peripherals::{FLASH, WATCHDOG};
use embassy_rp::watchdog::Watchdog;
use embassy_rp::Peri;
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embassy_sync::blocking_mutex::Mutex;
use embassy_time::{Duration, Instant};

const FLASH_SIZE: usize = 2 * 1024 * 1024;
type F = Flash<'static, FLASH, Blocking, FLASH_SIZE>;

const L: earc_common::ota::Layout = PORT_LAYOUT;
/// The parent must be talking to us this long after the start...
const CONFIRM_AFTER: Duration = Duration::from_secs(10);
/// ...or by now, else the old firmware comes back.
const TRIAL_LIMIT: Duration = Duration::from_secs(120);

pub struct Dfu(Mutex<NoopRawMutex, RefCell<F>>);

impl Dfu {
    fn state<R>(&mut self, f: impl FnOnce(&mut BlockingFirmwareState<'_, BlockingPartition<'_, NoopRawMutex, F>>) -> R) -> R {
        let mut word = [0u8; embassy_rp::flash::WRITE_SIZE];
        f(&mut BlockingFirmwareState::new(BlockingPartition::new(&self.0, L.state, PAGE as u32), &mut word))
    }
}

impl DfuFlash for Dfu {
    fn write_page(&mut self, offset: u32, page: &[u8; PAGE]) -> bool {
        let at = L.dfu + offset;
        let f = self.0.get_mut().get_mut();
        f.blocking_erase(at, at + PAGE as u32).is_ok() && f.blocking_write(at, page).is_ok()
    }
    fn read(&mut self, offset: u32, buf: &mut [u8]) -> bool {
        self.0.get_mut().get_mut().blocking_read(L.dfu + offset, buf).is_ok()
    }
    fn mark_updated(&mut self) -> bool {
        self.state(|s| s.mark_updated()).is_ok()
    }
}

pub struct Updater {
    pub rx: Receiver,
    pub flash: Dfu,
    pub boot: Boot,
    /// When the parent last read something from us.
    heard: Option<Instant>,
}

impl Updater {
    pub fn new(flash: Peri<'static, FLASH>) -> Self {
        let mut flash = Dfu(Mutex::new(RefCell::new(Flash::new_blocking(flash))));
        let boot = match flash.state(|s| s.get_state()) {
            Ok(embassy_boot::State::Swap) => Boot::Trial,
            Ok(embassy_boot::State::Revert) => Boot::RolledBack,
            _ => Boot::Confirmed,
        };
        Self { rx: Receiver::new(), flash, boot, heard: None }
    }

    pub fn heard_parent(&mut self) {
        self.heard = Some(Instant::now());
    }

    pub fn recently_heard(&self) -> bool {
        self.heard.is_some_and(|t| t.elapsed() < Duration::from_secs(3))
    }

    /// Call often. Ends the trial one way or the other.
    pub fn poll(&mut self) {
        if self.boot != Boot::Trial {
            return;
        }
        let up = Instant::now().duration_since(Instant::MIN);
        let talking = self.recently_heard();
        if up >= CONFIRM_AFTER && talking {
            if self.flash.state(|s| s.mark_booted()).is_ok() {
                self.boot = Boot::Confirmed;
                crate::plog!("new firmware confirmed");
            }
        } else if up >= TRIAL_LIMIT {
            full_reset();
        }
    }
}

/// Restart everything except the clocks' oscillator, including DMA and PIO. A plain processor
/// reset would leave the audio DMA writing into memory the bootloader is using.
pub fn full_reset() -> ! {
    let mut wd = Watchdog::new(unsafe { WATCHDOG::steal() });
    wd.trigger_reset();
    loop {
        cortex_m::asm::nop();
    }
}

/// The tag tools look for in the image. Read back through this so that it is really in there.
pub fn tag(raw: &'static [u8; earc_common::ota::TAG_LEN]) -> Tag {
    let b = unsafe { core::ptr::read_volatile(raw) };
    Tag::decode(&b).unwrap_or(Tag::this(Kind::Port))
}
