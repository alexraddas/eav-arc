//! Text console on the module's USB-C port (USB serial). Open it on the Mac with
//! `screen /dev/tty.usbmodem* 115200`. Lines typed there arrive on [`LINES`].

use core::cell::RefCell;
use core::fmt::Write;
use core::mem::MaybeUninit;

use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_rp::peripherals::USB;
use embassy_rp::usb::Driver;
use embassy_rp::Peri;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::channel::Channel;
use embassy_sync::pipe::Pipe;
use embassy_usb::class::cdc_acm::{CdcAcmClass, State};
use embassy_usb::{Builder, UsbDevice};
use static_cell::StaticCell;

use crate::board::Irqs;

pub static OUT: Pipe<CriticalSectionRawMutex, 8192> = Pipe::new();
pub type LineBuf = heapless::String<128>;
pub static LINES: Channel<CriticalSectionRawMutex, LineBuf, 4> = Channel::new();

pub struct Out;

/// The latest console text, for the `log` command. The oldest is dropped.
static HISTORY: Mutex<CriticalSectionRawMutex, RefCell<heapless::Deque<u8, 8192>>> =
    Mutex::new(RefCell::new(heapless::Deque::new()));

/// The newest whole lines that contain `needle` and fit in `out`, oldest first.
pub fn history<const N: usize>(needle: &str, out: &mut heapless::String<N>) {
    HISTORY.lock(|h| {
        let h = h.borrow();
        let mut end = h.len();
        let mut starts: heapless::Vec<(usize, usize), 64> = heapless::Vec::new();
        let mut room = N - out.len();
        let (a, b) = h.as_slices();
        let get = |i: usize| if i < a.len() { a[i] } else { b[i - a.len()] };
        while end > 0 {
            let mut s = end - 1;
            while s > 0 && get(s - 1) != b'\n' {
                s -= 1;
            }
            let n = needle.len();
            let hit = n == 0 || (s..end.saturating_sub(n - 1)).any(|i| needle.bytes().enumerate().all(|(k, c)| get(i + k) == c));
            if hit {
                if end - s > room || starts.push((s, end)).is_err() {
                    break;
                }
                room -= end - s;
            }
            end = s;
        }
        for &(s, e) in starts.iter().rev() {
            for i in s..e {
                let c = get(i);
                if c != b'\r' && c.is_ascii() {
                    let _ = out.push(c as char);
                }
            }
        }
    });
}

impl Write for Out {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        HISTORY.lock(|h| {
            let mut h = h.borrow_mut();
            for &c in s.as_bytes() {
                if h.is_full() {
                    h.pop_front();
                }
                let _ = h.push_back(c);
            }
        });
        let mut b = s.as_bytes();
        while !b.is_empty() {
            match OUT.try_write(b) {
                Ok(n) => b = &b[n..],
                Err(_) => break, // nobody reading: drop the rest
            }
        }
        Ok(())
    }
}

/// Print a line on the USB console, with the time in seconds in front.
#[macro_export]
macro_rules! say {
    ($($arg:tt)*) => {{
        use core::fmt::Write as _;
        let ms = embassy_time::Instant::now().as_millis();
        let mut o = $crate::console::Out;
        let _ = write!(o, "{:5}.{:03} ", ms / 1000, ms % 1000);
        let _ = write!(o, $($arg)*);
        let _ = o.write_str("\r\n");
    }};
}

type UsbDriver = Driver<'static, USB>;

#[embassy_executor::task]
async fn usb_task(mut dev: UsbDevice<'static, UsbDriver>) -> ! {
    dev.run().await
}

#[embassy_executor::task]
async fn serial_task(class: CdcAcmClass<'static, UsbDriver>) -> ! {
    let (mut tx, mut rx) = class.split();
    let writer = async {
        let mut buf = [0u8; 64];
        loop {
            tx.wait_connection().await;
            loop {
                let n = OUT.read(&mut buf).await;
                if tx.write_packet(&buf[..n]).await.is_err() {
                    break;
                }
                if n == 64 {
                    let _ = tx.write_packet(&[]).await;
                }
            }
        }
    };
    let reader = async {
        let mut buf = [0u8; 64];
        let mut line = LineBuf::new();
        loop {
            rx.wait_connection().await;
            while let Ok(n) = rx.read_packet(&mut buf).await {
                for &c in &buf[..n] {
                    match c {
                        b'\r' | b'\n' => {
                            let _ = OUT.try_write(b"\r\n");
                            if !line.is_empty() {
                                let _ = LINES.try_send(core::mem::take(&mut line));
                            }
                        }
                        8 | 127 => {
                            if line.pop().is_some() {
                                let _ = OUT.try_write(b"\x08 \x08");
                            }
                        }
                        c if c.is_ascii_graphic() || c == b' ' => {
                            if line.push(c as char).is_ok() {
                                let _ = OUT.try_write(&[c]);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    };
    join(writer, reader).await;
    unreachable!()
}

pub fn start(spawner: &Spawner, usb: Peri<'static, USB>, product: &'static str) {
    let driver = Driver::new(usb, Irqs);
    let mut config = embassy_usb::Config::new(0x2e8a, 0x000a);
    config.manufacturer = Some("EAV ARC");
    config.product = Some(product);
    config.serial_number = None;
    config.max_power = 100;
    config.max_packet_size_0 = 64;

    static CONFIG_DESC: StaticCell<[u8; 256]> = StaticCell::new();
    static BOS_DESC: StaticCell<[u8; 256]> = StaticCell::new();
    static CONTROL_BUF: StaticCell<[u8; 64]> = StaticCell::new();
    static STATE: StaticCell<State> = StaticCell::new();
    let mut builder = Builder::new(
        driver,
        config,
        CONFIG_DESC.init([0; 256]),
        BOS_DESC.init([0; 256]),
        &mut [],
        CONTROL_BUF.init([0; 64]),
    );
    let class = CdcAcmClass::new(&mut builder, STATE.init(State::new()), 64);
    let dev = builder.build();
    spawner.spawn(usb_task(dev).unwrap());
    spawner.spawn(serial_task(class).unwrap());
}

// ---- crash note kept across the restart ----

#[link_section = ".uninit.CRASH"]
static mut CRASH: MaybeUninit<[u8; 260]> = MaybeUninit::uninit();
const CRASH_MAGIC: u32 = 0x4352_4153;

struct Note<'a>(&'a mut [u8], usize);
impl Write for Note<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            if self.1 < self.0.len() {
                self.0[self.1] = b;
                self.1 += 1;
            }
        }
        Ok(())
    }
}

pub fn panic_note(info: &core::panic::PanicInfo) {
    let buf = unsafe { &mut *(core::ptr::addr_of_mut!(CRASH) as *mut [u8; 260]) };
    let (head, body) = buf.split_at_mut(4);
    let mut n = Note(body, 0);
    let _ = write!(n, "{}", info);
    let len = n.1;
    head.copy_from_slice(&(CRASH_MAGIC ^ len as u32).to_le_bytes());
    let _ = len;
}

/// Print and clear the note left by a crash before the last restart, if any.
pub fn report_last_crash() {
    let buf = unsafe { &mut *(core::ptr::addr_of_mut!(CRASH) as *mut [u8; 260]) };
    let tag = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let len = (tag ^ CRASH_MAGIC) as usize;
    if len <= 256 {
        if let Ok(s) = core::str::from_utf8(&buf[4..4 + len]) {
            crate::say!("last restart was a crash: {}", s);
        }
    }
    buf[..4].copy_from_slice(&[0; 4]);
}
