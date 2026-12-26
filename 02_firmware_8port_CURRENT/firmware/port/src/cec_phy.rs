//! The CEC wire, bit by bit, on GP27.
//!
//! GP27 is open drain: driven low, or let go so the pull-up on the board takes it high. The
//! board's FET level shifter passes it to HDMI pin 13. Times come from the 1 MHz timer, and the
//! task runs in a high-priority executor so edges are seen within tens of microseconds.

use earc_common::cec::{Msg, TxResult, MAX_LEN};
use embassy_futures::select::{select, Either};
use embassy_rp::gpio::Flex;
use embassy_time::{Duration, Instant, Timer};

const START_LOW: u64 = 3700;
const START_TOTAL: u64 = 4500;
const BIT_TOTAL: u64 = 2400;
const ONE_LOW: u64 = 600;
const ZERO_LOW: u64 = 1500;
const SAMPLE: u64 = 1050;
/// An edge counts only if the line still has its new level this much later.
const GLITCH: u64 = 60;

fn us(n: u64) -> Duration {
    Duration::from_micros(n)
}

pub enum TxOutcome {
    Done(TxResult),
    /// Someone else started talking; the falling edge time is given so it can be received.
    Busy(Instant),
}

pub struct Received {
    pub msg: Msg,
    /// The message was addressed to us and we acknowledged it.
    pub acked: bool,
}

/// Where reading a message went wrong: 0 is the start bit, then one step per bit.
pub struct RxFail {
    pub step: u8,
    /// The time that did not fit, in µs.
    pub us: u32,
}

pub struct CecPhy {
    /// False edges ignored so far.
    pub glitches: u32,
    pin: Flex<'static>,
    our_addr: u8,
    /// End of the last activity on the line.
    pub last_activity: Instant,
    /// Whether we were the last one to send.
    last_was_ours: bool,
}

impl CecPhy {
    pub fn new(mut pin: Flex<'static>, our_addr: u8) -> Self {
        pin.set_low();
        pin.set_as_input();
        // embassy-rp's Flex::new clears the whole pad register, Schmitt trigger included. CEC rises
        // slowly, and without it one edge gives several interrupts.
        pin.set_schmitt(true);
        Self { glitches: 0, pin, our_addr, last_activity: Instant::now(), last_was_ours: false }
    }

    fn drive_low(&mut self) {
        self.pin.set_as_output();
    }
    fn release(&mut self) {
        self.pin.set_as_input();
    }
    pub fn is_high(&self) -> bool {
        self.pin.is_high()
    }

    pub async fn wait_fall(&mut self) -> Instant {
        self.pin.wait_for_falling_edge().await;
        Instant::now()
    }

    /// The next falling edge after `prev`, ignoring glitches: the line must still be low a little
    /// later, and at least `min` µs must have passed. `Err` gives the µs waited in vain.
    async fn next_fall(&mut self, prev: Instant, min: u64, max: u64) -> Result<Instant, u32> {
        let deadline = prev + us(max);
        loop {
            match select(self.pin.wait_for_falling_edge(), Timer::at(deadline)).await {
                Either::First(_) => {
                    let t = Instant::now();
                    if t >= prev + us(min) {
                        Timer::at(t + us(GLITCH)).await;
                        if !self.is_high() {
                            return Ok(t);
                        }
                    }
                    self.glitches = self.glitches.wrapping_add(1);
                }
                Either::Second(_) => return Err((Instant::now() - prev).as_micros() as u32),
            }
        }
    }

    /// Receive a message whose start bit began with a falling edge at `t0`.
    pub async fn receive(&mut self, t0: Instant) -> Result<Received, RxFail> {
        // Start bit: low for 3.5 to 3.9 ms, with some room.
        let low = loop {
            match select(self.pin.wait_for_rising_edge(), Timer::at(t0 + us(4400))).await {
                Either::First(_) => {
                    let t = Instant::now();
                    Timer::at(t + us(GLITCH)).await;
                    if self.is_high() {
                        break (t - t0).as_micros() as u32;
                    }
                    self.glitches = self.glitches.wrapping_add(1);
                }
                Either::Second(_) => {
                    self.wait_idle_after_error().await;
                    return Err(RxFail { step: 0, us: 4400 });
                }
            }
        };
        if !(3200..=4300).contains(&low) {
            self.last_activity = Instant::now();
            return Err(RxFail { step: 0, us: low });
        }
        let mut data = [0u8; MAX_LEN];
        let mut n = 0;
        let mut step = 0u8;
        let mut prev = t0;
        let mut addressed_to_us = false;
        loop {
            let mut byte = 0u8;
            let mut eom = false;
            for bit in 0..10 {
                let (min, max) = if step == 0 { (4000, 5100) } else { (1800, 3100) };
                step = step.saturating_add(1);
                let tb = match self.next_fall(prev, min, max).await {
                    Ok(t) => t,
                    Err(us) => {
                        self.wait_idle_after_error().await;
                        return Err(RxFail { step, us });
                    }
                };
                prev = tb;
                if bit == 9 {
                    // ACK slot. For a message to us, hold the line low to acknowledge.
                    if addressed_to_us {
                        self.drive_low();
                        Timer::at(tb + us(ZERO_LOW)).await;
                        self.release();
                    } else {
                        Timer::at(tb + us(SAMPLE)).await;
                    }
                } else {
                    Timer::at(tb + us(SAMPLE)).await;
                    let v = self.is_high();
                    if bit < 8 {
                        byte = byte << 1 | v as u8;
                        // Known before the header's own ACK slot, or the sender gives up there.
                        if bit == 7 && n == 0 {
                            addressed_to_us = byte & 15 == self.our_addr;
                        }
                    } else {
                        eom = v;
                    }
                }
            }
            if n < MAX_LEN {
                data[n] = byte;
                n += 1;
            }
            if eom {
                break;
            }
        }
        // Let the last bit finish.
        Timer::at(prev + us(BIT_TOTAL)).await;
        self.last_activity = Instant::now();
        self.last_was_ours = false;
        Ok(Received { msg: Msg::from_bytes(&data[..n]), acked: addressed_to_us })
    }

    async fn wait_idle_after_error(&mut self) {
        // Wait for the line to be high, then for a bit period of quiet.
        let end = Instant::now() + Duration::from_millis(30);
        while !self.is_high() && Instant::now() < end {
            Timer::after(us(200)).await;
        }
        self.last_activity = Instant::now();
    }

    /// Wait until the line has been free for `periods` bit periods.
    async fn wait_free(&mut self, periods: u64) -> Result<(), Instant> {
        loop {
            let until = self.last_activity + us(periods * BIT_TOTAL);
            if Instant::now() >= until && self.is_high() {
                return Ok(());
            }
            match select(self.pin.wait_for_falling_edge(), Timer::at(until.max(Instant::now() + us(100)))).await {
                Either::First(_) => return Err(Instant::now()),
                Either::Second(_) => {}
            }
        }
    }

    /// Send one bit; returns the line level at the sample point.
    async fn send_bit(&mut self, v: bool) -> bool {
        let t = Instant::now();
        self.drive_low();
        Timer::at(t + us(if v { ONE_LOW } else { ZERO_LOW })).await;
        self.release();
        if v {
            Timer::at(t + us(SAMPLE)).await;
        }
        let level = self.is_high();
        Timer::at(t + us(BIT_TOTAL)).await;
        level
    }

    pub async fn transmit(&mut self, msg: &Msg) -> TxOutcome {
        let broadcast = msg.is_broadcast();
        for attempt in 0..3u8 {
            let free = if attempt > 0 { 3 } else if self.last_was_ours { 7 } else { 5 };
            if let Err(t) = self.wait_free(free).await {
                return TxOutcome::Busy(t);
            }
            // Start bit.
            let t = Instant::now();
            self.drive_low();
            Timer::at(t + us(START_LOW)).await;
            self.release();
            Timer::at(t + us(START_TOTAL)).await;

            let mut result = TxResult::Ack;
            'bytes: for (i, &b) in msg.bytes().iter().enumerate() {
                for bit in 0..8 {
                    let v = (b >> (7 - bit)) & 1 == 1;
                    let level = self.send_bit(v).await;
                    // Arbitration on the initiator address: a 1 we sent read back as 0.
                    if i == 0 && bit < 4 && v && !level {
                        result = TxResult::Failed;
                        break 'bytes;
                    }
                }
                let eom = i + 1 == msg.len;
                self.send_bit(eom).await;
                // ACK: we send a 1; a follower pulls it to 0.
                let acked_low = !self.send_bit(true).await;
                let ok = if broadcast { !acked_low } else { acked_low };
                if !ok {
                    result = if broadcast { TxResult::Failed } else { TxResult::Nack };
                    break 'bytes;
                }
            }
            self.last_activity = Instant::now();
            self.last_was_ours = true;
            if result == TxResult::Ack {
                return TxOutcome::Done(TxResult::Ack);
            }
            // A poll (header only) that nobody acknowledges is an answer, not an error.
            if msg.len == 1 || attempt == 2 {
                return TxOutcome::Done(result);
            }
        }
        TxOutcome::Done(TxResult::Failed)
    }
}
