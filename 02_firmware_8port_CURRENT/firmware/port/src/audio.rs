//! The audio path, run on core 1 with no interrupts: link in, delay line, S/PDIF out.
//!
//! * PIO0 SM0 receives the link (DAT on GP0, SYNC on GP1, BCLK on GP2) into a ring by DMA.
//! * PIO0 SM1 sends S/PDIF cells on GP26 from another ring by DMA. While the link runs at
//!   48 kHz it sends one cell per BCLK edge, so the output is locked to the parent's clock and
//!   no rate matching is needed. Without a link it runs from the Zero's own clock.

use core::sync::atomic::Ordering::Relaxed;

use earc_common::ctl::Source;
use earc_common::link::{self, PatternChecker};
use earc_common::spdif;
use earc_common::tone::Tone;
use embassy_rp::pac;
use embassy_time::{Duration, Instant};

use crate::ringdma::Ring;
use crate::shared::*;

pub const RX_WORDS: usize = 2048; // 1024 frames, 21 ms
pub const TX_WORDS: usize = 2048; // 512 frames, 10.7 ms
/// Delay line length in frames (512 ms).
pub const DELAY_FRAMES: usize = 24_576;
/// How far ahead of the S/PDIF DMA the encoder stays.
pub const TX_LEAD_FRAMES: usize = 192;
/// Delay that is always there: the S/PDIF lead plus about a millisecond in the link and rings.
pub const FIXED_DELAY_FRAMES: usize = TX_LEAD_FRAMES + 48;
pub const MAX_DELAY_MS: u16 = ((DELAY_FRAMES - 512) / 48) as u16;

#[repr(C, align(8192))]
pub struct Ring8k(pub [u32; 2048]);

pub static mut RX_RING: Ring8k = Ring8k([0; 2048]);
pub static mut TX_RING: Ring8k = Ring8k([0; 2048]);
static mut DELAY: [[u8; 6]; DELAY_FRAMES] = [[0; 6]; DELAY_FRAMES];

/// Where the two S/PDIF programs sit in PIO0, so core 1 can switch SM1 between them.
#[derive(Clone, Copy)]
pub struct SpdifPrograms {
    /// Follows BCLK edges: (start, wrap bottom, wrap top).
    pub follow: (u8, u8, u8),
    /// Runs from the Zero's clock.
    pub local: (u8, u8, u8),
    /// Clock divider register value for the local program.
    pub local_clkdiv: u32,
}

pub struct Audio {
    pub rx: Ring,
    pub tx: Ring,
    pub progs: SpdifPrograms,
    pub slot: u8,
}

#[derive(PartialEq, Clone, Copy)]
enum Clock {
    Local,
    Follow,
}

fn switch_spdif(progs: &SpdifPrograms, to: Clock) {
    const SM: usize = 1;
    let pio = pac::PIO0;
    let (start, bottom, top) = match to {
        Clock::Follow => progs.follow,
        Clock::Local => progs.local,
    };
    // Disable, retarget, then enable. The DMA keeps the FIFO full meanwhile.
    pio.ctrl().modify(|w| w.set_sm_enable(w.sm_enable() & !(1 << SM)));
    pio.sm(SM).execctrl().modify(|w| {
        w.set_wrap_bottom(bottom);
        w.set_wrap_top(top);
    });
    let div = match to {
        Clock::Follow => 1 << 16,
        Clock::Local => progs.local_clkdiv,
    };
    pio.sm(SM).clkdiv().write(|w| w.0 = div);
    // jmp start
    pio.sm(SM).instr().write(|w| w.set_instr(start as u16));
    pio.ctrl().modify(|w| {
        w.set_sm_enable(w.sm_enable() | (1 << SM));
        w.set_clkdiv_restart(1 << SM);
    });
}

#[inline]
fn store(i: usize, l: i32, r: i32) {
    let (l, r) = (l.to_le_bytes(), r.to_le_bytes());
    unsafe { DELAY[i] = [l[0], l[1], l[2], r[0], r[1], r[2]] };
}

#[inline]
fn load(i: usize) -> (i32, i32) {
    let d = unsafe { DELAY[i] };
    let l = i32::from_le_bytes([0, d[0], d[1], d[2]]) >> 8;
    let r = i32::from_le_bytes([0, d[3], d[4], d[5]]) >> 8;
    (l, r)
}

/// Runs forever on core 1.
pub fn run(a: Audio) -> ! {
    let rx_buf = unsafe { &*core::ptr::addr_of!(RX_RING.0) };
    let tx_buf = unsafe { &mut *core::ptr::addr_of_mut!(TX_RING.0) };

    let mut enc = spdif::Encoder::new();
    let mut tone = Tone::new();
    let mut checker = PatternChecker::new(a.slot);
    let mut checking = false;

    let mut rx_rd = a.rx.position() & !1;
    let mut tx_wr = (a.tx.position() + TX_LEAD_FRAMES * 4) % TX_WORDS & !3;
    // Delay line: next frame to write, and next frame to play.
    let mut d_w: usize = 0;
    let mut d_r: usize = 0;

    let mut clock = Clock::Local;
    let mut window_start = Instant::now();
    let mut window_frames: u32 = 0;
    let mut good_windows: u32 = 0;
    let mut link_up = false;
    let mut last_stats = Instant::now();

    loop {
        // 1. Take in link frames.
        let rx_pos = a.rx.position() & !1;
        while rx_rd != rx_pos {
            let f = [rx_buf[rx_rd], rx_buf[rx_rd + 1]];
            rx_rd = (rx_rd + 2) % RX_WORDS;
            window_frames += 1;
            if checking {
                checker.check(f);
            }
            let (l, r) = link::audio_samples(f);
            store(d_w, l, r);
            d_w = (d_w + 1) % DELAY_FRAMES;
        }

        // 2. Measure the link rate every 100 ms and choose the S/PDIF clock.
        let now = Instant::now();
        if now - window_start >= Duration::from_millis(100) {
            let rate = window_frames * 10;
            LINK_RATE.store(rate.min(65535) as u16, Relaxed);
            let at_48k = (47_000..=49_000).contains(&rate);
            good_windows = if at_48k { good_windows + 1 } else { 0 };
            let up = rate > 1000;
            if link_up && !up {
                LINK_RESYNCS.fetch_add(1, Relaxed);
            }
            link_up = up;
            set_flag(earc_common::ctl::flag::LINK, up);
            let want = if good_windows >= 2 { Clock::Follow } else { Clock::Local };
            if want != clock {
                clock = want;
                switch_spdif(&a.progs, clock);
                set_flag(earc_common::ctl::flag::LINK_CLOCK, clock == Clock::Follow);
            }
            window_frames = 0;
            window_start = now;
        }

        // 3. Link test bookkeeping.
        let want_check = LINK_CHECK.load(Relaxed);
        if want_check != checking || LINK_CLEAR.swap(false, Relaxed) {
            checking = want_check;
            checker.reset();
        }
        if now - last_stats >= Duration::from_millis(200) {
            LINK_FRAMES.store(checker.stats.frames, Relaxed);
            LINK_BIT_ERRORS.store(checker.stats.bit_errors, Relaxed);
            LINK_SEQ_ERRORS.store(checker.stats.seq_errors, Relaxed);
            last_stats = now;
        }

        // 4. Keep the S/PDIF ring filled ahead of its DMA.
        let source = Source::from_u8(SOURCE.load(Relaxed)).unwrap_or(Source::Silence);
        let delay_frames = (DELAY_MS.load(Relaxed) as usize * 48)
            .saturating_sub(FIXED_DELAY_FRAMES)
            .clamp(16, DELAY_FRAMES - 512);
        let tx_pos = a.tx.position();
        let ahead = |wr: usize| (wr + TX_WORDS - tx_pos) % TX_WORDS;
        // If the DMA overtook us (a stall), start again a lead ahead of it.
        if ahead(tx_wr) > TX_WORDS - 64 {
            tx_wr = (tx_pos + TX_LEAD_FRAMES * 4) % TX_WORDS & !3;
        }
        while ahead(tx_wr) < TX_LEAD_FRAMES * 4 {
            let (l, r) = match source {
                Source::Tone => tone.next(),
                Source::Silence => (0, 0),
                Source::Link if clock == Clock::Follow => {
                    // The delay line is filled and emptied at the same rate. Keep the read point
                    // the wanted distance behind the write point; jump if it drifts (link glitch
                    // or delay change).
                    let lag = (d_w + DELAY_FRAMES - d_r) % DELAY_FRAMES;
                    if lag.abs_diff(delay_frames) > 96 {
                        d_r = (d_w + DELAY_FRAMES - delay_frames) % DELAY_FRAMES;
                    }
                    let s = load(d_r);
                    d_r = (d_r + 1) % DELAY_FRAMES;
                    s
                }
                Source::Link => (0, 0),
            };
            enc.encode(l, r, &mut tx_buf[tx_wr..tx_wr + 4]);
            tx_wr = (tx_wr + 4) % TX_WORDS;
        }
    }
}
