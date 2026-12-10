# The area a designer's board has and the area the tool needs

Trial 6 (2026-12-10, eight public boards outside the benchmark) said: from
a schematic the tool completes 6 of 8 boards, on outlines of 1.6 to 3.4
times the designer's area; on the designer's outline 1 of 8 at the first
run, the place check often fails outright, and the tool calls boards
"112 to 133 % full" that their designers built. This package measured
where the area goes and changed what the measurement showed to be wrong
in the model of what a footprint denies to others.

Scripts: `experiments/designer-area/` (`census.sh`, `table.py`,
`table2.py`, `gaps.py`, `corpus.py`, `sides.py`, `bomscan.py`, `pc.sh`,
`lay.sh`, `short.sh`, `sum.py`, `evidence.py`, `layouts.py`,
`shortsum.py`, `q.sh`). Outputs:
`build/scratch/designer-area` (`area/` the census with main's model,
`area2/` with this branch's, `runs/<binary>/` the place checks and
layouts, `corpus/` the census over the benchmark's 109 designer boards
with both models). The boards: the trial's eight (`build/scratch/trial-1210/work/<board>`:
`designer` the designer's board, `a/proj` the same with the constraints
template, `c/proj` the schematic imported on the designer's outline) and
six of the short tier that complete (0xCB-1337, USB Cable Tester,
spell_tome_bottom, urchin, eternal-keypad, OpenFC).

## The measurement

`pcb-maker area-kicad-board <project> <board> <report.json>`
(`pcb-kicad-lab/src/area.rs`) lowers a board as the placer does, at its
own poses and sides (no side is chosen), and reports the room as the tool
counts it (`placement_room::room`), per side the movable parts' area by
each notion of a body, and for each movable part the gap from its body to
the nearest other body on its side.

### Where the area goes

Shares of the outline's area, the fuller side of the designer's board
(main's model, 802f5702). "Held parts": what the parts the tool keeps
where they are cover inside the outline (connectors at the edge, locked
parts, parts over the edge). "On the grid": each body with the spacing,
its sides rounded up to the placement grid of 0.635 mm (the first five
levels). The last two columns are the board as a schematic import
starts it: every part movable and on the front.

| Board | Outline mm2 | Edge band | Held parts | Movable: pads | tight body | body | + clearance | + spacing | on the grid | room.utilization as placed | All parts on the front, with spacing (a schematic's start) | The same, bodies alone |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| nrfmicro | 549 | 10 % | 85 % | 8 % | 17 % | 24 % | 28 % | 35 % | 44 % | 701 % | 207 % | 165 % |
| irtoy | 914 | 7 % | 19 % | 17 % | 42 % | 42 % | 47 % | 55 % | 62 % | 68 % | 119 % | 94 % |
| otterpill | 760 | 8 % | 46 % | 10 % | 26 % | 34 % | 37 % | 46 % | 55 % | 98 % | 134 % | 102 % |
| diybms | 10614 | 2 % | 31 % | 4 % | 13 % | 13 % | 16 % | 16 % | 19 % | 21 % | 82 % | 75 % |
| upduino | 1368 | 6 % | 41 % | 17 % | 31 % | 31 % | 35 % | 43 % | 51 % | 80 % | 117 % | 82 % |
| xesc (back) | 1436 | 5 % | 24 % | 12 % | 33 % | 33 % | 36 % | 44 % | 54 % | 62 % | 136 % | 103 % |
| bp6 | 3613 | 3 % | 13 % | 10 % | 39 % | 39 % | 43 % | 54 % | 63 % | 64 % | 124 % | 102 % |
| duel | 4291 | 3 % | 2 % | 3 % | 13 % | 13 % | 14 % | 15 % | 16 % | 14 % | 23 % | 18 % |
| 1337 | 3760 | 3 % | 8 % | 8 % | 42 % | 45 % | 46 % | 48 % | 49 % | 54 % | 86 % | 75 % |
| cabletester | 3380 | 4 % | 35 % | 1 % | 5 % | 5 % | 5 % | 8 % | 10 % | 13 % | 57 % | 47 % |
| spelltome | 6617 | 3 % | 5 % | 1 % | 4 % | 4 % | 5 % | 6 % | 7 % | 6 % | 13 % | 11 % |
| urchin (back) | 15396 | 2 % | 35 % | 10 % | 31 % | 31 % | 32 % | 34 % | 37 % | 28 % | 78 % | 71 % |
| eternal | 15706 | 2 % | 14 % | 17 % | 25 % | 25 % | 26 % | 28 % | 31 % | 24 % | 52 % | 46 % |
| openfc (back) | 1227 | 8 % | 33 % | 10 % | 28 % | 31 % | 33 % | 43 % | 48 % | 65 % | 129 % | 89 % |

Summed over the fourteen boards, the movable parts of the fuller side:
bodies 16 203 mm2 = 1; their pads 0.39, tight bodies 0.98 (few of these
projects let courtyards overlap), with the copper clearance 1.07, with
the spacing 1.18, on the grid 1.32.

What makes the designer's own board score over 100 % as a schematic's
start, per board (mm2 and share of the outline):

| Board | All parts on the front, with spacing | The largest body | Bodies on the designer's less full side | Bodies beyond the outline | room.utilization as placed (front, back) |
| --- | --- | --- | --- | --- | --- |
| nrfmicro | 207 % | U4, 16.5 x 29.2 mm, 88 %, held | 2 mm2, 0 % | 0 mm2, 0 % | 701 %, 0 % |
| irtoy | 119 % | J1, 12.3 x 26.4 mm, 36 %, held | 0 mm2, 0 % | 267 mm2, 29 % | 68 %, 0 % |
| otterpill | 134 % | J3, 3.6 x 39.1 mm, 19 %, held | 4 mm2, 1 % | 115 mm2, 15 % | 98 %, 1 % |
| diybms | 82 % | LCD1, 85.1 x 47.2 mm, 38 %, held | 0 mm2, 0 % | 31 mm2, 0 % | 21 %, 0 % |
| upduino | 117 % | J2, 2.3 x 62.0 mm, 11 %, held | 202 mm2, 15 % | 1 mm2, 0 % | 80 %, 23 % |
| xesc | 136 % | U4, 13.4 x 13.4 mm, 13 % | 618 mm2, 43 % | 2 mm2, 0 % | 56 %, 62 % |
| bp6 | 124 % | LCD201, 34.9 x 49.1 mm, 47 %, held, on the back | 1829 mm2, 51 % | 15 mm2, 0 % | 64 %, 9 % |
| duel | 23 % | U3, 15.5 x 11.8 mm, 4 % | 0 mm2, 0 % | 591 mm2, 14 % | 14 %, 0 % |
| 1337 | 86 % | MX3, 17.5 x 14.2 mm, 7 %, held | 805 mm2, 21 % | 0 mm2, 0 % | 54 %, 24 % |
| cabletester | 57 % | U1, 28.0 x 22.1 mm, 18 %, held | 0 mm2, 0 % | 21 mm2, 1 % | 13 %, 0 % |
| spelltome | 13 % | U1, 19.3 x 21.0 mm, 6 %, held, on the back | 406 mm2, 6 % | 8 mm2, 0 % | 6 %, 0 % |
| urchin | 78 % | REF_PUCK_R, 41.1 x 41.1 mm, 11 %, held, on the back | 1000 mm2, 6 % | 0 mm2, 0 % | 2 %, 28 % |
| eternal | 52 % | STAB1, 27.8 x 18.8 mm, 3 %, held | 55 mm2, 0 % | 0 mm2, 0 % | 24 %, 0 % |
| openfc | 129 % | Card1, 16.7 x 15.8 mm, 21 %, held, on the back | 363 mm2, 30 % | 0 mm2, 0 % | 45 %, 65 % |

(RP2350 Duel's board is unfinished, its parts parked outside the
outline. xESC2's and OpenFC's fuller side is the back. nrfmicro's 701 %
is the frame as a held body: it leaves 27 mm2 usable.)

So the model of a part is wrong in one place, the start from a schematic
lacks two decisions the designer made, and the count has the spacing in
it:

1. **A footprint that frames the board is taken as a body** (nrfmicro:
   `pro_micro`, the board's own two pin rows, 482 of 549 mm2). Fixed
   below.
2. **Sides.** A schematic import puts every part on the front. The
   designers of four of the eight trial boards did not: Bus Pirate 6 has
   its display (34.9 x 49.1 mm on twelve pads, 47 % of the outline) alone
   on the back, xESC2 has 60 % of the outline in bodies on the back,
   UPduino 15 %. "The designer built it on one side at 123 %" is not what
   the board says: by the tool's measure the designer's front is at 64 %
   (Bus Pirate 6), 56 % and 62 % (xESC2's two sides), 80 % (UPduino).
3. **Bodies over the edge.** irtoy's plank connector and its two IR LEDs
   lie with 267 mm2 (29 % of the outline) outside the board, OtterPill's
   USB-C receptacle and battery connector with 115 mm2 (15 %). As movable
   parts without an `overhang` they count, and are placed, wholly on the
   board.
4. **The spacing.** The room counts every body with 0.5 mm around it:
   1.31 to 1.44 times the bodies' area on the six dense boards (nrfmicro,
   irtoy, OtterPill, UPduino, xESC2, Bus Pirate 6), 1.18 over all
   fourteen (key switches and connectors weigh little). The edge band of
   0.5 mm takes another 5 to 10 % of a board under 15 cm2.

What is left of "the designer's board is over 100 %" once the frame, the
sides and the overhangs are as the designer has them is the column
"room.utilization as placed": 62 to 98 % on the dense boards, over the
tool's 70 % on UPduino (80 %) and OtterPill (98 %, its 48-pin QFN at 45
degrees, which the model counts by its bounding box).

Not found: silkscreen or fabrication outlines counted as body (the body
is the courtyard and the pads), through-hole parts blocking both sides
with their bodies (the far side has their holes and pads only:
`far_boxes_mm2` in the report).

### The gaps designers keep

The gap from each movable part's body (courtyard and pads) to the nearest
other body on its side, parts at quarter turns, pooled over the fourteen
boards. "chip": two pads and at most 12 mm2 (0402 to 1206 by their
courtyards); "ic": eight pads or more.

| Pair | Pairs | Overlap | Closer than the copper clearance | Clearance to 0.5 mm | 0.5 mm and more | p10 | p25 | Median | p75 | p90 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| chip, chip | 273 | 14 % | 33 % | 38 % | 14 % | -0.09 | 0.06 | 0.19 | 0.34 | 0.54 |
| chip, ic | 93 | 23 % | 31 % | 27 % | 19 % | -0.21 | 0.04 | 0.13 | 0.42 | 0.96 |
| chip, other | 193 | 22 % | 30 % | 31 % | 17 % | -0.31 | 0.02 | 0.18 | 0.35 | 0.72 |
| ic, ic | 19 | 0 % | 11 % | 26 % | 63 % | 0.15 | 0.16 | 0.68 | 1.83 | 2.87 |
| ic, other | 35 | 37 % | 17 % | 14 % | 31 % | -0.84 | -0.36 | 0.05 | 1.53 | 10.96 |
| other, other | 112 | 31 % | 32 % | 13 % | 23 % | -0.34 | -0.06 | 0.04 | 0.35 | 3.45 |

The placer's levels ask 0.5 mm between bodies at the first four
(`tuning.spacing_mm`), the largest copper clearance (0.09 to 0.2 mm on
these boards; diyBMS 0.5) at the next ones, and let courtyards touch only
at the last (KiCad's legality). Between two chips the designers' median
is 0.19 mm: 14 % of the pairs keep the 0.5 mm, 47 % are closer than the
copper clearance or overlap. The overlaps are boards whose projects do
not check courtyards (UPduino 31 of 44 chip pairs, OtterPill, OpenFC) and
chips at an IC's pads (the chip-ic row: a capacitor's courtyard inside
the IC's).

`legality-kicad-board` on the same boards says the same from the
levels' side: the designers' placements of Bus Pirate 6 and diyBMS are
legal in full only at the last level (0 of 212 and 0 of 79 parts
illegal there; 89 and 54 at the level before, courtyards a clearance
apart), irtoy 4 of 32, xESC2 11 of 105, OtterPill 5 of 37, nrfmicro 3
of 20.

The ladder reaches that level, so the spacing is no bar to placing at
the designer's density; it is where the count "N % full" comes from, and
the tool's own outline.

### The tool's own outline

An outline the tool sizes (`"outline": {}`) is `area_factor` times the
bodies' area with spacing: 2 on two layers and 1.5 on more, the medians
of 616 open-source boards (1.9 and 1.4; docs/constraints.md). The
trial's boards are denser than the median board: the same quotient on
the designers' outlines (less the edge band) is 0.48 (nrfmicro, the
frame counted), 0.75 (OtterPill), 0.73 (xESC2), 0.81 (Bus Pirate 6),
0.84 (irtoy), 0.85 (UPduino), 1.22 (diyBMS). The ratio of the two is the trial's "1.6 to
3.4 times the designer's area" board by board (diyBMS 2 / 1.22 = 1.6,
irtoy 2 / 0.84 = 2.4 against 2.2 measured, OtterPill 2.7 against 2.5,
xESC2 2.1 against 2.0, Bus Pirate 6 1.9 against 1.8): the gap on the
schematic path is the sizing rule, not the placer's packing.

### What routing needs

Placed at the designer's density the boards do not all route, which is
the README's limit and not a matter of the spacing model:

- Trial 6's path C (the schematic on the designer's outline, the
  trial's binary): irtoy, diyBMS and xESC2 complete; OtterPill 12 open
  (4 with every part held on the front); Bus Pirate 6 49 open; nrfmicro
  and UPduino fail the place check.
- OtterPill from its schematic with `"outline": {"area_factor": F}`
  (an earlier commit of this branch, 2 threads): F = 1.25, 42 x 28 mm, 1.55 times the
  designer's area: complete (673 s); F = 1.5, 46 x 30.5 mm: complete
  (422 s); the tool's own 2: complete in the trial. At F = 1 the default
  aspect gives 37.5 x 25 mm, shorter than the board's 39.1 mm headers,
  and they have no place. On each of them the tool sends 34 of 43 parts
  to the back: an outline below the tool's own is over the room's 70 %
  on one side.
- OtterPill with `"outline": {"shrink": true}` (the tool's own search
  for the smallest board a quick route completes, docs/constraints.md):
  the probes route at 2 and at 1.6 times the parts' area and leave 5
  open at 1.28; the layout is complete on 47.5 x 31.5 mm on one side
  (302 s, 81 vias, 1207 mm): 2.0 times the designer's area for the
  default's 2.5.

So the spacing the levels start from (0.5 mm, with halos) is what the
router is given where the board has the room, the levels give it up
where it has not, and the outline the tool sizes is not made smaller
here: on the one dense two-layer board measured, the designer's area
does not route and one and a half times it does.

## What changed

All in the lowering and the level walk; no setting, nothing in the agent
contract.

1. **Pin rows that frame the board's parts block with their pads**
   (`lower/perimeter.rs::frames_parts`). A footprint without a courtyard
   whose pads stand in rows gets a body over its pads' box
   (`solid_pin_rows`). Not where its pads are all drilled, that box
   covers at least half of the outline's box and leaves less area
   beside it than the bodies of the other footprints on its side take:
   then the rows are the board's own or the carrier its parts stand in,
   they block with their pads and holes, parts with holes may stand
   between them (no courtyard says
   otherwise: KiCad has no `pth_inside_courtyard` to report), and they
   have no courtless body that keeps other courtless parts out. nrfmicro:
   `pro_micro` 482 mm2 on a board of 549, the other front parts' bodies
   419 mm2. An intrinsic sign was looked for and not used: both this
   footprint and trial 5's helios module are `exclude_from_bom`, but of
   the 84 courtless footprints of six pads and more with that attribute
   in the benchmark's boards two are reflowed Xiao modules, bodies that
   are there (`bomscan.py`); for the same reason rows of surface pads
   stay a body, whatever room they leave. `hollow` in constraints.json
   is as it was.
2. **A movable footprint's rule area blocks on its own side**
   (`lower/obstacles.rs::add_footprint_rule_areas`, `keep_on_own_side`).
   The area was an obstacle for a held footprint and a far-side box for
   a movable one; on the movable footprint's own side nothing. Now the
   part blocks there with its body's box and the area's (`hollow`; the
   body is the box around both), in the footprint's own frame, so it
   goes where the part goes and turns with it. An area that forbids pads
   only keeps other parts' pads out (`hole_rings`). A part that reaches
   over an edge with its area (`overhang`) is left as it was: the area
   is outside the board.
3. **A level at which a part fits the outline at no angle is skipped**
   (`pcb-placer/src/lib.rs::misfit`, in `walk_levels` and
   `first_fitting_level`), as a level is whose bodies need more area
   than a side has. The margin is the level's: the edge margin, less the
   copper's inset from the level on that lets bodies near the edge (a
   touch at least on a board with constraints, as the outline test
   asks), none at KiCad's legality; parts held at an edge or reaching
   over one are left out. The room's limit ("J2 is 3.5 x 62.0 mm") and the outline
   the tool sizes keep the full margin around the longest part, as
   before.

`pcb-maker area-kicad-board` is the measurement, a research command
(docs/agents/other-commands.md).

## Tried and removed

- **A second start for the side choice, the largest parts first**
  (`side_assign.rs`, b2859ed5, removed in 6108a1be). The choice grows
  the back's set by the fewest nets on both sides; a part that alone is
  most of the area wanted and has a handful of nets is passed by until
  it no longer fits, and every small part goes instead: on Bus Pirate 6
  from its schematic the display stays on the front and 206 of 227 parts
  go to the back, the designer's sides mirrored but for the connectors
  and the 80-pin controller. With both starts refined and the one with
  fewer spanning nets kept, Bus Pirate 6 sends the display, one IC and
  41 capacitors (43 parts, 10 nets on both sides for 69, the front at
  65 % and the back at 55 %). But on laptop power, the one board of the
  benchmark's 109 tasks whose sides the tool chooses
  (`experiments/designer-area/sides.py`), the same rule sends the power
  stage (the controller, an inductor and six FETs among 74 parts for
  120; 26 nets for 30), and the layout that was complete at the first
  route (469 s wall, 166 vias, 3068 mm) needed four ladder attempts to
  get there (1698 s wall, 159 vias, 3362 mm; both from the night's
  prepared input, 2 threads). One board each way is no case for a
  default.
  Bus Pirate 6's layout with those sides left 22 connections open
  (2138 s; 49 in the trial with 206 parts on the back, 7 with the
  designer's own sides on path A): better, not complete. The mechanism
  is b2859ed5 if a wider judge is wanted.
- **Another edge for a part on `"edge": "any"` that the placement leaves
  without a place** (50edef01, removed in 1af6e575): the board placed
  again with that part at each other edge before any larger outline.
  nrfmicro (J4: 6, 6 and 9 parts without a place at the three other
  edges, for 4) and UPduino (J1: 5, 3, 5 for 5) both stayed without a
  place, and their failing place checks took three placements longer.

## Evidence

All runs at 2 threads, at most four side by side, on a machine at a load
of 50, `PCB_MAKER_LEDGER_SHORT=1` and a cold cache each; main is
802f5702 (`bin/pcb-maker-main`), this branch 62aae58e
(`bin/pcb-maker-fin`; later commits change comments and documents).
Five place checks (irtoy C, OtterPill C, xESC2 C, UPduino A and C) ran
on c0fadd2e, which differs from it in the room's limit alone (reverted
in 62aae58e: it enters the sizes a failing check tries and an outline
the tool sizes, not a placement on a given outline), and nrfmicro A on
6108a1be, before the frame rule asked for drilled pads (nrfmicro's are).
Wall seconds depend on the load.

### The place check on the designer's outline

`place-kicad-board` of the trial's projects (`pc.sh`): path A the
designer's board with the unedited constraints template, path C the
schematic imported on the designer's outline.

| Board, path | main | this branch | Placed board |
| --- | --- | --- | --- |
| nrfmicro A | exit 1, 5 without a place (J1, J3, J4, U1, U4), 18 of 25 on the back (16 by the tool), 465 s | exit 1, 3 without a place (J1, J4, U4), 2 constraints missed, 2 of 25 on the back, 1266 s | differs |
| nrfmicro C | exit 1, 9 without a place (J1, J2, J3, J4, Q1, Q2, U1, U4, X1), 14 of 24 on the back (14 by the tool), 212 s | exit 1, 4 without a place (J3, J4, U1, U4), 1 constraints missed, 0 of 24 on the back, 640 s | differs |
| irtoy A | exit 1, 1 constraints missed, 17 of 35 on the back (17 by the tool), 207 s | exit 1, 1 constraints missed, 17 of 35 on the back (17 by the tool), 122 s | identical |
| irtoy C | pass, 25 of 35 on the back (25 by the tool), 329 s | pass, 25 of 35 on the back (25 by the tool), 219 s | identical |
| OtterPill A | pass, 25 of 45 on the back (22 by the tool), 159 s | pass, 25 of 45 on the back (22 by the tool), 135 s | identical |
| OtterPill C | pass, 34 of 43 on the back (34 by the tool), 446 s | pass, 34 of 43 on the back (34 by the tool), 240 s | identical |
| diyBMS A | pass, 1 of 113 on the back, 100 s | pass, 1 of 113 on the back, 52 s | identical |
| diyBMS C | pass, 0 of 95 on the back, 185 s | pass, 0 of 95 on the back, 70 s | identical |
| UPduino A | exit 1, 1 without a place (J1), 42 of 113 on the back, 1188 s | exit 1, 1 without a place (J1), 42 of 113 on the back, 1201 s | identical |
| UPduino C | exit 1, 5 without a place (H1, H3, J2, J3, U3), 77 of 111 on the back (77 by the tool), 1963 s | exit 1, 5 without a place (H1, H3, J1, J2, J3), 77 of 111 on the back (77 by the tool), 1320 s | differs |
| xESC2 A | exit 1, 7 constraints missed, 66 of 114 on the back, 224 s | exit 1, 7 constraints missed, 66 of 114 on the back, 100 s | identical |
| xESC2 C | pass, 74 of 114 on the back (74 by the tool), 640 s | pass, 74 of 114 on the back (74 by the tool), 311 s | identical |
| Bus Pirate 6 A | exit 1, 45 constraints missed, 5 of 227 on the back, 261 s | exit 1, 45 constraints missed, 5 of 227 on the back, 86 s | identical |
| Bus Pirate 6 C | pass, 206 of 227 on the back (206 by the tool), 1021 s | pass, 206 of 227 on the back (206 by the tool), 429 s | identical |
| RP2350 Duel A | pass, 0 of 45 on the back, 85 s | pass, 0 of 45 on the back, 27 s | differs |
| kolibri (trial 5) | exit 1, 4 without a place (D2, PMOD1, U1, U3), 63 of 69 on the back (63 by the tool), 253 s | exit 1, 4 without a place (D2, PMOD1, U1, U3), 63 of 69 on the back (63 by the tool), 213 s | identical |

"Passes" went from 8 of 15 to 8 of 15; parts without a place from 20 to
13 over the four checks that fail for them (nrfmicro A 5 to 3, C 9 to
4; UPduino A 1 and C 5 unchanged); parts the tool sends to the back on
nrfmicro from 16 and 14 to none (the frame's holes count as the back's,
and its front is 105 % by the room for 200 %). The misses of path A's
template `near` entries and the locked connector with a flush `edge`
entry (UPduino A) are the trial's findings 1 and 7, another package's.
Where the lowering did not change, the placed board is the same file
(the last column: 11 of 15, and trial 5's kolibri, which still has four
parts without a place); it differs on nrfmicro (the frame), UPduino C
(the level) and RP2350 Duel (the rule area).

### Layouts

`layout-kicad-board` (`lay.sh`) on the three smallest boards whose place
check passes on the designer's outline:

| Board, path | main | this branch |
| --- | --- | --- |
| RP2350 Duel A (45 parts) | incomplete, 3 unconnected, `items_not_allowed` 9 (parts in the radio module's rule area), 53 vias, 1162 mm, 701 s | 0 unconnected, no `items_not_allowed`, 62 vias, 904 mm, 256 s; incomplete for the input's own parity findings (the designer's unfinished board: SW3's two pads without a net) and one `copper_edge_clearance`: a pad of J2, held at the left edge, 0.4993 mm from a corner arc where the project asks 0.5 |
| irtoy C (35 parts) | the placed board is the same file | complete, 24/24, 2 vias, 237 mm, 25 of 35 parts on the back, 208 s (the trial's result) |
| OtterPill C (43 parts) | the placed board is the same file | incomplete, 12 unconnected, 75 vias, 1019 mm, 34 of 43 parts on the back, 812 s (the trial's result: the designer's area does not route) |

On Duel the placed board of main has 103 `items_not_allowed` by
`drc-kicad-board` (85 in the radio module's `RF KEEPOUT`, 18 in J2's
own rule area), this branch's 16, all in J2's own rule area (its own
pads).

### The benchmark

- The lowering: `corpus.py` over the night's prepared tasks (109, the
  boards with their constraints as `layout-kicad-board` lowers them) and
  over the designers' boards as they are: 0 of 109 differ in any
  footprint's body, blocking flag or in the room, with main's model
  (76ad2988, the census alone) against this branch's. No task has a
  movable part longer than its board with the edge margin.
- The short tier in layout mode, one run each, from the night's prepared
  inputs at a third of the budget (`short.sh`: `layout-kicad-board` on
  `build/nightly/2026-12-10/short/<task>/source` with the task's
  `router.json` and `layout.json`; not through run.py, whose memory
  ledger had 20 runs of other packages reserved and 8 waiting):

| Board | main: verdict, open, new errors, vias, mm | this branch: verdict, open, new errors, vias, mm | Routed board |
| --- | --- | --- | --- |
| 0xCB-dev__0xCB-1337__1337-v4.0 | complete, 0, 0, 65, 1435 | complete, 0, 0, 65, 1435 | identical |
| CDFER__Business-Cards__USB_Cable_Tester__PCB | complete, 0, 0, 85, 1885 | complete, 0, 0, 85, 1885 | identical |
| CDFER__Business-Cards__USB_Keypad | incomplete, 0, 6, 155, 1974 | incomplete, 0, 6, 155, 1974 | identical |
| CDFER__Business-Cards__WLED_Matrix | incomplete, 3, 3, 139, 2660 | incomplete, 3, 3, 139, 2660 | identical |
| CRImier__MyKiCad__framework_mobo_lefthalf | incomplete, 0, 6, 105, 1329 | incomplete, 0, 6, 105, 1329 | identical |
| ISSUIUC__ISS-PCB__MIDAS-MK1.1__MIDAS-MK1.1-revA | complete, 0, 0, 277, 4107 | complete, 0, 0, 277, 4107 | identical |
| OpenDrone-hw__OpenFC-Lite__OpenFC | complete, 0, 0, 174, 1477 | complete, 0, 0, 174, 1477 | identical |
| Seeed-Studio__OSHW-reCamera-Series__reCamera_S101_v1.1 | incomplete, 0, 4, 72, 695 | incomplete, 0, 4, 72, 695 | identical |
| bitshiftcrazy__spell_tome__spell_tome_bottom | complete, 0, 0, 7, 256 | complete, 0, 0, 7, 256 | identical |
| duckyb__eternal-keypad__eternal-keypad | complete, 0, 0, 32, 3069 | complete, 0, 0, 32, 3069 | identical |
| duckyb__urchin__main | incomplete, 0, 8, 40, 2609 | incomplete, 0, 8, 40, 2609 | identical |
| tomunderwood99__CharlieBoard__Blue_Line | complete, 0, 0, 26, 230 | complete, 0, 0, 26, 230 | identical |
| sum | 7 complete, 3 open, 1177 vias, 21726 mm | 7 complete, 3 open, 1177 vias, 21726 mm | |

  The twelve routed boards are byte-identical: no completion lost, no
  via or millimetre moved. "Verdict" is the direct run's (without the
  designer's board as reference, so findings the harness subtracts
  count as new errors: the harness passed 10 of these 12 that night);
  0xCB-1337's run on this branch was on c0fadd2e.

### Gate

At bf5893e0 (the code of 62aae58e and a comment): `cargo fmt --check`
clean; `cargo clippy --workspace --all-targets -- -D warnings` clean;
`bash scripts/check.sh --fast`: "all checks passed (fast) on bf5893e0";
`cargo test --release --test agent_walkthrough`: 3 passed. The commit
after it changes this paragraph alone.

## Not verified, and left

- **UPduino on the designer's outline still has no place for its two
  headers**, and the cause is now one test. The level skip brings the
  placement to the level that counts the copper (the placement kept
  was of a level two short of it before), and there it puts the headers where the designer has
  them, along the two long edges (`runs/exp/upduino-right`). The
  library's `PinHeader_1x24` has a courtyard of 61.97 x 3.54 mm; the
  outline is 62.0 mm with corners rounded at 0.7 mm and mounting holes
  3.9 mm from each long edge, so a courtyard that keeps the holes' 0.2
  mm reaches into the corner arcs by 0.2 mm. KiCad checks copper against
  the edge, not courtyards (the designer's own header courtyard, 62.0 mm
  long, crosses the same arcs). The placer keeps a body no edge holds on
  the board: `Component::edge_margin` goes negative where the copper
  lies deeper in the body than the edge margin ("the body may then
  overhang the edge"), but `legal::on_board` honours that only on a
  board without any constraint or at an odd angle; with constraints the
  margin is clamped to a touch (`side_margins(..).map(|margin| if margin
  > 0.0 { margin } else { -1.0e-6 })`), and at KiCad's legality
  `pads_keep_edge` asks the body inside the outline. Letting a body no
  edge holds reach its copper's inset less the margin past the edge at
  the inset level and after (0.42 mm for this header) would seat both
  headers. Not done here: it changes the legal set of every board whose
  placement reaches that level, 21 of the night's 109 (none of the short
  tier), which a handful of runs cannot judge.
- **The edge of `"edge": "any"`** is the one nearest to where the part
  settles in a placement without the entry. On UPduino that is a long
  edge, where the headers must lie, and the right edge the designer uses
  has a 1 mm notch for the plug, so `flush` to the outline's box cannot
  hold there (the pads come 0.3 mm from the notch). On nrfmicro it is a
  long edge, which the board's own pin rows take.
- **nrfmicro still has parts without a place** (table below): the frame
  is no body now, and the passives, the regulators and the transistors
  stand between the rows, but the radio module (14.5 x 13.2 mm between
  rows 13.97 mm apart inside), the two-pin battery footprint in line
  with the rows (J3) and the 4-pin row on `any` (J4) are left in each
  other's way. The designer's own placement is not legal for the model
  either: its two rows of four test holes (J2, J4, `exclude_from_bom`)
  lie inside the box of the radio module's pads, a footprint without a
  courtyard whose pads stand in rows and so has a body
  (`legality-kicad-board` on the designer's board: 2 of 20 parts illegal
  at the last level, 3 before this branch). The outline found by placing
  on larger rectangles fell from 27.0 x 49.5 mm to 21.5 x 38.5 mm (2.2
  to 1.4 times the designer's 18.1 x 33.3 mm; path C).
- **On an outline the tool sizes, a frame is a body still** (the size
  comes from the bodies), so nrfmicro from its schematic alone stays on
  55.5 x 37 mm.
- **The room's count** ("the front side is N % full") is unchanged: the
  bodies with 0.5 mm around them over the area less the edge band. A
  designer's one-sided board reads 68 to 98 % by it (irtoy, Bus Pirate
  6, UPduino, OtterPill as placed) and over 100 % as a schematic's
  start for the reasons above; the 70 % at which the tool uses both
  sides was measured on the benchmark (side-assign.md) and is not
  re-judged here.
- **The sides of a part that is most of the board** (Bus Pirate 6's
  display): see "Tried and removed".
- Not run: the schematic tier, the designer tier, the expansion tier
  (route mode on fixed placements: none of the changes is in the
  router), the held-out boards. The corpus checks say what the tiers
  would see: over the benchmark's 109 tasks as the layout lowers them
  (the night's prepared boards with their constraints), no footprint's
  body, blocking boxes' flag or room changes (`corpus.py --sources`:
  "0 of 109 boards differ"), and no movable part is longer than its
  board with the edge margin, so no level is skipped that ran before.
  A rule area that forbids pads only on its footprint's own side
  (`hole_rings`) is not in that comparison.
