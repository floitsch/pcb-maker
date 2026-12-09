# Power copper (2026-12-09)

Branch `power-copper`. The trial of 2026-12-09
(`build/scratch/trial-1209/findings.md`, section 5) took seven public
boards from their schematics to released fab outputs. On the five that
completed, the first thing a reviewer objects to is the power copper: no
ground pour on the two-layer boards, a stepper driver's phases and a 24 V
input at the signal width (lumenpnp), a buck converter's switch node on a
0.25 mm track (bitaxe), and a verdict that says nothing of it.

Scripts and outputs: `build/scratch/power-copper/` (`scripts/nets.py`,
`power_census.py`, `power_tables.py`, `widths_table.py`, `layout.sh`; the
census lines in `power-census.jsonl`, the trial boards' runs in `t3/` and
`t4/`, the expansion tier in `exp-main/` and `exp-mine/`).

## What main did

- **Pours.** `planned_pours` planned a board's pours only with two inner
  copper layers or more (a ground plane, a supply plane, regions). A
  two-layer board without zones got none: aioc, opentendo and smartknob
  were routed without any pour. An agent could ask for one with
  `add_pours`; no default did.
- **Widths.** A ground, a rail by its name or a net with a power-input pin
  (three pads or more, no class width) was widened on the routed copper to
  twice its class's width where it had room. A switch node, a driver's
  output or the net before a fuse is none of these, and a rail that is one
  got twice 0.25 mm whatever its pads.
- **The verdict** had one line, ranked for review, on how much supply
  track was widened. Nothing named a power net left narrow.
- **The saved fill.** On the trial's two-layer boards with a pour added,
  the result's board was written without its fill (`fill_publication`
  skipped, "the saved fill is unverified" first among the next lines):
  the comparison of the stored board's check with the refilled one keys
  every finding by its items' identifiers, the footprints an import takes
  from KiCad's libraries have none on their drawings, KiCad makes one up
  at each load, and a `silk_edge_clearance` warning naming such a line
  (aioc J2, opentendo P4) then differed between two checks of one board.
  The fab export fills zones itself (`--check-zones`), so the gerbers
  were filled either way.

## What changed

1. **Ground on both layers of a two-layer board without a pour**
   (`pour_plan.rs`, `planned_pours`): the ground of the most pads (three
   at least). No setting: `automatic_planes: false` and `add_pours` are
   the overrides they were. The zones go through the pour machinery every
   board with a designer's zones uses: the ladder's rungs with the pours
   connecting pads or only filling, stitching vias, the starved-thermal
   step, KiCad's check of the refilled board as the judge. A multilayer
   board keeps the plan it had ("Tried and removed").
2. **The saved fill's comparison** (`fill_handoff.rs`, `keys`): a
   footprint's drawing or field in a finding is told by its description
   and position, not by its identifier.
3. **Power paths** (`supply_widths.rs`, `power_path`): a net with a
   power-output pin, or with a pad of a two-pad inductor, ferrite or fuse
   (`L`, `FB`, `F`), never a ground, from two pads on. Widened in steps
   from the narrower side of its median pad down to the supply width
   (`KiCadSupplyWidth::steps`, `supply_widen.rs`); over another net's
   pour that connects pads a step above the least only where the pour
   keeps its passage beside the track (`pour_passage`).
4. **The verdict** (`class_view/wide_tracks.rs`): `supply_widths` has per
   net its longest run of connected track at the class's width or
   narrower; a net on a power path with 10 mm or more of it is named in a
   line ranked with those that decide the verdict, with the `net_classes`
   entry that routes it at a width.

## Designers' outer-layer ground pours

From the supply-planes census (`build/scratch/supply-planes/census.jsonl`,
the designers' boards and the four earlier trial boards; a pour is a zone
of a tenth of the board's box):

| | two layers | four layers or more |
| --- | ---: | ---: |
| boards | 58 | 55 |
| any pour | 53 | 52 |
| a ground pour on F.Cu or B.Cu | 52 | 41 |
| a pour of another net on F.Cu or B.Cu | 5 | 2 |

## Which nets carry power: the census

`power_census.py` over the 109 designers' boards (`tasks/v7`), every net
with 3 mm of the designer's track or more; the designer's width is the
width at half the net's track length, the signal width the same over all
of the board's track. A supply is a rail by name or a net with a
power-input pin, as the tool tells one; the three candidate marks are a
power-output pin (`pout`), a pad of a two-pad part with the reference `L`,
`FB` or `F` (`series`), and three pads or more of one part on the net
(`parallel`).

| group | nets | boards | designer / signal width (q1 / median / q3) | 1.5 x or more | poured | designer / median pad (q1 / median / q3) |
| --- | ---: | ---: | --- | ---: | ---: | --- |
| not a supply, no mark | 12477 | 109 | 1.00 / 1.00 / 1.00 | 5 % | 12 % | 0.15 / 0.24 / 0.37 |
| not a supply, series | 259 | 57 | 1.00 / 2.00 / 3.00 | 61 % | 20 % | 0.24 / 0.40 / 0.66 |
| not a supply, pout | 68 | 30 | 1.00 / 1.25 / 2.00 | 38 % | 41 % | 0.24 / 0.35 / 0.50 |
| not a supply, parallel | 73 | 30 | 1.00 / 1.11 / 2.50 | 40 % | 33 % | 0.37 / 0.76 / 0.83 |
| not a supply, parallel alone | 51 | 20 | 0.85 / 1.00 / 3.03 | 31 % | 24 % | 0.33 / 0.76 / 0.83 |
| a supply, no mark | 414 | 75 | 1.00 / 1.00 / 2.00 | 38 % | 14 % | 0.33 / 0.33 / 0.50 |
| a supply, series | 195 | 63 | 1.00 / 1.75 / 2.60 | 62 % | 50 % | 0.33 / 0.45 / 0.67 |
| a supply, pout | 161 | 67 | 1.00 / 1.67 / 2.95 | 52 % | 37 % | 0.31 / 0.45 / 0.66 |
| a supply, parallel | 198 | 71 | 1.00 / 1.82 / 3.00 | 60 % | 61 % | 0.37 / 0.54 / 0.83 |
| ground | 124 | 95 | 1.00 / 1.50 / 2.00 | 49 % | 90 % | 0.29 / 0.39 / 0.56 |

- An inductor, ferrite or fuse on a net that is no supply by name or pin
  is the clearest mark: the designers draw 61 % of these nets at 1.5 times
  the signal width or more, against 5 % of the unmarked nets, and at twice
  at the median. A power-output pin alone is weaker by width (38 %) and
  poured on 41 %.
- Among supplies the same marks split the widened from the rest: with one,
  the median is 1.7 to 1.8 times the signal width; without, 1.0.
- Three pads of one part on a net (a FET's drain pads, a connector's
  doubled power pins) mark supplies the designers pour (61 %), but alone
  the median is the signal width: not taken as a mark.
- The designers' width is 0.35 to 0.45 of the median pad's narrower side
  at the median and two thirds at the upper quartile. The tool's widest
  step is the pad itself, taken only where the track has room; half and a
  quarter of it follow.

Not marked by any of this, and not widened beyond what their name gives
them: a FET's drain to a load without an inductor (lumenpnp's valve
outputs, `Net-(D10-A)`, 0.5 mm by the designer), a driver's sense
resistors (`Net-(U10-BRA)`, poured by the designer), a diode's far side
(bitaxe `Net-(D1-Pad2)`, the USB input behind its diode).

## The trial boards

The five boards that completed in the trial, laid out again from their
imported projects on defaults (`layout-kicad-board <project> <board> <out>
auto <project>/layout.json`, bitaxe and kolibri with the trial's
`--placement-seed 101`, kolibri on the trial's larger outline), 4 threads,
the trial's result (binary `df859d9a`) against this branch. Wall times
are on a machine with a load of 30 to 47 from other work.

| board | layers | | verdict | pours (pieces, copper share of the layer) | fill saved in the board | wall s |
| --- | ---: | --- | --- | --- | --- | ---: |
| aioc | 2 | trial | complete, 40/40 | none | no zone | 102 (3 threads) |
| | | now | complete, 40/40, 0 new errors | GND F.Cu 15 pieces 37 %, GND B.Cu 26 pieces 40 % | saved | 303 |
| opentendo | 2 | trial | complete, 120/120 | none | no zone | 381 (2 threads) |
| | | now | complete, 120/120, 0 new errors | GND F.Cu 59 pieces 37 %, GND B.Cu 50 pieces 40 % | saved | 749 |
| lumenpnp | 4 | trial | complete, 206/206, 495 vias, 7598 mm | GND In1, +3.3V, VDC and VIN on In2 | saved | 697 |
| | | now | the same route (495 vias, 7598 mm) | the same | saved | 608 |
| bitaxe | 4 | trial | complete, 61/61, 140 vias | GND In1, 5V and VDD on In2 | saved | 297 |
| | | now | the same route (140 vias, 2085 mm) | the same | saved | 424 |
| kolibri | 6 | trial | complete, 73/73, 139 vias | GND In1, PWR3V3 on In4 | saved | 938 (8 threads) |
| | | now | the same route (139 vias, 1128 mm) | the same | saved | 840 |

KiCad's check of each board as stored finds no unconnected item and no
new error; `fab-kicad-board ... --profile jlcpcb` released aioc with its
pours (0 errors, 0 unconnected; the F.Cu and B.Cu gerbers hold the fill).
The multilayer boards route as in the trial to the via and the
millimetre: the widening works on the emitted copper.

A pour cannot count an open ground connection as closed: the verdict's
`complete` is KiCad's check of the board with its zones filled, whichever
rung of the ladder the board comes from, and on both two-layer boards it
finds no unconnected item. The ladder kept the attempt with the pours
connecting the pads on both; aioc needed three attempts with the pours as
without (`build/scratch/power-copper/pre/aioc-gnd.err`, `aioc-auto.err`).

### Power nets: the designer's width, ours before, ours after

The width at half the net's track length, with the track length and the
length at the class's width or narrower; nets that differ only in a
number are one row (`widths_table.py`).

lumenpnp (class 0.25 mm), the nets on a power path:

| net | nets | pads take mm | designer | ours before | ours after | longest narrow run after mm |
| --- | ---: | ---: | --- | --- | --- | ---: |
| Motor */A1, A2 (the phases behind their inductors) | 12 | 1 | 1.5 (108 mm, 0 narrow) | 0.25 (413 mm, all narrow) | 0.5 to 1 (413 mm, 142 narrow) | 23 |
| Motor */B1, B2 | 12 | 1 | 1.5 (107 mm, 0 narrow) | 0.25 (449 mm, all narrow) | 0.25 to 1 (449 mm, 182 narrow) | 23 |
| Net-(U*-OA*), Net-(U*-OB*) (the drivers' outputs) | 24 | 0.85 | pour only | 0.25 (285 mm, all narrow) | 0.5 to 0.85 (285 mm, 119 narrow) | 7 |
| VDC (24 V behind the fuse and the converter) | 1 | 1 | 2.75 (576 mm, 123 narrow, poured) | 0.5 (480 mm, 101 narrow, poured) | 1 (480 mm, 111 narrow, poured) | 17 |
| +5V | 1 | 1 | 1 (244 mm, 86 narrow) | 0.5 (248 mm, 73 narrow) | 1 (248 mm, 76 narrow) | 13 |
| +3.3V | 1 | 1 | 0.25 (266 mm, 196 narrow, poured) | 0.5 (99 mm, 20 narrow, poured) | 1 (99 mm, 20 narrow, poured) | 5 |
| Power/POWER_SUPPLY (the input before its fuse) | 1 | 3.5 | pour only | 0.25 (27 mm, all narrow) | 1.75 (27 mm, 5 narrow) | 5 |
| Net-(D1-K) (a converter's switch node) | 1 | 2.35 | 0.25 (8 mm, poured) | 0.25 (59 mm, all narrow) | 2.35 (59 mm, 4 narrow) | 2 |
| Net-(C10-Pad2) (a converter's switch node) | 1 | 0.6 | 1 (7 mm, poured) | 0.25 (60 mm, all narrow) | 0.25 (60 mm, 36 narrow) | 12 |
| VBUS | 1 | 1.8 | 0.85 (19 mm, 8 narrow) | 0.5 (23 mm, 4 narrow) | 1.8 (23 mm, 4 narrow) | 2 |

All 62 nets on a power path together: 2206 mm of track, before 133 mm at
0.127, 1389 mm at 0.25 and 684 mm at 0.5 mm; after 133 mm at 0.127, 586 mm
at 0.25, 372 mm at 0.5, 1039 mm at 0.6 to 1.15 and 75 mm at 1.75 to 3.5 mm.
The verdict names eight of them (`8 nets on a power path keep a signal's
width over a long run: Motor L/B2 23 mm at 0.25 mm (its pads take 1 mm),
...`).

bitaxe (class 0.254 mm): `Power/SW`, the switch node, 18 mm: before all
of it at 0.254 mm and narrower, after 0.7 mm at half its length and 5 mm
narrow (the designer pours it). `VDD` 0.5 to 0.55 mm.

kolibri (class 0.125 mm): `Net-(J1-VBUS)` (the USB input before its fuse)
7 mm from 0.125 to 1.1 mm; the three rails behind regulators stay at
0.25 mm, twice the class, at half their length as before (a dense
six-layer board: no room for more).

aioc (two layers, class 0.25 mm): `VBUS` from 0.25 to 0.5 mm at half its
length; `+3V3`, `+3.3VA` and the regulator's output stay at 0.25 mm at
half their length (the designer: 0.3 mm), and the verdict names `+3.3VA`
(13 mm at 0.2 mm). With the ground poured on both layers less of the
supplies' track is widened than without (33 % of 179 mm against 45 % of
220 mm): a piece within reach of the thermal spokes of a ground pad
keeps its class's width, and a wider step needs the pour's passage
beside it. opentendo has no net on a power path (no regulator, inductor
or fuse on the board); its supplies are widened as before (82 % of
1296 mm at 0.5 mm).

## Tried and removed

- **A ground pour on the outer layers of a multilayer board** beside its
  planes (three in four designers' boards have one). lumenpnp completed
  with it (1089 and 1228 s of wall clock against 608 s without, the F.Cu
  pour in 246 pieces); bitaxe ended with one connection open after the
  whole budget (`/BM1366/BI` at U14:6, 93 vias, `t3/bitaxe`) where the same
  placement completes without it (`t4/bitaxe`, the trial's route). A
  signal's via through an outer layer's pour pays the plane cut, and over
  such a pour the power paths' wider steps need the pour's passage
  (lumenpnp's power paths have 440 mm of track at 0.85 mm or more with
  it, 1098 mm without). Removed: a multilayer board has its ground plane
  inside.
- **Three pads of one part as a mark of a power path:** the census above.

## The expansion tier

Route mode on the designers' placements, 46 boards, `run.py --tier
expansion --jobs 4 --threads 1`, main `a0adbd2e`
(`build/bin/pcb-maker-main-a0adbd2e`) against this branch
(`exp-main/`, `exp-mine/`; `exp_diff.py`):

| | unconnected | passes (strict) | new errors (strict) | vias | length mm | work s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| main | 506 | 28 (29) | 4 (0) | 4545 | 110128 | 1124 |
| branch | 506 | 28 (29) | 4 (0) | 4546 | 110036 | 1124 |

- 45 boards have main's row: unconnected items, KiCad's errors by type,
  the strict findings, vias, length and pour mode. Every board with a pour
  of its own keeps its zones and its route.
- One board has no pour and two layers, bread-modular's noise: it gets
  `GND on F.Cu, B.Cu`, routes with the pours connecting the pads and still
  passes (13 vias for 12, 559 mm of track for 652).
- 28 boards have nets on a power path, 112 nets in all, widened in steps
  on the emitted copper: no route moves and KiCad finds no error it did
  not find before. 19 of them on 11 boards keep a signal's width over
  10 mm and are named in their board's verdict.
- The census of open causes (`scripts/nightly-causes.py --run`,
  `causes-main/`, `causes-mine/`) has the same causes on every board;
  no item is an island of a zone on either side, and the two
  `pour_apart_before_stitching` items are Miniboard's on both.

## Not verified, not done

- The designer tier, the sweep, the short tier and the schematic tier:
  the nightly's. Every two-layer layout from a board without zones now
  routes with ground pours; the night will show what that costs in
  completions beyond the three trial boards and the one expansion board
  measured here. Wall clock rose on the two-layer trial boards (aioc 102 s
  at 3 threads to 303 s at 4, opentendo 381 s at 2 threads to 749 s at 4,
  on a loaded machine): the pour analyses and the saved fill's checks.
- smartknob (two layers) does not complete for another reason (tracks
  through its LEDs' custom pads, the trial's finding 1.1).
- A FET's drain, a sense resistor's net and a diode's far side are not
  told as power paths (above); a net on a power path is widened where
  room is left, never routed wide: a net that needs its width gets it
  from a net class, and the verdict's line says so.
- On a two-layer board the ground pours take room from the widening
  (aioc): the spokes' guard and the pour's passage. Routing the power
  paths first at their width was not tried; the supplies as a class of
  twice the width lost on the expansion tier
  ([supply-widths](supply-widths.md)).
- The widest step is the median pad's narrower side, above the designers'
  upper quartile (two thirds of it): taken from the census's bound, not
  from a judged comparison of steps.
- The saved fill's comparison no longer tells two drawings of one
  footprint with the same description at the same place apart.
- Windows: nothing here was run there.
