# Bridge protocol and design history

## What the EAV-Bridges send

Observed on the network, not documented by Ubiquiti. Nothing on the bridges was changed. Use wired Ethernet to capture:
Wi-Fi lost 13 to 50% of the packets. IGMP snooping should be on for the board's network, or video multicast can flood it.

**Audio is NOT AES67.** No SAP, no PTP was ever seen. It is a proprietary multicast:
- **Discovery:** send 8 zero bytes to `225.1.0.0:3333`. Every bridge replies to the sender's UDP
  port **3334** with 296 bytes: u32 LE role at 0 (1 = transmitter, 2 = receiver), state at 8,
  hostname at 40. A transmitter's hostname `EAV-Bridge-gatewayNNNN` ends in its **channel N**.
  Receivers are `EAV-Bridge-client` + MAC. Bridges answer in about 10 ms.
- **Audio:** channel N is multicast to `225.3.(N/100).(N%100):59300`. Each packet: 56-byte header
  starting `DS2I`, then 64 stereo frames of 24-bit little-endian samples in 32-bit slots, 48 kHz
  (750 packets/s per stream, about 3.6 Mbit/s payload). **No sequence number and no timestamp.**
- Video is at 225.2.0.N:59200 (position counter only, no clock). Side channel :59203, heartbeats
  59003/59004/59007, control messages 225.1.0.1:59101 (carry a channel number that can be wrong),
  preview TCP 8080, msgd TCP 6850. None carries usable sync data.
- **mDNS** (Avahi) gives only `_http._tcp` and `_workstation._tcp` with empty TXT records. Not useful. Port 10001 (UniFi discovery) did not answer.
- Channels can change if a route is deleted and recreated; streams can come and go. Track a TX by IP
  and re-run discovery periodically.
- **Sync:** since there are no timestamps, lip sync is a **fixed delay per TV/port**, set by ear
  (or with a microphone test). On wired Ethernet, packet gaps were under 1.6 ms, so only a
  small jitter buffer is needed. The board can only delay audio, not advance it.
- Reference: github.com/bobby-barber/unifi-eav-ha (address scheme, internals,
  gotchas, CEC notes). Also github.com/atramiel/ha-unifi-eav and DHurtado714/pantallas (protocol notes).

**EAV-Bridge firmware 1.0.17** (downloaded from Ubiquiti, checksum verified, inspected read-only on
the Mac 2026-12-14; nothing on the bridges was changed):
- Main chip ASPEED **AST1530**. Input or output mode is chosen at boot with separate software.
- **No ARC return:** HDMI-CEC is disabled at every boot, so the AST1530's ARC return path is unused.
- **AES67 is included** (2 ch, 48 kHz, SAP + PTP) but off and apparently SSH-only. A possible better,
  timestamped input for the board later.
- **Dante** is included (2x2, off, trial mode); licence status unknown.
- A local HDMI loopback setting exists (a TX can feed a local TV with its own input). A TX's HDMI
  output only copies its own input; network audio never reaches it.
- Idea noted: each RX announces which channel it is on, so a board port could be **locked to one TV**
  and follow its channel changes. Firmware feature only, not built, not verified on a channel change.

## How the hardware got here

### 5a. 4-port board, STM32H743 (2026-12-13 to 14) - SCRAPPED
Designed on the Mac in KiCad 10, reviewed by several expert agents (architecture x4, placement x3,
routed copper x2), routed with the GPU router **Tracewright** (`tracewright-cli` built from
github.com/alexraddas/tracewright; 122/122 nets in ~15 s).
Full notes: `07_4port_board_ARCHIVED_scrapped/design_notes/design_revA_20261213T2331_LATEST.md`.
- STM32H743ZGT6 + LAN8742A PHY, 4 SAI S/PDIF outputs, 74LVC1G125 ARC buffers, 165/82R + 1 uF to pin 14,
  EDID emulated on I2C, CEC via FET level shift, HPD via N-FET. 120 x 95 mm, 4 layers (JLC04161H-7628).
- PoE: HR873168AE magjack, TPS2378, isolated 5 V module. The original URB4805YMD was discontinued at
  DigiKey; Traco THN 10-4811WIR fits ($39, 3 kV); a cheaper one was wanted, so it went to DEXU ($4.62)
  then **GDHUIZHI URB4805YMD-10WR3 at $3.49** (1500 V isolation, below the 2250 V PoE ask; acceptable
  for a private prototype only).
- Cost passes: swapped to JLC basic/promotional parts, SOFNG HDMI019S connector ($0.26), AP63200
  regulator after AP63203 sold out, then an LDO in v4. Silkscreen refs added (v2). Order file
  versions: v1 first; v2 = silkscreen + PS1 rotation fix; v3 = U1 omitted; v4 = 9 extended fees
  removed; v5 = PS1 omitted (same gerbers as v4); **v6 = PS1 and U1 fitted by JLC, J3 debug header
  left off, ~$163 assembly for 5, 53 BOM lines**. v6 was finished, then scrapped.
- Processor alternatives considered: RP2350B (+W5500), STM32H750, i.MX RT1052, SAM E70, ESP32-P4,
  Teensy 4.1, CM5. Kept STM32 at the time.

### 5b. Redesign decision (2026-12-14)
The question was one RP2040 per port plus a controller. Analysis: per-port RP2040 chips on the board
saved only ~$2.50/board; a single RP2350B for all ports saved ~$5.50 but capped delay near 300 ms.
Then came the idea of **off-the-shelf modules on headers**: no processors assembled by JLCPCB. The
Waveshare **RP2350-POE-ETH** replaces processor, Ethernet and PoE; cheap **RP2040-Zero** modules
(AliExpress ~$1.73, Waveshare $3.99) give each port its own MCU and bring back the 500 ms delay.
Estimate ~$165 to 172 for 5 boards including modules, vs ~$213 for v6. **v6 was scrapped.** Port count: PoE could power ~16 ports, but the limit is the module's single-SPI network chip,
so **8 ports**, with **vertical HDMI** for density.

### 5c. 8-port header board (CURRENT, finished 2026-12-14 21:09, ordered 2026-12-14)
- 100 x 100 mm, 4 copper layers (gerbers include GND_Cu and PWR_Cu inner layers), all parts top side.
- Parent: RP2350-POE-ETH in two 1x16 sockets (J1, J2). Buy the **"M-Kit"** (includes PoE Module (B),
  pins soldered). Ports: 8 x RP2040-Zero in pairs of 1x9 sockets (J102/J103 ... J802/J803), USB-C
  facing the side edges. 8 x upright HDMI-A **LianXin XDHF-1901-0150** (C19186143), J101...J801.
- Per port (from the BOM): 180R/82R + 1 uF ARC network, 2SK3018 FETs (hot plug gate, DDC/CEC level
  shifting), B5819WS + SS34 diodes (SS34 stops a Zero's USB back-feeding the board), six H5VL10B ESD
  diodes, slot-ID straps (ID0-ID2, port number minus one in binary), 27k CEC pull-up, 10 uF + 100 nF.
  33R series resistors on the link lines (DAT1-8, BCLK, SYNC).
- Link from parent to ports: BCLK 3.072 MHz, SYNC, one DAT line per port; shared I2C control bus
  (CTL_SDA/SCL) and ATTN. Spare-pin header J3 (1x9) at the top; test pads TP1 +5V, TP2 3V3, TP3 GND.
- Power: all ports from the module's VSYS (5 V). Estimate 0.7 A typical, 1.3 A worst (3.6 W / 6.6 W).
  The module's 3.3 V LDO (800 mA limit) feeds only ~7 mA of pull-ups. Each port's 3.3 V comes from
  its own Zero.
- Reviews (circuit, layout/fit): nothing fatal; fixes made: two hot-plug signals moved to safer pins
  (amp-on/board-off case), HDMI sockets moved 0.75 mm for plug clearance, extra power capacitor per
  port. KiCad ERC/DRC clean. All 23 BOM lines in JLC stock on 2026-12-14 (HDMI socket lowest, 4,040).
- Ordering notes: HDMI socket and module sockets are extended parts; ask for edge rails top and
  bottom only. **Unplug a Zero from the board before using its USB.** No per-port fuse: one shorted
  Zero takes down all eight.
- PoE add-on ("PoE Module (B)": MB10F bridges, 22 uF 100 V, taped flyback transformer, 2 x 220 uF
  16 V) is very probably isolated and ~10 to 13 W, but **isolation and wattage are unconfirmed**.
  Check with a multimeter on arrival: header pins 1 to 4 each against pin 6 (and pin 5), ohms and
  diode mode, both ways; all should read open. Measured open on the first unit (2026-12-26). The module's jack is HBJ-6117ANL.
