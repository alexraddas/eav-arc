# 8-port network audio to HDMI ARC, plug-in modules (rev A, 2026-12-14)

Replaces the 4-port STM32H743 board in `../earc_4port`. The board carries sockets and per-port analog parts only. No processor, Ethernet or PoE parts are on it.

## Blocks
- **Parent:** Waveshare RP2350-POE-ETH (RP2350A + W6300, PoE add-on on top) in two 1x16 sockets. Receives up to 8 stereo multicast streams from UniFi EAV-Bridges (48 kHz, 24 bit, about 3.7 Mbit/s each).
- **Ports 1-8:** Waveshare RP2040-Zero in two 1x9 sockets. Makes S/PDIF for ARC, speaks CEC, answers EDID, drives hot plug. This board plays the TV; the Sonos Amp is the ARC receiver.
- **HDMI:** upright SMD receptacle, cables go straight up.

## Parent to port link
| Parent pin | Net | Zero pin |
|---|---|---|
| GP0-GP7 | DAT1-DAT8, one per port, 33R | GP0 (SPI0 RX) |
| GP8 | BCLK, shared, 33R | GP2 (SPI0 SCK) |
| GP9 | SYNC, shared, 33R | GP1 (SPI0 CSn) |
| GP10 / GP11 (I2C1) | CTL_SDA / CTL_SCL, 1.5k to +3V3 | GP4 / GP5 (I2C0) |
| GP12 | ATTN, open drain, 1.5k to +3V3 | GP3 |

BCLK about 3.1 MHz (64 x 48 kHz). Firmware is Rust on both. Slot straps on Zero GP28 (ID0), GP29 (ID1), GP8 (ID2): GND = 0, open = 1 with the internal pull-up.

Port pins shared with the XIAO ARC test firmware (which has not been run on an amp): GP26 S/PDIF out, GP27 CEC, GP6/GP7 DDC. Different from that test: GP14 HPD gate (high = HPD low), GP15 amp 5 V sense. They moved because the amp can be on while the Zero is off, and only GP0-GP25 tolerate a voltage with no supply.

Firmware notes: SYNC must be a short pulse or be read with PIO, because the RP2040 SPI slave needs chip select low for a whole word. Use 4 mA drive and slow slew on BCLK and SYNC.

## Power
PoE add-on or USB-C on the parent, through the parent's own 2 A Schottky, to VSYS = +5V (about 4.7 V) on an inner plane. One SS34 per port to the Zero's 5V pin, so USB in a Zero cannot feed the board. Each port's 3.3 V comes from its Zero. The parent's 3V3 feeds three pull-ups only (about 7 mA).
Estimate: 3.6 W typical, 6.6 W worst for 8 ports. Not measured. PoE add-on wattage and isolation are unpublished; photos show a transformer supply. Alex accepted this risk on 2026-12-14.

## Mechanics
100 x 100 mm, 4 layers (signal, GND, +5V, signal). Ports 1-4 down the left edge, 5-8 down the right (same tile turned 180 degrees), 22.67 mm pitch. Zero USB ends face outwards. Parent in the middle, RJ45 at the bottom edge, USB pointing up the board. Sockets are 8.5 mm tall; small parts sit under the modules.

## Use
- Unplug a Zero from the board before using its USB socket: the socket carries 5 V from the board.
- On USB power, use a source of 1.5 A or more.
- Put a stick-on foot about 11 mm tall under the jack end of the parent. Check its underside for a clear spot first.
- HDMI plugs thicker than about 15 mm or wider than about 21 mm may not fit side by side. Estimated from the drawing, not tried.
- Ask JLCPCB for edge rails on the top and bottom only.

## Review, 2026-12-14
Two independent reviews (circuit, layout and fit) found nothing fatal. Fixed: HPD and 5 V sense pins moved, HPD divider changed to 22k/39k, HDMI sockets moved 0.75 mm inward, 100 nF from +5V to GND added at every port, fiducials moved in. Left as is: no fuse per port, so one shorted Zero takes down all eight; ARC level is about 0.45 Vpp by calculation, confirm on the XIAO test.

## Not proven
- The ARC circuit against a real Sonos Amp: run the XIAO test before ordering.
- W6300 carrying 8 streams on single SPI.
- PoE add-on power and isolation.
