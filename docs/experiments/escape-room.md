# The room number, the escape demand's guard, blocked exits (2026-11-29)

Three follow-ups of [dense-qfn.md](dense-qfn.md) (pico-ice Rev3, two
fine-pitch QFNs between two headers, about 40 unconnected where the
designer's placement routes to 2). Each stands alone.

Scripts and outputs: `build/scratch/escape-room/` (`tools/`, `place/` the
place checks, `panel/` SmartSpin2k's panel, `c/` the census and traces,
`screen/` and `judge/` the layouts; not in git). The base is main 46e5ac1c
(`bin/pcb-maker-base`). Budgets in work, the reference work rate.

## A. The reported room

`placement_room::room` took the outline's area less its edge band and less
the *sum* of every fixed part's box. Boxes overlap (a header's pin labels
lie on the header), reach outside the outline (a USB socket, mounting
holes) and lie in the band already taken off. pico-ice: 126 mm2 usable on
the front where the placer's own raster (`fit_halos`) finds 480 mm2 free.

Now one computation serves both (`pcb_placer::fixed_raster`): the raster
`fit_halos` decides by also gives the room its fixed cover, the union of
the fixed bodies inside the outline, beyond the edge band and outside the
solid cutouts. `usable_mm2` is the outline's area less the band, less the
cutouts and less that cover. The two numbers differ by the band's free
part (`fit_halos` leaves the band in) and by the raster's resolution
(below); `fit_halos` is unchanged, so that no placement moves.

Fixed bodies are everything held that keeps bodies out: footprints,
board marks, rule areas that forbid footprints, a panel's stock. The
board's marks and rule areas stay in the cover: the placer cannot put a
body there, so the area is not room. What is gone is counting them a
second time on top of the part they lie on.

A layout's `room` was computed anew on the problem at the relaxation the
placement was kept at (tight bodies, the reduced spacing), so the same
board and constraints gave 3.02 at the place check and 0.66 in the layout.
The layout now keeps the place stage's room (it states sizes and sides,
not poses); only a part on another side than the place stage left it (a
reused board) has it counted anew.

pico-ice, place check, the trial's first constraints:

| | usable front / back | utilization | missing | smallest outline | `allow_back_additions` |
| --- | ---: | ---: | ---: | --- | ---: |
| before | 126.4 / 1057.2 | 3.017 / 0.284 | 418.2 | 26.5 x 70.0 | 23 parts, 101.4 mm2 |
| after | 498.8 / 1044.6 | 0.764 / 0.287 | 45.8 | 23.5 x 62.0 | 5 parts, 37.3 mm2 |
| `fit_halos` (its coarser raster, the band left in) | 480 / 1084 free | 0.79 | | | |

The placed board is the same byte for byte. A layout of the board (seed
1) now states the same room as the place check, 0.764 / 0.287 in both.

### What reads the room

- `board-placer.json` and the verdict: `room`, `utilization`, the hints
  ("the front side is N % full"), `rear_routing_candidates` and
  `rear_placement_recovery` (which parts to permit on the back, by the
  area over the target), the next actions (`room_action`: the other side,
  `smallest_outline_mm`, `suggested_outline_mm`).
- `placement_constraints/fixed.rs`: the room noted with an input error
  (a row or an edge's parts the outline cannot hold).
- **One reader decides a placement**: `alternate_side::move_to_back`,
  with `placer.allow_back` set. It moves permitted front parts to the
  back while the front is over the target, sized by `usable_mm2` of both
  sides. No task of the fingerprints tier, the short tier or the sweep
  sets `allow_back` (only `benchmarks/from-schematic/` cases do); on a
  board with fixed parts and the permission, fewer parts move now (the
  front was over-stated).
- Nothing else: the layout's automatic sizing and `free_dimension` do not
  read it.

### Which placements change

None. The room is computed after the placement (the report), in the
error path of the outline tests and in `move_to_back`, which returns
before it without `allow_back`; `fit_halos` calls the same raster code at
its own resolution and gets the same number as before, bit for bit.
Checked with `place-kicad-board` on the stored task directories of the
short tier and the 25 sweep boards (their `source/` and `layout.json`,
placer seed 1), the base against the branch with only this part
(`tools/placecheck.sh`, `placequick.sh`, `placecmp.py`):

| | boards | placed board |
| --- | ---: | --- |
| the layout's placement budget (the short tier's 12 and eurorack-pmod) | 13 | the same file, byte for byte, on each |
| 20 s of placement work | 14 | the same on each |
| 3 s of placement work (the largest five) | 5 | the same on each |

(The machine was at a load of 60 to 75 from other projects; the full
budget on the remaining sweep boards would have taken the afternoon's
cores from the judge below, whose base side is the same binary.) The
fingerprints tier routes stored placements and does not place.

What changes is the report: `usable_mm2` rises where fixed boxes
overlapped or lay off the board (eurorack-pmod's front 748 to 1374 mm2,
utilization 1.65 to 0.90; the framework board's 241 to 362) and falls a
little where the sum had missed nothing (1337-v4.0's front 3249 to 3170:
the raster's cells around the bodies). The room's raster has four times
`fit_halos`' resolution (800 cells along the longer side): at 200 a
fixed body covers every cell it touches, which on urchin (99 held parts)
took 15 % off the back's usable area. `fit_halos` keeps its 200 cells,
since a finer raster there changes the halos' fit and so placements: a
lead, to be judged like any lever.

## B. The escape demand's guard

The guard switches the demand off where at least 0.6 of the placer's
bodies are held, obstacles included. Counting footprints only won on
pico-ice and lost SmartSpin2k's panel at two seeds (dense-qfn.md). The
question here: what the demand does on the panel, and what separates
"helps" from "hurts".

### The panel is one cell nine times

`panel_copies` places one copy (79 parts, 70 movable) and replicates it.
Every open item is on a pad of U2 or U5 (two QFN-28 at 0.5 mm, thermal
pads 0.175 and 0.375 mm inside the ring: no via fits inward), in every
copy alike: 5 to 6 per copy with the demand off at seed 1, 6 to 9 with it
on. The board's count is one cell's count times nine, and its seed spread
is as wide: main alone 24 to 90 over five seeds.

Further seeds, the base binary, the demand off (the guard) and on
(`fixed_share` 0.9, which places the panel as counting footprints does);
seeds 1 and 101 and the off side of 201 from dense-qfn's runs (main
13145b79, which places this board as the base does: the nightly of
2026-11-29 has the same 51 on the same kept seed):

| placer seed | off | on |
| ---: | ---: | ---: |
| 1 | 51 | 65 |
| 101 | 40 | 66 |
| 201 | 24 | 46 |
| 301 | 37 | 73 |
| 401 | 90 | 89 |
| pooled | 242 | 339 |

Worse at four seeds of five, equal at one, 40 % pooled: the loss is real,
not the cell's noise. (In October, with the board's obstacles not yet in
the count, the demand was on for this panel and measured -37, +8, -4
against off over three seeds: the sign of the demand on this board has
changed with the placer around it.)

### What the demand does there: it closes the rings' exits

`tools/census.py` classes every row pad (a surface pad under 0.5 mm with
a neighbour of its footprint closer than a track and two clearances) by
whether a via fits inward of it and whether a straight track outward
meets another footprint's other-net pad within 0.3 mm ("blocked", as in
dense-qfn.md). On the panel, pads of rows without a via site inward that
are blocked, per run (nine copies; a run whose U2 stands at 45 degrees
counts U5 only):

| | seed 1 | 101 | 201 | 301 | 401 |
| --- | ---: | ---: | ---: | ---: | ---: |
| off | 171 | 90 | 45 | 90 | not counted |
| on | 126 | 225 | 180 | 170 | 269 |

Pooled over these runs 283 of 1366 blocked pads are open (21 %) against
126 of 2171 others of such rows (6 %), and no pad of a row with a via
site inward is open at all (0 of 1539). With the demand on the rings have
about twice the blocked exits. The channel rule explains it: a side
facing a part *without demand towards it* costs nothing at any gap, and a
part with no counted net (a capacitor between two pours) has no exits at
all, so the demand pushes the parts with demand away from a dense side
and leaves the place at the ring to exactly the parts whose pads close
its exits.

On pico-ice the demand does not raise them (blocked pads of such rows 17,
19, 18 off and 17, 17, 11 on; open among them 34 and 22).

### No property of the board separates the two

- The share of held footprints is the property the guard was introduced
  for (parts that are mostly passives among held parts); it is 0.21 on
  pico-ice and 0.16 on the panel. Both get the demand under any honest
  count.
- Halos: both boards fit them to zero. Layers: 4 and 2, but two layers
  are shared with boards the demand helps (MegaDrive in October). Copies:
  the 0xCB panel lost and this one gained in October.
- What separates them is what the demand does to the exits of rows that
  cannot go inward, which is known only after placing: an effect of the
  term, not a trait a guard can test.

So no guard is the answer by itself: no property of the board exists to
put in its place. The guard is unchanged by this part (the code counts as
before, docs/placer.md says what it counts); the term's blind spot is
part C's subject, and the count by footprints was judged together with
it there.

## C. Blocked outward exits

### The objective prefers our QFN poses: a term is missing

Holding U3 and U6 at the designer's poses halves pico-ice's open items
(120 to 65, dense-qfn.md). Whether our objective scores those poses better
or worse than ours, by the trace's whole objective without halos
(`objective_bare` at `final`; `PCB_PLACER_TRACE`, a place check at seed 1,
16 seeds each, `experiments/objective-terms/terms.py`'s split):

| 16 seeds | total, median (min to max) | wire | crossings |
| --- | ---: | ---: | ---: |
| free | 3068 (2916 to 3362) | 1441 (1419 to 1461) | 532 |
| U3, U6 held at the designer's poses | 3350 (3248 to 3433) | 1582 (1565 to 1599) | 578 |

Every seed with the two held scores worse than the free median, and its
wire is longer than every free seed's: 10 % more wire and 9 % more
crossings for a placement that routes to half the open items. The search
is not what keeps the QFNs close together; the objective is, and it has no
term for what the designer's distance buys.

### Blocked exits over the sweep

`tools/census.py` over the nightly of 2026-11-29 (111 sweep boards, the
45 with row pads on a result; pico-ice is not among them). Row pads by
their way inward and outward, open over all:

| | blocked outward (another net's pad within 0.3 mm) | free outward |
| --- | ---: | ---: |
| no via site inward | 46 of 237 (19 %) | 60 of 2534 (2.4 %) |
| a via site inward | 167 of 1215 (14 %) | 223 of 11935 (1.9 %) |

Six boards have open pads at blocked exits of rows without a via site:
SmartSpin2k's panel (32), eurorack-pmod (5), Glasgow (4),
poly_corne_split42_right (3), OpenRX's panel (1), the laptop's keyboard
(1). A blocked exit goes with an open pad seven to eight times as often as
a free one, with or without a via site inward. This is a correlation (a
crowded place has both), which the screen below takes apart.

### The mechanism: walled pads in the escape demand

One mechanism, in the escape demand (so it holds where halos are dropped
for crowding, and nowhere as a hard rule that could leave a part without
a place). `escape::walled_pins`: a surface pad in a row no track passes
(a pad of its footprint beside it closer than a track and two clearances)
with no via site inward (less than a via and two clearances to the
footprint's next pad that way) is *walled*. A walled pad's exit lies on
its own side wherever its net goes, and its side's channel counts against
any part with pads standing there, also one without demand towards it or
without a counted net (the old rule: "a side facing a part without demand
towards it costs nothing"). Rules: the default class of the router's
configuration. A board without walled pads places as before, at the same
work. On pico-ice U6's 48 ring pads, RN1 and three small parts are
walled; U3 (1.4 mm inside its ring) is not.

Together with it the guard counts footprints (part B's count, commit
3bb795e4 again as 5dc3694b): the term acts on what made the demand lose
where the guard was miscounted.

### Screen

Full layouts, KiCad unconnected; "demand" is the base with `fixed_share`
0.9 (the demand on, no walled pads), "walled" the branch with the same
override (commit 3d344fad; on these two boards the override places as the
guard by footprints does):

| pico-ice, placer seed | base (guard) | demand | walled |
| ---: | ---: | ---: | ---: |
| 1 | 40 | 37 | 41 |
| 101 | 39 | 24 | 35 |
| 201 | 41 | 35 | 31 |
| pooled | 120 | 96 | 107 |

| SmartSpin2k's panel, placer seed | base (guard) | demand | walled |
| ---: | ---: | ---: | ---: |
| 1 | 51 | 65 | 2 |
| 101 | 40 | 66 | 27 |
| 201 | 24 | 46 | 46 |
| 301 | 37 | 73 | 19 |
| 401 | 90 | 89 | 33 |
| pooled | 242 | 339 | 127 |

No run was cut by the wall clock (work 1027 to 1314 s on pico-ice, 1210
to 1288 s on the panel).

- **The panel**: the walled rule turns the demand's loss (339) into half
  the base's count (127), better than the base at four seeds of five and
  worse at one (seed 201: 46 against the base's best draw, 24). Blocked
  pads of rows without a via site fall to 45 and 99 at seeds 1 and 101
  (base 171 and 90, demand 126 and 225), and none of them is open.
- **pico-ice**: the blocked pads of such rows fall from 17, 19, 18 (base)
  and 17, 17, 11 (demand) to 8, 4, 6, and the open items do not follow:
  107 against the plain demand's 96. The open pads move to the free pads
  of the same rows (36 of 150 open). On this board a blocked exit marks a
  crowded ring more than it causes an open pad; the room between the two
  QFNs (above) is what the objective does not see.

### Judge

The branch state judged: the room (A), walled pads and the guard by
footprints (commits 3d344fad, 3b75d074, 5dc3694b), against the base, both binaries side by
side, five boards on one thread each a side, placer seeds 1, 101, 201
(`tools/judge.sh`, `rows.py`; `judge/c4/`). No row was cut or ended in an
error. pico-ice with the guard's own count places and routes as in the
screen (41, 35, 31).

| | base | branch | |
| --- | ---: | ---: | --- |
| pico-ice, three seeds pooled | 120 | 107 | 40 to 41, 39 to 35, 41 to 31 |
| sweep subset (25), seed 1 | 775, 12 strict | 681, 12 strict | work 22132 to 23986 s |
| seed 101 | 682, 10 | 645, 10 | 23372 to 23881 s |
| seed 201 | 715, 11 | 683, 11 | 23312 to 22910 s |
| pooled | 2172, 33 strict, 30 pass | 2009, 33, 30 | work +2.9 % |
| short tier (12), seeds 1 / 101 / 201 | 2 / 3 / 4 unconnected, 10 / 10 / 8 strict | 3 / 6 / 2, 10 / 10 / 10 | |
| pooled | 9, 28 strict, 25 pass | 11, 30, 28 | work +4.6 % |

The boards that move at some seed (unconnected, base to branch, per
seed; a star is a strict pass):

| board | seed 1 | 101 | 201 |
| --- | ---: | ---: | ---: |
| SmartSpin2k_Panelized | 51 to 2 | 40 to 27 | 24 to 46 |
| Glasgow revC3 | 81 to 65 | 79 to 68 | 72 to 64 |
| OpenESC 4in1-mini | 98 to 86 | 72 to 63 | 118 to 88 |
| Business-Cards Batch_1 | 137 to 127 | 114 to 106 | 107 to 98 |
| OpenRX-panel-rev2 | 71 to 70 | 79 to 71 | 98 to 91 |
| eurorack-pmod | 18 to 5 | 16 to 17 | 6 to 3 |
| protoesp | 3 to 1 | 4 to 1 | 2 to 1 |
| OpenESC 4in1 | 81 to 82 | 54 to 68 | 77 to 83 |
| laptop power | 9 to 17 | 8 to 8 | 13 to 10 |
| WLED_Matrix (sweep's task) | 0* to 0* | 1 to 1 | 1 to 2 |
| WLED_Matrix (short tier's) | 2 to 3 | 2 to 3 | 1 to 2 |
| MIDAS-MK1.1 (short) | 0* to 0* | 1 to 3 | 1 to 0* |
| framework_mobo_lefthalf (short) | 0* to 0* | 0* to 0* | 2 to 0* |

Against the judge as it was set:

| condition | result |
| --- | --- |
| pico-ice pooled improves | yes, 120 to 107 (the plain demand alone: 96) |
| the sweep subset pooled is not worse beyond noise | better at each seed, 7.5 % pooled (the base's own seeds span 682 to 775); five boards better at all three seeds, the 4in1 worse at all three |
| SmartSpin2k is not worse at any seed | **no**: better at seeds 1 and 101 (and at 301 and 401 in the screen), worse at 201, where the base has its best draw of five (24 to 46); five seeds pooled 242 to 127 |
| the short tier equal | **not equal**: strict passes 28 to 30 and passes 25 to 28, unconnected 9 to 11; WLED_Matrix one item worse at every seed |
| fingerprints equal | yes: every fingerprint line of the four boards the same (below) |
| total work within 1 % | **no**: +2.9 % on the sweep, +4.6 % on the short tier. The placement's own work is within a few per cent (little_red_rover's seeds 111 to 113 s, BAGEL's 528 to 558 s); the rest is boards whose other placement needed the ladder's later rungs before it completed (little_red_rover 202 to 1096 s, BAGEL-MK1 333 to 966 s at seed 1, both complete on both sides). Budgets cap it; nothing ran over. |

**Verdict: merged by the coordinator's decision, with three of the
conditions as set missed.** Said plainly, the state fails (1) "SmartSpin2k
not worse at any seed" at seed 201 (24 to 46), (2) "the short tier equal"
(unconnected 9 to 11, WLED_Matrix one item worse at every seed; strict
passes 28 to 30) and (3) "total work within 1 %" (+2.9 % and +4.6 %). The
three commits were reverted for that (e52f6388) and restored (9dcbcba3)
when the coordinator judged the first condition too strict for one board
whose base seeds span 24 to 90, and the paired result the evidence that
counts: the sweep falls at each of three seeds (7.5 % pooled; 8.0 % with
each replicated panel counted per cell, 1487 to 1368), the strict passes
fall nowhere and rise on the short tier, the panel that sank the
footprint count is halved over five seeds, pico-ice gains (120 to 107).
The side finding stands beside it: on pico-ice the rule removes two
thirds of the blocked exits and the open pads move to the free pads of
the same rows, so there the plain demand alone was better (96).

**Where the work goes.** The placement's own work is within a few per
cent. The sweep's +1962 s over three seeds are boards whose other
placement did not complete at the first rung and climbed the ladder, or
completed sooner: at seed 1 little_red_rover 202 to 1096 s and BAGEL-MK1
333 to 966 s (both complete on both sides; together 1527 of that seed's
+1854 s), WLED_Matrix 838 to 1027 s, against SmartSpin2k 1427 to 1288 s.
On the short tier (+302 s) it is the same kind of row. Budgets cap every
board; none ran over and none was cut.

**The OpenESC 4in1** (worse at all three seeds: 81 to 82, 54 to 68, 77
to 83), from the stored runs only. Its one walled part is U15 (six
pads), and U15's open pads go from 2, 0, 2 to none; the open items are
on U4, U8 and U10 on both sides, at the same relaxation level (spacing
0.16 mm, tight bodies). What changes is the draw: another seed is kept
at seeds 1 and 101, the kept placement's wire is 22 and 25 % longer
there (710 to 867 mm, 652 to 814 mm) and the first route leaves more
terminals open (141 to 158, 87 to 133); at seed 201 the same seed is
kept, the wire is 3 % shorter and the count still rises by 6. The
board's base seeds span 54 to 81. So six walled pads re-draw this
board's placement towards longer wire at two seeds; the 4in1-mini, with
the same six-pad part, is re-drawn the other way at all three (98 to 86,
72 to 63, 118 to 88). Neither is the rule acting on its pads; no
mechanism follows from it.

**Held-out boards.** The repository's held-out set
(`benchmarks/expansion/holdout`, 56 boards) is route mode on the
designers' placements, which a placer change does not reach; there is no
held-out layout set. In its place the fingerprints tier was run for the
restored state: every fingerprint line of its four boards equals the
base's (`judge/final/fingerprints-off`, `judge/restored/fingerprints-on`).

What the judge leaves open on the lever itself:

- WLED_Matrix: one item worse at every seed in the short tier's task.
  Its walled pads are its USB socket's and its RGB LEDs' (four pads each).
- Walled pads are found by geometry alone, and wide default rules make
  many (a 0.8 mm via needs 1.2 mm inward): keyboard sockets and small LEDs
  count. Through-hole pads are left out.
- No held-out layout boards exist to count it on (above).

## Left

- `fit_halos`' raster (200 cells) understates the free area by up to a
  cell around each fixed body; the finer one would change halo fits.
- The room between two dense parts: the objective prefers our QFN poses
  to the designer's (above) and nothing prices what the distance buys.
  Followed up in [dense-spacing.md](dense-spacing.md): the stored data
  does not support a term for it (with the demand on the distance is
  there and the gain is not).
- The lattice chooser and the track pitch (dense-qfn.md).
- `experiments/keep-arrangement/judge.py` now has a last column that
  counts a replicated panel's items per cell; the plain columns still
  weigh SmartSpin2k's nine copies as nine boards.
