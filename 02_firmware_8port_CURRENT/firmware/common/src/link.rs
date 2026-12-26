//! The audio link from the parent to the eight ports.
//!
//! The parent drives BCLK (3.072 MHz), SYNC and one data line per port (DAT1..DAT8). A frame is
//! 64 BCLK periods, one 48 kHz stereo sample pair: slots 0..31 are word 0 (left), slots 32..63 are
//! word 1 (right), each sent most significant bit first. Data changes on the falling edge of BCLK
//! and is sampled on the rising edge. SYNC is high for the whole of slot 0.
//!
//! Audio words hold a 24-bit sample in the top 24 bits (like I2S), so the low byte is free.
//!
//! In link test mode the words are a test pattern instead: word 0 is a frame counter and
//! word 1 is a hash of the counter and the port number, so a port can count bit errors in every
//! slot without needing to lock to a pseudo-random sequence.

pub const PORTS: usize = 8;
pub const SLOTS_PER_FRAME: usize = 64;
pub const BCLK_HZ: u32 = 3_072_000;
pub const SAMPLE_RATE: u32 = 48_000;
/// 32-bit words per frame in the parent's PIO FIFO: 64 slots x 8 data lines = 64 bytes.
pub const PARENT_WORDS_PER_FRAME: usize = SLOTS_PER_FRAME * PORTS / 32;
/// 32-bit words per frame received by a port: 64 slots x 1 data line.
pub const PORT_WORDS_PER_FRAME: usize = 2;

/// One frame for one port.
pub type PortFrame = [u32; 2];

pub const fn audio_frame(l: i32, r: i32) -> PortFrame {
    [(l as u32) << 8, (r as u32) << 8]
}

pub const fn audio_samples(f: PortFrame) -> (i32, i32) {
    ((f[0] as i32) >> 8, (f[1] as i32) >> 8)
}

/// Test-pattern hash (a 32-bit finaliser), different for each port.
pub const fn pattern_hash(counter: u32, port: u8) -> u32 {
    let mut x = counter ^ ((port as u32 + 1).wrapping_mul(0x9E37_79B9));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

pub const fn pattern_frame(counter: u32, port: u8) -> PortFrame {
    [counter, pattern_hash(counter, port)]
}

/// Transpose an 8x8 bit matrix held in a u64 (row i = byte i, bit j of row = column j).
/// Hacker's Delight 7-3.
#[inline(always)]
pub const fn transpose8(mut x: u64) -> u64 {
    let mut t;
    t = (x ^ (x >> 7)) & 0x00AA_00AA_00AA_00AA;
    x = x ^ t ^ (t << 7);
    t = (x ^ (x >> 14)) & 0x0000_CCCC_0000_CCCC;
    x = x ^ t ^ (t << 14);
    t = (x ^ (x >> 28)) & 0x0000_0000_F0F0_F0F0;
    x = x ^ t ^ (t << 28);
    x
}

/// Interleave eight port frames into the 16 words the parent's PIO program shifts out.
///
/// The PIO shifts each word out to the right, 8 bits at a time onto GP0..GP7, so byte `s` of
/// the output (little-endian across words) is slot `s`, and bit `p` of that byte is port `p`.
#[inline(always)]
pub fn interleave(ports: &[PortFrame; PORTS], out: &mut [u32; PARENT_WORDS_PER_FRAME]) {
    // Slot s (0 = MSB of word 0) is bit (63 - s) of the u64 (w0 << 32 | w1).
    let mut v = [0u64; PORTS];
    for p in 0..PORTS {
        v[p] = (ports[p][0] as u64) << 32 | ports[p][1] as u64;
    }
    // Process 8 slots at a time. Slots 8k..8k+7 are bits (63-8k) down to (56-8k): byte (7-k).
    for k in 0..8 {
        let shift = 56 - 8 * k;
        // Matrix: row p = the 8 bits of port p for these slots, MSB = earliest slot.
        // Reverse bit order so that bit j = slot 8k + j.
        let mut m = 0u64;
        for p in 0..PORTS {
            let b = ((v[p] >> shift) as u8).reverse_bits();
            m |= (b as u64) << (8 * p);
        }
        // After transposing, row j = slot 8k + j, bit p = port p.
        let t = transpose8(m);
        out[2 * k] = t as u32;
        out[2 * k + 1] = (t >> 32) as u32;
    }
}

/// The inverse of [`interleave`] for one port, used in tests and by the parent's self-check.
pub fn deinterleave(words: &[u32; PARENT_WORDS_PER_FRAME], port: usize) -> PortFrame {
    let mut v = 0u64;
    for s in 0..SLOTS_PER_FRAME {
        let byte = (words[s / 4] >> (8 * (s % 4))) as u8;
        let bit = (byte >> port) & 1;
        v |= (bit as u64) << (63 - s);
    }
    [(v >> 32) as u32, v as u32]
}

/// Counts errors in the test pattern, on a port.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatternStats {
    pub frames: u32,
    pub bit_errors: u32,
    /// Frames whose counter did not follow the previous one.
    pub seq_errors: u32,
}

pub struct PatternChecker {
    port: u8,
    last: Option<u32>,
    pub stats: PatternStats,
}

impl PatternChecker {
    pub const fn new(port: u8) -> Self {
        Self { port, last: None, stats: PatternStats { frames: 0, bit_errors: 0, seq_errors: 0 } }
    }

    pub fn reset(&mut self) {
        self.last = None;
        self.stats = PatternStats::default();
    }

    pub fn check(&mut self, f: PortFrame) {
        self.stats.frames = self.stats.frames.wrapping_add(1);
        self.stats.bit_errors = self
            .stats
            .bit_errors
            .saturating_add((f[1] ^ pattern_hash(f[0], self.port)).count_ones());
        if let Some(prev) = self.last {
            if f[0] != prev.wrapping_add(1) {
                self.stats.seq_errors = self.stats.seq_errors.saturating_add(1);
            }
        }
        self.last = Some(f[0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transpose_is_involution() {
        let x = 0x0123_4567_89ab_cdefu64;
        assert_eq!(transpose8(transpose8(x)), x);
        // Single bit at row 1 col 2 moves to row 2 col 1.
        assert_eq!(transpose8(1 << (8 + 2)), 1 << (16 + 1));
    }

    #[test]
    fn interleave_roundtrip() {
        let mut ports = [[0u32; 2]; PORTS];
        for p in 0..PORTS {
            ports[p] = pattern_frame(12345 + p as u32 * 7, p as u8);
        }
        let mut out = [0u32; PARENT_WORDS_PER_FRAME];
        interleave(&ports, &mut out);
        for p in 0..PORTS {
            assert_eq!(deinterleave(&out, p), ports[p], "port {p}");
        }
    }

    #[test]
    fn interleave_slot_order() {
        // Only port 2 has a single 1 in the MSB of word 0: slot 0, so byte 0 bit 2.
        let mut ports = [[0u32; 2]; PORTS];
        ports[2][0] = 0x8000_0000;
        let mut out = [0u32; PARENT_WORDS_PER_FRAME];
        interleave(&ports, &mut out);
        assert_eq!(out[0], 1 << 2);
        assert!(out[1..].iter().all(|&w| w == 0));
        // LSB of word 1 is slot 63: last byte, bit 2.
        let mut ports = [[0u32; 2]; PORTS];
        ports[2][1] = 1;
        interleave(&ports, &mut out);
        assert_eq!(out[15], (1 << 2) << 24);
    }

    #[test]
    fn audio_roundtrip() {
        for &(l, r) in &[(0, 0), (1, -1), (0x7f_ffff, -0x80_0000)] {
            assert_eq!(audio_samples(audio_frame(l, r)), (l, r));
        }
    }

    #[test]
    fn checker() {
        let mut c = PatternChecker::new(3);
        for n in 0..100 {
            c.check(pattern_frame(n, 3));
        }
        assert_eq!(c.stats, PatternStats { frames: 100, bit_errors: 0, seq_errors: 0 });
        let mut f = pattern_frame(100, 3);
        f[1] ^= 0b101;
        c.check(f);
        c.check(pattern_frame(105, 3));
        assert_eq!(c.stats.bit_errors, 2);
        assert_eq!(c.stats.seq_errors, 1);
        // Another port's pattern looks like errors.
        let mut c = PatternChecker::new(0);
        c.check(pattern_frame(1, 1));
        assert!(c.stats.bit_errors > 0);
    }
}
