//! Saved settings: which bridge channel and delay each port uses. Kept in the last 4 KB sector
//! of the module's 16 MB flash.

use core::cell::RefCell;

use embassy_rp::flash::{Blocking, Flash};
use embassy_rp::peripherals::FLASH;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::blocking_mutex::Mutex;

pub const FLASH_SIZE: usize = 16 * 1024 * 1024;
const OFFSET: u32 = (FLASH_SIZE - 4096) as u32;
const MAGIC: u32 = 0x4352_4145; // "EARC"
const VERSION: u8 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Bridge channel per port, 0 = off.
    pub channel: [u16; 8],
    pub delay_ms: [u16; 8],
    /// Run the network chip's SPI at 76.8 MHz instead of 38.4 MHz (applies after a restart).
    pub fast_spi: bool,
}

impl Settings {
    pub const fn default() -> Self {
        Self { channel: [1, 2, 3, 4, 5, 6, 7, 8], delay_ms: [0; 8], fast_spi: false }
    }

    fn encode(&self) -> [u8; 256] {
        let mut b = [0xFFu8; 256];
        b[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        b[4] = VERSION;
        b[5] = self.fast_spi as u8;
        for i in 0..8 {
            b[8 + 2 * i..10 + 2 * i].copy_from_slice(&self.channel[i].to_le_bytes());
            b[24 + 2 * i..26 + 2 * i].copy_from_slice(&self.delay_ms[i].to_le_bytes());
        }
        let c = checksum(&b[..40]);
        b[40..44].copy_from_slice(&c.to_le_bytes());
        b
    }

    fn decode(b: &[u8]) -> Option<Self> {
        if u32::from_le_bytes([b[0], b[1], b[2], b[3]]) != MAGIC || b[4] != VERSION {
            return None;
        }
        if u32::from_le_bytes([b[40], b[41], b[42], b[43]]) != checksum(&b[..40]) {
            return None;
        }
        let mut s = Self::default();
        s.fast_spi = b[5] == 1;
        for i in 0..8 {
            s.channel[i] = u16::from_le_bytes([b[8 + 2 * i], b[9 + 2 * i]]);
            s.delay_ms[i] = u16::from_le_bytes([b[24 + 2 * i], b[25 + 2 * i]]);
        }
        Some(s)
    }
}

fn checksum(b: &[u8]) -> u32 {
    // FNV-1a
    b.iter().fold(0x811c_9dc5u32, |h, &x| (h ^ x as u32).wrapping_mul(0x0100_0193))
}

pub static CURRENT: Mutex<CriticalSectionRawMutex, RefCell<Settings>> = Mutex::new(RefCell::new(Settings::default()));

pub fn get() -> Settings {
    CURRENT.lock(|s| *s.borrow())
}

pub fn update(f: impl FnOnce(&mut Settings)) {
    CURRENT.lock(|s| f(&mut s.borrow_mut()));
}

pub type Store = Flash<'static, FLASH, Blocking, FLASH_SIZE>;

pub fn load(flash: &mut Store) -> bool {
    let mut b = [0u8; 256];
    if flash.blocking_read(OFFSET, &mut b).is_ok() {
        if let Some(s) = Settings::decode(&b) {
            update(|c| *c = s);
            return true;
        }
    }
    false
}

/// Write the settings. Takes about 50 ms, during which core 1 is paused.
pub fn save(flash: &mut Store) -> bool {
    let b = get().encode();
    flash.blocking_erase(OFFSET, OFFSET + 4096).is_ok() && flash.blocking_write(OFFSET, &b).is_ok()
}
