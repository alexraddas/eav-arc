//! Hardware-free code shared by the parent (RP2350) and port (RP2040-Zero) firmware.
//!
//! Everything here is plain `no_std` Rust with no chip dependencies, so it is tested on the
//! computer with `cargo test`.

#![cfg_attr(not(test), no_std)]

pub mod api;
pub mod cec;
pub mod ctl;
pub mod eav;
pub mod edid;
pub mod link;
pub mod mdns;
pub mod ota;
pub mod resample;
pub mod spdif;
pub mod tone;

/// Firmware version, shared by every program so the port monitor can spot a mismatch.
pub const FW_VERSION: (u8, u8) = (0, 3);
