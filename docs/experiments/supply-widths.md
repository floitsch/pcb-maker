# Supply widths (2026-11-30)

A board laid out from a schematic routed its supply rails at the signal
width without saying so: the trial board of 2026-11-29 (antmicro's
hdmi-mipi-bridge, a Default class of 0.1 mm) had every rail at 0.1 mm,
and the trial of 2026-11-28 (pico-ice) had rails at the class width that
its designer drew at 0.508 mm. An agent had to know to write
`net_classes` by hand, and the one trial run that did (a Power class of
0.3 mm among other settings) lost completion.

The question: can the tool give supply nets without a class width of
their own a wider track by default, without costing connections?

Binaries: main `d8f844b9` (`build/bin/pcb-maker-main-d8f844b9`) and this
branch. Everything measured is under
`build/scratch/supply-widths/`; the scripts are
`experiments/supply-widths/census.py` (the census tables) and
`achieved.py` (the widths two runs achieved).

## The census: what designers do

The 109 harvested boards (`tasks/v7`) with the designers' own tracks,
16561 nets, 13742 of them with 3 mm of track or more; per net the
designer's width is the width at half its track length, the class width
is what the project's rules resolve to (`resolve_project_rules`). The
lines come from the ignored test `supply_widths::tests::census`
(docs/router.md says how nets are told apart: a ground and a rail by
name as `quality::ground` and `quality::rail_name` have them, a power
pin by the pad's `pintype`, the same three the decoupling pull uses).

Nets without a width of their own (class Default, no custom width rule):

| kind | nets | boards | designer / class (q1 / median / q3) | 1.5 x class or more |
| --- | ---: | ---: | --- | ---: |
| ground | 107 | 84 | 1.00 / 1.57 / 2.00 | 59 % |
| supply: rail name and power pin | 211 | 80 | 1.18 / 2.00 / 3.20 | 72 % |
| supply: rail name only | 299 | 66 | 1.18 / 1.18 / 2.00 | 33 % |
| supply: power pin only | 197 | 55 | 1.00 / 1.50 / 2.00 | 51 % |
| signal | 11989 | 108 | 1.00 / 1.00 / 1.18 | 13 % |

The unclassed supplies (name or pin), by what could decide a rule:

| group | nets | boards | designer / class (q1 / median / q3) | 1.5 x class or more |
| --- | ---: | ---: | --- | ---: |
| 2 pads | 171 | 15 | 1.18 / 1.18 / 1.18 | 15 % |
| 3 or 4 pads | 156 | 50 | 1.00 / 1.00 / 2.00 | 38 % |
| 5 to 9 pads | 153 | 65 | 1.23 / 1.85 / 2.90 | 69 % |
| 10 pads or more | 226 | 79 | 1.18 / 2.00 / 3.00 | 71 % |
| no voltage in the name (3 pads or more, as below) | 325 | 75 | 1.00 / 1.60 / 2.50 | 57 % |
| up to 3.3 V | 118 | 66 | 1.00 / 1.98 / 2.50 | 65 % |
| 3.3 to 5.5 V | 74 | 42 | 1.00 / 2.00 / 2.80 | 62 % |
| above 5.5 V | 18 | 15 | 2.50 / 4.19 / 8.50 | 89 % |
| median pad's narrower side under 0.3 mm | 8 | 4 | 1.14 / 2.00 / 3.75 | 75 % |
| 0.3 to 0.6 mm | 194 | 50 | 1.00 / 1.34 / 2.12 | 47 % |
| 0.6 to 1.0 mm | 202 | 59 | 1.00 / 1.97 / 2.80 | 65 % |
| 1.0 mm or more | 131 | 48 | 1.11 / 2.00 / 3.28 | 73 % |
| narrowest pad under 0.25 mm | 100 | 36 | 1.00 / 1.50 / 2.48 | 51 % |
| narrowest pad 0.25 to 0.4 mm | 213 | 62 | 1.00 / 1.60 / 2.00 | 56 % |
| narrowest pad 0.4 mm or more | 222 | 75 | 1.00 / 2.00 / 3.33 | 69 % |
| 2 copper layers | 211 | 44 | 1.00 / 1.60 / 2.00 | 53 % |
| 4 layers | 240 | 38 | 1.00 / 2.00 / 3.33 | 66 % |
| 6 layers | 52 | 10 | 1.25 / 2.10 / 3.28 | 71 % |
| a zone on the net | 185 | 57 | 1.18 / 1.82 / 3.00 | 68 % |
| no zone on the net | 350 | 76 | 1.00 / 1.67 / 2.50 | 57 % |
| ground, a zone on the net | 97 | 79 | 1.00 / 1.57 / 2.00 | 60 % |
| ground, no zone | 10 | 9 | 0.96 / 1.55 / 2.29 | 50 % |

- Board-weighted (the median unclassed rail of each of 94 boards): 1.47 /
  2.00 / 2.80 times the class; 71 boards at 1.5 times or more, 53 at
  twice. On the 46 boards of the expansion tier (another harvest) it is
  1.00 / 1.25 / 2.00, 16 of 36 boards at 1.5 times or more: about half
  of all designers widen their supplies, and those who do draw them
  about twice as wide.
- The width is at most the narrower side of the net's median pad on 87 %
  of the rails (96 % on the expansion boards), at most its largest pad on
  97 %.
- 94 of the 102 boards with a supply of three pads or more have one
  without a width of its own (574 such supplies against 95 in a class
  with a width): the case is the rule, not the exception.
- Two pads are a link (1.18 whatever the name). Pad size and pitch move
  the ratio little (1.34 to 2.00 across the pad bins; the bound by the
  median pad carries what there is). The voltage does: above 5.5 V the
  designers draw 4 times the class, on 18 nets of 15 boards. That tier
  is not in the rule: 18 nets do not carry a second factor, and a rail's
  current is not in its name.

## The rule

A ground, a rail by name or a net with a power-input pin; three pads or
more; in no project class with a width, under no custom width rule:
twice its class's width, at most the narrower side of its median pad, on
0.05 mm steps down, and none where that is not a fifth and 0.05 mm over
the class. On the 109 boards it names 704 nets of 95 boards; our width
over the designer's goes from 0.40 / 0.57 / 1.00 at the class width to
0.79 / 1.14 / 1.97. On the expansion boards (176 nets of 40 boards) it
goes from 0.50 / 1.00 / 1.00 to 1.00 / 1.96 / 2.00.

## Lever 1: the supplies as a class of that width (lost, removed)

The rule's widths written into the nets' routing rules, so that the
router routes the supplies wide from the start and necks down only
within 1.5 mm of their own narrow pads (what it does for any class).
Expansion tier (46 boards, the designers' placements, route mode, 8 x 1,
pinned rates), one binary with the lever off and on:

| | unconnected | passes (strict) | new errors (strict) | vias | length mm | work s | supply track at the width |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| off (equal to main, row by row) | 569 | 27 (28) | 4 (0) | 4241 | 111997 | 1115 | 0 % |
| supplies and grounds as a class | 744 | 23 (24) | 4 (0) | 4134 | 107588 | 1171 | 85 % |
| supplies without the grounds | 758 | 22 (23) | 5 (0) | 4009 | 109658 | 1178 | 87 % |

Better 3, same 29, worse 14 boards; five boards that were complete lost
one or two connections (backplane, atmega32u4-prototyping-board, proto,
nervous-ecg, facade60_daughterboard) and MSign went from 19 to 96 open.
A wide class is a second, larger lattice footprint for the nets that
reach every part, and the router necks only at the net's own pads, not
in a channel between two others. This is also what the trial's Power
class cost. The lever is gone from the code.

## Lever 2: the routed copper widened (kept)

The supplies route at their class's width, exactly as on main, and what
the router emitted for them is widened before the copper is written, in
route mode's `write_attempt` and in a layout's `write_kept_board`
(`board_router/supply_widen.rs`, docs/router.md "Supply widths"): every track at the class's width is cut into pieces of
1 mm, each piece set to the supply width (with 0.01 mm a side to spare),
the final model check run over all copper, and a piece of a finding put
back; the check repeats until it finds nothing new, and pieces of one
segment that end alike are joined again. No search runs and no
connection moves: a supply necks down at its narrow pads, at a pad's
thermal spokes and wherever a neighbour leaves the wider track no room.

Three things KiCad counts that the model check does not, each found on a
tier and each now a place that is not widened:

- A widened edge exactly on a rule area's edge is `items_not_allowed`
  for KiCad (ZSWatch, two findings): the pieces are checked 0.01 mm a
  side wider than they are written.
- A piece at the corridor out of a pad that its footprint's own copper
  walls in came 0.111 mm from the antenna's polygon under a clearance of
  0.1397 (nrf24_remote, one finding the strict rule counts as the
  designer's): the corridor is cut for the class's track.
- A wider track beside a pad that joins another net's pour makes KiCad's
  fill keep back over a thermal spoke: Castor's attempt with the pours
  connected came back with three starved thermals, the ladder went on
  and kept the pours as tracks (complete either way, 95 s more work, 185
  vias for 240). Pieces within the spokes' reach (thermal gap plus bridge
  width, the track's half width, its clearance and 0.1 mm) of such a pad
  keep the class's width; the share of supply track widened on the
  expansion tier went from 78 % to 69 % for it.

A guard that widened nothing under another net's pour was tried first
and is not needed: without it the expansion tier keeps every connection,
and it left 43 % of the supply track widened where the spoke guard
leaves 69 %.

## The tiers

The branch against main `d8f844b9`. The expansion tier is route mode on
the designers' placements (46 boards, pinned rates), the fingerprints
tier route mode at a quarter budget on four placements of an earlier
sweep, the short tier twelve layouts at a third of the budget, each as
`scripts/nightly.sh` runs it; main's rows are the nightly's of
2026-11-30 (fingerprints), a run of the branch's first build with the
widening off (expansion; equal to the nightly's row by row) and main's
binary run beside the branch's (short).

| tier | unconnected | passes (strict) | new errors (strict) | vias | length mm | work s | boards with supplies widened | their supply track at the width | mean width mm |
| --- | --- | --- | --- | --- | --- | --- | ---: | --- | --- |
| expansion (46) | 569 -> 569 | 27 (28) -> 27 (28) | 4 (0) -> 4 (0) | 4241 -> 4241 | 111997 -> 111997 | 1115 -> 1115 | 40 (176 nets) | 0 -> 69 % of 19513 mm | 0.183 -> 0.309 |
| fingerprints (4) | 20 -> 20 | 2 (2) -> 2 (2) | 20 (20) -> 20 (20) | 1590 -> 1590 | 36571 -> 36571 | 1125 -> 1125 | 4 (42 nets) | 0 -> 72 % of 6010 mm | 0.147 -> 0.252 |
| short (12 layouts, 3 x 2) | 3 -> 3 | 9 (10) -> 10 (10) | 8 (8) -> 7 (6) | 1132 -> 1132 | 21988 -> 21988 | 2209 -> 2224 | 11 (55 nets) | 0 -> 71 % of 4936 mm | 0.129 -> 0.214 |

- Expansion: every row has main's KiCad findings, strict findings, vias,
  length, pour mode and work. Six boards have no supply net without a
  width of its own (anthracite-bottom, bms, light, pdlc, tuxkeychain,
  and Multi_saturation_module) and do not move; the other 40 are the
  boards the change touches. Per board the share of supply track at the
  width is 49 / 61 / 75 % (quartiles), from 21 % (ED052TC4-Adapter, 23 mm
  of supply track) to 93 %.
- Fingerprints: every phase fingerprint of Castor, k30-SBC, jetson and
  Sisu is the nightly's (the widening runs after the router, on the
  emitted copper, so no phase can change); the ladders stop where they
  stopped. Supply track at the width: jetson 74 % of 2971 mm at 0.25 mm,
  k30-SBC 79 % of 1640 mm at 0.3, Castor 58 % of 1275 mm at 0.4, Sisu
  57 % of 123 mm at 0.3.
- Short: the layouts place and route as on main (the same vias, and
  the same length but for 1 mm on USB_Keypad). USB_Keypad's
  `track_dangling` error and one of its connection-width findings are
  gone and its neck repair kept 12 tracks for 14 (15 s more work in the
  repair), WLED_Matrix's kept 2 for 3; why the repair comes out
  differently beside wider tracks was not looked into. Per board 60 to 87 % of the supply track is at the width.
  A layout that completes on its own routes never reaches the ladder
  and writes its board in `write_kept_board`; the first build widened
  only in `write_attempt` and left ten of these eleven boards at 0 %.
- The widening itself: 165 model checks over the 76 attempts the
  expansion tier writes, 0.75 s of wall clock in all; 1.4 s on jetson
  (2949 mm in 28 nets, three checks). It is not counted as work.

## The trial board

`layout-kicad-board` on the trial's project with its defaults
(`build/scratch/trial-1129/work`, 1500 s of work), placer seeds 1, 101,
201, main `d8f844b9` against the branch, the work rates pinned
(`PCB_WORK_RATE=3.15e6,150e6`) so that a run does not depend on the
machine's load; 23 supply nets (GND, +3V3, +5V, the regulators' outputs,
the HDMI 5 V lines) at 0.2 mm over a class of 0.1 mm.

| | seed 1 | seed 101 | seed 201 | pooled |
| --- | ---: | ---: | ---: | ---: |
| unconnected, main | 0 | 0 | 4 | 4 |
| unconnected, branch | 0 | 0 | 3 | 3 |
| new DRC errors, main / branch | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
| vias, main / branch | 173 / 173 | 189 / 189 | 183 / 184 | |
| track length mm, main / branch | 2460 / 2460 | 2221 / 2221 | 2544 / 2549 | |
| pours kept as, main / branch | tracks / tracks | connect / connect | tracks / tracks | |
| work s, main / branch | 1436 / 1436 | 1327 / 1327 | 1360 / 1356 | |
| supply track mm, branch | 1191 | 610 | 1067 | 2868 |
| of it at 0.2 mm, branch | 78 % | 73 % | 80 % | 78 % |
| of it at 0.2 mm, main | 0 % | 0 % | 0 % | 0 % |
| mean supply width mm, main / branch | 0.100 / 0.178 | 0.100 / 0.173 | 0.100 / 0.180 | |

Seeds 1 and 101 place and route alike on both sides, to the via and the
work second; at seed 201 the ladder keeps another attempt (one via and
one connection apart). With measured rates, as the trial and the
pair-coupling package ran the board, the outcome moves with the
machine's load: main gave 0, 2 and 3 unconnected there, this code with
the widening switched off 0, 0 and 4 and with it on 0, 0 and 3 on a calm
machine, and 5, 6 and 7 at a load of 54 from other projects, where the
rate measured at the start was a third of the usual and the budget
bought a third of the search. Those last three runs say nothing about
the change.

The verdict's line on seed 1: `supply nets without a class width were
widened where their track had room: 23 at 0.2 mm (class 0.1 mm), 78 % of
their 1191 mm; most left narrower on GND (107.4 of 533.0 mm). A track
keeps its class's width beside other copper, at another net's thermal
spokes and at narrow pads; a net_classes entry sets a net's width
(supply_widths)`. The command prints it cut to the first clause with its
`next_actions` index, after the lines that decide the verdict.

## What is not verified

- The designer tier (109 boards) and the sweep are the nightly's; no
  package runs them. The census says the rule names 704 nets on 95 of
  those boards.
- The schematic tier was not run.
- The width is the designers' median factor, not a current: a rail that
  carries amperes still needs a class of its own, and the verdict's line
  says how to give it one. The designers' four times above 5.5 V is not
  in the rule.
- A narrow passage of another net's pour beside a widened track: the
  pour model does not see the wider cut. The spokes are guarded; no tier
  lost a connection, a strict pass or a pour mode, but nothing holds
  such a passage open by construction.
- Copper reuse (`--reuse-routes`) accepts a supply's track at its supply
  width by the code's check; no change request was run through it.
- The model check costs 1.4 s on jetson; it was not timed on the
  largest boards of the sweep (MegaDrive), and it is not counted as
  work.
- Copper texts a layout moves off the copper are placed against the
  routes before the widening.
