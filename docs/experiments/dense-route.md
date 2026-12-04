# Dense route: a placement the designer routed and we do not (2026-12-04)

greatscottgadgets/cynthion-hardware: 348 footprints, 6 layers, an ECP5 in
caBGA-256 at 0.8 mm (IC1, front), three QFN-24 PHYs, 56 x 56 mm, 253 parts
on the back. The designer's board is fully routed. Our router on the
designer's placement with all copper stripped left 36 of 337 connections
open by KiCad (`build/scratch/two-sided/route/designer`, main a66acf9a,
2026-12-03); 8 of them were four net-tie resistors
([net-ties.md](net-ties.md), fixed since), 28 are the router's.

Scripts: `experiments/dense-route/` (`diagnose.py` reads the designer's
board, our result and `board-router.json`; `queue_route.sh` routes the
stripped board; `plan_census.py` prints the grid arrays' fan-out plans of
a night's route tiers; `queue_judge.sh` is the judge). Outputs:
`build/scratch/dense-route/`.

## Where the 28 are

From the stored run (`diagnose-stored.txt`): 53 open pads on 34 nets by the
router's count.

| Group | Nets | Open pads | Reason the router gives | Where |
| --- | ---: | ---: | --- | --- |
| Signals with a ball on IC1 | 22 | 27 | `no_path_hard:board` | the pad listed is the far end (RN, R, QFN, J5); the net's ball is in ring 1 (5 pads), 2 (7), 3 (10), 4 (4), 5 (5), counted from the rim; every net's conflict (`repair.conflict_at`) is on F.Cu inside or on the rim of IC1's ball field, against another signal of the field in 20 of 22 |
| Supplies at IC1's balls | 3 | 9 | `lost:trouble_repair` 7, `no_path_hard:board` 2 | +1V1 (6 balls, rings 6 and 7), VCCRAM (2), GND (1) |
| Sense pads of the net-tie resistors | 8 | 16 | `no_access`, `net_not_routable` | R1, R2, R42, R59; fixed on main |

All ten hot spots are on F.Cu at IC1's rim. No open net is outside the
grid array's nets: every open net has a ball. The board is a BGA-escape
subject.

The rerun with main a2b191de (`build/scratch/dense-route/route/main`,
`main.diagnose.txt`; the net ties joined): 21 unconnected items by KiCad,
27 open pads on 21 nets, all `no_path_hard:board`, every net with a ball
on IC1 (outermost ball in ring 1: 11 pads, ring 2: 4, ring 3: 6, ring 4:
3, ring 5: 3); 329 vias, all the class's, 54 of them in IC1's field; the
kept rung again `pours=tracks`, 1199 s of work.

## The designer's escape against ours

IC1: 256 balls of 0.41 mm at 0.8 mm; by ring from the rim, signals 48, 37,
30, 23, 5 and supplies 9, 9, 11, 13, 21, 20, 12, 4.

| | Designer | Ours (stored run) |
| --- | --- | --- |
| Vias on the board | 651: 480 of 0.457/0.203, 109 of 0.41/0.15, 62 of 0.762/0.381 | 309, all 0.457/0.203 (the class's) |
| Vias in IC1's field | 105, all 0.41/0.15, all in a diagonal gap between balls (no via in a pad): 47 signal, 58 supply | 42, all 0.457/0.203: 30 signal, 12 supply |
| Ring 3 signals (30) leave by | a via beside the ball 21, a surface track 9 | via 8, surface 15, open 7 |
| Ring 4 signals (23) leave by | via 18, surface 5 | via 10, surface 9, open 4 |
| Ring 2 signals (37) leave by | surface 34, via 3 | surface 29, via 1, open 7 |
| Supply balls of rings 5 to 8 (57) | via beside the ball 49, surface 8 | via 10, surface track to a neighbour 47 |
| Track in the field, B.Cu, signal | 120 mm | 19 mm |
| Track in the field, inner layers | none | 118 mm on In1 to In4 |
| Signal track, whole board | F 1608, B 1438, In2 432, In3 6 mm | F 1275, B 950, In1 259, In2 169, In3 186, In4 100 mm |
| Supply track, whole board | F 288, B 218, In2 37 mm; 347 supply vias (GND 210, +3V3 72) | F 638, B 819, inner 157 mm (1166 mm at 0.25 mm); 79 supply vias (GND 28, +3V3 24) |
| Planes | In1 GND, In4 GND, In2 +3V3/+5V/GND with 432 mm of signals, In3 split among +1V1, +2V5, +5V, VCCRAM and three VBUS_IN; pours on F and B | GND on In1, +3V3 on In4 (automatic); the kept rung is `pours=tracks`; +1V1 and VCCRAM are tracks |

The project's rules: class Default 0.127 mm track, 0.127 mm clearance, via
0.457/0.203; minimum via 0.41 mm, minimum hole 0.15 mm, annulus 0.125 mm,
hole clearance 0.24 mm; predefined via sizes 0.41/0.15, 0.457/0.203,
0.762/0.381, 1.016/0.508.

The arithmetic of the field. A via in a diagonal gap is 0.566 mm from four
ball centres; the class's 0.457/0.203 keeps 0.132 mm from the balls
(0.127 asked) and its hole 0.259 mm (0.24 asked): it fits, at one lattice
node, so `bga_fanout` left all 139 inner balls to the search ("the
search's (its via fits a gap) 139"). Two such vias in neighbouring gaps
are 0.8 mm apart: 0.343 mm of copper gap where a 0.127 mm track with its
clearances asks 0.381 mm, and 0.235 mm from track to hole where 0.24 is
asked. So every class via under the array closes the channel beside it on
all six layers, the vias wall each other in, the inner rings go out on
F.Cu through the channels the second ring needs, and F.Cu at the rim is
where every open net conflicts. The designer's 0.41/0.15 leaves 0.39 mm of
copper gap and 0.2615 mm to the hole: one track between two vias on every
layer. The project's minimums are set to exactly that via.

## Causes ranked

| # | Cause | Open it accounts for | Evidence | State |
| --- | --- | --- | --- | --- |
| 1 | The via under the array: the class's size closes the channels between dog-bones on every layer; the designer takes the project's smaller predefined size for all 105 | the 22 signal nets (22 of the 28 items) | the table and the arithmetic above; our B.Cu signal track in the field is 19 mm against 120 | changed (below), judge queued |
| 2 | Supplies routed as surface tracks where the designer drops each pad to a plane: 1457 mm of 0.25 mm supply track on F and B against 506 mm, 79 supply vias against 347; +1V1 and VCCRAM have no pour (the designer splits In3 among five supplies) | the 3 supply nets at IC1's inner balls (about 6 items); and room on F and B in general, not attributable by net | the kept rung is `pours=tracks`; the `pours=connect` rungs ended at 46 and 47 items with a third of the work | not changed here; the dog-bones of cause 1 give the supply balls a via too |
| 3 | Via count half the designer's (309 against 651) | none of its own | it is causes 1 and 2 counted in vias: 42 against 105 in the field, 79 against 347 on supplies; signal vias outside the field are 200 against 257 | no change to the via cost |
| 4 | The work budget | to be read from the queued `main3x` run | the stored run stopped `stalled` after 59 iterations at 1098 of 1260 s; the negotiation did not end on its limit | one run queued |
| - | Automatic planes taking signal layers | none found | we route signals on all four inner layers (714 mm), the designer on one (432 mm); In1 carries 259 mm of signals through the GND plane (12 pieces) | - |
| - | Fan-out order by ring, via in pad | not the cause | the designer uses no via in a pad; his pattern is the plan's own (a via in the diagonal gap, rings 3 and deeper) | - |

## The change

`board_router/bga_fanout.rs` (`vias_leave_channel`): an array whose class
via fits the diagonal gap was left to the search. It still is, unless two
class vias one pitch apart leave no track of the net's class between them
(copper clearance or hole clearance) and one of the project's predefined
sizes within the board's via minimums both fits the gap and keeps that
channel: then the inner balls take the prepared dog-bones at the sizes
that keep it. No setting; a board without such an array lowers and routes
as before. On cynthion the plan becomes: IC1, 139 inner balls, 109 planned
at 0.41/0.15, 30 refused (balls of the centre rows F to P, no gap of theirs
keeps every clearance; they stay the search's).

Not changed: the placer's far-side rule (`far_side_balls`) still reads only
whether the class via fits, so a layout does not yet keep the back free
under such an array; the plan refuses a gap a back-side pad covers.

Boards of the nightly's route tiers whose plan the change alters:
`build/scratch/dense-route/plans.diff` (`touched.txt` for the designer
tier, `touched-expansion.txt`).

## Judge

Queued 2026-12-04 (`experiments/dense-route/queue_judge.sh`; results in
`build/scratch/dense-route/judge.md`, marker `judge.done`): cynthion on the
designer's placement with main a2b191de, with the change and with main at
three times the ladder budget (`route/table.md`, a diagnosis per run in
`route/<run>.diagnose.txt`); the fingerprints tier and the expansion tier,
main against the change; the designer tier on the touched boards at the
night's budget scale (0.542).
