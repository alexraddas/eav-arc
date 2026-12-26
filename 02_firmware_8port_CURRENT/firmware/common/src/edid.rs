//! The display ID (EDID) each port shows the amp. The board plays the part of a TV, and the amp
//! is plugged into its HDMI input 1, so the HDMI block gives the amp physical address 1.0.0.0.
//!
//! Base block: 1080p60 preferred, name "EAV ARC". CTA-861 extension: 1080p/720p/480p video,
//! 2-channel LPCM at 32/44.1/48 kHz and 16/20/24 bits, front left/right speakers, and the HDMI
//! vendor block with the physical address.

pub const LEN: usize = 256;
pub const NAME: &[u8] = b"EAV ARC";
/// Physical address given to the amp.
pub const AMP_PA: u16 = 0x1000;

const fn base_block() -> [u8; 128] {
    let mut b = [0u8; 128];
    // Header.
    let hdr = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
    let mut i = 0;
    while i < 8 {
        b[i] = hdr[i];
        i += 1;
    }
    // Manufacturer "EAV": E=5, A=1, V=22 -> 0 00101 00001 10110.
    b[8] = 0x14;
    b[9] = 0x36;
    b[10] = 0x01; // product code
    b[11] = 0x00;
    // serial 12..16 = 0
    b[16] = 0; // week
    b[17] = (2026 - 1990) as u8;
    b[18] = 1; // EDID 1.3
    b[19] = 3;
    b[20] = 0x80; // digital input
    b[21] = 80; // 80 x 45 cm
    b[22] = 45;
    b[23] = 120; // gamma 2.2
    b[24] = 0x0E; // RGB colour, sRGB, preferred timing is the first descriptor
    // sRGB-ish chromaticity.
    let chroma = [0xEE, 0x91, 0xA3, 0x54, 0x4C, 0x99, 0x26, 0x0F, 0x50, 0x54];
    i = 0;
    while i < 10 {
        b[25 + i] = chroma[i];
        i += 1;
    }
    // Established timings: 640x480@60, 800x600@60, 1024x768@60.
    b[35] = 0x21;
    b[36] = 0x08;
    b[37] = 0x00;
    // No standard timings.
    i = 38;
    while i < 54 {
        b[i] = 0x01;
        i += 1;
    }
    // Descriptor 1: 1920x1080p60, 148.5 MHz.
    let dtd = [
        0x02, 0x3A, 0x80, 0x18, 0x71, 0x38, 0x2D, 0x40, 0x58, 0x2C, 0x45, 0x00, 0x20, 0xC2, 0x31,
        0x00, 0x00, 0x1E,
    ];
    i = 0;
    while i < 18 {
        b[54 + i] = dtd[i];
        i += 1;
    }
    // Descriptor 2: range limits 23-61 Hz, 15-68 kHz, 150 MHz.
    let range = [
        0x00, 0x00, 0x00, 0xFD, 0x00, 0x17, 0x3D, 0x0F, 0x44, 0x0F, 0x00, 0x0A, 0x20, 0x20, 0x20,
        0x20, 0x20, 0x20,
    ];
    i = 0;
    while i < 18 {
        b[72 + i] = range[i];
        i += 1;
    }
    // Descriptor 3: name.
    b[90] = 0;
    b[91] = 0;
    b[92] = 0;
    b[93] = 0xFC;
    b[94] = 0;
    i = 0;
    while i < 13 {
        b[95 + i] = if i < NAME.len() {
            NAME[i]
        } else if i == NAME.len() {
            0x0A
        } else {
            0x20
        };
        i += 1;
    }
    // Descriptor 4: dummy.
    b[108] = 0;
    b[109] = 0;
    b[110] = 0;
    b[111] = 0x10;
    b[126] = 1; // one extension
    b[127] = checksum(&b);
    b
}

const fn cta_block() -> [u8; 128] {
    let mut b = [0u8; 128];
    b[0] = 0x02;
    b[1] = 0x03;
    b[3] = 0xC1; // underscan, basic audio, one native detailed mode
    let blocks = [
        // Video: VIC 16 (1080p60), 4 (720p60), 3 (480p 16:9), 1 (640x480).
        0x44, 0x10, 0x04, 0x03, 0x01,
        // Audio: LPCM, 2 channels; 32/44.1/48 kHz; 16/20/24 bit.
        0x23, 0x09, 0x07, 0x07,
        // Speakers: front left/right.
        0x83, 0x01, 0x00, 0x00,
        // Video capability: RGB quantization range selectable.
        0xE2, 0x00, 0x4A,
        // HDMI vendor block: OUI 00-0C-03, physical address 1.0.0.0.
        0x65, 0x03, 0x0C, 0x00, (AMP_PA >> 8) as u8, AMP_PA as u8,
    ];
    let mut i = 0;
    while i < blocks.len() {
        b[4 + i] = blocks[i];
        i += 1;
    }
    b[2] = (4 + blocks.len()) as u8; // no detailed timings follow
    b[127] = checksum(&b);
    b
}

const fn checksum(b: &[u8; 128]) -> u8 {
    let mut s: u8 = 0;
    let mut i = 0;
    while i < 127 {
        s = s.wrapping_add(b[i]);
        i += 1;
    }
    0u8.wrapping_sub(s)
}

const fn build() -> [u8; LEN] {
    let a = base_block();
    let c = cta_block();
    let mut e = [0u8; LEN];
    let mut i = 0;
    while i < 128 {
        e[i] = a[i];
        e[128 + i] = c[i];
        i += 1;
    }
    e
}

pub static EDID: [u8; LEN] = build();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums() {
        for blk in EDID.chunks(128) {
            let s = blk.iter().fold(0u8, |a, &b| a.wrapping_add(b));
            assert_eq!(s, 0);
        }
    }

    #[test]
    fn vendor_block_has_pa() {
        let ext = &EDID[128..];
        let end = ext[2] as usize;
        let mut i = 4;
        let mut found = None;
        while i < end {
            let tag = ext[i] >> 5;
            let len = (ext[i] & 31) as usize;
            if tag == 3 && ext[i + 1..i + 4] == [0x03, 0x0C, 0x00] {
                found = Some(u16::from_be_bytes([ext[i + 4], ext[i + 5]]));
            }
            i += 1 + len;
        }
        assert_eq!(i, end);
        assert_eq!(found, Some(AMP_PA));
    }

    #[test]
    fn write_bin_for_edid_decode() {
        // `edid-decode target/edid.bin` checks it further, if installed.
        std::fs::create_dir_all("target").unwrap();
        std::fs::write("target/edid.bin", EDID).unwrap();
    }
}
