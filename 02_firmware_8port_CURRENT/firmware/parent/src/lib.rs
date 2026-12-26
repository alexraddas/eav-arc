//! Firmware for the RP2350-POE-ETH parent module of the 8-port board.

#![no_std]

pub mod api;
pub mod board;
pub mod console;
pub mod ctlbus;
pub mod linktx;
pub mod mdns;
pub mod monitor;
pub mod net;
pub mod ringdma;
pub mod settings;
pub mod streams;
pub mod update;
pub mod cmd;
