//! UniFi EAV-Bridge network protocol, as observed (not documented by Ubiquiti).
//!
//! * Discovery: 8 zero bytes to 225.1.0.0:3333. Each bridge answers to the sender's UDP port 3334
//!   with 296 bytes: u32 LE role (1 transmitter, 2 receiver), state string at 8, hostname at 40.
//!   A transmitter's hostname ends in its channel, e.g. `EAV-Bridge-gateway0003`.
//! * Audio: channel N is multicast to 225.3.(N / 100).(N % 100):59300. Each packet is a 56-byte
//!   header starting `DS2I`, then stereo frames of 24-bit little-endian samples in 32-bit slots,
//!   at 48 kHz (64 frames per packet seen so far). No sequence number or timestamp is known.

pub const DISCOVERY_GROUP: [u8; 4] = [225, 1, 0, 0];
pub const DISCOVERY_PORT: u16 = 3333;
pub const DISCOVERY_REPLY_PORT: u16 = 3334;
pub const DISCOVERY_REQUEST: [u8; 8] = [0; 8];
pub const AUDIO_PORT: u16 = 59300;
pub const HEADER_LEN: usize = 56;
pub const MAGIC: &[u8; 4] = b"DS2I";
pub const MAX_CHANNEL: u16 = 9999;

/// Multicast group that carries channel `ch`.
pub const fn group_for_channel(ch: u16) -> [u8; 4] {
    [225, 3, (ch / 100) as u8, (ch % 100) as u8]
}

/// Channel number for a multicast group, if it is an audio group.
pub fn channel_for_group(g: [u8; 4]) -> Option<u16> {
    if g[0] == 225 && g[1] == 3 && g[3] < 100 {
        Some(g[2] as u16 * 100 + g[3] as u16)
    } else {
        None
    }
}

/// Stereo audio frames inside one packet.
pub struct Frames<'a> {
    data: &'a [u8],
}

impl<'a> Frames<'a> {
    pub fn len(&self) -> usize {
        self.data.len() / 8
    }
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

impl<'a> Iterator for Frames<'a> {
    /// Left and right, as 24-bit signed values in an i32.
    type Item = (i32, i32);
    fn next(&mut self) -> Option<(i32, i32)> {
        if self.data.len() < 8 {
            return None;
        }
        let l = sample24(&self.data[0..3]);
        let r = sample24(&self.data[4..7]);
        self.data = &self.data[8..];
        Some((l, r))
    }
}

#[inline]
fn sample24(b: &[u8]) -> i32 {
    // Put the 3 bytes at the top of an i32, then shift back down to sign-extend.
    (((b[0] as u32) << 8 | (b[1] as u32) << 16 | (b[2] as u32) << 24) as i32) >> 8
}

#[derive(Debug, PartialEq, Eq)]
pub enum PacketError {
    TooShort,
    BadMagic,
    OddLength,
}

/// Check an audio packet and return its frames.
pub fn parse_audio(packet: &[u8]) -> Result<Frames<'_>, PacketError> {
    if packet.len() < HEADER_LEN + 8 {
        return Err(PacketError::TooShort);
    }
    if &packet[0..4] != MAGIC {
        return Err(PacketError::BadMagic);
    }
    let body = &packet[HEADER_LEN..];
    if body.len() % 8 != 0 {
        return Err(PacketError::OddLength);
    }
    Ok(Frames { data: body })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bridge {
    pub role: u32,
    pub hostname: [u8; 64],
    pub hostname_len: usize,
    pub channel: Option<u16>,
}

impl Bridge {
    pub fn is_transmitter(&self) -> bool {
        self.role == 1
    }
    pub fn hostname(&self) -> &str {
        core::str::from_utf8(&self.hostname[..self.hostname_len]).unwrap_or("?")
    }
}

/// Parse a discovery reply.
pub fn parse_discovery_reply(d: &[u8]) -> Option<Bridge> {
    if d.len() < 104 {
        return None;
    }
    let role = u32::from_le_bytes([d[0], d[1], d[2], d[3]]);
    let raw = &d[40..104];
    let n = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let mut hostname = [0u8; 64];
    hostname[..n].copy_from_slice(&raw[..n]);
    let channel = if role == 1 { channel_from_hostname(&raw[..n]) } else { None };
    Some(Bridge { role, hostname, hostname_len: n, channel })
}

/// `EAV-Bridge-gateway0003` -> 3.
pub fn channel_from_hostname(h: &[u8]) -> Option<u16> {
    const KEY: &[u8] = b"-gateway";
    if h.len() < KEY.len() + 4 {
        return None;
    }
    let (head, digits) = h.split_at(h.len() - 4);
    if !head.ends_with(KEY) {
        return None;
    }
    let mut v = 0u16;
    for &c in digits {
        if !c.is_ascii_digit() {
            return None;
        }
        v = v * 10 + (c - b'0') as u16;
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups() {
        assert_eq!(group_for_channel(3), [225, 3, 0, 3]);
        assert_eq!(group_for_channel(1234), [225, 3, 12, 34]);
        assert_eq!(channel_for_group([225, 3, 12, 34]), Some(1234));
        assert_eq!(channel_for_group([225, 1, 0, 0]), None);
    }

    #[test]
    fn audio_packet() {
        let mut p = vec![0u8; HEADER_LEN];
        p[..4].copy_from_slice(MAGIC);
        // frame 0: L = +1, R = -1 ; frame 1: L = max, R = min
        p.extend_from_slice(&[1, 0, 0, 0, 0xff, 0xff, 0xff, 0]);
        p.extend_from_slice(&[0xff, 0xff, 0x7f, 0, 0, 0, 0x80, 0]);
        let f: Vec<_> = parse_audio(&p).unwrap().collect();
        assert_eq!(f, vec![(1, -1), (0x7f_ffff, -0x80_0000)]);
        p[0] = b'X';
        assert_eq!(parse_audio(&p).err(), Some(PacketError::BadMagic));
    }

    #[test]
    fn discovery() {
        let mut d = vec![0u8; 296];
        d[0] = 1;
        d[8..13].copy_from_slice(b"ready");
        let h = b"EAV-Bridge-gateway0002";
        d[40..40 + h.len()].copy_from_slice(h);
        let b = parse_discovery_reply(&d).unwrap();
        assert!(b.is_transmitter());
        assert_eq!(b.hostname(), "EAV-Bridge-gateway0002");
        assert_eq!(b.channel, Some(2));
        assert_eq!(channel_from_hostname(b"EAV-Bridge-rx"), None);
    }
}
