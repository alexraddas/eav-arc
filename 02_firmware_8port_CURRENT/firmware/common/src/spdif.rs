//! S/PDIF (IEC 60958) encoder for the ARC output.
//!
//! A frame is two subframes of 32 time slots. Each slot is two "cells" in biphase mark code, so a
//! 48 kHz frame is 128 cells at 6.144 MHz. Cells are packed most significant bit first, four 32-bit
//! words per frame, ready for a PIO program that shifts one cell out per half BCLK period.

pub const CELLS_PER_FRAME: usize = 128;
pub const WORDS_PER_FRAME: usize = 4;
pub const BLOCK_FRAMES: usize = 192;
pub const CELL_RATE_HZ: u32 = 6_144_000;

/// Channel status: consumer, linear PCM, copying permitted, general category, 48 kHz,
/// 24-bit words. Byte n bit k is block bit 8n + k.
pub const CHANNEL_STATUS: [u8; 24] = {
    let mut c = [0u8; 24];
    c[0] = 0x04; // consumer, PCM, no copyright asserted, no pre-emphasis
    c[1] = 0x00; // general category
    c[2] = 0x00; // source and channel number not given
    c[3] = 0x02; // 48 kHz, clock accuracy level II
    c[4] = 0x0B; // maximum 24 bits, sample length 24 bits
    c
};

// Preambles for a previous cell of 0. Invert them when the previous cell was 1.
const PRE_B: u8 = 0b1110_1000;
const PRE_M: u8 = 0b1110_0010;
const PRE_W: u8 = 0b1110_0100;

/// Biphase mark code for a byte, bit 0 sent first, starting from a cell level of 0.
/// The first cell is the most significant bit of the result.
const BMC: [u16; 256] = {
    let mut t = [0u16; 256];
    let mut v = 0;
    while v < 256 {
        let mut level = 0u16;
        let mut out = 0u16;
        let mut bit = 0;
        while bit < 8 {
            level ^= 1; // every slot starts with a transition
            out = (out << 1) | level;
            if (v >> bit) & 1 == 1 {
                level ^= 1; // a 1 has a second transition in the middle
            }
            out = (out << 1) | level;
            bit += 1;
        }
        t[v] = out;
        v += 1;
    }
    t
};

pub struct Encoder {
    frame: usize,
    /// Level of the last cell sent.
    level: bool,
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Encoder {
    pub const fn new() -> Self {
        Self { frame: 0, level: false }
    }

    #[inline]
    fn byte(&mut self, b: u8) -> u64 {
        let mut cells = BMC[b as usize];
        if self.level {
            cells = !cells;
        }
        self.level ^= b.count_ones() & 1 == 1;
        cells as u64
    }

    #[inline]
    fn subframe(&mut self, preamble: u8, sample: i32, cs_bit: bool) -> u64 {
        let pre = if self.level { !preamble } else { preamble };
        // The preamble ends on the level it started from, so `level` is unchanged.
        let s = (sample as u32) & 0x00FF_FFFF;
        let v = 0u32;
        let u = 0u32;
        let c = cs_bit as u32;
        let p = (s.count_ones() + v + u + c) & 1;
        let vucp = (v | u << 1 | c << 2 | p << 3) as u8;
        let mut x = (pre as u64) << 56;
        x |= self.byte(s as u8) << 40;
        x |= self.byte((s >> 8) as u8) << 24;
        x |= self.byte((s >> 16) as u8) << 8;
        // Only the first 4 bits of the last "byte": the top 8 cells.
        let cells = self.byte(vucp) >> 8;
        // byte() toggled the level for the 4 unused (zero) bits too, which is a no-op for parity.
        x | cells
    }

    /// Encode one stereo frame of 24-bit samples into four words.
    pub fn encode(&mut self, l: i32, r: i32, out: &mut [u32]) {
        let cs = (CHANNEL_STATUS[self.frame / 8] >> (self.frame % 8)) & 1 == 1;
        let pre = if self.frame == 0 { PRE_B } else { PRE_M };
        let a = self.subframe(pre, l, cs);
        let b = self.subframe(PRE_W, r, cs);
        out[0] = (a >> 32) as u32;
        out[1] = a as u32;
        out[2] = (b >> 32) as u32;
        out[3] = b as u32;
        self.frame += 1;
        if self.frame == BLOCK_FRAMES {
            self.frame = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A strict decoder: checks the biphase rules, the preambles and the parity.
    struct Decoded {
        samples: Vec<(i32, i32)>,
        cs: Vec<bool>,
        block_starts: Vec<usize>,
    }

    fn decode(words: &[u32]) -> Decoded {
        let mut cells = Vec::new();
        for w in words {
            for i in (0..32).rev() {
                cells.push((w >> i) & 1 == 1);
            }
        }
        let mut prev = false;
        let mut out = Decoded { samples: vec![], cs: vec![], block_starts: vec![] };
        let mut left = 0;
        for (n, sub) in cells.chunks(64).enumerate() {
            let pre: u8 = sub[..8].iter().fold(0, |a, &c| a << 1 | (c ^ prev) as u8);
            assert_eq!(sub[0], !prev, "preamble must start with a transition");
            let kind = match pre {
                PRE_B => 'B',
                PRE_M => 'M',
                PRE_W => 'W',
                _ => panic!("bad preamble {pre:08b} at subframe {n}"),
            };
            let mut last = sub[7];
            let mut bits = 0u32;
            for slot in 0..28 {
                let c1 = sub[8 + 2 * slot];
                let c2 = sub[9 + 2 * slot];
                assert_ne!(c1, last, "missing slot transition");
                bits |= ((c1 != c2) as u32) << slot;
                last = c2;
            }
            prev = last;
            assert_eq!(bits.count_ones() % 2, 0, "parity");
            let sample = ((bits << 8) as i32) >> 8;
            let c = (bits >> 26) & 1 == 1;
            match kind {
                'B' | 'M' => {
                    assert_eq!(n % 2, 0);
                    if kind == 'B' {
                        out.block_starts.push(n / 2);
                    }
                    left = sample;
                    out.cs.push(c);
                }
                _ => {
                    assert_eq!(n % 2, 1);
                    out.samples.push((left, sample));
                }
            }
        }
        out
    }

    #[test]
    fn roundtrip_with_channel_status() {
        let mut e = Encoder::new();
        let mut words = Vec::new();
        let mut want = Vec::new();
        for n in 0..400i32 {
            let l = (n * 40_000 - 8_000_000) % 8_388_607;
            let r = -l ^ 0x5A5A;
            let r = ((r << 8) >> 8) as i32;
            want.push((l, r));
            let mut w = [0u32; 4];
            e.encode(l, r, &mut w);
            words.extend_from_slice(&w);
        }
        let d = decode(&words);
        assert_eq!(d.samples, want);
        assert_eq!(d.block_starts, vec![0, 192, 384]);
        let mut cs = [0u8; 24];
        for (i, &b) in d.cs[..192].iter().enumerate() {
            cs[i / 8] |= (b as u8) << (i % 8);
        }
        assert_eq!(cs, CHANNEL_STATUS);
    }

    #[test]
    fn extremes() {
        let mut e = Encoder::new();
        let mut words = Vec::new();
        for &(l, r) in &[(0, 0), (-1, 1), (0x7f_ffff, -0x80_0000), (-0x80_0000, 0x7f_ffff)] {
            let mut w = [0u32; 4];
            e.encode(l, r, &mut w);
            words.extend_from_slice(&w);
        }
        let d = decode(&words);
        assert_eq!(d.samples[2], (0x7f_ffff, -0x80_0000));
    }
}
