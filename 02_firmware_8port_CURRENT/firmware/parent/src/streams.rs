//! Real audio: bridge streams in from the network (core 0), rate-matched and sent on the link
//! (core 1). One lock-free queue per port joins the two cores.

use core::sync::atomic::Ordering::Relaxed;

use earc_common::eav;
use earc_common::link::{self, PortFrame, PORTS};
use earc_common::resample::{Resampler, Servo};
use heapless::spsc::{Consumer, Producer, Queue};
use portable_atomic::{AtomicBool, AtomicI32, AtomicU16, AtomicU32};

use crate::linktx::FrameSource;

pub const QUEUE: usize = 4096; // about 85 ms, room for late packets arriving all at once
/// Queue fill the servo aims for: 12 ms. This is most of the delay the board adds. The fill of two
/// real streams dipped up to 8 ms below it (2026-12-26); `status` shows the lowest and highest.
pub const TARGET_FRAMES: u32 = 576;

pub type Frame = (i32, i32);

static mut QUEUES: [Queue<Frame, QUEUE>; PORTS] = [const { Queue::new() }; PORTS];

/// Channel each port plays (0 = off). Set by the control code, read by the receiver.
pub static CHANNEL: [AtomicU16; PORTS] = [const { AtomicU16::new(0) }; PORTS];
/// While set, every port sends silence (used around flash writes).
pub static MUTE: AtomicBool = AtomicBool::new(false);

pub struct Stats {
    pub packets: AtomicU32,
    pub overflows: AtomicU32,
    pub underruns: AtomicU32,
    pub fill: AtomicU16,
    /// Resampler offset in tenths of a ppm.
    pub ppm_x10: AtomicI32,
    pub playing: AtomicBool,
    /// Longest time between two packets since the last `status`, and when the last one came, in µs.
    pub gap: AtomicU32,
    pub last: AtomicU32,
    /// Lowest and highest queue fill while playing, since the last `status`.
    pub low: AtomicU32,
    pub high: AtomicU32,
}

/// Longest time core 0 left a ready task waiting since the last `status`, in µs.
pub static STALL: AtomicU32 = AtomicU32::new(0);

pub static STATS: [Stats; PORTS] = [const {
    Stats {
        packets: AtomicU32::new(0),
        overflows: AtomicU32::new(0),
        underruns: AtomicU32::new(0),
        fill: AtomicU16::new(0),
        ppm_x10: AtomicI32::new(0),
        playing: AtomicBool::new(false),
        gap: AtomicU32::new(0),
        last: AtomicU32::new(0),
        low: AtomicU32::new(u32::MAX),
        high: AtomicU32::new(0),
    }
}; PORTS];

pub struct Producers(pub [Producer<'static, Frame>; PORTS]);
pub struct Consumers(pub [Consumer<'static, Frame>; PORTS]);

/// Split the queues. Call once.
pub fn split() -> (Producers, Consumers) {
    let qs = unsafe { &mut *core::ptr::addr_of_mut!(QUEUES) };
    let mut it = qs.iter_mut().map(|q| q.split());
    let pairs: [(Producer<'static, Frame>, Consumer<'static, Frame>); PORTS] =
        core::array::from_fn(|_| it.next().unwrap());
    let mut prods = pairs.map(|(p, c)| (Some(p), Some(c)));
    let p = core::array::from_fn(|i| prods[i].0.take().unwrap());
    let c = core::array::from_fn(|i| prods[i].1.take().unwrap());
    (Producers(p), Consumers(c))
}

impl Producers {
    /// Hand one audio packet to every port that plays its channel.
    pub fn push_packet(&mut self, channel: u16, packet: &[u8]) {
        if eav::parse_audio(packet).is_err() {
            return;
        }
        for (p, prod) in self.0.iter_mut().enumerate() {
            if CHANNEL[p].load(Relaxed) != channel {
                continue;
            }
            let now = embassy_time::Instant::now().as_micros() as u32;
            let gap = now.wrapping_sub(STATS[p].last.swap(now, Relaxed));
            if STATS[p].packets.fetch_add(1, Relaxed) > 0 {
                STATS[p].gap.fetch_max(gap, Relaxed);
            }
            for f in eav::parse_audio(packet).into_iter().flatten() {
                if prod.enqueue(f).is_err() {
                    STATS[p].overflows.fetch_add(1, Relaxed);
                    break;
                }
            }
        }
    }
}

struct Pipe {
    cons: Consumer<'static, Frame>,
    rs: Resampler,
    servo: Servo,
    running: bool,
}

/// Core 1 side: one rate-matched stream per port.
pub struct Mixer {
    pipes: [Pipe; PORTS],
    n: u32,
}

impl Mixer {
    pub fn new(c: Consumers) -> Self {
        let mut it = c.0.into_iter();
        Self {
            pipes: core::array::from_fn(|_| Pipe {
                cons: it.next().unwrap(),
                rs: Resampler::new(),
                servo: Servo::new(TARGET_FRAMES),
                running: false,
            }),
            n: 0,
        }
    }
}

impl FrameSource for Mixer {
    #[inline(always)]
    fn fill(&mut self, ports: &mut [PortFrame; PORTS]) {
        let mute = MUTE.load(Relaxed);
        let update = self.n % 48 == 0; // once a millisecond
        self.n = self.n.wrapping_add(1);
        for (p, pipe) in self.pipes.iter_mut().enumerate() {
            let mut out = (0, 0);
            if pipe.running {
                match pipe.rs.next(|| pipe.cons.dequeue()) {
                    Some(f) => out = f,
                    None => {
                        // Ran dry: the stream stopped or stalled. Wait for it to refill.
                        pipe.running = false;
                        STATS[p].underruns.fetch_add(1, Relaxed);
                        STATS[p].playing.store(false, Relaxed);
                    }
                }
            } else if pipe.cons.len() as u32 >= TARGET_FRAMES {
                pipe.running = true;
                pipe.rs.reset();
                pipe.servo.reset();
                STATS[p].playing.store(true, Relaxed);
            }
            if update {
                let fill = pipe.cons.len() as u32;
                if pipe.running {
                    // Not fetch_min: only this core writes them, bar the reset, and a lost reset is harmless.
                    if fill < STATS[p].low.load(Relaxed) {
                        STATS[p].low.store(fill, Relaxed);
                    }
                    if fill > STATS[p].high.load(Relaxed) {
                        STATS[p].high.store(fill, Relaxed);
                    }
                    let ppm = pipe.servo.update(fill);
                    pipe.rs.set_ppm(ppm);
                    STATS[p].ppm_x10.store((ppm * 10.0) as i32, Relaxed);
                }
                STATS[p].fill.store(fill.min(65535) as u16, Relaxed);
            }
            ports[p] = if mute { link::audio_frame(0, 0) } else { link::audio_frame(out.0, out.1) };
        }
    }
}
