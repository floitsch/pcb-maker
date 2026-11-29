# Dense QFNs between two headers: the pico-ice trial (2026-11-28)

A fresh-agent trial on a board the tool had never seen (pico-ice Rev3,
tinyvision-ai-inc/pico-ice at 00e13360, `Board/Rev3`: 101 footprints, 95
nets, 4 layers, 22.86 x 60.96 mm, an iCE40 QFN-48 at 0.5 mm (U6) and an
RP2040 QFN-56 at 0.4 mm (U3) between two 2x20 headers, one class 0.1524 mm
track / 0.127 mm clearance) ended with 29 to 44 unconnected items in three
full layouts; the designer's board has none. This is the diagnosis, the one
change it led to (measured, lost a guard, removed), and the measurements. The board is evidence about the
tool, not a benchmark: nothing here is fitted to it.

Inputs: `build/scratch/trial-1128/` (the trial's project, constraints and
runs). Scripts and outputs: `build/scratch/dense-qfn/` (`tools/` the
measurement scripts, `step1/`, `step1b/` route mode, `layouts/` full
layouts, `guards/` the tiers; not in git). Binaries: main 13145b79
(`build/bin/pcb-maker-main-13145b79`) and the branch with the change
(`build/bin/pcb-maker-dense-qfn`, commit 3bb795e4, reverted by 4d293c1c). All runs at the reference work rate
(`PCB_WORK_RATE=3.15e6,150e6`), budgets in work.

## Diagnosis

### 1. Placement, not the router

The designer's placement in route mode (`--strip`, default budget 1200 s):

| arm | KiCad unconnected | work s | regular lattice |
| --- | ---: | ---: | --- |
| default | 2 | 803 | 0.1 mm |
| `pin_lines: true` | 2 | 803 | 0.1 mm |
| `ladder_budget_seconds: 2400` | 2 | 803 | 0.1 mm |
| both | 2 | 803 | 0.1 mm |
| `tuning.pitches: [0.125]` | 5 | 857 | 0.125 mm |

The four first arms are identical to the attempt: the 0.1 mm lattice hits
both rows (0.4 and 0.5 mm), so pin lines add no line, and the ladder ends
after 803 s of its 1200, so the budget does not bind. The two open items
are one pad each of U3 and U6 (ICE_20_G3, ICE_27; `no_path_hard:board` and
`lost:trouble_repair`). Applying `pin_lines` or a larger budget
automatically would have changed nothing here.

Our placements, in route mode and as full layouts (the trial's constraints
of its first run, placer seeds 1, 101, 201, default budget):

| placement | route mode, lattice chosen (0.125) | route mode, 0.1 mm forced | full layout |
| --- | ---: | ---: | ---: |
| trial run 1 (`run1/placed`) | 40 | 33 | 42 |
| trial run 2 (`run2/placed`) | 40 | 30 | 29 |
| free, seed 1 / 101 / 201 | | | 40 / 39 / 41 |
| U3 and U6 held at the designer's poses, seed 1 / 101 / 201 | | | 27 / 20 / 18 |
| the designer's placement | 5 (0.125 forced) | 2 | |

- The gap between 2 and about 40 is the placement.
- **Where the two QFNs stand is about half of it**: holding U3 and U6 at
  the designer's poses (everything else placed anew) takes the three seeds
  from 120 to 65 unconnected. The designer keeps their centres 19.1 mm
  apart; ours come out 9.4 to 12.7 mm apart (the trial's runs: 12.7 mm
  29 open, 11.0 mm 42, 9.4 mm 44), so both parts' escapes and the nets
  between them share 1.5 to 5 mm of board.
- **The lattice is a smaller part**: 7 to 10 items on our placements, 3 on
  the designer's. The choice does follow from the placement:
  `Grid::choose` takes the candidate pitch (0.127, 0.125, 0.1 mm) and
  phase that put the most narrow pads exactly on nodes, so the parts'
  poses modulo the pitch decide. With the designer's poses 0.1 mm wins;
  with ours it was 0.125 mm on the trial's two placements and on two of
  three free seeds, 0.1 mm on the others (which residues did it was not
  taken apart). The chooser does not look at what a pitch costs
  in tracks: this board's legal track pitch is 0.2794 mm, which the
  0.125 mm lattice rounds up to 0.375 mm and the 0.1 mm lattice to 0.3 mm,
  a quarter more tracks per channel. Not pursued here (one mechanism per
  package); a lead for the router.

### 2. What the designer does at the QFNs

Measured on the designer's copper (`tools/qfn.py`, `copper.py`):

| | U6, QFN-48 0.5 mm | U3, QFN-56 0.4 mm |
| --- | --- | --- |
| pads / gap between pads | 0.25 / 0.25 mm | 0.20 / 0.20 mm |
| room between the ring and the thermal pad | 0.2 mm | 1.4 mm |
| pads leaving outward on F.Cu | 48 of 48 | 34 |
| pads leaving inward to a via under the part | 0 | 12 to 14 |
| first via beyond the ring's edge | 0.1 to 3 mm | 0.1 to 6 mm |
| vias under the part | 8 (GND, in the thermal pad) | 12 signal |

- Everything is at the class's rules: all tracks at 45 degrees, signal
  escapes at 0.1524 mm, supply pads at 0.254 mm (legal on a 0.2 mm pad at
  0.4 mm pitch: 0.146 mm to the neighbour), via-to-track gaps of 0.126 to
  0.127 mm, vias 0.64 to 0.70 mm apart (the minimum is 0.635), one via
  size (0.508 / 0.254). KiCad's DRC has no clearance finding. No neck
  below the class, no rule we read too strictly.
- No track passes between two pads of either ring; none can (0.1524 +
  2 x 0.127 = 0.41 mm against gaps of 0.20 and 0.25 mm).
- In1.Cu is a whole GND plane (22 mm of track on it); In2.Cu carries a
  +3V3 pour and 538 mm of signal; F.Cu and B.Cu about 770 mm of signal
  each. Supplies run at 0.254 to 0.508 mm.
- Our router makes the same moves: straight exits, vias staggered beyond
  the ring, dog-bones inward on U3 (12 to 14 vias under it in every run). There
  is no escape move it lacks on this board.

What differs is around the rings (`tools/room.py`, `exits.py`; ours are
the trial's three layouts; a pad of the same net does not count as in the
way):

| measure | designer | ours |
| --- | ---: | ---: |
| foreign pads within 0.5 mm of U6's ring | 2 | 13 / 11 / 7 |
| foreign pads within 0.5 mm of U3's ring | 0 | 8 / 9 / 8 |
| U6 pads whose straight exit meets another net's pad within 0.3 mm | 0 of 48 | 17 / 11 / 9 |
| U3 pads, the same | 0 of 56 | 10 / 16 / 8 |
| back-side parts under U6 / U3 | 1 / 1 | 2 to 8 / 3 to 4 |

- **A blocked exit at U6 is mostly an open pad.** U6's thermal pad leaves
  0.2 mm inside the ring: a pad whose way out is blocked has no way in.
  Pooled over the trial's runs 25 of 37 such pads are open (68 %) against
  35 of 107 others (33 %); with the QFNs held at the designer's poses, 31
  of 44 (70 %), and they are 31 of the 46 open U6 pads left.
- **At U3 it does not matter** (6 of 34 blocked pads open against 35 of 134
  others): there are 1.4 mm inside the ring for vias.
- The property, without a threshold: *a pad row whose pads cannot reach a
  via site inward needs its outward exit kept free.* The placer has no
  such notion today: its halos are all it has, and on this board they are
  zero (below).

### 3. Layers and pours do not explain the opens

| run | signal | supply | GND | ending on a U6 or U3 pad |
| --- | ---: | ---: | ---: | ---: |
| trial run 1 (42) | 34 | 5 | 3 | 36 |
| trial run 2 (29) | 25 | 3 | 1 | 27 |
| trial run 3 (44) | 35 | 9 | 0 | 40 |

- GND is 0 to 3 items. The router's reasons in run 2: `no_path_hard:board`
  15, `lost:trouble_repair` 9, `no_path_static` 3, `no_lattice_exit` 2, no
  dead pad: nets fighting for room, not walls.
- On the designer's placement our route puts 591 mm of signal on In1.Cu
  and still closes all but two. Signals on the plane layer cost the plane
  (the trial's 19 pieces), not connections.
- In every run the kept attempt is the `pours=tracks` rung, which joins
  GND by 300 to 360 mm of track where the designer has 35 mm. On the
  designer's placement the probes rank it far ahead (17 unfinished nets
  against 58 for `pours=connect` and 92 with exclusive planes): the whole
  plane is not affordable for our router on this board even there.

### 4. The room numbers

Three numbers describe the front side's room, from two computations:

| where | usable | parts | ratio | how |
| --- | ---: | ---: | ---: | --- |
| `fit_halos` (the placer's decision) | 480 mm2 | 379 mm2 | 0.79 | `free_areas`: the outline rastered, less the union of the fixed bodies |
| board-placer.json `room` (place check) | 126 mm2 | 381 mm2 | 3.02 | `placement_room::room`: outline less the edge band less the *sum* of every fixed part's box |
| the layout verdict's `room` | 326 mm2 | 215 mm2 | 0.66 | the same formula on the placement's relaxed problem (spacing 0.127 mm, tight bodies) |

- **The placer's own number is right** (the fixed footprints' bodies cover
  867 mm2 of the 1393 mm2 outline; 480 to 526 mm2 are free). The front is
  crowded in fact: bodies with the 0.5 mm spacing take 0.79 of it, above
  `maximum_utilization` 0.6 with no halo at all, so `fit_halos` takes
  every halo to zero and the placement ends at the last relaxation levels
  (spacing 0.127 mm, tight bodies). That decision does not rest on the
  wrong number.
- **`room.usable_mm2` 126 is wrong** by a factor of four. `room` sums the
  boxes of all fixed parts of the problem (1183 mm2 here). The fixed
  footprints' boxes sum to 1000 mm2 where their union inside the outline
  is 867 mm2: boxes overlap (the switches on the headers' courtyards) and
  reach outside the outline (the mounting holes, the USB socket). The
  other 180 mm2 or so are consistent with the board's obstacles, which
  the problem holds as fixed parts too (198 of them here; the place check
  says 97 texts and silkscreen graphics lie on 9 fixed parts, the headers'
  pin labels on the headers); not itemised. It also takes the whole edge
  band off (84 mm2) although the headers cover most of it. `utilization` 3.0, `missing_mm2` 418 and
  `smallest_outline_mm` 26.5 x 70 follow from it and mislead; the same
  numbers size `placer.allow_back`'s transfer. Not changed here (left
  below): it decides no placement on this board.
- **The same miscount did decide something**: see the mechanism.

### 5. Sides

The trial kept every part on the designer's side (55 front, 26 back). The
tool can reassign sides today, with permission: `placer.allow_back` in
the layout settings (references or patterns; docs/constraints.md) lets it
move front SMD parts to the back while the front is over the target, and
without the permission board-placer.json's `rear_routing_candidates`
names the parts to permit (the trial's run 1 listed 23 of them and
439.8 mm2 of rear headroom). What stopped the trial: the hint is one of 15
`next:` lines and the key is not in the constraints template; and the
amount moved is sized by the wrong `room` (by its formula 293 mm2 are over
the target where the placer's own area gives about 45 mm2; `allow_back`
was not run). The designer's back-side parts are
not under the QFNs (one each); ours are (2 to 8), where the QFNs' vias
come out.

### Ranked

1. Placement (about 38 of 40 items). In it: the two QFNs' poses about
   half (120 to 65 over three seeds); outward exits blocked at the ring
   with no room inside (31 of the 46 open U6 pads that remain with the
   poses held).
2. The escape demand, the placer's one term for room at dense parts, is
   switched off on this board by a miscount (the mechanism below): 120 to
   96 with it on.
3. The lattice the placement induces (0.125 instead of 0.1 mm): 7 to 10
   items on our placements.
4. The router on the designer's placement: 2 items.
5. Not causes: `pin_lines`, the budget, the plane layer, GND pours.

## The mechanism tried: the escape demand's guard counts footprints

**Verdict: pico-ice won, the sweep subset lost on one board beyond its
noise, so the change is removed** (commit 3bb795e4, reverted). The
miscount is real and stays described here.

`tuning.escape_demand` (docs/placer.md) is not applied where at least
`fixed_share` (0.6) of the footprints are held. The guard counted the
placer's parts, and those hold the board's obstacles after the footprints
(silkscreen marks, keepouts, copper graphics, cutouts), every one fixed.
pico-ice has 21 of 101 footprints held and was counted as 219 of 299
(0.73): the escape demand is off on a board whose 80 movable parts
include two QFNs. The change counted the footprints only (the parts hold
the footprints first; `fixed_footprints` in
`board_placer/place/demand.rs`, with a unit test).

On the nightly of 2026-11-28 the guard fired on 4 short-tier and 36 sweep
boards; counted by footprints, 3 and 10 of them fall below 0.6 and get the
demand (0xCB-1337, USB_Cable_Tester, spell_tome_bottom, protoesp, d20_pcb,
mackerel-08, SmartSpin2k's panel, slab-pcb-left, katia). Every other board
places as before; route mode is not touched. The guard's 0.6 was
calibrated with the miscount in place (katia, the board it was introduced
for, has 0.52 of its footprints held and 0.68 of its parts).

### pico-ice

Full layouts, the trial's first constraints, default budget; main with
`escape_demand.fixed_share` 0.9 places this board byte for byte as the
branch does (checked on the place check), which is how the middle column
was run:

| placer seed | main | the fix | QFNs held (main) |
| --- | ---: | ---: | ---: |
| 1 | 40 | 37 | 27 |
| 101 | 39 | 24 | 20 |
| 201 | 41 | 35 | 18 |
| pooled | 120 | 96 | 65 |

Work 1017 to 1237 s (main) and 1325 to 1422 s (the fix) of 1500; no run
was cut by the wall clock (wall 824 to 1327 s against a guard of 3000 s).
Better at each seed, 20 % pooled; not a complete board at any.

### Guards

Both binaries side by side, placer seed 1, five boards at a time on one
thread each, at the reference work rate. No row was cut by the wall clock
(compare.py: cut 0 on every stage).

| guard | main | the fix | |
| --- | --- | --- | --- |
| fingerprints (4 boards, route mode, quarter budget) | | | identical: every `fingerprint` line of every board, and every result field but the binary |
| short tier (12) | 2 unconnected, 9 pass, 10 strict, work 2242 s | 2, 9, 10, 2231 s | 12 boards the same |
| sweep subset (25) | 776 unconnected, 11 pass, 12 strict, work 22136 s | 788, 11, 12, 21896 s | SmartSpin2k's panel 51 to 65; protoesp 3 to 2; SNSP-CPU-01 9 to 8 on the same placement digest (so one item is the run-to-run noise); 22 the same |
| the six other boards the fix moves | 3 unconnected, 5 pass, 5 strict, work 3009 s | 4, 5, 5, 2832 s | katia 3 to 4; five the same |
| expansion tier | | | not run: it is route mode on the designers' placements, which the change does not reach (the fingerprints stand for it) |

The two boards that moved, at further placer seeds:

| board | seed | main | the fix |
| --- | ---: | ---: | ---: |
| SmartSpin2k_Panelized | 1 | 51 | 65 |
| | 101 | 40 | 66 |
| | 201 | 24 | not run (the nightly's window) |
| katia | 1 | 3 | 4 |
| | 101 | 2 | 2 |
| | 201 | 2 | not run |

- **The sweep subset is not equal or better: 776 to 788, all of it
  SmartSpin2k's panel**, and the panel loses at the second seed too (40
  to 66). Main's own spread there is wide (24 to 51 over three seeds), but
  both pairs point the same way and the fix's two results (65, 66) lie
  above all three of main's. On that panel (nine copies; 119 of 749
  footprints held) the escape demand costs connections.
- katia, which the guard was introduced for (162 to 38 then), does not
  lose with the demand on now: 3 to 4 and 2 to 2.
- Strict passes are equal everywhere; the work is 0.5 to 6 % less on the
  four stages at seed 1 and 2 % more on the seed-101 pair (2656 to
  2718 s).

So the count is wrong, and correcting it alone trades pico-ice's gain for
SmartSpin2k's loss: the share of held footprints is not what tells where
the escape demand hurts. The panel has few held footprints and loses; katia
has half of them held and does not. What the guard should test instead is
open (the demand on a panel's copies is the first thing to look at). Until
then the code stays as it was, and docs/placer.md now says what the guard
counts.

## Left

- The escape demand's guard: it counts obstacles as held footprints, and
  the plain correction loses SmartSpin2k's panel (above). An agent can turn
  the demand on for a board like this one with
  `{"placer": {"tuning": {"escape_demand": {"fixed_share": 0.9}}}}`
  (pico-ice 120 to 96).

- The outward exits of rings without room inside (diagnosis 2): the
  largest measured cause the placer has no term for. A relaxable band at
  such rows (a via and its clearance beyond the pad tips), kept while the
  other halos go, is the candidate; not built (one mechanism per package).
  The cut census (docs/experiments/cut-census.md) found a per-part escape
  flow weak as a general seed metric, so it needs its own controlled run.
- `placement_room::room`: fixed area as the union inside the outline (the
  placer's `free_areas`), obstacles not counted as bodies.
- The lattice chooser and the track pitch (diagnosis 1).
- The constraints template writes `near` limits of 1.5 mm for decoupling
  capacitors; with the escape demand on, four of them are missed by 0.06
  to 0.23 mm at the place check. The limit and the room at the ring pull
  against each other.
