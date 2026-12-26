# Will a Sonos Amp accept ARC from our port circuit?

A Seeed XIAO RP2040 pretends to be a TV. It uses the same ARC resistor and capacitor network as one port of the
4 port board, does the HDMI control (CEC) handshake and plays a test tone. No network, no bridge.

**Status: built and simulated only. Not yet run on a XIAO or a Sonos Amp.**

## Parts

| Part | Notes |
|---|---|
| Seeed XIAO RP2040, with header pins | |
| [Adafruit 3120](https://www.adafruit.com/product/3120) HDMI socket with screw terminals | $5.95, in stock on 2026-12-13 |
| [Adafruit 757](https://www.adafruit.com/product/757) 4-channel I2C level shifter | Any BSS138 type with built-in 10k pull-ups. Needs its header pins soldered |
| HDMI cable | To the Amp. "High Speed with Ethernet" is the safe choice, it guarantees pin 14 |
| Resistors | 82R, 180R, 1k, 27k, two 10k. If 180R and 82R are missing, 220R and 100R are close enough |
| Capacitor | 1 uF ceramic |
| Breadboard, jumper wires, multimeter | |

## Check the breakout first

With nothing connected, plug the HDMI cable into the breakout and find which screw terminal is which HDMI pin.
The terminals should be numbered, but check with the multimeter that 2, 5, 8, 11 and 17 (grounds) are the ones you expect.
There are 20 terminals for 19 pins; the extra one is probably the metal shell.
**Find pin 18 for certain: it carries 5 V from the Amp and must never touch a XIAO signal pin directly.**

## Wiring

| HDMI pin | What | Goes to |
|---|---|---|
| 2, 5, 8, 11, 17 | Grounds | XIAO GND. Pin 17 matters most |
| 13 | CEC | XIAO D1, plus 27k from D1 to 3V3 |
| 14 | ARC audio | See below |
| 15 | Display ID clock (SCL) | Level shifter B1. A1 to XIAO D5 |
| 16 | Display ID data (SDA) | Level shifter B2. A2 to XIAO D4 |
| 18 | 5 V from the Amp | Level shifter HV, and 10k to XIAO D3, and 10k from D3 to GND |
| 19 | Hot plug | 1k to XIAO D2 |
| All others | Video | Leave empty |

ARC: XIAO D0, then 180R to a joint. From the joint, 82R to GND, and 1 uF to HDMI pin 14.

Level shifter: LV to XIAO 3V3, HV to HDMI pin 18, both GNDs to XIAO GND.

**Do not connect HDMI pin 18 to the XIAO's 5V pin.** The XIAO is powered by its own USB cable.

Differences from the real board: the XIAO pin drives the network directly instead of through the SN74LVC1G125 buffer,
hot plug is 3.3 V instead of 5 V, and the level shifter is a module. The calculated ARC level is about 0.45 V
peak to peak, assuming about 30R inside the XIAO pin. The board aims for 0.4 to 0.6 V.

## Load the firmware

This replaces whatever is on the XIAO. If it holds the CAN bus project, first copy `CIRCUITPY` to a safe place.
CircuitPython can be installed again afterwards.

1. Hold the B button while plugging the XIAO into the Mac. A drive called `RPI-RP2` appears.
2. Copy `arc_test.uf2` to it. The drive disappears and the program starts.
3. To see the log: `screen /dev/tty.usbmodem* 115200`

## Test

1. Turn the Amp's volume down low. The tone is quiet (-30 dBFS), but an Amp can be loud.
2. Connect the HDMI cable between the breakout and the Amp.
3. Watch the light: red is no 5 V from the Amp, blue is waiting, green is ARC on.
4. On green, listen for 1 kHz on the left and 500 Hz on the right. If needed, set up or select TV in the Sonos app.

| What happens | What it means |
|---|---|
| Green and the tone plays | The Amp accepts our ARC circuit |
| Red | The Amp gives no 5 V, or pin 18 or D3 is miswired |
| Blue, log shows `NO ANSWER` | The Amp isn't answering on CEC. Check pins 13 and 19, then press `h` |
| Blue, log shows messages but no `Initiate ARC` | The Amp sees us but refuses ARC. Save the log, it says why |
| Green, no sound | ARC was agreed, so suspect the ARC wiring or level, or the Sonos app input |
| Press `f` and sound plays without green | The audio circuit works and only the CEC part needs fixing |

Keys: `a` ask for ARC, `x` end ARC, `f` force audio, `t` tone or silence, `h` replug, `?` status.

## Code

`src/cec_phy.c` the CEC wire, `src/tv.c` what the TV says, `src/spdif_block.c` the prepared audio, `src/main.c` the rest.
`./build.sh` runs the checks in `test/` and builds `arc_test.uf2`, all inside Docker.

Checked on the computer: the CEC handshake between two simulated devices with clocks 2% apart, the S/PDIF data with a
separate decoder, and the display ID with `edid-decode`. Not checked: real voltages, real timing, a real Amp.
