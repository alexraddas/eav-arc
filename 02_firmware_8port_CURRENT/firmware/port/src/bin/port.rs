//! Normal port firmware: plays the parent's link, silent without one.
#![no_std]
#![no_main]

use earc_common::ota::{Kind as ImageKind, Tag, TAG_LEN};

static TAG: [u8; TAG_LEN] = Tag::this(ImageKind::Port).encode();

#[cortex_m_rt::entry]
fn main() -> ! {
    earc_port::app::run(earc_port::app::Kind::Port, &TAG)
}
