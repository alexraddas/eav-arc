//! uf2 <rp2040|rp2350> <out.uf2> <image.bin@offset>...
//!
//! Offsets are from the start of flash. `blank@offset` fills one 4 KB page with 0xFF, used to
//! clear the bootloader's state. Every image is padded to a whole page, so pages are never left
//! partly erased.

use std::{env, fs, process};

const MAGIC0: u32 = 0x0A32_4655;
const MAGIC1: u32 = 0x9E5D_5157;
const MAGIC_END: u32 = 0x0AB1_6F30;
const FLAG_FAMILY: u32 = 0x0000_2000;
const FLASH_BASE: u32 = 0x1000_0000;
const PAGE: usize = 4096;

fn number(s: &str) -> u32 {
    match s.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16),
        None => s.parse(),
    }
    .unwrap_or_else(|_| panic!("bad offset {s}"))
}

fn main() {
    let a: Vec<String> = env::args().collect();
    if a.len() < 4 {
        eprintln!("usage: uf2 <rp2040|rp2350> <out.uf2> <image.bin@offset>...");
        process::exit(2);
    }
    let family = match a[1].as_str() {
        "rp2040" => 0xE48B_FF56u32,
        "rp2350" => 0xE48B_FF59u32, // RP2350, Arm, secure
        f => {
            eprintln!("unknown family {f}");
            process::exit(2);
        }
    };
    let mut blocks: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut end = 0;
    for part in &a[3..] {
        let (file, at) = part.rsplit_once('@').expect("image.bin@offset");
        let at = number(at);
        let mut img = if file == "blank" { vec![0xFF; PAGE] } else { fs::read(file).expect("read image") };
        img.resize(img.len().div_ceil(PAGE) * PAGE, 0xFF);
        assert!(at as usize % PAGE == 0 && at >= end, "{part}: overlaps the part before it, or not on a page");
        end = at + img.len() as u32;
        blocks.extend(img.chunks(256).enumerate().map(|(i, c)| (FLASH_BASE + at + i as u32 * 256, c.to_vec())));
    }
    let mut out = Vec::with_capacity(blocks.len() * 512);
    for (i, (addr, data)) in blocks.iter().enumerate() {
        let mut b = [0u8; 512];
        let words = [MAGIC0, MAGIC1, FLAG_FAMILY, *addr, 256, i as u32, blocks.len() as u32, family];
        for (k, w) in words.iter().enumerate() {
            b[k * 4..k * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        b[32..288].copy_from_slice(data);
        b[508..512].copy_from_slice(&MAGIC_END.to_le_bytes());
        out.extend_from_slice(&b);
    }
    fs::write(&a[2], out).expect("write uf2");
    println!("{}: {} blocks", a[2], blocks.len());
}
