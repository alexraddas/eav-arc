//! Bench self-test (validation stages 7 and 9): plays the 1 kHz / 500 Hz tone from the start,
//! with or without a parent. Everything else is the same as the normal firmware, including the
//! link test checker and the control bus.
#![no_std]
#![no_main]

use earc_common::ota::{Kind as ImageKind, Tag, TAG_LEN};

static TAG: [u8; TAG_LEN] = Tag::this(ImageKind::PortSelfTest).encode();

#[cortex_m_rt::entry]
fn main() -> ! {
    earc_port::app::run(earc_port::app::Kind::SelfTest, &TAG)
}
