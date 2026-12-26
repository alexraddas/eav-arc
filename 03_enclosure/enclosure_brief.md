# 8-port ARC board enclosure: brief for Bob

Model with Bob (a scripted 3D modeler), `units("mm")` first.

## Board geometry (from the 2026-12-14 order gerbers/CPL and part datasheets)
Coordinates relative to the board's lower-left corner. X right, Y up as in the top-view render: HDMI 1 and 5 at the top, network jack at the bottom edge (Y=0).

- Outline 100.0 x 100.0 mm, 1.6 mm thick. All parts on top; bottom has only through-hole pins.
- Mounting holes, 3.2 mm (M3): (3.5, 3.1), (3.5, 96.9), (96.5, 3.1), (96.5, 96.9).
- Extra 3.2 mm hole at (50.0, 42.0) under the parent module ("stick-on foot here"): add a 5th standoff.
- 8 upright HDMI-A, LianXin XDHF-1901-0150: body 16.0 x 6.2 mm, 11.5 mm tall, mouth straight up, long axis along Y.
  Body centres approx. X=32.0 (ports 1-4) and X=68.0 (ports 5-8); Y = 84.0, 61.3, 38.7, 16.0 (pitch 22.67). Footprint origins are X=31.3 / 68.7, so verify.
- 8 RP2040-Zero in pairs of 1x9 sockets (8.5 mm tall) on the outer strips (X 0-24 and 76-100), USB-C facing the side edges. Plugged height about 15-16 mm. No side USB cutouts needed.
- Parent: Waveshare RP2350-POE-ETH (63 x 21 mm PCB, 65.88 mm with connectors) in two 1x16 sockets, rows at X=41.1 and 58.9, pins from Y=62.65 to 24.55. USB-C end toward the board centre (~Y=64). RJ45 at the bottom edge, face at about Y=0 to -2 (may overhang 1-2 mm). Jack ~16 mm wide, about Z=12.5 to 26 above the main PCB.
- PoE daughterboard plugs on top of the parent near the RJ45 end. Total stack height unconfirmed: budget ~38 mm. Measure on arrival.
- Spare-pin header (1x9) along the top edge, X 40-60, Y about 95. Test pads +5V/3V3/GND near (44,88), (50,88), (56,88).

## Proposed enclosure (base tray + lid, prints without supports)
- Base: 2.0 mm walls and floor, 0.5 mm clearance around the PCB, 5 standoffs 5 mm tall for M3 heat-set inserts (4.2 mm bore, 5.5 deep). Floor vent slots.
- RJ45 cutout in the front wall (Y=0), centred X=50, about 18 W x 17 H, spanning Z about 11-28 above the PCB, so a booted plug and latch fit.
- Lid, stepped: outer zones top at about 18 mm above the PCB (2 mm over the Zeros). HDMI tops are at 11.5 mm, so each port gets an opening that admits the plug overmold: 13 x 21.5 mm (along Y), leaving ~1.2 mm ribs, chamfered. Engrave port numbers 1-8 to match the silkscreen.
- Raised central spine over the parent (X 37-63) to about 40 mm above the PCB, with vents for the PoE module.
- 4 M3 screws through the lid into the corner standoffs.
- Optional: rack ears or keyhole slots on the base.

## Outputs
- `bob eval --json` on each part (must be watertight), a preview PNG, STEP, and a 3MF with `--parts base,lid`.
