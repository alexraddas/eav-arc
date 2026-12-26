//! State shared between tasks and the two cores.

use core::cell::RefCell;
use core::fmt::Write;

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::blocking_mutex::Mutex;
use portable_atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU8, Ordering::Relaxed};

pub static FLAGS: AtomicU16 = AtomicU16::new(0);
pub static SOURCE: AtomicU8 = AtomicU8::new(0);
pub static DELAY_MS: AtomicU16 = AtomicU16::new(0);
pub static AMP_PA: AtomicU16 = AtomicU16::new(0xFFFF);
pub static LINK_RATE: AtomicU16 = AtomicU16::new(0);
pub static LINK_RESYNCS: AtomicU16 = AtomicU16::new(0);
pub static LINK_CHECK: AtomicBool = AtomicBool::new(false);
pub static LINK_CLEAR: AtomicBool = AtomicBool::new(false);
pub static LINK_FRAMES: AtomicU32 = AtomicU32::new(0);
pub static LINK_BIT_ERRORS: AtomicU32 = AtomicU32::new(0);
pub static LINK_SEQ_ERRORS: AtomicU32 = AtomicU32::new(0);

pub fn set_flag(f: u16, on: bool) {
    if on {
        FLAGS.fetch_or(f, Relaxed);
    } else {
        FLAGS.fetch_and(!f, Relaxed);
    }
}

pub fn has_flag(f: u16) -> bool {
    FLAGS.load(Relaxed) & f != 0
}

/// What the parent sees of CEC.
pub static CEC_STATUS: Mutex<CriticalSectionRawMutex, RefCell<earc_common::ctl::CecStatus>> = Mutex::new(RefCell::new(earc_common::ctl::CecStatus {
    volume: None,
    muted: false,
    id: 0,
    result: earc_common::ctl::CecResult::Pending,
    reply_len: 0,
    reply: [0; 16],
}));

/// A message the parent wants sent, with its id. A new one replaces one not yet taken.
pub static CEC_SEND: Mutex<CriticalSectionRawMutex, RefCell<Option<(u8, earc_common::cec::Msg)>>> = Mutex::new(RefCell::new(None));

/// Text log, read out by the parent over the control bus. Oldest text is dropped when full.
static LOG: Mutex<CriticalSectionRawMutex, RefCell<heapless::Deque<u8, 2048>>> =
    Mutex::new(RefCell::new(heapless::Deque::new()));

pub fn log_str(s: &str) {
    LOG.lock(|l| {
        let mut l = l.borrow_mut();
        for &b in s.as_bytes().iter().chain(b"\n") {
            if l.is_full() {
                l.pop_front();
            }
            let _ = l.push_back(b);
        }
    });
}

/// Take up to `out.len()` bytes of log text.
pub fn log_take(out: &mut [u8]) -> usize {
    LOG.lock(|l| {
        let mut l = l.borrow_mut();
        let mut n = 0;
        while n < out.len() {
            match l.pop_front() {
                Some(b) => {
                    out[n] = b;
                    n += 1;
                }
                None => break,
            }
        }
        n
    })
}

pub struct Line(pub heapless::String<120>);

impl Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for c in s.chars() {
            if self.0.push(c).is_err() {
                break;
            }
        }
        Ok(())
    }
}

/// `plog!("x = {}", x)` adds a line to the log, prefixed with the time in seconds.
#[macro_export]
macro_rules! plog {
    ($($arg:tt)*) => {{
        use core::fmt::Write as _;
        let mut line = $crate::shared::Line(heapless::String::new());
        let ms = embassy_time::Instant::now().as_millis();
        let _ = write!(line, "{}.{:03} ", ms / 1000, ms % 1000);
        let _ = write!(line, $($arg)*);
        $crate::shared::log_str(&line.0);
    }};
}
