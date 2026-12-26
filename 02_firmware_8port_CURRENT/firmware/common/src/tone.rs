//! Test tone: 1 kHz on the left and 500 Hz on the right, at -30 dBFS, as in the XIAO ARC test.

/// -30 dBFS of a 24-bit full scale.
pub const AMPLITUDE: f32 = 8_388_607.0 * 0.031_622_78;

/// One period of 500 Hz at 48 kHz is 96 samples; 1 kHz uses every second entry.
pub const PERIOD: usize = 96;

pub struct Tone {
    table: [i32; PERIOD],
    n: usize,
}

impl Tone {
    /// `sin` is passed in so that this needs no maths library on the chip
    /// (the chips build the table once at start with a small series).
    pub fn new() -> Self {
        let mut table = [0i32; PERIOD];
        for (i, t) in table.iter_mut().enumerate() {
            *t = (AMPLITUDE * sin_turns(i as f32 / PERIOD as f32)) as i32;
        }
        Self { table, n: 0 }
    }

    #[inline]
    pub fn next(&mut self) -> (i32, i32) {
        let l = self.table[(2 * self.n) % PERIOD];
        let r = self.table[self.n];
        self.n = (self.n + 1) % PERIOD;
        (l, r)
    }
}

impl Default for Tone {
    fn default() -> Self {
        Self::new()
    }
}

/// sin(2 pi x) for x in [0, 1), accurate to about 1e-6, without libm.
pub fn sin_turns(x: f32) -> f32 {
    // Reduce to [-0.5, 0.5) then to [-0.25, 0.25] by symmetry.
    let mut x = x - (x + 0.5) as i32 as f32;
    if x < -0.5 {
        x += 1.0;
    }
    let mut sign = 1.0;
    if x < 0.0 {
        x = -x;
        sign = -1.0;
    }
    if x > 0.25 {
        x = 0.5 - x;
    }
    let t = x * core::f32::consts::TAU;
    let t2 = t * t;
    // Taylor series to t^11 on [0, pi/2].
    let s = t * (1.0 - t2 / 6.0 * (1.0 - t2 / 20.0 * (1.0 - t2 / 42.0 * (1.0 - t2 / 72.0 * (1.0 - t2 / 110.0)))));
    sign * s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_is_accurate() {
        for i in 0..1000 {
            let x = i as f32 / 1000.0;
            let want = (x as f64 * std::f64::consts::TAU).sin() as f32;
            assert!((sin_turns(x) - want).abs() < 2e-6, "{x}");
        }
    }

    #[test]
    fn tone_frequencies() {
        let mut t = Tone::new();
        let v: Vec<_> = (0..96).map(|_| t.next()).collect();
        // Left repeats every 48 samples, right every 96.
        assert_eq!(v[0].0, v[48].0);
        assert_eq!(v[10].0, v[58].0);
        assert_ne!(v[10].1, v[58].1);
        let peak = v.iter().map(|f| f.1.abs()).max().unwrap();
        assert!((peak - AMPLITUDE as i32).abs() < 10);
    }
}
