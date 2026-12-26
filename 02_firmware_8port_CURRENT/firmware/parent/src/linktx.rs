//! The audio link to the eight ports: PIO0 SM0 drives DAT1-8 (GP0-GP7), BCLK (GP8) and
//! SYNC (GP9) from a ring buffer that DMA keeps feeding. Core 1 keeps the ring filled with
//! frames from a [`FrameSource`].
//!
//! Each half BCLK period is one PIO instruction lasting 5 PIO cycles (4 delay). At a divider of
//! 5 from 153.6 MHz that is 3.072 MHz exactly.

use core::sync::atomic::Ordering::Relaxed;

use earc_common::link::{self, PortFrame, PARENT_WORDS_PER_FRAME, PORTS};
use embassy_rp::gpio::{Drive, SlewRate};
use embassy_rp::pac;
use embassy_rp::peripherals::{PIN_0, PIN_1, PIN_2, PIN_3, PIN_4, PIN_5, PIN_6, PIN_7, PIN_8, PIN_9, PIO0};
use embassy_rp::pio::{self, Direction, FifoJoin, Pio, ShiftConfig, ShiftDirection};
use embassy_rp::Peri;
use fixed::types::U24F8;
use portable_atomic::{AtomicBool, AtomicU32};

use crate::ringdma::Ring;

pub const RING_WORDS: usize = 4096; // 256 frames, 5.3 ms
const LEAD_FRAMES: usize = 96; // 2 ms

#[repr(C, align(16384))]
pub struct Ring16k(pub [u32; RING_WORDS]);
pub static mut RING: Ring16k = Ring16k([0; RING_WORDS]);

/// Frames sent since start (approximate, updated by core 1).
pub static FRAMES: AtomicU32 = AtomicU32::new(0);
/// Times core 1 fell behind the DMA.
pub static UNDERRUNS: AtomicU32 = AtomicU32::new(0);
/// Request for double speed (6.144 MHz BCLK), link test only.
pub static FAST: AtomicBool = AtomicBool::new(false);

pub trait FrameSource {
    /// Fill one frame for every port.
    fn fill(&mut self, ports: &mut [PortFrame; PORTS]);
}

pub struct LinkPins {
    pub pio: Peri<'static, PIO0>,
    pub d: (
        Peri<'static, PIN_0>,
        Peri<'static, PIN_1>,
        Peri<'static, PIN_2>,
        Peri<'static, PIN_3>,
        Peri<'static, PIN_4>,
        Peri<'static, PIN_5>,
        Peri<'static, PIN_6>,
        Peri<'static, PIN_7>,
    ),
    pub bclk: Peri<'static, PIN_8>,
    pub sync: Peri<'static, PIN_9>,
}

embassy_rp::bind_interrupts!(struct PioIrqs {
    PIO0_IRQ_0 => pio::InterruptHandler<PIO0>;
});

pub fn clkdiv(fast: bool) -> U24F8 {
    let pio_hz = earc_common::link::BCLK_HZ as f64 * 10.0 * if fast { 2.0 } else { 1.0 };
    U24F8::from_num(embassy_rp::clocks::clk_sys_freq() as f64 / pio_hz)
}

/// Set up PIO0 and the DMA ring (DMA channels 0 and 1) and start sending whatever is in the ring.
pub fn start(p: LinkPins) -> Ring {
    let Pio { mut common, mut sm0, .. } = Pio::new(p.pio, PioIrqs);
    let prog = pio::program::pio_asm!(
        ".side_set 2",
        ".wrap_target",
        "    out pins, 8   side 0b10 [4]", // slot 0: SYNC high, BCLK low, data out
        "    set x, 30     side 0b11 [4]", // BCLK high: ports sample
        "l1:",
        "    out pins, 8   side 0b00 [4]", // slots 1..31
        "    jmp x-- l1    side 0b01 [4]",
        "    out pins, 8   side 0b00 [4]", // slot 32
        "    set x, 30     side 0b01 [4]",
        "l2:",
        "    out pins, 8   side 0b00 [4]", // slots 33..63
        "    jmp x-- l2    side 0b01 [4]",
        ".wrap",
    );
    let prog = common.load_program(&prog.program);
    let mut d = [
        common.make_pio_pin(p.d.0),
        common.make_pio_pin(p.d.1),
        common.make_pio_pin(p.d.2),
        common.make_pio_pin(p.d.3),
        common.make_pio_pin(p.d.4),
        common.make_pio_pin(p.d.5),
        common.make_pio_pin(p.d.6),
        common.make_pio_pin(p.d.7),
    ];
    let mut bclk = common.make_pio_pin(p.bclk);
    let mut sync = common.make_pio_pin(p.sync);
    // 4 mA and slow edges on the shared lines, as the layout review assumed.
    for pin in d.iter_mut().chain([&mut bclk, &mut sync]) {
        pin.set_drive_strength(Drive::_4mA);
        pin.set_slew_rate(SlewRate::Slow);
    }
    let mut cfg = pio::Config::default();
    cfg.use_program(&prog, &[&bclk, &sync]);
    let refs: [&pio::Pin<'_, PIO0>; 8] = [&d[0], &d[1], &d[2], &d[3], &d[4], &d[5], &d[6], &d[7]];
    cfg.set_out_pins(&refs);
    cfg.shift_out = ShiftConfig { threshold: 32, direction: ShiftDirection::Right, auto_fill: true };
    cfg.fifo_join = FifoJoin::TxOnly;
    cfg.clock_divider = clkdiv(false);
    sm0.set_config(&cfg);
    sm0.set_pin_dirs(Direction::Out, &refs);
    sm0.set_pin_dirs(Direction::Out, &[&bclk, &sync]);

    let ring = unsafe {
        Ring::start_tx(
            0,
            1,
            pac::PIO0.txf(0).as_ptr(),
            pac::dma::vals::TreqSel::PIO0_TX0,
            core::ptr::addr_of!(RING.0) as *const u32,
            RING_WORDS,
        )
    };
    sm0.set_enable(true);
    core::mem::forget((common, sm0, prog, d, bclk, sync));
    ring
}

fn set_speed(fast: bool) {
    let div = clkdiv(fast);
    pac::PIO0.sm(0).clkdiv().write(|w| w.0 = div.to_bits() << 8);
}

/// Share of core 1's time spent making frames, in percent. Near 100 it can't keep up.
pub static LOAD: AtomicU32 = AtomicU32::new(0);

#[inline(always)]
fn now_us() -> u32 {
    pac::TIMER0.timerawl().read()
}

/// Keep the ring filled from `src`. Runs forever on core 1.
///
/// This and all it calls run from RAM. From flash it shared the 16 KB flash cache with core 0, and
/// with one stream coming in the network code there slowed it to 40,000 frames a second.
#[link_section = ".data.ram_func"]
#[inline(never)]
pub fn run<S: FrameSource>(ring: Ring, mut src: S) -> ! {
    let buf = unsafe { &mut *core::ptr::addr_of_mut!(RING.0) };
    let mut ports = [[0u32; 2]; PORTS];
    let mut frame = [0u32; PARENT_WORDS_PER_FRAME];
    let wpf = PARENT_WORDS_PER_FRAME;
    let mut wr = (ring.position() + LEAD_FRAMES * wpf) % RING_WORDS / wpf * wpf;
    let mut fast = false;
    let mut frames: u32 = 0;
    let (mut busy, mut since) = (0u32, now_us());
    loop {
        let want_fast = FAST.load(Relaxed);
        if want_fast != fast {
            fast = want_fast;
            set_speed(fast);
        }
        let pos = ring.position();
        let ahead = |w: usize| (w + RING_WORDS - pos) % RING_WORDS;
        if ahead(wr) > RING_WORDS - 2 * wpf {
            // The DMA caught up with us: start again a lead ahead.
            UNDERRUNS.fetch_add(1, Relaxed);
            wr = (pos + LEAD_FRAMES * wpf) % RING_WORDS / wpf * wpf;
        }
        let t0 = now_us();
        while ahead(wr) < LEAD_FRAMES * wpf {
            src.fill(&mut ports);
            link::interleave(&ports, &mut frame);
            for (k, w) in frame.iter().enumerate() {
                // Not copy_from_slice: that would call memcpy, in flash.
                unsafe { core::ptr::write_volatile(buf.as_mut_ptr().add(wr + k), *w) };
            }
            wr = (wr + wpf) % RING_WORDS;
            frames = frames.wrapping_add(1);
        }
        FRAMES.store(frames, Relaxed);
        let t1 = now_us();
        busy += t1.wrapping_sub(t0);
        if t1.wrapping_sub(since) >= 1_000_000 {
            LOAD.store(busy / (t1.wrapping_sub(since) / 100), Relaxed);
            busy = 0;
            since = t1;
        }
    }
}

/// Test pattern source for the link test.
pub struct Pattern {
    counter: u32,
}

impl Pattern {
    pub const fn new() -> Self {
        Self { counter: 0 }
    }
}

impl Default for Pattern {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameSource for Pattern {
    #[inline(always)]
    fn fill(&mut self, ports: &mut [PortFrame; PORTS]) {
        for (p, f) in ports.iter_mut().enumerate() {
            *f = link::pattern_frame(self.counter, p as u8);
        }
        self.counter = self.counter.wrapping_add(1);
    }
}
