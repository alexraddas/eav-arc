# EAV ARC: UniFi EAV-Bridge audio to eight HDMI ARC outputs

A PoE board that takes the audio of up to eight UniFi EAV-Bridge transmitters off the network and plays each one into a
Sonos Amp (or another ARC amplifier) over HDMI ARC. To each amp, the board looks like a TV.

    EAV-Bridge multicast -> RP2350 main module -> 8 x RP2040-Zero -> HDMI ARC -> amps

![The board](01_8port_board_CURRENT/docs/board_top_FINAL.png)

The board carries only sockets and small analog parts. The processors are plug-in modules: one Waveshare
RP2350-POE-ETH and eight RP2040-Zero. All firmware is Rust (embassy). Sound is 48 kHz stereo PCM.

## Status (2026-12-26)

Working on the first board: a Sonos Amp on port 1 plays an EAV-Bridge stream, with picture and sound measured 20 to
30 ms apart. All eight ports are found and update over the network. An
[HTTP API](02_firmware_8port_CURRENT/firmware/API.md) sets channels and delays, and sends the amps HDMI-CEC commands such
as volume and mute. [rust-eav-arc](https://github.com/alexraddas/rust-eav-arc) is a home control driver that uses it.

**Not tested yet:** eight different streams at once, amps on several ports at once, a long soak, and losing power
during a firmware update.

## Planned

**AES67 input** (not started). Today the firmware only understands the EAV-Bridges' own audio format. The plan is to also
play standard AES67 streams, for example from Dante devices with AES67 mode turned on. It should need new firmware only,
no hardware changes.

1. Play an AES67 stream from an address set by hand, following the sender's speed (no PTP).
2. Find streams automatically (SAP/SDP).
3. PTP, to lock outputs to the shared network clock. Full AES67 compliance needs this step.

## Before you build one

- **There is no password.** Anyone on the same network can send the board commands or new firmware.
- **Never plug USB into a Zero while it is on the board.** Take it out first.
- **Check the PoE add-on's isolation** with a multimeter before connecting an amp (stage 3 of the bench validation).
  Its isolation rating is not published.
- The bridge protocol was worked out by observation. A bridge firmware update could break it.
- This is a hobby prototype. It has no safety or EMC approval.

## What is where

| Folder | Contents |
|---|---|
| `01_8port_board_CURRENT/` | `kicad/hardware/` KiCad 10 project, `kicad/gen/` scripts that generated it, `order_files_jlcpcb/` gerbers, parts list and placement as ordered, `docs/` schematic and design notes |
| `02_firmware_8port_CURRENT/firmware/` | Firmware source, `build.sh`, the `earcctl` network tool, ready-made files in `out/`. Start with its README |
| `03_enclosure/flat_top/` | Printed two-part case: STEP, 3MF, and files sliced for a Bambu H2D |
| `04_bench_validation/` | Step-by-step checks for a new board |
| `05_xiao_arc_test/` | Test of ARC with a single XIAO RP2040 (firmware file and wiring) |
| `06_eav_tap_app_and_stream_research/` | Python scripts that find the bridges and their audio |
| `07_4port_board_ARCHIVED_scrapped/` | The earlier 4-port STM32 design. Never built; don't order it |
| `docs/` | Bridge protocol and design history |

## Loading the firmware

1. Main module: hold BOOT while plugging in USB, copy `out/parent.uf2` onto the `RP2350` drive.
2. Each Zero, off the board: hold BOOT while plugging in USB, copy `out/port.uf2` onto the `RPI-RP2` drive. All eight
   get the same file; the socket tells a Zero which port it is. `load_zeros.sh` does this one by one on a Mac.
3. Fit the modules with the power off. Port N plays bridge channel N until you change it.

Later updates go over the network with `earcctl`, which `build.sh` makes for your computer.

The two libraries in `02_firmware_8port_CURRENT/firmware/vendor/` are changed copies of embassy crates, under their own
MIT or Apache-2.0 licences. UniFi, Sonos and the other names belong to their owners, who have nothing to do with this project.
