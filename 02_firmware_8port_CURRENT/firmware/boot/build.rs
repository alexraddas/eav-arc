use std::{env, fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let rp2040 = env::var_os("CARGO_FEATURE_RP2040").is_some();
    // RAM: the top 64 KB only, so that the parent's crash note (low in RAM) survives a restart.
    let memory = if rp2040 {
        "MEMORY {
            BOOT2 : ORIGIN = 0x10000000, LENGTH = 0x100
            FLASH : ORIGIN = 0x10000100, LENGTH = 60K - 0x100
            RAM   : ORIGIN = 0x20030000, LENGTH = 64K
        }"
        .to_string()
    } else {
        "MEMORY {
            FLASH : ORIGIN = 0x10000000, LENGTH = 60K
            RAM   : ORIGIN = 0x20070000, LENGTH = 64K
        }
        SECTIONS {
            .start_block : ALIGN(4) {
                __start_block_addr = .;
                KEEP(*(.start_block));
            } > FLASH
        } INSERT AFTER .vector_table;
        _stext = ALIGN(ADDR(.start_block) + SIZEOF(.start_block), ALIGNOF(.text));"
        .to_string()
    };
    fs::write(out.join("memory.x"), memory).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg-bins=--nmagic");
    println!("cargo:rustc-link-arg-bins=-Tlink.x");
    if rp2040 {
        println!("cargo:rustc-link-arg-bins=-Tlink-rp.x");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
