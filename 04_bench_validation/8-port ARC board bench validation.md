# 8-port ARC board: bench validation

Dec 15, 2026 · @Alex

Each board goes through eleven stages, from a bare board to a 24-hour soak with real amps. Each stage adds one thing, so a fault shows up next to its cause. Stop at the first failed check and fix it before plugging in more modules.

The expected values below are calculated from the design, not measured yet. Write the readings from board 1 into the record sheet. Use those readings as the reference for boards 2 to 5.

## Stages and what each one proves

| Stage | What goes in | What it proves | Needs test firmware |
| --- | --- | --- | --- |
| 0 Inspection | Bare board | Assembly is right | No |
| 1 Resistance | Bare board, unpowered | No shorts on any rail | No |
| 2 First power | Bench supply, no modules | 5 V reaches every port socket | No |
| 3 PoE add-on | Add-on alone | No DC path from the network cable to the board's ground | No |
| 4 XIAO ARC test | XIAO on the breadboard, Sonos Amp | The ARC circuit idea works with a real amp | Already written (`arc_test`) |
| 5 Amp side, no modules | Board unpowered, amp plugged in | Hot plug and 5 V sense with no Zero fitted | No |
| 6 Parent alone | RP2350-POE-ETH, no Zeros | Parent power, 3.3 V, link pins | Pin toggle |
| 7 One Zero per port | One Zero, moved to each socket | Slot ID, hot plug, EDID, CEC, ARC tone | Port self-test |
| 8 Link | Parent and all 8 Zeros | Audio link with no bit errors | Link test |
| 9 Full power | Everything, USB then PoE | Current, voltage at the farthest port, heat, PoE load margin | Port self-test plus link test |
| 10 Network and soak | 8 real streams, real amps | Whole system for 24 hours | Real firmware |

## Equipment

- Multimeter with diode mode.
- Bench supply that can be set to 5.0 V with a 100 mA and a 2 A current limit.
- Oscilloscope, at least 50 MHz, with a 10x probe.
- USB-C power meter, and a USB-C charger rated 1.5 A or more.
- PoE switch. A UniFi switch also shows the watts each port draws.
- About 1.3 A of load at 5 V. A 3.9 ohm 10 W resistor gives 1.28 A.
- One HDMI cable per amp, the Sonos Amp, and a magnifier or loupe.

## Where to probe

- **TP1 (+5V), TP2 (3V3), TP3 (GND):** the three round pads below the spare pins at the top of the board.
- **J3 spare pins:** these give the parent's 3V3, GND and GP28, 27, 26, 22, 15, 14 and 13. Pin 1 (3V3) is the square pad.
- **Each port:** the Zero's 5V-side socket is J2 and its GP0-side socket is J3. Pin 1 of both is at the USB end, marked 5V and GP0 on the silkscreen.
- **5V-side socket (J2), pins 1 to 9:** 5V\_Z, GND, 3V3\_Z, ID1, ID0, CEC, S/PDIF, 5 V sense, HPD gate.
- **GP0-side socket (J3), pins 1 to 9:** DAT, SYNC, BCLK, ATTN, CTL\_SDA, CTL\_SCL, DDC SDA, DDC SCL, ID2.
- **Part names:** each port's parts have the port number in front, so R7 at port 3 is R307.

## Stage 0: inspection

Compare each board with the board picture under a loupe. Pass when every item below is right.

- [ ] The 19 HDMI pins on each socket have no bridges. They are 0.5 mm apart, so this is the most likely assembly fault.
- [ ] The HDMI sockets sit flat, and all three legs are soldered through.
- [ ] D2 (SS34) has its band toward the Zero socket. D1 (B5819WS) matches the silkscreen.
- [ ] Q1 to Q4 and the six ESD diodes D3 to D8 are fitted at every port. R14 and R15 are empty on purpose.
- [ ] All 16 Zero sockets and the 2 parent sockets are straight and soldered on every pin.

## Stage 1: resistance, unpowered

This stage finds shorts and confirms the slot straps before anything is powered. Use the meter's ohms range. Readings on rails with capacitors climb for a few seconds, so read the settled value.

| Measure between | Expected | Fail if |
| --- | --- | --- |
| TP1 (+5V) and TP3 (GND) | Climbs to open circuit | Under 1 kohm |
| TP2 (3V3) and TP3 | Climbs to open circuit | Under 1 kohm |
| Each port, 5V-side socket pin 1 (5V\_Z) and GND | Climbs to open circuit | Under 1 kohm |
| Each port, 5V-side socket pin 3 (3V3\_Z) and GND | Tens of kohms | Under 1 kohm |
| Each port, HDMI pin 18 (amp 5 V) and GND | About 18 kohm | Under 5 kohm |
| TP1 and each port's 5V-side pin 1, diode mode, red on TP1 | 0.15 to 0.35 V (the SS34) | Open, or reversed |

HDMI pin 18 is the second pad from the pin 19 end of the socket's pad row.

**Link wiring:** in ohms, measure from the parent's left socket (J1, square pad 1 at the USB end) to each port's GP0-side socket.

| Parent J1 pin | Signal | Goes to | Expected |
| --- | --- | --- | --- |
| 1, 2, 4, 5, 6, 7, 9, 10 | DAT1 to DAT8 | GP0-side pin 1 of ports 1 to 8, in that order | 33 ohm, and open to every other port |
| 11 | BCLK | GP0-side pin 3 of all 8 ports | 33 ohm |
| 12 | SYNC | GP0-side pin 2 of all 8 ports | 33 ohm |
| 16 | ATTN | GP0-side pin 4 of all 8 ports | Under 1 ohm |
| 14 | CTL\_SDA | GP0-side pin 5 of all 8 ports | Under 1 ohm |
| 15 | CTL\_SCL | GP0-side pin 6 of all 8 ports | Under 1 ohm |

**Slot straps:** a 0 bit is tied to GND, a 1 bit is open. The port number minus one is written in binary.

| Port | ID2 (GP0-side pin 9) | ID1 (5V-side pin 4) | ID0 (5V-side pin 5) |
| --- | --- | --- | --- |
| 1 | GND | GND | GND |
| 2 | GND | GND | open |
| 3 | GND | open | GND |
| 4 | GND | open | open |
| 5 | open | GND | GND |
| 6 | open | GND | open |
| 7 | open | open | GND |
| 8 | open | open | open |

## Stage 2: first power, no modules

This stage proves that 5 V reaches every port and goes nowhere else. Set the bench supply to 5.0 V with a 100 mA limit, and connect it to TP1 (+) and TP3 (-).

| Check | Expected | Fail if |
| --- | --- | --- |
| Supply current | Under 5 mA after the capacitors charge | Current limit reached |
| Each port, 5V-side pin 1 | 4.6 to 5.0 V | Under 4.5 V |
| Each port, 5V-side pin 3 (3V3\_Z) | 0 V | Over 0.2 V |
| TP2 (3V3) | 0 V | Over 0.2 V |
| Each port, HDMI pin 18 | 0 V | Over 0.2 V: the board would feed power to the amp |

**Reverse check, one port:** disconnect TP1, set the supply's current limit to 20 mA, and put 5.0 V on one port's 5V-side pin 1. TP1 should stay under 0.2 V. This proves that USB in a Zero cannot feed the rest of the board.

## Stage 3: PoE add-on isolation

This stage checks for a DC path between the network cable and the board's ground. Isolation is not published for the add-on. The board's ground also connects to every amp through the HDMI cables. Do it once per add-on, with the add-on off the parent and nothing connected.

The add-on's 6-pin header matches the parent's: 1 to 4 are the network pairs (RJ45 pins 7/8, 4/5, 3/6, 1/2), 5 is the 5 V output and 6 is the output ground.

| Measure | Meter mode | Expected if isolated | Means not isolated |
| --- | --- | --- | --- |
| Pins 1, 2, 3, 4 each to pin 6 | Ohms, both lead ways round | Open (OL) | Any reading |
| Pins 1, 2, 3, 4 each to pin 6 | Diode, both lead ways round | Open (OL) | 0.3 to 0.8 V one way (a bridge diode) |
| Pins 1, 2, 3, 4 each to pin 5 | Diode, both lead ways round | Open (OL) | 0.3 to 0.8 V one way |

A multimeter only shows that there is no DC path. It does not prove the 1500 V rating that PoE asks for. If any reading says the add-on is not isolated, power the board from USB until it is replaced. The PoE load test is in stage 9, because it needs the parent on the board.

## Stage 4: XIAO ARC test on the Sonos Amp

This stage proves the ARC circuit with a real amp before any board is powered with an amp attached. Follow `05_xiao_arc_test/README_xiao_arc_test_LATEST.md`, which has the parts list, wiring and firmware. It is unchanged.

The XIAO test is a fair stand-in for this board. Both drive the 180 ohm and 82 ohm network straight from an RP2040 pin. Its hot plug runs at 3.3 V instead of 5 V. Its pin numbers also differ from the Zero's, which does not matter for the test.

| Result | Meaning for this board |
| --- | --- |
| Light goes green and both tones play (1 kHz left, 500 Hz right) | Pass: ARC, CEC and EDID all work with the amp |
| Sound plays only with `f` (forced audio) | The audio circuit works. The CEC side needs work in the firmware thread before stage 7 |
| Green, but no sound | Measure ARC at HDMI pin 14: 0.4 to 0.6 V peak to peak expected. If it is low, try 160 ohm in place of 180 ohm |
| Blue, `Initiate ARC` never appears | Save the log and stop. The amp refuses this kind of source, so the board design needs a rethink |

Also record the peak-to-peak ARC level with the amp connected, measured with a 10x probe on pin 14 to pin 17. Stage 7 compares the board against it.

## Stage 5: amp side, no modules

This stage proves that an amp sees no TV and gets no stray voltage while no Zero is fitted. Keep the board unpowered with no modules in it. Turn the amp on and connect one HDMI cable from the amp to port 1. Then move the cable through ports 2 to 8.

| Check, at the port in use | Expected | Fail if |
| --- | --- | --- |
| 5V-side pin 9 (HPD gate) | 3.1 to 3.4 V | Over 3.6 V |
| 5V-side pin 8 (5 V sense) | 2.9 to 3.2 V | Over 3.6 V |
| HDMI pin 19 (hot plug), probe the pin 19 end pad | Under 0.4 V | Over 0.8 V: the amp would think a TV is there |
| 5V-side pin 3 (3V3\_Z) | Under 0.3 V | Over 0.5 V: the amp is feeding the port |
| GP0-side pins 7 and 8 (DDC) | Under 0.3 V | Over 0.5 V |
| TP1 (+5V) | 0 V | Over 0.2 V |

Repeat the port 1 checks with the bench supply on TP1 at 5.0 V. The values should not change, because hot plug stays low until a Zero asks for it.

## Stage 6: parent alone

This stage proves the parent's power path, its 3.3 V and every link pin, with no Zeros in the way. Fit the RP2350-POE-ETH with its USB end toward the "USB END" arrow and its network jack at the bottom edge. Stick the foot under the jack end. Leave the PoE add-on off for now.

**On USB-C,** powered through the USB meter:

| Check | Expected | Fail if |
| --- | --- | --- |
| Supply current | About 0.1 to 0.2 A; record it | Over 0.3 A |
| TP1 (+5V) | 4.6 to 4.9 V | Under 4.5 V |
| TP2 (3V3) | 3.25 to 3.35 V | Outside 3.2 to 3.4 V |
| GP0-side pins 4, 5, 6 at any port (ATTN, CTL\_SDA, CTL\_SCL) | 3.3 V, from the 1.5 kohm pull-ups | Under 3.0 V |

**With the pin toggle firmware:** the parent drives each link pin as a square wave at its own frequency. Check each one with the scope at every port.

| Parent pin | Frequency | Check at |
| --- | --- | --- |
| GP0 to GP7 (DAT1 to DAT8) | 1 to 8 kHz | GP0-side pin 1 of ports 1 to 8. Each port sees only its own frequency |
| GP8 (BCLK) | 9 kHz | GP0-side pin 3, all ports |
| GP9 (SYNC) | 10 kHz | GP0-side pin 2, all ports |
| GP10, GP11, GP12 | Pulled low one at a time | GP0-side pins 5, 6, 4, all ports |

The same firmware should bring up the network and print the parent's IP address over USB. Ping it from the Mac.

**On PoE:** fit the add-on, unplug USB and plug in the PoE switch. TP1 should read 4.6 to 5.0 V and the parent should start normally. Record the watts the switch shows. Then plug USB in as well. The parent must not reset.

## Stage 7: one Zero per port

This stage proves each port's circuit with a real amp, one port at a time. Flash a Zero with the port self-test firmware over its own USB, off the board. Then fit it with its USB end at the board edge. Keep the parent fitted, running its test firmware, so it can print each port's report over its USB. Never plug USB into a Zero while it is on the board.

**Socket check, on all 8 sockets:** move the one Zero through every socket, with the amp on that port.

| Check | Expected | Fail if |
| --- | --- | --- |
| Zero's 5V-side pin 1 (5V\_Z) | 4.2 to 4.7 V | Under 4.0 V |
| Zero's 5V-side pin 3 (3V3\_Z) | 3.25 to 3.35 V | Outside 3.2 to 3.4 V |
| Slot ID the Zero reports | The port it is in | Any other number |
| 5 V sense with the HDMI cable in, then out | High, then low | Wrong or stuck |
| Hot plug requested by the firmware, at HDMI pin 19 | Over 4.0 V | Under 2.4 V |
| Hot plug released, at HDMI pin 19 | Under 0.4 V | Over 0.8 V |

**Audio check, port by port:** leave a Zero in the port and turn the amp's volume down low.

- [ ] The amp reads the EDID. The report shows the read, and the scope shows bursts on HDMI pin 15 after hot plug rises.
- [ ] CEC gets an answer: the report shows the amp's Report Physical Address and Initiate ARC.
- [ ] The tone plays from the amp: 1 kHz on the left and 500 Hz on the right.
- [ ] ARC level at HDMI pin 14 is 0.4 to 0.6 V peak to peak with the amp connected, within 20% of the XIAO reading. It should be about 1.0 V with the cable unplugged.

**Power loss check, ports 1 and 5:** this checks the review fix for an amp left on while the board is off.

- [ ] With the amp on and the board unpowered, 5V-side pin 3 (3V3\_Z) stays under 0.5 V, and HDMI pin 19 stays under 0.4 V.
- [ ] Power the board on. The port starts and the tone returns without replugging HDMI. Repeat 10 times.
- [ ] With the Zero held in BOOTSEL (no program running), 5V-side pin 9 reads at least 2.2 V and HDMI pin 19 stays under 0.4 V.

## Stage 8: link

This stage proves the audio link from the parent to all eight Zeros with no bit errors. Fit all eight Zeros with the link test firmware, and the parent with its side of it. The parent sends a known pattern on each DAT line at the real BCLK of 3.072 MHz, framed by SYNC. Each Zero counts its bit errors and reports them over the control bus.

| Check | Expected | Fail if |
| --- | --- | --- |
| Control bus scan | 8 ports, each at the address for its slot | Any missing or doubled |
| ATTN, each Zero pulls it in turn | The parent sees each one | Any missed |
| Bit errors, 1 hour at 3.072 MHz | 0 on every port | Any error |
| Bit errors, 10 minutes at 6.144 MHz (2x margin) | 0 on every port | Errors: record them. The board may still be usable, with less margin |
| BCLK and SYNC on the scope, at ports 1, 4, 5 and 8 | Each edge rises through 0.8 to 2.0 V once, with under 0.5 V overshoot | A step or double crossing between 0.8 and 2.0 V |

The parent must drive BCLK and SYNC at 4 mA with slow slew, as the layout review assumed.

## Stage 9: full power

This stage measures the whole board's power, first on USB and then on PoE. Run all eight Zeros on the port self-test, playing the tone, with the link test running. Connect an amp, or at least an HDMI cable, to as many ports as you have.

| Check | On USB (1.5 A charger or better) | On PoE |
| --- | --- | --- |
| Input | Record the current: about 0.7 A expected, fail over 1.3 A | Record the switch's watts: about 4 to 7 W expected |
| TP1 (+5V) | At least 4.5 V | At least 4.5 V |
| 5V\_Z at the port farthest from the parent | At least 4.0 V | At least 4.0 V |
| 3V3\_Z at every port | 3.2 to 3.4 V | 3.2 to 3.4 V |
| After 30 minutes | SS34s and the parent's diode warm, but can be touched | Same, and the add-on can be touched |

**PoE load margin:** this measures what the add-on can really deliver, since its rating is not published. Use the parent alone on PoE, no Zeros. Clip the 3.9 ohm 10 W resistor across TP1 and TP3 with short leads. This adds about 1.2 A, which with the parent is about the 6.6 W worst case.

- [ ] TP1 stays at or above 4.4 V for 30 minutes.
- [ ] The switch does not cut power, and the add-on's transformer can still be touched.
- [ ] Optional, 10 minutes: 2.7 ohm (about 1.7 A). Go no lower, because the parent's diode is rated 2 A.

If the add-on fails here, run the boards from a 3 A USB-C charger.

**Power loss:** with everything running on PoE, pull the network cable for 10 seconds and plug it back in. Every port must start again and play without replugging HDMI.

## Stage 10: network and soak

This stage tests the whole system with the real firmware and real streams. It also needs a way to send eight streams at once: eight EAV-Bridges, or a test sender on the Mac.

- [ ] The parent joins eight streams. The packet loss counter stays at 0 for 1 hour.
- [ ] Every amp plays its stream with no dropouts or clicks.
- [ ] Lip sync: run the EAV Tap microphone test beside each TV and set each port's delay.
- [ ] Hot plug: unplug and replug each HDMI cable while the board runs. Turn each amp off and on. Audio returns without a board reset.
- [ ] 24-hour soak on PoE with amps attached: no resets, no dropouts, and temperatures steady.

## Test firmware to write

The firmware thread writes these, in Rust. Stages 0 to 5 need none, and the XIAO test already has its firmware.

| Firmware | Runs on | Stage | What it does |
| --- | --- | --- | --- |
| Pin toggle | Parent | 6 | Square wave on GP0 to GP9 at 1 to 10 kHz, pulls GP10 to GP12 low in turn, brings up the network and prints the IP over USB |
| Port self-test | Zero | 7, 9 | Reads the slot straps, shows the port on its RGB LED, reads 5 V sense, drives hot plug, answers EDID and CEC, plays the 1 kHz / 500 Hz tone, reports over the control bus |
| Port monitor | Parent | 7, 9 | Polls each port over the control bus and prints its report over USB |
| Link test | Parent and Zeros | 8, 9 | Sends a known pattern at 3.072 MHz (and 6.144 MHz on request), counts bit errors per port, tests ATTN |

Zero pins on this board: GP26 S/PDIF, GP27 CEC, GP14 hot plug gate (high = hot plug low), GP15 5 V sense, GP6/GP7 DDC, GP28/GP29/GP8 slot straps (internal pull-ups), GP4/GP5 control bus, GP3 ATTN (open drain), GP0 to GP2 link (DAT, SYNC, BCLK). The hot plug and 5 V sense pins differ from the XIAO test.

## Record sheet

| Stage | Board 1 | Board 2 | Board 3 | Board 4 | Board 5 |
| --- | --- | --- | --- | --- | --- |
| 0 Inspection | Not started | Not started | Not started | Not started | Not started |
| 1 Resistance | Not started | Not started | Not started | Not started | Not started |
| 2 First power | Not started | Not started | Not started | Not started | Not started |
| 3 PoE add-on isolation | Not started | Not started | Not started | Not started | Not started |
| 5 Amp side | Not started | Not started | Not started | Not started | Not started |
| 6 Parent alone | Not started | Not started | Not started | Not started | Not started |
| 7 One Zero per port | Not started | Not started | Not started | Not started | Not started |
| 8 Link | Not started | Not started | Not started | Not started | Not started |
| 9 Full power | Not started | Not started | Not started | Not started | Not started |
| 10 Network and soak | Not started | Not started | Not started | Not started | Not started |

Stage 4, the XIAO test, is done once: Not started

| Reading | Board 1 | Board 2 | Board 3 | Board 4 | Board 5 |
| --- | --- | --- | --- | --- | --- |
| TP1 (V), stage 2 |  |  |  |  |  |
| Parent current on USB (A), stage 6 |  |  |  |  |  |
| TP2 (V), stage 6 |  |  |  |  |  |
| ARC level, port 1 (V peak to peak), stage 7 |  |  |  |  |  |
| Input on USB (A), stage 9 |  |  |  |  |  |
| Input on PoE (W), stage 9 |  |  |  |  |  |
| Lowest 5V\_Z (V), stage 9 |  |  |  |  |  |
| TP1 with 3.9 ohm load on PoE (V), stage 9 |  |  |  |  |  |
| Bit errors in 1 hour, stage 8 |  |  |  |  |  |
