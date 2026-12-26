# 4-port network audio to HDMI ARC board: design, rev A

Markers: **[D]** read in a datasheet, **[R]** raised or checked by a reviewing expert agent, **[G]** a guess or second-hand claim that still needs a test.

## Job
Receive four UniFi EAV-Bridge audio streams (UDP multicast 225.3.0.N:59300, 48 kHz 24-bit stereo, 750 packets/s each, every source on its own clock; discovery is 8 zero bytes to 225.1.0.0:3333, replies on 3334) and play each one to its own Sonos amp over one HDMI cable. Stereo only. One Ethernet cable brings data and power.

## ARC, not eARC
Forum answers say the Sonos Amp's HDMI port is ARC only **[G]**. Plain ARC carries 48 kHz 24-bit stereo PCM as S/PDIF on HDMI pin 14, which is all a stereo stream needs. Available eARC transmitter chips were not in the parts catalogue on this Mac. The board acts as the TV: it has the HDMI sink connector, presents an EDID (physical address 1.0.0.0 for the amp) and is CEC address 0.

## Blocks
| Block | Choice |
|---|---|
| RJ45 | HanRun HR873168AE, 10/100 PoE+ magjack, 2250 VDC (J1) |
| PoE input | 2x ABS210 bridge, ACM7060-701 common-mode choke, SMAJ58A, TPS2378 (RDEN 24.9k, class 2 = 137R) |
| Isolated 5 V | DEXU URB4805YMD-10WR3 module, 1500 VDC isolation, CTRL driven by TPS2378 CDB |
| 5 V sources | PoE and USB-C, each through an SS34, then AP63203 buck to 3.3 V (3.9 uH) |
| MCU | STM32H743ZGT6, 25 MHz crystal, SWD, USB-C (console, DFU, bench power) |
| PHY | LAN8742A, RMII, own 25 MHz crystal, 50 MHz reference out to the MCU |
| Audio out | 4 SAI S/PDIF blocks, common 48 kHz clock; each stream resampled in software |

Power estimate: 2.3 W typical, 3.7 W worst case at the RJ45, plus 0.6 W for the 5 V preload resistor the module needs. Any standard PoE port is enough.

## Each port
- ARC: S/PDIF -> 74LVC1G125 (output off until firmware enables it) -> 165R / 82R -> 1 uF -> pin 14. Target 0.4 to 0.6 Vpp into 55R **[D: TI and Diodes receiver datasheets]**.
- HPD: 1k from the amp's own 5 V, held low by an N-FET until firmware releases it.
- 5 V sense: divider to a GPIO. DDC: level shift FETs to one hardware I2C peripheral per port, which emulates the EDID EEPROM. SCL 47k to port 5 V, 10k on the 3.3 V side.
- CEC: FET level shift, 27k through a Schottky on the line side, 100k at the MCU.
- ESD: two TPD4E05U06. Two unfitted 49.9R positions on the TMDS clock pair in case an amp wants to see a termination.

## MCU pins
S/PDIF PD11 (SAI2_A), PG10 (SAI2_B), PD1 (SAI3_A), PD9 (SAI3_B). CEC PD12-15. HPD gates PG2-5. 5 V sense PE2-5. Buffer enables PD3-6. Port LEDs PG9, PD7, PG12, PG14. I2C PB8/9, PF1/0, PA8/PC9, PF14/15. PHY reset PG15. RMII TX_EN PB11, TXD0 PB12, TXD1 PB13; other RMII pins as on NUCLEO-H743ZI2. Heartbeat PE0. USB PA11/12, VBUS sense PA9.

## Firmware facts
- PLL3 M=5 N=108 FRACN=1101 P=11 gives 49.152 MHz. DMA cannot reach DTCM.
- RAM allows about 600 to 680 ms per port. Plan for a 500 ms delay cap; more needs external memory.
- Four multicast streams need IGMP snooping on the switch. Without it, the video streams could nearly fill the 100 Mbit/s link **[R]**.
- The eav_bridge notes say a route with a single receiver may be sent unicast, which this board might not hear **[G, test before ordering]**.

## Layout
120 x 95 mm, 4 layers: F signal, In1 ground, In2 3.3 V (and 48 V on the PoE side), B signal. HDMI x4 on the top edge, RJ45 and USB-C on the bottom edge. 48 V side kept at least 4 mm from everything else by a checked design rule, except inside the RJ45's own pin field (about 1.1 mm) and across the 1808 Y capacitor C6. The jack's own line pairs and shell run as close as 2.3 mm. A test run with the limit raised showed the rule does check the planes; the smallest real gap is 4.03 mm.

Stack-up to order: JLC04161H-7628 (the 0.22 mm Ethernet pairs assume about 0.21 mm to the ground plane).

The copper that matters was drawn by script and locked: 48 V section, Ethernet pairs, crystals, 3.3 V converter, 5 V run, and a via from every ground and 3.3 V pad to its plane. The rest is for the autorouter.

## Open risks, most important first
1. No Sonos amp has been tested with ARC driven this way. Prototype one port on a real amp first.
2. The 5 V module is rated 1500 VDC; IEEE 802.3 wants 2250 VDC (or 1500 Vrms). Fine for a private prototype in a plastic or earthed enclosure, not a compliance claim.
3. RJ45, 5 V module and choke footprints were drawn from datasheet drawings, not vendor libraries. Check them against real parts before ordering boards. The choke's winding pairs (1-4 and 2-3) were confirmed in the TDK datasheet by a reviewer.
4. Single-receiver unicast routes (above).

5. USB power: worst case load is about 0.6 A at 5 V, more than an old 500 mA port gives. Use a 1.5 A source for bench work.
6. With the amp connected and off, CEC may be loaded slightly by D101-D401 leakage. Swap to 1N4148WS if CEC misbehaves.

## Second review (placed board, three expert agents) and what changed
- PHY crystal: added the 499R series resistor the LAN8742A datasheet requires for a 100 uW crystal. Added 100 nF right at PHY pins 1 and 19.
- 5 V sense and USB sense dividers lowered to 1k / 1.5k so leakage cannot look like a connected amp or cable.
- Isolation rule had a hole (whole planes were exempt); rewritten and proven. Routing-only keepouts now fence the 48 V area.
- PHY group moved 2.5 mm away from the 48 V side, Y capacitor moved away from the module's metal case, unfitted second Y capacitor removed.
- 5 V run moved to the top layer so ports can reach the MCU on the bottom layer. Preload resistor moved away from the electrolytic.
- Screw hole moved to the USB corner, USB connector moved out, RJ45 shell kept 2 mm from ground copper, fiducials, test points and labels added.
- Firmware must keep Ethernet Auto-MDIX on, hold PHY reset for at least 25 ms, treat PA9 as a plain GPIO, and override USB VBUS sensing.

## Routing status
Routed with Tracewright on the Mac's GPU, from the command line (`gen/route.sh`): 122 of 122 nets in about 15 seconds. The hand-drawn critical tracks were kept, and `finish.py` then added ground fills, stitching vias and labels. KiCad: 0 electrical rule errors, 0 design rule errors, 0 unconnected. What is left is 12 silkscreen warnings, and 199 notes that the board file lacks the schematic's datasheet links.

`routing/` holds the board just before and just after the router.

To repeat it: `check.sh`, `place.py`, `preroute.py`, `rules.py`, `route.sh`, `finish.py`. GND and +3V3 are left out of the router on purpose: every pad already has its own via to the plane, and the router hangs when it is given those two nets.

## Third review (routed copper, two expert agents) and what changed
- A ground via sat 0.07 mm from a USB connector slot, so the drill could break through. Moved.
- USB data lines now run side by side on the top layer with no vias between the MCU and the ESD chip.
- No foreign tracks under the 3.3 V converter, the MCU crystal, the HDMI shells or the 5 V module's metal case.
- No via holes in solder pads, except U2's heat pad on purpose.
- Ground vias stay 2 mm from the RJ45 shell net, so a static discharge goes through C20.
- Left as is: the HDMI ESD chips are reached by short stubs on some lines, the Ethernet clock resistor is about 16 mm from the PHY, and U5's heat pad uses 0.2 mm vias (check the price at JLCPCB).

## Files
`hardware/` is the KiCad 10 project. `gen/` holds the scripts that build it: `check.sh` (schematic, ERC, netlist), `place.py`, `preroute.py`, `rules.py`, `route.sh`, `finish.py`.
