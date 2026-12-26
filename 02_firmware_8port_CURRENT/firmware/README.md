# Firmware for the 8-port network audio to ARC board

All in Rust (embassy). **Version 0.3, running on the first board, with a real amp and stream since 2026-12-26.** The host tests pass, the display
ID passes `edid-decode`, and the link's PIO programs were checked against each other in a PIO
emulator. Eight different streams at once are untested.

## HTTP API

For home control systems: status, channels, delays, and CEC commands to the amps (volume, mute, or any
message). See [API.md](API.md).

Tested on the board, 2026-12-26: about 430 status requests in 3.5 minutes without a dropout on two streams;
junk and floods refused; volume, mute and questions to a Sonos Amp. The network chip's SPI still loses a
transfer about once a minute while the API is in use, cause not known. It is now given up after 4 ms, inside
the 12 ms of audio in reserve; at 20 ms each one was a gap (`status` counts them).

The parent once crashed at the start because large buffers were built on its stack. Use `ConstStaticCell`
for them; `build.sh` stops if less than 40 KB of stack is left.

## Updating over the network

    out/earcctl find                               # boards on this network
    out/earcctl - version                          # "-" is the only board; or use eav-arc-xxxx.local
    out/earcctl - upgrade out/update/parent.bin    # main board, about 10 s
    out/earcctl - upgrade out/update/port.bin      # all fitted Zeros, one after another
    out/earcctl - upgrade out/update/port.bin 1,5  # only these

Send `out/update/*.bin`, never a `.uf2`. **Every chip needs one USB load of 0.2 first** (`out/parent.uf2`,
`out/port.uf2`); 0.1 cannot be updated over the network. All Zeros get the same file: the socket tells
a Zero which port it is.

* The board announces itself by mDNS as `eav-arc-xxxx.local` and as service `_eav-arc._udp` (port 4210,
  TXT `fw=`, `update=`, `api=`). mDNS stays inside one VLAN; across VLANs use the address.
* New firmware is checked, swapped in by a bootloader (`boot/`, embassy-boot), and runs on trial. The main
  board keeps it once a network command arrives (`earcctl` sends one), a Zero once the main board has
  talked to it for 10 s. If it crashes, or after 5 minutes (Zero: 2), the old firmware comes back.
* A Zero's port goes silent during its update and hot plug drops, so the amp sees the TV leave and return.
* **No password and no signature:** anyone on the same network can send commands or firmware.
* Flash layout: `common/src/ota.rs`, and the two `memory.x` files.

Tested on the main board: 10 updates in a row, damaged, wrong, oversized and cut-off uploads, firmware that
crashes, firmware that never answers. Tested on a Zero in port 1 (2026-12-25): 8 updates in a row (about 25 s
each), damaged and wrong files (refused by the main board), main board restarted half way, firmware that
crashes, hangs, or never confirms: the old firmware came back each time. **Not tested:** cutting power during
an update, updating while an amp is playing.

**Zeros loaded before 2026-12-25 12:27 cannot be updated over the network.** Load `out/port.uf2` by USB once.

Real amp and real stream, 2026-12-26 (Sonos Amp on port 1, EAV-Bridge channel 2): the amp reads the EDID, answers
CEC as 1.0.0.0 and starts ARC. Faults found and fixed:
CEC reception (the Schmitt trigger was off, see `port/src/cec_phy.rs`, and the first byte of a message to us was
not acknowledged); the main board's audio core ran from flash and fell to 40,000 frames a second with one stream
(now in RAM: 48,000, about 83% busy with one channel on all eight ports; eight different channels not tested);
the stream buffer ran dry every few seconds (`Servo`; the cause was bursts of other traffic filling the network
chip's buffer, so the driver now reads frames in bulk). `TARGET_FRAMES` is 12 ms: no dropouts on two streams in
about 7 minutes (the Apple TV itself once stopped sending for 18 s). Picture and sound measured 20 to 30 ms apart on a Sonos Amp. `log [port]` shows the console over the
network, `status` shows the audio core's load and the longest gap between packets. After a restart the switch port
and DHCP took 42 s before sound came back.

Faults fixed on the way: `save` crashed the main board (`parent/Cargo.toml`); flash writes could stop the
network for good (`SPI_QUIET` in `parent/src/net.rs`); the two cores could lock up at a flash write
(`vendor/embassy-rp/EAV_ARC_CHANGES.md`). If a Zero restarts during an update, `version` shows a mark: the
step it had reached, listed in that same file.

## Files in `out/`

| File | Goes on | Bench stage | What it does |
|---|---|---|---|
| `parent_pin_toggle.uf2` | RP2350-POE-ETH | 6 | Square wave on GP0-GP9 at 1-10 kHz, pulls GP10, GP11, GP12 low in turn, brings up the network and prints the IP over USB |
| `port_selftest.uf2` | RP2040-Zero | 7, 9 | The port firmware, but plays the 1 kHz / 500 Hz tone from the start, with or without a parent |
| `parent_port_monitor.uf2` | RP2350-POE-ETH | 7, 9 | Polls each port over the control bus and prints its log (EDID read, CEC messages, ARC) and status over USB |
| `parent_link_test.uf2` | RP2350-POE-ETH | 8, 9 | Sends a test pattern at 3.072 MHz (`fast` for 6.144 MHz), checks the bus and ATTN, prints bit errors every 10 s |
| `parent.uf2` | RP2350-POE-ETH | 10 | Real parent firmware: receives up to 8 bridge streams and sends each one to its port |
| `port.uf2` | RP2040-Zero | 10 | Real port firmware: plays the link, silent without one |

Both Zero programs answer the link test, so for stage 8 either one works on the Zeros.
The `.elf` files are the same programs, for `picotool load` or a debug probe.

## Loading

* **Zero:** off the board only (its USB would feed the board). Hold BOOT, plug in USB, copy the `.uf2` to `RPI-RP2`.
* **Parent:** hold BOOT while plugging in USB-C, copy the `.uf2` to `RP2350`. Once the real firmware runs,
  `bootsel` on the console restarts it into the bootloader.
* **Console:** `screen /dev/tty.usbmodem* 115200`. Type `help`. Messages from before you connect are kept (up to 8 KB).

## Real firmware: settings

By default port N plays channel N with no delay. Change them on the USB console, or over the network
with UDP to port 4210, for example from the Mac:

    echo "set 1 ch 2" | nc -u -w1 <board-ip> 4210
    echo "set 1 delay 120" | nc -u -w1 <board-ip> 4210
    echo save | nc -u -w1 <board-ip> 4210
    echo status | nc -u -w1 <board-ip> 4210
    echo bridges | nc -u -w1 <board-ip> 4210

`status` shows each port's channel, packets, queue fill, clock offset (ppm), underruns, and the port's
own report (amp 5 V, hot plug, EDID read, amp seen, ARC, link lock). `save` mutes for about 50 ms
while the flash is written.

## How it works

    EAV-Bridge multicast --> W6300 --> RP2350 core 0: UDP, one queue per port
                                       RP2350 core 1: rate matching, interleave --> PIO0 --> link
    link (BCLK, SYNC, DAT1-8) --> each Zero: PIO RX --> 512 ms delay line --> S/PDIF PIO --> ARC pin 14
                                  Zero also: CEC (TV role), EDID on DDC, hot plug, control bus slave

* **Clocks.** The parent runs at 153.6 MHz (2.4% above the RP2350's 150 MHz rating) so that a
  whole-number PIO divider gives exactly 3.072 MHz. Each Zero sends one S/PDIF cell per BCLK edge, so
  all eight outputs are locked to the parent's crystal. Without a 48 kHz link, the Zero falls back to
  its own clock (used by the self-test tone, and at the 6.144 MHz test speed).
* **Bridge clocks.** Each bridge has its own clock. The parent keeps 12 ms in each queue and an 8-tap,
  256-phase resampler, with a servo that tracks the offset (tested to settle on 150 ppm within 5 ppm).
* **Delay.** Set per port, 0 to 500 ms, kept on the Zero (the RP2350 doesn't have the RAM for eight).
  About 5 ms is always there; settings below that give the minimum.
* **Link format.** 64 BCLK periods per 48 kHz frame, left then right, each 32 bits MSB first with the
  24-bit sample at the top. SYNC is high for slot 0. Data changes on the falling edge.
* **Control bus.** Port N answers at I2C address 0x20 + N - 1 (from its straps). Registers are in
  `common/src/ctl.rs`. ATTN is only used by the link test so far.
* **CEC.** The Zero is the TV (logical 0, physical 0.0.0.0) and gives the amp 1.0.0.0 in its EDID.
  After hot plug it announces itself, sends System Audio Mode Request and Request ARC Initiation, and
  answers Initiate ARC with Report ARC Initiated. It retries every 5 s until ARC is on.
* **LEDs.** Zero: blinks white once per slot number at start, then red (no amp 5 V), blue (amp there),
  green (ARC on), with a white flash every 2 s while the link runs. Parent: blue (no IP), green blink
  (ready), green (playing).
* **Safety.** Watchdogs on both. A Zero that resets lets hot plug fall, so the amp sees the TV leave.
  The parent restarts if core 1 stops feeding the link.

## Code

| Path | What |
|---|---|
| `common/` | Shared, chip-free code with tests: bridge packets, link format, control registers, EDID, S/PDIF encoder, CEC TV logic, resampler, tone |
| `boot/` | Bootloader for both chips |
| `tools/earcctl/` | The Mac tool |
| `vendor/` | Changed copies of embassy-rp and the network chip driver |
| `port/` | RP2040-Zero: `audio.rs` (core 1 audio path), `cec_phy.rs` (CEC wire timing), `app.rs` (the rest) |
| `parent/` | RP2350: `linktx.rs` (link PIO and core 1), `streams.rs` (queues, rate matching), `net.rs` (W6300), `monitor.rs` (control bus), `api.rs` (HTTP), `cmd.rs` (commands), `settings.rs` (flash) |
| `tools/uf2/` | Makes `.uf2` files |
| `build.sh` | Runs the tests and builds everything into `out/` |

## Risks and unknowns, most important first

1. **Network throughput.** One W6300 on a single-line SPI has to carry about 29 Mbit/s for eight
   streams, plus per-packet overhead. WIZnet's own figure for single SPI is about 36 Mbit/s at 43 MHz.
   It runs at 38.4 MHz by default. `netspeed fast` (then `save`, `reboot`) tries 76.8 MHz. Watch
   `status` for overflows and underruns as streams are added. Two or four streams should be fine.
2. **IGMP snooping** must be on for the board's VLAN, or other multicast (video) floods the W6300.
3. **CEC** works with one Sonos Amp. Other amps are untested.
4. **Sonos input switching.** If the amp needs a different CEC sequence, the logs from the port
   monitor will show what it says.
5. **LED colours:** red and green look swapped on the parent, so its "green" shows as red.
6. **RP2350 at 153.6 MHz** is a small overclock. If it misbehaves, the fallback is 150 MHz with a
   fractional divider (a little more jitter on the link).
7. **Updating Zeros** through the main board works: all eight in one go took 206 s (2026-12-25).
