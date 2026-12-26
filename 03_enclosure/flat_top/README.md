# Flat-top enclosure (printed and fitted, 2026-12-25)

`enclosure.pipe` is the source (Bob). 112 x 107 x 51 mm, two parts, no supports.

- `lid.3mf`: already turned over, prints on its flat top. `base.3mf`: prints on its floor.
- Hardware: 4 M3 heat-set inserts, 5 mm across the knurl and 5 mm long (4.5 mm holes, 5.5 deep), in the lid's corner posts, 4 M3 cap screws from below, 12 to 20 mm long.
- Measured by Alex on 2026-12-25: PoE stack 38 mm (`STACK`), network jack top 27 mm (`JACK_TOP`), both above the
  main board's top. HDMI plug size was not measured.
- HDMI plugs up to about 11 mm thick and 21 mm wide fit.
- The Zeros' USB sockets stick out 3.2 mm past the board edge (0.8 mm left over). `GAPX` sets this.
- `fitcheck.pipe` repeats the model with stand-in parts and prints the clearances. It is a copy: keep it in step.

Replaces an earlier draft (2026-12-21, not in this repository), which had front and back swapped: port numbers and the centre
standoff (it is at (50,42), the hole in the drill file) are wrong there, and its HDMI openings are 1.1 mm off
(sockets are centred on X 32.6 and 67.4 by the footprint).

Sliced 2026-12-25 for the H2D: right 0.4 nozzle, 0.2 mm layers, Bambu PETG Basic, Arachne, 3 walls, textured plate, no
supports. Base 1 h 53 min, 38 g; lid 5 h 11 min,
83 g. No slicer warnings (`arc_*_h2d_petg.gcode.3mf`). Use an AMS slot that feeds the right nozzle (B2, white PETG).
The base was sent to the printer on 2026-12-25.

Port numbers: `labels` in `enclosure.pipe`, black, 0.6 mm deep, flush with the top. Print the lid from
`arc_lid_black_numbers_h2d_petg.gcode.3mf` with filament 1 = B2 (white, right nozzle) and 2 = A1 (black, left nozzle):
5 h 12 min, 83 g. `arc_lid_h2d_petg.gcode.3mf` is the one-colour version, with engraved numbers.
