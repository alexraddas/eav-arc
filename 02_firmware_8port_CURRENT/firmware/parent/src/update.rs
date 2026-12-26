//! Firmware updates over the network.
//!
//! An upload (TCP port 4211) is a header, a short answer, the image, and a final answer. Parent
//! firmware goes to the DFU area and the board restarts into it. Port firmware goes to a store
//! in this flash, and the `update` command sends it on over the control bus (see `monitor`).
//!
//! New parent firmware is on trial until a network command reaches it, which proves the next
//! update can too. After five minutes without one it restarts, and the bootloader puts the old
//! firmware back.

use core::cell::RefCell;
use core::fmt::Write as _;
use core::sync::atomic::Ordering::Relaxed;

use earc_common::ctl::Boot;
use earc_common::ota::{self, vectors_ok, Crc32, Header, Tag, HEADER_LEN, PAGE, PARENT_LAYOUT, PORT_LAYOUT, PORT_STORE, PORT_STORE_IMAGE, TAG_LEN, XIP_BASE};
use embassy_boot::BlockingFirmwareState;
use embassy_embedded_hal::flash::partition::BlockingPartition;
use embassy_net::tcp::TcpSocket;
use embassy_net::Stack;
use embassy_rp::peripherals::WATCHDOG;
use embassy_rp::watchdog::Watchdog;
use embassy_sync::blocking_mutex::raw::{CriticalSectionRawMutex, NoopRawMutex};
use embassy_sync::mutex::Mutex;
use embassy_time::{Duration, Timer};
use portable_atomic::{AtomicBool, AtomicU8};
use static_cell::ConstStaticCell;

use crate::net::SPI_QUIET;
use crate::settings::Store;
use crate::{monitor, say, streams};

/// The flash, shared by saving settings and updates.
pub type SharedFlash = Mutex<CriticalSectionRawMutex, RefCellStore>;
/// Partitions want this shape.
pub type RefCellStore = embassy_sync::blocking_mutex::Mutex<NoopRawMutex, RefCell<Store>>;

const L: ota::Layout = PARENT_LAYOUT;
const TRIAL_LIMIT: Duration = Duration::from_secs(300);

static BOOT: AtomicU8 = AtomicU8::new(Boot::Confirmed as u8);
/// An upload is running.
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn boot() -> Boot {
    Boot::from_u8(BOOT.load(Relaxed))
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

fn with_state<R>(store: &RefCellStore, f: impl FnOnce(&mut BlockingFirmwareState<'_, BlockingPartition<'_, NoopRawMutex, Store>>) -> R) -> R {
    let mut word = [0u8; embassy_rp::flash::WRITE_SIZE];
    f(&mut BlockingFirmwareState::new(BlockingPartition::new(store, L.state, PAGE as u32), &mut word))
}

/// Find out how this firmware got here. Call once at the start.
pub fn read_boot_state(store: &RefCellStore) {
    let b = match with_state(store, |s| s.get_state()) {
        Ok(embassy_boot::State::Swap) => Boot::Trial,
        Ok(embassy_boot::State::Revert) => Boot::RolledBack,
        _ => Boot::Confirmed,
    };
    BOOT.store(b as u8, Relaxed);
    match b {
        Boot::Trial => say!("new firmware, on trial until a network command arrives"),
        Boot::RolledBack => say!("the last update failed its trial: old firmware restored"),
        _ => {}
    }
}

/// A command came in over the network, so this firmware can be updated again: keep it.
pub async fn confirm(flash: &'static SharedFlash) {
    if boot() != Boot::Trial {
        return;
    }
    let f = flash.lock().await;
    mute(true).await;
    let quiet = SPI_QUIET.lock().await;
    if with_state(&f, |s| s.mark_booted()).is_ok() {
        BOOT.store(Boot::Confirmed as u8, Relaxed);
        say!("new firmware confirmed");
    }
    drop(quiet);
    mute(false).await;
}

#[embassy_executor::task]
pub async fn trial_task() {
    Timer::after(TRIAL_LIMIT).await;
    if boot() == Boot::Trial {
        full_reset();
    }
}

/// Core 1 stops while the flash is written, and the link repeats what is in its ring. Make that
/// silence.
pub async fn mute(on: bool) {
    streams::MUTE.store(on, Relaxed);
    if on {
        Timer::after(Duration::from_millis(20)).await;
    }
}

/// Restart everything including DMA and PIO, so nothing writes into the bootloader's memory.
pub fn full_reset() -> ! {
    let mut wd = Watchdog::new(unsafe { WATCHDOG::steal() });
    wd.trigger_reset();
    loop {
        cortex_m::asm::nop();
    }
}

/// Read the tag back from the image so that it is really in there.
pub fn tag(raw: &'static [u8; TAG_LEN]) -> Tag {
    let b = unsafe { core::ptr::read_volatile(raw) };
    Tag::decode(&b).unwrap_or(Tag::this(ota::Kind::Parent))
}

fn xip(offset: u32, len: usize) -> &'static [u8] {
    unsafe { core::slice::from_raw_parts((XIP_BASE + offset) as *const u8, len) }
}

/// The stored port firmware, if there is a complete one.
///
/// Only read the image while no upload is running (`busy()`).
pub fn port_image() -> Option<(Header, &'static [u8])> {
    // The header page is erased first and written last, so a valid header means a whole image.
    let mut h = [0u8; HEADER_LEN];
    for (i, b) in h.iter_mut().enumerate() {
        *b = unsafe { core::ptr::read_volatile(((XIP_BASE + PORT_STORE) as *const u8).add(i)) };
    }
    let h = Header::decode(&h).filter(|h| h.tag.kind.is_port() && h.size_ok())?;
    Some((h, xip(PORT_STORE_IMAGE, h.size as usize)))
}

type Msg = heapless::String<96>;

fn err(s: &str) -> Msg {
    let mut m = Msg::new();
    let _ = write!(m, "error: {}", s);
    m
}

async fn read_exact(sock: &mut TcpSocket<'_>, mut b: &mut [u8]) -> bool {
    while !b.is_empty() {
        match sock.read(b).await {
            Ok(n) if n > 0 => b = &mut b[n..],
            _ => return false,
        }
    }
    true
}

async fn reply(sock: &mut TcpSocket<'_>, s: &str) -> bool {
    use embedded_io_async::Write;
    sock.write_all(s.as_bytes()).await.is_ok() && sock.write_all(b"\n").await.is_ok() && sock.flush().await.is_ok()
}

/// Receive one upload. `Ok(true)` means restart into it.
async fn receive(sock: &mut TcpSocket<'_>, flash: &'static SharedFlash, page: &mut [u8; PAGE]) -> Result<(Msg, bool), Msg> {
    let mut h = [0u8; HEADER_LEN];
    if !read_exact(sock, &mut h).await {
        return Err(err("no header"));
    }
    let Some(h) = Header::decode(&h) else { return Err(err("bad header")) };
    if !h.size_ok() {
        return Err(err("bad size"));
    }
    if monitor::updating() {
        return Err(err("a port is being updated"));
    }
    let to_port = h.tag.kind.is_port();
    if !to_port && boot() == Boot::Trial {
        return Err(err("this firmware is still on trial"));
    }
    let base = if to_port { PORT_STORE_IMAGE } else { L.dfu };
    let layout = if to_port { &PORT_LAYOUT } else { &PARENT_LAYOUT };

    let store = flash.lock().await;
    mute(true).await;
    let erase = |at: u32| store.lock(|f| f.borrow_mut().blocking_erase(at, at + PAGE as u32).is_ok());
    let write = |at: u32, d: &[u8]| store.lock(|f| f.borrow_mut().blocking_write(at, d).is_ok());

    if to_port {
        let _quiet = SPI_QUIET.lock().await;
        if !erase(PORT_STORE) {
            return Err(err("flash erase failed"));
        }
    }
    if !reply(sock, "ready").await {
        return Err(err("connection lost"));
    }
    let mut at = 0u32;
    while at < h.size {
        let n = (h.size - at).min(PAGE as u32) as usize;
        page.fill(0xFF);
        if !read_exact(sock, &mut page[..n]).await {
            return Err(err("connection lost"));
        }
        if at == 0 && !vectors_ok(layout, &page[..8]) {
            return Err(err("not an update image for this board"));
        }
        {
            let _quiet = SPI_QUIET.lock().await;
            if !erase(base + at) || !write(base + at, &page[..]) {
                return Err(err("flash write failed"));
            }
        }
        at += n as u32;
        // Let the network and the watchdog have a turn.
        embassy_futures::yield_now().await;
    }
    // Check what is really in the flash.
    let mut c = Crc32::new();
    let mut at = 0u32;
    while at < h.size {
        let n = (h.size - at).min(PAGE as u32) as usize;
        if !store.lock(|f| f.borrow_mut().blocking_read(base + at, &mut page[..n]).is_ok()) {
            return Err(err("flash read failed"));
        }
        c.update(&page[..n]);
        at += n as u32;
    }
    if c.finish() != h.crc {
        return Err(err("checksum mismatch"));
    }
    let mut m = Msg::new();
    let _quiet = SPI_QUIET.lock().await;
    if to_port {
        page.fill(0xFF);
        page[..HEADER_LEN].copy_from_slice(&h.encode());
        if !write(PORT_STORE, &page[..]) {
            return Err(err("flash write failed"));
        }
        let _ = write!(m, "ok stored");
    } else {
        if with_state(&store, |s| s.mark_updated()).is_err() {
            return Err(err("could not mark the update"));
        }
        let _ = write!(m, "ok restarting");
    }
    Ok((m, !to_port))
}

#[embassy_executor::task]
pub async fn upload_task(stack: Stack<'static>, flash: &'static SharedFlash) -> ! {
    static RX: ConstStaticCell<[u8; 8192]> = ConstStaticCell::new([0; 8192]);
    static TX: ConstStaticCell<[u8; 256]> = ConstStaticCell::new([0; 256]);
    static PAGE_BUF: ConstStaticCell<[u8; PAGE]> = ConstStaticCell::new([0; PAGE]);
    let (rx, tx, page) = (RX.take(), TX.take(), PAGE_BUF.take());
    loop {
        let mut sock = TcpSocket::new(stack, &mut rx[..], &mut tx[..]);
        sock.set_timeout(Some(Duration::from_secs(10)));
        if sock.accept(ota::UPLOAD_PORT).await.is_err() {
            Timer::after(Duration::from_millis(200)).await;
            continue;
        }
        say!("update: upload started");
        BUSY.store(true, Relaxed);
        let r = receive(&mut sock, flash, page).await;
        BUSY.store(false, Relaxed);
        let (msg, restart) = match r {
            Ok(x) => x,
            Err(m) => (m, false),
        };
        say!("update: {}", msg.as_str());
        reply(&mut sock, &msg).await;
        sock.close();
        let _ = embassy_time::with_timeout(Duration::from_secs(1), sock.flush()).await;
        if restart {
            Timer::after(Duration::from_millis(300)).await;
            full_reset();
        }
        mute(false).await;
        sock.abort();
        let _ = embassy_time::with_timeout(Duration::from_secs(1), sock.flush()).await;
    }
}
