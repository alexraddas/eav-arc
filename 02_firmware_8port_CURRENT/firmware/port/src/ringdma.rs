//! Endless DMA between a PIO FIFO and a ring buffer, with no CPU help.
//!
//! Two channels take turns. Each one runs for a whole number of laps of the ring and then
//! starts the other. The ring's address wrap brings the address back to the start of the
//! buffer at the end of every lap, so the hand-over needs nothing reloaded.

use embassy_rp::pac;
use embassy_rp::pac::dma::vals::{DataSize, TreqSel};

pub struct Ring {
    a: usize,
    b: usize,
    base: u32,
    words: u32,
    rx: bool,
}

/// Laps per channel turn. Only needs to keep the count register in range.
const LAPS: u32 = 1024;

impl Ring {
    /// Start moving words from `fifo` into `buf` forever. `buf` must be aligned to its size,
    /// which must be a power of two in bytes.
    ///
    /// # Safety
    /// The channels must not be used by anything else, and `buf` must live forever.
    pub unsafe fn start_rx(a: usize, b: usize, fifo: *const u32, treq: TreqSel, buf: *mut u32, words: usize) -> Self {
        let r = Self { a, b, base: buf as u32, words: words as u32, rx: true };
        r.setup(fifo as u32, treq);
        r
    }

    /// Start moving words from `buf` into `fifo` forever.
    ///
    /// # Safety
    /// As for [`Ring::start_rx`].
    pub unsafe fn start_tx(a: usize, b: usize, fifo: *mut u32, treq: TreqSel, buf: *const u32, words: usize) -> Self {
        let r = Self { a, b, base: buf as u32, words: words as u32, rx: false };
        r.setup(fifo as u32, treq);
        r
    }

    fn setup(&self, fifo: u32, treq: TreqSel) {
        let bytes = self.words * 4;
        assert!(bytes.is_power_of_two() && self.base % bytes == 0);
        let ring_bits = bytes.trailing_zeros() as u8;
        let dma = pac::DMA;
        for (me, other) in [(self.a, self.b), (self.b, self.a)] {
            let ch = dma.ch(me);
            if self.rx {
                ch.read_addr().write_value(fifo);
                ch.write_addr().write_value(self.base);
            } else {
                ch.read_addr().write_value(self.base);
                ch.write_addr().write_value(fifo);
            }
            set_count(ch, self.words * LAPS);
            let mut c = pac::dma::regs::CtrlTrig(0);
            c.set_en(true);
            c.set_high_priority(true);
            c.set_data_size(DataSize::SIZE_WORD);
            c.set_incr_read(!self.rx);
            c.set_incr_write(self.rx);
            c.set_ring_sel(self.rx);
            c.set_ring_size(ring_bits);
            c.set_chain_to(other as u8);
            c.set_treq_sel(treq);
            c.set_irq_quiet(true);
            // Write the control without starting the channel.
            ch.al1_ctrl().write_value(c.0);
        }
        // Start channel a.
        dma.multi_chan_trigger().write(|w| w.set_multi_chan_trigger(1 << self.a));
    }

    /// Index of the word the DMA will move next.
    #[inline]
    pub fn position(&self) -> usize {
        let dma = pac::DMA;
        let ch = if dma.ch(self.a).ctrl_trig().read().busy() { dma.ch(self.a) } else { dma.ch(self.b) };
        let addr = if self.rx { ch.write_addr().read() } else { ch.read_addr().read() };
        ((addr.wrapping_sub(self.base) / 4) % self.words) as usize
    }

    pub fn words(&self) -> usize {
        self.words as usize
    }
}

#[cfg(feature = "rp2040")]
fn set_count(ch: pac::dma::Channel, n: u32) {
    ch.trans_count().write_value(n);
}

#[cfg(not(feature = "rp2040"))]
fn set_count(ch: pac::dma::Channel, n: u32) {
    ch.trans_count().write(|w| {
        w.set_mode(pac::dma::vals::TransCountMode::NORMAL);
        w.set_count(n);
    });
}
