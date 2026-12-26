//! Control bus between the parent (I2C master on GP10/GP11) and the ports (I2C slaves on the
//! Zero's GP4/GP5). Every port answers at `BASE_ADDR + slot`, where slot 0..7 comes from its
//! straps.
//!
//! A read is a write of the register number followed by a repeated-start read.
//! A write is the register number followed by its arguments.

pub const BASE_ADDR: u8 = 0x20;

pub const fn addr_for_slot(slot: u8) -> u8 {
    BASE_ADDR + slot
}

/// Read registers.
pub mod reg {
    /// 12 bytes: see [`super::Info`].
    pub const INFO: u8 = 0x00;
    /// 16 bytes: see [`super::Status`].
    pub const STATUS: u8 = 0x01;
    /// Up to [`super::LOG_CHUNK`] bytes: first byte is the text length, then the text.
    /// Each read takes text out of the port's log.
    pub const LOG: u8 = 0x02;
    /// 12 bytes: link test frames, bit errors, sequence errors (u32 LE each).
    pub const LINK_STATS: u8 = 0x03;
    /// 8 bytes: see [`crate::ota::RxStatus`].
    pub const OTA_STATUS: u8 = 0x04;
    /// 24 bytes: see [`super::CecStatus`].
    pub const CEC_STATUS: u8 = 0x05;

    // Write registers.
    /// u16 LE, milliseconds of audio delay.
    pub const SET_DELAY: u8 = 0x10;
    /// u8: see [`super::Source`].
    pub const SET_SOURCE: u8 = 0x11;
    /// u8: 1 pulls ATTN low, 0 lets it go.
    pub const ATTN: u8 = 0x12;
    /// u8: 0 hot plug off, 1 on, 2 replug (off for a second then on), 3 automatic.
    pub const HOTPLUG: u8 = 0x13;
    /// u8: 1 ask the amp to start ARC, 2 end ARC.
    pub const CEC: u8 = 0x14;
    /// u8: 1 check the link test pattern, 0 stop checking. Clears the link statistics.
    pub const LINK_CHECK: u8 = 0x15;
    /// Send a CEC message: an id (1 to 255), the address to send to, then opcode and arguments.
    /// A key press is followed by its release and a question for the volume.
    pub const CEC_SEND: u8 = 0x16;
    /// Firmware update, see [`crate::ota::Receiver`]: start, a piece of the image, check and
    /// hand over to the bootloader, give up.
    pub const OTA_BEGIN: u8 = 0x18;
    pub const OTA_DATA: u8 = 0x19;
    pub const OTA_COMMIT: u8 = 0x1A;
    pub const OTA_ABORT: u8 = 0x1B;
    /// u8: 0x00 restart, 0xB0 restart into the USB bootloader.
    pub const REBOOT: u8 = 0x1F;
}

pub const LOG_CHUNK: usize = 32;
pub const INFO_MAGIC: u8 = 0xEA;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Source {
    /// Audio from the link (silence if there is none).
    Link = 0,
    /// 1 kHz on the left, 500 Hz on the right, at -30 dBFS.
    Tone = 1,
    Silence = 2,
}

impl Source {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Link),
            1 => Some(Self::Tone),
            2 => Some(Self::Silence),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Link => "link",
            Self::Tone => "tone",
            Self::Silence => "silence",
        }
    }
}

/// How the running firmware got there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Boot {
    /// Firmware from before updates over the network (0.1).
    NoOta = 0,
    Confirmed = 1,
    /// New, and swapped back if it restarts before it is confirmed.
    Trial = 2,
    /// The last update failed its trial, so this is the firmware from before it.
    RolledBack = 3,
}

impl Boot {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Confirmed,
            2 => Self::Trial,
            3 => Self::RolledBack,
            _ => Self::NoOta,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::NoOta => "no-ota",
            Self::Confirmed => "confirmed",
            Self::Trial => "trial",
            Self::RolledBack => "rolled-back",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub slot: u8,
    /// 0 = port firmware, 1 = port self-test.
    pub kind: u8,
    pub version: (u8, u8),
    pub boot: Boot,
    /// Build time, seconds since 1970.
    pub build: u32,
}

pub const INFO_LEN: usize = 12;

impl Info {
    pub fn encode(&self) -> [u8; INFO_LEN] {
        let b = self.build.to_le_bytes();
        [INFO_MAGIC, 1, self.kind, self.slot, self.version.0, self.version.1, self.boot as u8, 0, b[0], b[1], b[2], b[3]]
    }
    /// Firmware 0.1 sends eight bytes with zeros at the end, then filler zeros.
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < INFO_LEN || b[0] != INFO_MAGIC {
            return None;
        }
        Some(Self {
            kind: b[2],
            slot: b[3],
            version: (b[4], b[5]),
            boot: Boot::from_u8(b[6]),
            build: u32::from_le_bytes([b[8], b[9], b[10], b[11]]),
        })
    }
}

pub mod flag {
    pub const AMP_5V: u16 = 1 << 0;
    pub const HOTPLUG: u16 = 1 << 1;
    pub const EDID_READ: u16 = 1 << 2;
    pub const AMP_SEEN: u16 = 1 << 3;
    pub const ARC_ON: u16 = 1 << 4;
    pub const SYSTEM_AUDIO: u16 = 1 << 5;
    /// Link frames are arriving and SYNC is found.
    pub const LINK: u16 = 1 << 6;
    /// The S/PDIF output follows the link clock (otherwise the Zero's own clock).
    pub const LINK_CLOCK: u16 = 1 << 7;
    pub const LINK_CHECK: u16 = 1 << 8;
    pub const ATTN: u16 = 1 << 9;
    /// The last restart was caused by the watchdog or a crash.
    pub const CRASHED: u16 = 1 << 10;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub flags: u16,
    pub source: u8,
    /// Amp's CEC physical address, 0xFFFF if not known.
    pub amp_pa: u16,
    pub delay_ms: u16,
    /// Link frame rate measured by the port, in Hz.
    pub link_rate: u16,
    /// Count of times the link lost SYNC.
    pub link_resyncs: u16,
    /// Seconds since the port started.
    pub uptime_s: u32,
}

impl Status {
    pub fn encode(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0..2].copy_from_slice(&self.flags.to_le_bytes());
        b[2] = self.source;
        b[3..5].copy_from_slice(&self.amp_pa.to_le_bytes());
        b[5..7].copy_from_slice(&self.delay_ms.to_le_bytes());
        b[7..9].copy_from_slice(&self.link_rate.to_le_bytes());
        b[9..11].copy_from_slice(&self.link_resyncs.to_le_bytes());
        b[11..15].copy_from_slice(&self.uptime_s.to_le_bytes());
        b
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < 15 {
            return None;
        }
        let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        Some(Self {
            flags: u16_at(0),
            source: b[2],
            amp_pa: u16_at(3),
            delay_ms: u16_at(5),
            link_rate: u16_at(7),
            link_resyncs: u16_at(9),
            uptime_s: u32::from_le_bytes([b[11], b[12], b[13], b[14]]),
        })
    }
    pub fn has(&self, f: u16) -> bool {
        self.flags & f != 0
    }
}

/// How a [`reg::CEC_SEND`] went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum CecResult {
    #[default]
    Pending = 0,
    Ack = 1,
    /// Nobody at that address.
    Nack = 2,
    /// The line was busy or stuck.
    Failed = 3,
    /// Not sent: no amp connected.
    NoAmp = 4,
}

impl CecResult {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Ack,
            2 => Self::Nack,
            3 => Self::Failed,
            4 => Self::NoAmp,
            _ => Self::Pending,
        }
    }
}

pub const CEC_STATUS_LEN: usize = 24;
const CEC_STATUS_MAGIC: u8 = 0xCE;

/// CEC as the parent sees it. Firmware without it answers something without the magic byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CecStatus {
    /// The amp's volume (0 to 100) and mute, once it has told us.
    pub volume: Option<u8>,
    pub muted: bool,
    /// The last [`reg::CEC_SEND`], and how it went.
    pub id: u8,
    pub result: CecResult,
    /// What came back from there, header byte first.
    pub reply_len: u8,
    pub reply: [u8; 16],
}

impl CecStatus {
    /// `audio` is the argument of Report Audio Status.
    pub fn set_audio(&mut self, audio: Option<u8>) {
        // 0x7F means "unknown" in the standard.
        self.volume = audio.map(|a| a & 0x7F).filter(|&v| v <= 100);
        self.muted = audio.is_some_and(|a| a & 0x80 != 0);
    }
    pub fn encode(&self) -> [u8; CEC_STATUS_LEN] {
        let mut b = [0u8; CEC_STATUS_LEN];
        b[..6].copy_from_slice(&[CEC_STATUS_MAGIC, self.volume.unwrap_or(0xFF), self.muted as u8, self.id, self.result as u8, self.reply_len]);
        b[6..22].copy_from_slice(&self.reply);
        b
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < CEC_STATUS_LEN || b[0] != CEC_STATUS_MAGIC {
            return None;
        }
        let mut reply = [0u8; 16];
        reply.copy_from_slice(&b[6..22]);
        Some(Self {
            volume: (b[1] <= 100).then_some(b[1]),
            muted: b[2] != 0,
            id: b[3],
            result: CecResult::from_u8(b[4]),
            reply_len: b[5].min(16),
            reply,
        })
    }
}

pub fn encode_link_stats(s: &crate::link::PatternStats) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[0..4].copy_from_slice(&s.frames.to_le_bytes());
    b[4..8].copy_from_slice(&s.bit_errors.to_le_bytes());
    b[8..12].copy_from_slice(&s.seq_errors.to_le_bytes());
    b
}

pub fn decode_link_stats(b: &[u8]) -> Option<crate::link::PatternStats> {
    if b.len() < 12 {
        return None;
    }
    let at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    Some(crate::link::PatternStats { frames: at(0), bit_errors: at(4), seq_errors: at(8) })
}

/// Physical address as "a.b.c.d".
pub fn fmt_pa(pa: u16, out: &mut impl core::fmt::Write) -> core::fmt::Result {
    if pa == 0xFFFF {
        return out.write_str("none");
    }
    write!(out, "{}.{}.{}.{}", pa >> 12, (pa >> 8) & 15, (pa >> 4) & 15, pa & 15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_roundtrip() {
        let s = Status {
            flags: flag::AMP_5V | flag::ARC_ON,
            source: 1,
            amp_pa: 0x1000,
            delay_ms: 123,
            link_rate: 48000,
            link_resyncs: 2,
            uptime_s: 99999,
        };
        assert_eq!(Status::decode(&s.encode()), Some(s));
    }

    #[test]
    fn cec_status_roundtrip() {
        let mut s = CecStatus { id: 9, result: CecResult::Ack, reply_len: 3, ..Default::default() };
        s.reply[..3].copy_from_slice(&[0x50, 0x7A, 0x99]);
        assert_eq!(CecStatus::decode(&s.encode()), Some(s));
        s.set_audio(Some(0x99));
        assert_eq!((s.volume, s.muted), (Some(25), true));
        assert_eq!(CecStatus::decode(&s.encode()), Some(s));
        s.set_audio(Some(0x7F));
        assert_eq!(s.volume, None);
        assert_eq!(CecStatus::decode(&[0; CEC_STATUS_LEN]), None);
    }

    #[test]
    fn info_roundtrip() {
        let i = Info { slot: 5, kind: 1, version: (0, 1), boot: Boot::Trial, build: 1_798_200_000 };
        assert_eq!(Info::decode(&i.encode()), Some(i));
        assert_eq!(Info::decode(&[0; 12]), None);
        let old = [INFO_MAGIC, 1, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        assert_eq!(Info::decode(&old).unwrap().boot, Boot::NoOta);
    }

    #[test]
    fn pa_text() {
        let mut s = String::new();
        fmt_pa(0x1000, &mut s).unwrap();
        assert_eq!(s, "1.0.0.0");
    }
}
