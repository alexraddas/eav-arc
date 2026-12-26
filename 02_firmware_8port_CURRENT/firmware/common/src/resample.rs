//! Rate matching on the parent.
//!
//! Each bridge sends at its own clock, and the link runs at the parent's clock. The parent keeps
//! a small queue per port and reads it through a resampler whose ratio a servo nudges, so the
//! queue stays near its target fill. The difference is a few tens of ppm, so the ratio stays
//! within ±1000 ppm.
//!
//! The interpolator is an 8-tap windowed sinc with 256 phases (table made by `build.rs`).

mod table {
    include!(concat!(env!("OUT_DIR"), "/resample_table.rs"));
}
pub use table::{PHASES, TAPS};

pub type Frame = (i32, i32);

pub struct Resampler {
    /// The last TAPS input frames, stored twice so a window never wraps: it is win[pos..pos + TAPS],
    /// oldest first.
    win: [Frame; 2 * TAPS],
    pos: usize,
    /// Position between the window's frames 3 and 4, as a fraction of 2^32.
    frac: u32,
    /// Input frames per output frame, Q32.
    step: u64,
}

impl Default for Resampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Resampler {
    pub const ONE: u64 = 1 << 32;

    pub const fn new() -> Self {
        Self { win: [(0, 0); 2 * TAPS], pos: 0, frac: 0, step: Self::ONE }
    }

    #[inline(always)]
    pub fn reset(&mut self) {
        for f in self.win.iter_mut() {
            *f = (0, 0);
        }
        self.pos = 0;
        self.frac = 0;
        self.step = Self::ONE;
    }

    /// Set the ratio as an offset in parts per million (positive reads the input faster).
    #[inline(always)]
    pub fn set_ppm(&mut self, ppm: f32) {
        // Within an i32 for any offset the servo gives, and no library call: this runs from RAM.
        let off = (ppm * (1e-6 * Self::ONE as f32)) as i32 as i64;
        self.step = (Self::ONE as i64 + off) as u64;
    }

    /// Produce one output frame. `pull` gives the next input frame; if it runs dry this returns
    /// `None` and the resampler should be reset before use.
    #[inline(always)]
    pub fn next(&mut self, mut pull: impl FnMut() -> Option<Frame>) -> Option<Frame> {
        let acc = self.frac as u64 + self.step;
        self.frac = acc as u32;
        for _ in 0..(acc >> 32) {
            let f = pull()?;
            self.win[self.pos] = f;
            self.win[self.pos + TAPS] = f;
            self.pos = (self.pos + 1) % TAPS;
        }
        let c = &table::COEFFS[(self.frac >> (32 - 8)) as usize];
        let w = &self.win[self.pos % TAPS..][..TAPS];
        let (mut l, mut r) = (0i64, 0i64);
        for k in 0..TAPS {
            l += w[k].0 as i64 * c[k] as i64;
            r += w[k].1 as i64 * c[k] as i64;
        }
        let clip = |v: i64| ((v + (1 << 29)) >> 30).clamp(-0x80_0000, 0x7f_ffff) as i32;
        Some((clip(l), clip(r)))
    }
}

/// Keeps a queue near its target fill by adjusting the resampler ratio.
pub struct Servo {
    pub target: f32,
    filtered: f32,
    integral: f32,
    pub ppm: f32,
    primed: bool,
}

impl Servo {
    /// Proportional gain, ppm per frame of error.
    const KP: f32 = 0.5;
    /// Integral gain, ppm per frame of error per update.
    const KI: f32 = 0.0005;
    /// Fill filter: weight of a new reading (updates about every millisecond).
    const ALPHA: f32 = 0.005;
    pub const LIMIT_PPM: f32 = 1000.0;
    const CLOCKS_PPM: f32 = 300.0;
    const NEAR: f32 = 400.0;

    pub const fn new(target_frames: u32) -> Self {
        Self { target: target_frames as f32, filtered: 0.0, integral: 0.0, ppm: 0.0, primed: false }
    }

    #[inline(always)]
    pub fn reset(&mut self) {
        *self = Self::new(self.target as u32);
    }

    /// Call regularly (about every millisecond) with the queue fill in frames. Returns the ratio in ppm.
    #[inline(always)]
    pub fn update(&mut self, fill: u32) -> f32 {
        let fill = fill as f32;
        if !self.primed {
            self.filtered = fill;
            self.primed = true;
        }
        self.filtered += (fill - self.filtered) * Self::ALPHA;
        let err = self.filtered - self.target;
        // Bursts throw the fill far off for a while. Only learn the clock offset from readings near
        // the target, and never more than real clocks differ, or the queue is then run dry.
        if err > -Self::NEAR && err < Self::NEAR {
            self.integral = (self.integral + err * Self::KI).clamp(-Self::CLOCKS_PPM, Self::CLOCKS_PPM);
        }
        self.ppm = (err * Self::KP + self.integral).clamp(-Self::LIMIT_PPM, Self::LIMIT_PPM);
        self.ppm
    }

    pub fn filtered_fill(&self) -> f32 {
        self.filtered
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn table_sums_to_one() {
        for p in table::COEFFS.iter() {
            assert_eq!(p.iter().map(|&c| c as i64).sum::<i64>(), 1 << 30);
        }
    }

    #[test]
    fn dc_passes_exactly() {
        let mut r = Resampler::new();
        r.set_ppm(137.0);
        let mut out = (0, 0);
        for _ in 0..1000 {
            out = r.next(|| Some((1_000_000, -2_000_000))).unwrap();
        }
        assert_eq!(out, (1_000_000, -2_000_000));
    }

    fn tone_error_db(freq: f64, ppm: f32) -> f64 {
        // Resample a sine and compare with the ideal sine at the output times.
        let mut r = Resampler::new();
        r.set_ppm(ppm);
        let step = 1.0 + ppm as f64 * 1e-6;
        let amp = 4_000_000.0;
        let mut n_in = 0u64;
        let mut err2 = 0.0;
        let mut sig2 = 0.0;
        for n in 0..20_000u64 {
            let y = r
                .next(|| {
                    let v = (amp * (2.0 * std::f64::consts::PI * freq * n_in as f64 / 48_000.0).sin()) as i32;
                    n_in += 1;
                    Some((v, v))
                })
                .unwrap();
            if n > 1000 {
                // After n+1 outputs, (n+1)*step input frames have been consumed; the output point is
                // 5 frames behind the newest one (window delay).
                let t = (n as f64 + 1.0) * step - 5.0;
                let ideal = amp * (2.0 * std::f64::consts::PI * freq * t / 48_000.0).sin();
                err2 += (y.0 as f64 - ideal).powi(2);
                sig2 += ideal.powi(2);
            }
        }
        10.0 * (err2 / sig2).log10()
    }

    #[test]
    fn audio_quality() {
        // Error against an ideal sine, including the filter's small treble droop (not distortion).
        let e1 = tone_error_db(1000.0, 80.0);
        let e10 = tone_error_db(10_000.0, -250.0);
        println!("error 1 kHz {e1:.1} dB, 10 kHz {e10:.1} dB");
        assert!(e1 < -65.0, "1 kHz error {e1}");
        assert!(e10 < -40.0, "10 kHz error {e10}");
    }

    #[test]
    fn servo_tracks_clock_offset() {
        // Source runs 150 ppm fast and arrives in packets of 64 frames; the link takes 48 per ms.
        let target = 480;
        let mut q: VecDeque<Frame> = VecDeque::new();
        let mut r = Resampler::new();
        let mut s = Servo::new(target);
        let src_rate = 48_000.0 * (1.0 + 150e-6);
        let mut produced = 0.0f64;
        for _ in 0..480 {
            q.push_back((0, 0));
        }
        let mut min_fill = usize::MAX;
        let mut max_fill = 0;
        for ms in 0..600_000u64 {
            // Source side: whole packets of 64 frames when due, with some jitter.
            let due = src_rate * (ms as f64 + 1.0) / 1000.0 + if ms % 7 == 0 { 30.0 } else { 0.0 };
            while produced + 64.0 <= due {
                for _ in 0..64 {
                    q.push_back((0, 0));
                }
                produced += 64.0;
            }
            for _ in 0..48 {
                r.next(|| q.pop_front()).expect("queue ran dry");
            }
            let ppm = s.update(q.len() as u32);
            r.set_ppm(ppm);
            if ms > 120_000 {
                min_fill = min_fill.min(q.len());
                max_fill = max_fill.max(q.len());
            }
        }
        println!("ppm {:.1}, fill {min_fill}..{max_fill}", s.ppm);
        assert!((s.ppm - 150.0).abs() < 5.0, "ppm {}", s.ppm);
        assert!(min_fill > 300 && max_fill < 700);
    }
}
