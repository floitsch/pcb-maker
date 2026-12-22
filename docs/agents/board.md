# Look at the board and say what you want

Answers: what `describe-kicad-board` lists and what its constraints template infers, the keys of `constraints.json` in short with a table from what people say to the entry to write, and how entries apply on a panel of copies. The full constraint reference is [../constraints.md](../constraints.md).

Entry point and cookbook: [../agents.md](../agents.md).

## Look at the board

```sh
pcb-maker describe-kicad-board <project-dir> <board-id> > board.json
```

The file lists what constraints refer to:
- the outline's box and the copper layers (`outline` is null without
  one; `from_footprints: true` when the board draws no Edge.Cuts itself
  and the box is only footprints' slots and cut-outs, as on a fresh
  import: give the board its size with `outline` in `constraints.json`);
  `points` are the outline's outer corners (arcs as short chords) and
  `cutouts` the holes the board's own Edge.Cuts draws inside it (a
  panel's slots between its boards and rails, holes drawn on Edge.Cuts): to keep the shape of another board (the designer's,
  an older revision), describe that board and copy its `points` into
  `outline.polygon`, its `minimum` into `outline.x`, `outline.y` (so
  that positions read off it, `place` with `"origin": "absolute"`, stay
  where they were) and each of its `cutouts` into `outline.cutouts` as
  `{"polygon": [...], "origin": "absolute"}` (without them a panel comes
  back as one plate, and no tab or frame is found);
- `sub_boards` where the outline falls into pieces at tabs, narrow necks
  or V-cuts (a panel; absent for a board of one
  piece): `pieces`, `cut_by`, the `tabs`' boxes (a V-cut is one box per
  cut line, a strip about 2 mm wide along it), the `frames` (pieces
  no part with pins lies on, or where no part lies on any piece, the
  pieces that span the panel along a side with at most a fifth of its
  area: `frames_by` `parts` or `shape`), `parts_assigned` (parts with
  pins whose origin lies on a piece: 0 for a netlist import's stack) and
  `sub_boards`, the other pieces' boxes with the parts with pins on each
  (`parts`; no `movable`, which a description cannot tell: the place
  check's `sub_boards.sub_boards[].movable` in board-placer.json counts
  the parts it moves there). With
  `parts_assigned` 0 nothing tells which part goes on which board: give
  `--reference <the designer's project>` or a `region` per board (the
  boxes are the regions);
- every footprint with `reference`, `value`, library name (`footprint`),
  its place (`at`: `[x, y, angle]`, mm and degrees), `side`
  (where its pads put it), `layer` (the footprint's own, `F.Cu` or `B.Cu`:
  what `back` and `front` set; a key socket under its switch is a front
  footprint with its pads on the back), size (`size_mm`), whether it is
  `through_hole` or `locked`, its `uuid` (which footprint
  an entry for a repeated reference means, [constraints.md](../constraints.md)),
  and its pads with their nets;
- every net with its pads (`REF:PAD`, the form `pin_of` takes), its
  `class` (its highest-priority net class, `Default` for a net in none)
  and its track width and clearance;
- `classes`: one row per class of the project, Default first, with its
  `track_width_mm` and `clearance_mm` as the project states them, its
  `nets` (how many of the board's nets are in it), and where custom rules
  speak of its nets `layer_widths_mm` (the width a `track_width` rule with
  an `opt` or a `max` sets per layer, on some layers only: a controlled
  impedance per layer, such as Sisu_SSE-9's USB at 0.1 mm on In1.Cu and
  In4.Cu; a `min` alone is the process's floor on those layers, such as
  the 4in1-mini's "2 oz outer copper" 0.16 mm on F.Cu and B.Cu, and gives none) and
  `disallowed_layers` (the layers a `disallow track` rule keeps them
  off). A class narrower than Default is likely a controlled impedance, a
  wider one a current to carry; nothing in KiCad ties a class without
  such rules to a layer (a route's `verdict.class_layers` says where it
  went);
- `class_assignment_suggestions`, where a net in `Default` matches one
  unused project class by name (ignoring a leading sheet slash and ASCII
  case). Each row gives the net's router name (`net`), its full KiCad
  name (`kicad_net`), its current class and resolved track width and
  clearance, and the matching class and its declared values. For
  example, the RP2040 motor controller's `VMOT` resolves to 0.2 mm in
  `Default` while its unused `VMOT` class declares 2 mm. If the class is
  intended for that net, add the row's `netclass_pattern` entry to
  `net_settings.netclass_patterns` in the `.kicad_pro`, or set the class
  with a schematic directive and update the board. Use the directive
  for names with special characters, where the row omits the pattern.
  Describe the board again to confirm the class. The field is absent
  when there are no suggestions;
- `custom_rules`: every constraint of the project's
  `.kicad_dru` with its `status` as the router reads it (`applied`,
  `approximated`, `no_effect`, `not_routing`, `unmodelled`, `skipped`)
  and `detail`, the length and skew rules as the length matching keeps
  them (a route's `verdict.custom_rules` is the same list, with the pair
  rules `applied` where route mode routes the pairs coupled), and
  `unmodelled_rules` (the routing rules the router does not keep, which
  KiCad still checks);
- `swap_candidates`: parts whose general-purpose pins the layout could
  reassign (pin swapping, [layout.md](layout.md)), by their pad functions or, where
  the board names none, by their pins' electrical types.

**Starter constraints for a board**: `pcb-maker
describe-kicad-board <project-dir> <board-id> --constraints-template
constraints.json` also writes a `constraints.json` skeleton to a new file
(an existing file is refused, exit 2), as `import-kicad-netlist` writes its
starter for a schematic:

- `edge`: the plug-in connectors (USB, jacks, coax, terminal blocks, by
  footprint name), `flush`, with `opening_outwards` where the footprint
  shows its mouth. On a board with a placement (most parts at positions of
  their own) each gets the side of the outline its body lies within 3 mm
  of (at a corner, the side its courtyard reaches farthest beyond its pads
  towards, else the one its mouth faces); on a board without one (a fresh
  import, the parts stacked) `any`.
- A part the board locks gets no entry (no `edge`, no `near`) on a placed
  board: it stays where it is, and an entry would free it to move
  ([constraints.md](../constraints.md)); a comment names those left out.
- `near`: each decoupling capacitor (two pins, a supply rail and ground,
  the rail on an IC's supply pin) at the closest supply pin of its IC on a
  placed board; on a board without a placement at a supply pin of the IC
  the project's schematic draws it nearest to (an IC drawn in several
  units is as near as its nearest unit; an IC of the rail drawn without a
  capacitor takes the extra of one with more capacitors than supply pins
  on the rail, then an IC with a supply pin still without does; at an IC
  its supply pins in turn), else at the rail's supply pins in turn. An IC
  the board marks as not fitted (KiCad's do-not-populate, `dnp` in the
  footprint's `attr`; "exclude from BOM" or "from position files" alone
  does not say that) gets no fitted capacitor while a fitted IC has a
  supply pin on the rail, and the comment names it; a capacitor that is
  itself not fitted may go to any; `max_mm` 1.5 (3 for 4.7 uF and more), or
  what the two footprints can keep where that is more: the pin's depth in
  its IC's body (a ball inside a grid array), the 0.5 mm bodies keep
  apart, a capacitor's width for each capacitor given the pin before it,
  and one step of the placer's grid, rounded up to 0.5 mm (2 mm at a pin
  half a millimetre inside its package, 3 mm at a ball in the second row
  of a 0.65 mm BGA-64, 3.5 mm for a second capacitor there); on a
  placed board at least the board's own distance from the capacitor's
  courtyard to the pin, rounded up to 0.5 mm, where that is more (the
  `comment` lists them). A capacitor a constraint names is placed with the
  skeleton, before the passives, and many entries at one grid array are
  still missed: on the board the limits were derived on (two BGA-64, 40
  entries) a place check kept 14 to 18 of 40 at three seeds, without the
  skeleton race 36 or 37
  ([decoupling.md](../experiments/decoupling.md)). The template therefore
  writes each of these entries with `"advisory": true`: the placer works
  towards every one, the verdict lists the misses in `advisory_missed`
  with the distance reached, and a miss does not make the result
  incomplete ([constraints.md](../constraints.md#advisory-entries)). For
  the capacitor that must be at a given pin (the verdict's
  `decoupling_at_pins` names the ICs left without one), remove
  `"advisory"` from its entry or write one without it: that entry is
  binding, and a miss is in `constraints_missed`. A
  supply pin is told by the pin's function where the board names it
  (`VDD`, `VCC`, `AVDD`, `VIN`, `VM`, `3V3`, ...; never an enable or
  control input tied to the rail: `EN`, `SHDN`, `CE`, `SLEEP`, `CS`), else
  by its electrical type (power in or out; an input, output or
  bidirectional pin tied to a rail is none), else by the net's name
  (VDD/VCC/AVDD/+xVx).
- RF modules (KiCad's `RF_Module:` footprints and
  footprints named for ESP32, WROOM, WROVER or nRF modules): where the
  footprint has a keepout zone (KiCad's ESP32 and nRF modules draw the
  antenna's), an `edge` entry, `flush`, with `overhang` (the keepout
  beyond the edge, the module inside): on a placed board the edge the
  keepout faces, else `any` with `"overhang": {}` (the edge chosen). The
  comment names the rotations that turn the antenna end to each edge,
  for keeping the keepout on the board instead. Where the footprint marks
  its antenna only in text ("Antenna", "Keepout Area" on a drawing layer,
  as laptop power's ESP32-S2-MINI-1 does) no entry, a comment: `U5
  (RF_Module:ESP32-S2-MINI-1) is an RF module whose footprint marks its
  antenna in text only (no keepout zone, so no overhang): the antenna end
  faces the bottom edge at 180 degrees here. To put it at an edge, add an
  edge entry ("flush": true) and the rotation that turns that end to it:
  top 0, right 270, bottom 180, left 90.`
- a `bank:` comment for six or more two-pad
  parts of one footprint on the same two nets that no `near` entry holds
  (bulk capacitors on a supply and ground), holding the `row` to paste
  that keeps them one block: `columns`, across their short side at their
  pads' pitch as they are turned (neighbours in a line 0.1 mm apart, their
  facing pads sharing a net; the lines the pads' span and the project's
  copper clearance apart, as every part of a row is turned alike and two
  lines face with opposite nets), about as wide as it is tall with the
  fewest empty places in the last line. The
  placement starts each part where its nets pull it, which for parts on
  the same two nets is one spot, and spreads them wherever they fit. A comment, not an entry: whether the bank becomes one block is the agent's call (an enclosure, a designer's
  look). stderr counts it (`1 bank of parts on two nets with its row in
  a comment`).
- `move_all`, and a `comment` list saying what was inferred and what to
  decide: connectors whose mouth the footprint does not show (give them a
  `rotation`; the comment names their angle on the board), the other
  connectors (headers), fixed parts, keepouts, regions.


## Say what you want: `constraints.json`

```json
{"version": 1,
 "move_all": true,
 "outline": {"width": 60, "height": 40},
 "edge": [{"part": "J1", "edge": "left", "flush": true}],
 "near": [{"part": "C1", "pin_of": "U1:3", "max_mm": 2}]}
```

Full reference: [constraints.md](../constraints.md).
- **`move_all`** places each movable part. It keeps native locks, the
  brief's `fixed` entries, and the placer's `fixed` and `fixed_patterns`
  holds. Use `placer.free` to release a default hold. Mounting holes no
  constraint names go to the corners.
- **`place`** says where a part goes in words (`"at": "top-left"`,
  `"center"`, `"front"` with `device_front`) or exactly (`x`, `y`,
  `angle`, for a part that must match an enclosure).
- **`outline`** sets the board size, or its shape: a `polygon`, round
  corners (`corner_radius`), holes (`cutouts`) or several `pieces`
  ([constraints.md](../constraints.md#outlines-that-are-not-rectangles)).
  On a polygon, `edge` means the nearest side of the polygon facing that
  way.
- **`edge`, `region`, `keepout`, `rotation` and `fixed`** decide where parts may be;
  **`back`/`front`** on which side. Parts neither list names: on a board
  whose free parts are all on the front (an import from a schematic),
  the tool puts surface-mount parts on the back by itself when the front
  lacks room for them (more than 70 % full), connectors, switches and large ICs excepted, and says so
  in a `next:` line (how many, how full each side is now). For one-sided
  assembly add the `front` entries that line prints; to restrict which parts may move, name
  them in `placer.allow_back`
  ([constraints.md](../constraints.md#allow-additional-parts-on-the-back)).
  A board that already has free parts on the back keeps its sides. Parts the placer keeps where they are
  (`fixed`, `fixed_patterns`, locked) that lie on top of each other (a
  glob that fixed parts still stacked at their import position) are
  warned of before the run, in the log and first in the verdict's
  next_actions: `fixed parts C1 and C2 overlap (courtyards and pads on
  F.Cu)`. These warnings use the contours and pads at the held poses.
  A `bounding boxes` warning marks a pair whose exact overlap remains
  unverified, for example when just one footprint has a reverse-side
  courtyard. Inspect the held poses and contours in KiCad.
- **`hollow`** lets parts sit inside a big part's outline (a shield, a
  module above parts): only its pads block. Parts with holes still stay
  out of its courtyard's shapes, as KiCad forbids holes inside a
  courtyard. Pin rows without a courtyard that span the board and leave
  its other parts no room (a board in a Pro Micro's form, its two rows
  one footprint) need no entry: the tool places the other parts between
  them, those with holes too.
- A rule area inside a footprint (a radio module's antenna keepout)
  goes where the footprint goes: no part is placed in it, on either
  side it covers. To let it reach over the board's edge instead, give
  the part an `edge` entry with `overhang`.
- **`near`, `group` and `relative`** keep parts together; **`apart`** keeps
  them away from each other; **`row`** puts parts in a line at a pitch (LED
  bars, key rows). A row moves as its first part: other constraints name
  that part (and then hold the whole row: `"below": "SW1"` is below the
  grid), except that `near`'s `part_of` and `pin_of` may name any key of
  it (a diode at its switch).
- **`overhang`** lets a module's antenna reach beyond an edge.

Unknown keys, parts or pads are errors, not silently ignored.

### Cookbook: from what people say to constraints

| They say | Write |
| --- | --- |
| "The buttons are at the front, the front is the left side" | `"device_front": "left"`, `"place": [{"part": "SW1", "at": "front"}]` |
| "Power jack at the back" | `"place": [{"part": "J2", "at": "rear"}]` (with `device_front`) |
| "USB-C on the bottom edge, plug from outside" | `"edge": [{"part": "J1", "edge": "bottom", "flush": true, "opening_outwards": true}]` |
| "The connectors on the edge, whichever suits" | `"edge": [{"part": "J1", "edge": "any", "flush": true, "opening_outwards": true}, ...]` |
| "Mounting holes 3.5 mm in from each corner" | `"place": [{"part": "H1", "x": 3.5, "y": 3.5}, ...]` |
| "Four M3 holes on GND" (the schematic has none) | `"add": [{"part": "H1", "footprint": "MountingHole:MountingHole_3.2mm_M3_Pad", "nets": {"1": "GND"}, "x": 3.5, "y": 3.5}, ...]`, then import again |
| "Use the footprints of the old board" | `import-kicad-netlist ... --footprints-from old.kicad_pcb` (missing footprints from it, its versions over the libraries'; `drifted_footprints` says what differs) |
| "The old board's outline, my own placement" | `import-kicad-netlist ... --outline-from old.kicad_pcb` (its Edge.Cuts and mounting holes; no other part held) |
| "Keep the old board's extra parts" | `"add": [{"part": "MX37_1", "from_board": true}, ...]` with `--footprints-from` |
| "The connector must match the enclosure cut-out" | `"place": [{"part": "J3", "x": 12, "y": 0, "angle": 90}]` |
| "Status LED in the top-right corner" | `"place": [{"part": "D1", "at": "top-right"}]` |
| "The bulk capacitors in one block, as on the old board" (a bank: many parts of one footprint on the same two nets) | `"row": [{"parts": ["CL*"], "pitch_mm": 2.0, "row_pitch_mm": 4.3, "columns": 6}]`, `"place": [{"part": "CL32", "x": 71.3, "y": 40.3, "origin": "absolute"}]` (`--constraints-template` writes this row with the pitches from the pads in a `bank:` comment; every part of a row takes the first part's angle, so two lines face with opposite nets and keep the copper clearance: a pitch too small is refused with the one needed and which setting it is, `pitch_mm` in a line or `row_pitch_mm` between lines) |
| "Eight LEDs in a row, 5 mm apart, along the top" | `"row": [{"parts": ["D1", "D2", ..., "D8"], "pitch_mm": 5}]`, `"place": [{"part": "D1", "at": "top"}]` |
| "The eight jacks down the left side, 13.79 mm apart" (vertical jacks on a narrow board) | `"row": [{"parts": ["J11", "J10", ..., "J4"], "pitch_mm": 13.79, "axis": "x"}]`, `"rotation": [{"part": "J11", "angle": 90}]`, `"place": [{"part": "J11", "x": 6.8, "y": 102.5}]`: a row's parts keep their angle within it, so a row of parts turned a quarter from its line is the other axis turned; it runs from its first part along the axis in that part's frame (turned 90 degrees: up the board, so the first part goes at the bottom; 270: down) ([constraints.md](../constraints.md)) |
| "It's a keyboard" (a key matrix in the schematic) | copy `constraints.starter.json` to `constraints.json`, give it an `outline`, then decide what its `comment` asks (pitch, stagger, thumbs, the controller's edge) |
| "This half on the left of the board" | `"region": [{"parts": ["SW1", "U1"], "at": "left-half"}]` (`right-half`, `top-half`, `bottom-half`, `center`: on any outline) |
| "A 4 x 4 key matrix, 19.05 mm pitch" | `"row": [{"parts": ["SW*"], "pitch_mm": 19.05, "columns": 4}]` |
| "Each key's diode right at its switch" | `"near": [{"part": "D2", "part_of": "SW2", "max_mm": 3}, ...]` (one per key; the keys may be in a row) |
| "The thumb keys below the grid" | `"relative": [{"part": "SW16", "below": "SW1", "max_gap_mm": 10}]` (`SW1`, the row's first key, stands for the grid) |
| "WiFi antenna over the board edge" | `"edge": [{"part": "U1", "edge": "top", "flush": true, "overhang": {"edge": "top"}}]` (the footprint needs an antenna keepout zone; one without is refused: then the edge entry alone and a `rotation` that turns the antenna end to that edge) |
| "Place the capacitor's supply pad as close as feasible to the IC supply pin" | `"near": [{"part": "C1", "pad": "1", "pin_of": "U1:3", "minimize": true}]`. Use `describe-kicad-board` to find the pad numbers on the supply net. Read the achieved centre-to-centre distance in millimetres from the `pad_near_objective` row. |
| "Keep those two pad centres within 2 mm" | `"near": [{"part": "C1", "pad": "1", "pin_of": "U1:3", "max_mm": 2}]`. The `pad_near` evidence gives the measured distance and any excess over 2 mm. |
| "Keep the capacitor body within 2 mm of the supply pin" | `"near": [{"part": "C1", "pin_of": "U1:3", "max_mm": 2}]`. A missed, unambiguous request reports the pin, measured gap and limit in `body_near_pin`. |
| "Keep the temperature sensor away from the regulator" | `"apart": [{"parts": ["U4"], "from": ["U2"], "min_mm": 10}]` |
| "Keep the power supply together, bottom right" | `"group": [{"parts": ["U2", "L1", "C1?"], "max_mm": 4}]`, `"place": [{"part": "U2", "at": "bottom-right"}]` |
| "Nothing under the display window" | `"keepout": [{"x": [10, 40], "y": [5, 25]}]` |
| "No copper under the antenna" | `"keepout": [{"x": [...], "y": [...], "copper": true}]` |
| "Battery holder on the back" | `"back": ["BT1"]` |
| "A HAT: the Pi's outline is fixed, parts go inside it" | `"fixed": ["J5"]`, `"hollow": ["J5"]` |
| "As small as possible" | `"outline": {"shrink": true}`: the smallest board a quick route completes (each size tried costs a placement and a route) |
| "The height can be anything, keep it under 100 mm" | in `layout.json`: `"free_dimension": {"edge": "bottom", "min": 34, "max": 60, "step": 2, "prefer_below": [100]}`: the smallest height whose layout comes out clean ([constraints.md](../constraints.md#a-free-dimension-free_dimension)) |
| "100 x 60 mm with 3 mm round corners" | `"outline": {"width": 100, "height": 60, "corner_radius": 3}` |
| "It must fit the enclosure: an L, the right part 30 mm lower" | `"outline": {"polygon": [[0, 0], [115, 0], [115, 30], [230, 30], [230, 125], [0, 125]]}`; `"edge": "top"` for a part in the right part puts it against the step |
| "A window for the display, nothing in it" | `"outline": {"width": 80, "height": 50, "cutouts": [{"x": [20, 60], "y": [10, 35]}]}` (relative to the outline's corner; a `polygon` works too) |
| "I routed the USB pair and the crystal by hand, route the rest" | route the traces in KiCad (or through its API), save, then `route-kicad-board <dir> <id> <out> auto`: the board's own tracks and vias are kept and only what they leave open is routed ([routing.md](routing.md#pre-routed-nets-keep-what-is-routed)) |
| "Throw away the old tracks" | `route-kicad-board ... --strip` |
| "Send it to JLCPCB" | `fab-kicad-board <out>/result <id> <release> --profile jlcpcb` ([check-and-fab.md](check-and-fab.md#order-it)) |
| "The sensor board breaks off the main board" | `"outline": {"pieces": [{"width": 60, "height": 40}, {"width": 15, "height": 40, "x": 65}]}`; parts wired to a fixed part on a piece stay on it |

Router side (the file passed in place of `auto`):

| They say | Write |
| --- | --- |
| "Ground plane on the bottom" | `"add_pours": [{"net": "GND", "layers": ["B.Cu"]}]` |
| "In1 is a solid ground plane, no traces on it" | `"add_pours": [{"net": "GND", "layers": ["In1.Cu"], "plane": true}]` |
| "Keep the bottom ground solid under the MCU" | `"add_pours": [{"net": "GND", "layers": ["B.Cu"], "keep_whole": [{"parts": ["U1"]}]}]` |
| "Our fab fills and caps vias, vias in pads are fine" | `"via_in_pad": true` |
| "We reflow it by hand, no open vias under the solder" | `"via_in_pad": false` (no via in any SMD pad, a thermal pad included; pour its net on its own layer) |
| "The BGA's inner balls need vias in their pads" (the verdict names them) | `"via_in_pad": ["U106"]` (only that part's pads no track leaves get a filled and capped via) |
| "Power traces 0.8 mm wide" | `"net_classes": [{"name": "Power", "nets": ["VBUS", "+5V", "GND"], "track_width_mm": 0.8}]` |
