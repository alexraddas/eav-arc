//! Firmware updates: flash layouts, the tag inside every updatable image, the network upload
//! header, and the port's side of an update over the control bus.
//!
//! Both chips use `embassy-boot`: a new image is written to the DFU area, checked, and swapped
//! into the ACTIVE area by the bootloader. The new firmware is on trial until it confirms
//! itself; if it restarts before that, the bootloader swaps the old one back.

pub const PAGE: usize = 4096;
/// Flash is mapped here on both chips.
pub const XIP_BASE: u32 = 0x1000_0000;

/// Offsets from the start of flash.
#[derive(Clone, Copy)]
pub struct Layout {
    pub state: u32,
    pub active: u32,
    pub active_len: u32,
    pub dfu: u32,
    /// One page more than `active_len`, which the swap needs.
    pub dfu_len: u32,
    /// RAM range the first word of an image (initial stack pointer) must fall in.
    pub ram: (u32, u32),
}

/// RP2040-Zero, 2 MB flash. The bootloader has 0..0xF000. Keep in step with `port/memory.x`.
pub const PORT_LAYOUT: Layout = Layout {
    state: 0xF000,
    active: 0x1_0000,
    active_len: 0x4_0000,
    dfu: 0x8_0000,
    dfu_len: 0x4_1000,
    ram: (0x2000_0000, 0x2004_2000),
};

/// RP2350 parent. The bootloader has 0..0xF000. Keep in step with `parent/memory.x`.
pub const PARENT_LAYOUT: Layout = Layout {
    state: 0xF000,
    active: 0x1_0000,
    active_len: 0x8_0000,
    dfu: 0x10_0000,
    dfu_len: 0x8_1000,
    ram: (0x2000_0000, 0x2008_2000),
};

/// Where the parent keeps the port firmware it hands out: one header page, then the image.
pub const PORT_STORE: u32 = 0x20_0000;
pub const PORT_STORE_IMAGE: u32 = PORT_STORE + PAGE as u32;

/// Do the first two words look like a program built for this layout's ACTIVE area?
pub fn vectors_ok(l: &Layout, first8: &[u8]) -> bool {
    let sp = u32_at(first8, 0);
    let reset = u32_at(first8, 4);
    let start = XIP_BASE + l.active;
    sp > l.ram.0 && sp <= l.ram.1 && sp % 4 == 0 && reset & 1 == 1 && (start..start + l.active_len).contains(&reset)
}

pub fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

// ---- checksums ----

/// CRC-32 (the zip one). Start with `Crc32::new()`.
#[derive(Clone, Copy)]
pub struct Crc32(u32);

const CRC_TABLE: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

impl Crc32 {
    pub const fn new() -> Self {
        Self(0xFFFF_FFFF)
    }
    pub fn update(&mut self, b: &[u8]) {
        for &x in b {
            self.0 = CRC_TABLE[((self.0 ^ x as u32) & 0xFF) as usize] ^ (self.0 >> 8);
        }
    }
    pub fn finish(self) -> u32 {
        !self.0
    }
    pub fn of(b: &[u8]) -> u32 {
        let mut c = Self::new();
        c.update(b);
        c.finish()
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

// ---- image tag ----

/// What an image is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Parent = 1,
    Port = 2,
    PortSelfTest = 3,
}

impl Kind {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Parent),
            2 => Some(Self::Port),
            3 => Some(Self::PortSelfTest),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Parent => "parent",
            Self::Port => "port",
            Self::PortSelfTest => "self-test",
        }
    }
    pub fn is_port(self) -> bool {
        self != Self::Parent
    }
    pub fn layout(self) -> &'static Layout {
        if self.is_port() {
            &PORT_LAYOUT
        } else {
            &PARENT_LAYOUT
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    pub kind: Kind,
    pub version: (u8, u8),
    /// Build time, seconds since 1970. 0 if built without `build.sh`.
    pub build: u32,
}

pub const TAG_LEN: usize = 24;

const fn parse_u32(s: Option<&str>) -> u32 {
    let Some(s) = s else { return 0 };
    let b = s.as_bytes();
    let mut v = 0u32;
    let mut i = 0;
    while i < b.len() {
        v = v * 10 + (b[i] - b'0') as u32;
        i += 1;
    }
    v
}

pub const BUILD: u32 = parse_u32(option_env!("EARC_BUILD"));

impl Tag {
    pub const fn this(kind: Kind) -> Self {
        Self { kind, version: crate::FW_VERSION, build: BUILD }
    }

    /// The bytes that go into the image, for tools to find.
    pub const fn encode(&self) -> [u8; TAG_LEN] {
        let b = self.build.to_le_bytes();
        let k = self.kind as u8;
        let (v, w) = self.version;
        let sum = k ^ v ^ w ^ b[0] ^ b[1] ^ b[2] ^ b[3] ^ 0x5A;
        [
            b'E', b'A', b'R', b'C', b'-', b'F', b'W', b'-', b'T', b'A', b'G', b'1', k, v, w, sum, b[0], b[1], b[2], b[3], 0, 0,
            0, 0,
        ]
    }

    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < TAG_LEN || &b[..12] != b"EARC-FW-TAG1" {
            return None;
        }
        let t = Self { kind: Kind::from_u8(b[12])?, version: (b[13], b[14]), build: u32_at(b, 16) };
        (t.encode()[..] == b[..TAG_LEN]).then_some(t)
    }

    /// Look for a tag in an image. For the computer; the boards never search.
    pub fn find(image: &[u8]) -> Option<Self> {
        image.windows(TAG_LEN).step_by(1).find_map(Self::decode)
    }
}

// ---- header: sent first on the TCP upload, and kept in front of the stored port image ----

pub const HEADER_LEN: usize = 24;
/// TCP port for uploads.
pub const UPLOAD_PORT: u16 = 4211;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub tag: Tag,
    pub size: u32,
    pub crc: u32,
}

impl Header {
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[..4].copy_from_slice(b"EOTA");
        b[4] = 1;
        b[5] = self.tag.kind as u8;
        b[6] = self.tag.version.0;
        b[7] = self.tag.version.1;
        b[8..12].copy_from_slice(&self.tag.build.to_le_bytes());
        b[12..16].copy_from_slice(&self.size.to_le_bytes());
        b[16..20].copy_from_slice(&self.crc.to_le_bytes());
        let c = Crc32::of(&b[..20]);
        b[20..24].copy_from_slice(&c.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < HEADER_LEN || &b[..4] != b"EOTA" || b[4] != 1 || u32_at(b, 20) != Crc32::of(&b[..20]) {
            return None;
        }
        Some(Self {
            tag: Tag { kind: Kind::from_u8(b[5])?, version: (b[6], b[7]), build: u32_at(b, 8) },
            size: u32_at(b, 12),
            crc: u32_at(b, 16),
        })
    }

    pub fn size_ok(&self) -> bool {
        self.size >= 256 && self.size <= self.tag.kind.layout().active_len
    }
}

// ---- update over the control bus ----

/// Image bytes per OTA_DATA write.
pub const CHUNK: usize = 256;
/// Offset, CRC, then data.
pub const DATA_HEAD: usize = 8;
/// Longest control bus write: register, head, data.
pub const MAX_WRITE: usize = 1 + DATA_HEAD + CHUNK;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RxState {
    Idle = 0,
    Receiving = 1,
    /// Checked and marked for the bootloader; restart to use it.
    Ready = 2,
    Failed = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RxError {
    None = 0,
    BadSize = 1,
    Flash = 2,
    BadCrc = 3,
    BadImage = 4,
    /// Still on trial from the last update.
    OnTrial = 5,
}

impl RxError {
    pub fn text(v: u8) -> &'static str {
        match v {
            0 => "none",
            1 => "bad size",
            2 => "flash write failed",
            3 => "checksum mismatch",
            4 => "not port firmware",
            5 => "still on trial from the last update",
            _ => "unknown error",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RxStatus {
    pub state: u8,
    pub error: u8,
    /// Next offset the port wants.
    pub next: u32,
}

impl RxStatus {
    pub fn encode(&self) -> [u8; 8] {
        let n = self.next.to_le_bytes();
        let b = [self.state, self.error, n[0], n[1], n[2], n[3], 0];
        [b[0], b[1], b[2], b[3], b[4], b[5], 0xA7, sum8(&b)]
    }
    pub fn decode(b: &[u8; 8]) -> Option<Self> {
        let s = Self { state: b[0], error: b[1], next: u32_at(b, 2) };
        (s.encode() == *b).then_some(s)
    }
}

fn sum8(b: &[u8]) -> u8 {
    b.iter().fold(0x3C, |s: u8, &x| s.rotate_left(1) ^ x)
}

/// Build the arguments of an OTA_DATA write. Returns the length.
pub fn encode_chunk(offset: u32, data: &[u8], out: &mut [u8]) -> usize {
    out[..4].copy_from_slice(&offset.to_le_bytes());
    out[DATA_HEAD..DATA_HEAD + data.len()].copy_from_slice(data);
    let mut c = Crc32::new();
    c.update(&offset.to_le_bytes());
    c.update(data);
    out[4..8].copy_from_slice(&c.finish().to_le_bytes());
    DATA_HEAD + data.len()
}

/// What the receiver needs from the flash. Offsets are inside the DFU area.
pub trait DfuFlash {
    /// Erase a page and write it.
    fn write_page(&mut self, offset: u32, page: &[u8; PAGE]) -> bool;
    fn read(&mut self, offset: u32, buf: &mut [u8]) -> bool;
    /// Tell the bootloader to swap at the next restart.
    fn mark_updated(&mut self) -> bool;
}

/// The port's side. Chunks may be repeated or lost: only the next expected one is taken, and
/// the parent asks where to continue.
pub struct Receiver {
    state: RxState,
    error: RxError,
    size: u32,
    crc: u32,
    next: u32,
    page: [u8; PAGE],
}

impl Receiver {
    pub const fn new() -> Self {
        Self { state: RxState::Idle, error: RxError::None, size: 0, crc: 0, next: 0, page: [0xFF; PAGE] }
    }

    pub fn status(&self) -> RxStatus {
        RxStatus { state: self.state as u8, error: self.error as u8, next: self.next }
    }

    pub fn active(&self) -> bool {
        self.state == RxState::Receiving
    }

    fn fail(&mut self, e: RxError) {
        self.state = RxState::Failed;
        self.error = e;
    }

    /// Arguments: size u32, CRC-32 u32, CRC-32 of those eight bytes.
    pub fn begin(&mut self, args: &[u8], on_trial: bool) {
        if args.len() < 12 || Crc32::of(&args[..8]) != u32_at(args, 8) {
            return;
        }
        self.size = u32_at(args, 0);
        self.crc = u32_at(args, 4);
        self.next = 0;
        self.error = RxError::None;
        self.state = RxState::Receiving;
        self.page.fill(0xFF);
        if on_trial {
            self.fail(RxError::OnTrial);
        } else if self.size < 256 || self.size > PORT_LAYOUT.active_len {
            self.fail(RxError::BadSize);
        }
    }

    pub fn encode_begin(size: u32, crc: u32) -> [u8; 12] {
        let mut b = [0u8; 12];
        b[..4].copy_from_slice(&size.to_le_bytes());
        b[4..8].copy_from_slice(&crc.to_le_bytes());
        let c = Crc32::of(&b[..8]);
        b[8..].copy_from_slice(&c.to_le_bytes());
        b
    }

    pub fn data(&mut self, args: &[u8], flash: &mut impl DfuFlash) {
        if self.state != RxState::Receiving || args.len() <= DATA_HEAD {
            return;
        }
        let offset = u32_at(args, 0);
        let data = &args[DATA_HEAD..];
        let mut c = Crc32::new();
        c.update(&args[..4]);
        c.update(data);
        let at = offset as usize % PAGE;
        if c.finish() != u32_at(args, 4)
            || offset != self.next
            || data.len() as u32 > self.size - self.next
            || at + data.len() > PAGE
        {
            return; // the parent sees that `next` did not move and sends it again
        }
        self.page[at..at + data.len()].copy_from_slice(data);
        let end = offset + data.len() as u32;
        if end as usize % PAGE == 0 || end == self.size {
            if !flash.write_page(offset - at as u32, &self.page) {
                return self.fail(RxError::Flash);
            }
            self.page.fill(0xFF);
        }
        self.next = end;
    }

    /// Check the whole image as it reads back from flash, then hand it to the bootloader.
    pub fn commit(&mut self, flash: &mut impl DfuFlash) {
        if self.state != RxState::Receiving || self.next != self.size {
            return;
        }
        let mut c = Crc32::new();
        let mut first = [0u8; 8];
        let mut at = 0u32;
        while at < self.size {
            let n = (self.size - at).min(256) as usize;
            let mut b = [0u8; 256];
            if !flash.read(at, &mut b[..n]) {
                return self.fail(RxError::Flash);
            }
            if at == 0 {
                first.copy_from_slice(&b[..8]);
            }
            c.update(&b[..n]);
            at += n as u32;
        }
        if c.finish() != self.crc {
            self.fail(RxError::BadCrc);
        } else if !vectors_ok(&PORT_LAYOUT, &first) {
            self.fail(RxError::BadImage);
        } else if !flash.mark_updated() {
            self.fail(RxError::Flash);
        } else {
            self.state = RxState::Ready;
        }
    }

    pub fn abort(&mut self) {
        self.state = RxState::Idle;
    }
}

impl Default for Receiver {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mem {
        d: Vec<u8>,
        marked: bool,
        corrupt: bool,
    }
    impl DfuFlash for Mem {
        fn write_page(&mut self, o: u32, p: &[u8; PAGE]) -> bool {
            let o = o as usize;
            assert_eq!(o % PAGE, 0);
            self.d[o..o + PAGE].copy_from_slice(p);
            if self.corrupt {
                self.d[o + 9] ^= 1;
            }
            true
        }
        fn read(&mut self, o: u32, b: &mut [u8]) -> bool {
            b.copy_from_slice(&self.d[o as usize..o as usize + b.len()]);
            true
        }
        fn mark_updated(&mut self) -> bool {
            self.marked = true;
            true
        }
    }
    fn mem() -> Mem {
        Mem { d: vec![0xFF; PORT_LAYOUT.dfu_len as usize], marked: false, corrupt: false }
    }
    fn image(n: usize) -> Vec<u8> {
        let mut v: Vec<u8> = (0..n).map(|i| (i * 7 + i / 251) as u8).collect();
        v[..4].copy_from_slice(&0x2004_2000u32.to_le_bytes());
        v[4..8].copy_from_slice(&0x1001_0101u32.to_le_bytes());
        v
    }
    /// Send like the parent does; `drop` says which chunk numbers get lost or damaged.
    fn send(img: &[u8], m: &mut Mem, mut drop: impl FnMut(usize) -> u8) -> Receiver {
        let mut r = Receiver::new();
        r.begin(&Receiver::encode_begin(img.len() as u32, Crc32::of(img)), false);
        let mut n = 0;
        while r.active() && (r.status().next as usize) < img.len() {
            let mut at = r.status().next as usize;
            let stop = (at / PAGE + 1) * PAGE;
            while at < stop.min(img.len()) {
                let len = CHUNK.min(img.len() - at);
                let mut b = [0u8; DATA_HEAD + CHUNK];
                let l = encode_chunk(at as u32, &img[at..at + len], &mut b);
                match drop(n) {
                    1 => {}
                    2 => {
                        b[20] ^= 0x10;
                        r.data(&b[..l], m)
                    }
                    3 => {
                        r.data(&b[..l], m);
                        r.data(&b[..l], m)
                    }
                    _ => r.data(&b[..l], m),
                }
                n += 1;
                at += len;
            }
            assert!(n < 10_000);
        }
        r.commit(m);
        r
    }

    #[test]
    fn crc32_known_value() {
        assert_eq!(Crc32::of(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn clean_transfer() {
        for n in [256, 4096, 4097, 62_436, PORT_LAYOUT.active_len as usize] {
            let (img, mut m) = (image(n), mem());
            let r = send(&img, &mut m, |_| 0);
            assert_eq!(r.status().state, RxState::Ready as u8, "{n}");
            assert!(m.marked && m.d[..n] == img[..]);
        }
    }

    #[test]
    fn lost_damaged_and_repeated_chunks() {
        let (img, mut m) = (image(62_436), mem());
        // Random, a quarter of them. (A regular pattern can hit the same chunk for ever.)
        let mut x = 7u32;
        let r = send(&img, &mut m, |_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            match x >> 28 {
                0 | 1 => 1,
                2 => 2,
                3 => 3,
                _ => 0,
            }
        });
        assert_eq!(r.status().state, RxState::Ready as u8);
        assert!(m.d[..img.len()] == img[..]);
    }

    #[test]
    fn bad_flash_is_caught() {
        let mut m = mem();
        m.corrupt = true;
        let r = send(&image(9000), &mut m, |_| 0);
        assert_eq!(r.status().error, RxError::BadCrc as u8);
        assert!(!m.marked);
    }

    #[test]
    fn refuses_wrong_image_size_and_trial() {
        let mut img = image(9000);
        img[4..8].copy_from_slice(&0x1000_0101u32.to_le_bytes()); // old layout
        let mut m = mem();
        assert_eq!(send(&img, &mut m, |_| 0).status().error, RxError::BadImage as u8);
        assert!(!m.marked);
        let mut r = Receiver::new();
        r.begin(&Receiver::encode_begin(PORT_LAYOUT.active_len + 1, 0), false);
        assert_eq!(r.status().error, RxError::BadSize as u8);
        r.begin(&Receiver::encode_begin(1000, 0), true);
        assert_eq!(r.status().error, RxError::OnTrial as u8);
    }

    #[test]
    fn early_commit_is_ignored() {
        let img = image(9000);
        let mut m = mem();
        let mut r = Receiver::new();
        r.begin(&Receiver::encode_begin(9000, Crc32::of(&img)), false);
        r.commit(&mut m);
        assert!(!m.marked && r.active());
    }

    #[test]
    fn tag_and_header() {
        let t = Tag { kind: Kind::PortSelfTest, version: (0, 2), build: 1_798_200_000 };
        let mut img = image(5000);
        img[1234..1234 + TAG_LEN].copy_from_slice(&t.encode());
        assert_eq!(Tag::find(&img), Some(t));
        assert_eq!(Tag::find(&image(5000)), None);
        let h = Header { tag: t, size: 5000, crc: 77 };
        assert_eq!(Header::decode(&h.encode()), Some(h));
        let mut b = h.encode();
        b[13] ^= 1;
        assert_eq!(Header::decode(&b), None);
        let s = RxStatus { state: 1, error: 0, next: 123_456 };
        assert_eq!(RxStatus::decode(&s.encode()), Some(s));
        assert_eq!(RxStatus::decode(&[0xFF; 8]), None);
        assert_eq!(RxStatus::decode(&[0; 8]), None);
    }

    #[test]
    fn layouts_do_not_overlap() {
        for l in [&PORT_LAYOUT, &PARENT_LAYOUT] {
            assert!(l.state + PAGE as u32 <= l.active);
            assert!(l.active + l.active_len <= l.dfu);
            assert_eq!(l.dfu_len, l.active_len + PAGE as u32);
            // Swap and revert progress: 4 marks per page, plus 2.
            assert!(l.active_len / PAGE as u32 * 4 + 4 < PAGE as u32);
        }
        assert!(PORT_LAYOUT.dfu + PORT_LAYOUT.dfu_len <= 2 * 1024 * 1024);
        assert!(PARENT_LAYOUT.dfu + PARENT_LAYOUT.dfu_len <= PORT_STORE);
        assert!(PORT_STORE_IMAGE + PORT_LAYOUT.active_len <= 4 * 1024 * 1024);
    }
}
