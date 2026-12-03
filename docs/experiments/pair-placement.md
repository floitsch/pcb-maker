# Differential pairs in the placement (2026-12-01)

An outside tester laid out an FPGA board with HDMI at 250 MHz (four TMDS
pairs, each line FPGA -> series resistor -> socket) and reported three
things: the two resistors of a pair ended far apart (R69 and R70: 21 mm),
so the router had no two parts with the pair's pads side by side and every
pair fell back to two separate lines; nothing kept the FPGA near the
socket; and the nets on the FPGA's side of the resistors (`/tmds_d2_p`,
lower case) are no pair by KiCad's name rule at all.

## Census: what designers do

`experiments/pair-placement/census.py` over the 109 sweep boards, the
designers' boards against the layouts of the nightly of 2026-12-01
(`build/nightly/2026-12-01/sweep`). A *chain* is a pair by name continued
through two-pad parts on both lines, as `pair_chains.rs` finds it.

| | |
| --- | ---: |
| boards with a pair by name | 60 of 109 |
| pairs by name | 602 |
| of them between two parts (two parts or more carry both lines) | 527 |
| boards with series parts on a pair | 23 |
| chains with series parts / pairs of series parts | 67 / 80 |

How far apart the two series parts of a pair are (centre to centre):

| | 10 % | 25 % | median | 75 % | 90 % | within 3 mm | within 5 mm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| designers | 0.94 | 1.00 | 1.10 | 1.54 | 4.44 | 70 of 80 | 78 of 80 |
| main's layouts | 2.29 | 3.24 | 5.75 | 12.57 | 17.33 | 19 of 80 | 37 of 80 |

Designers put the two parts side by side nearly always; main does where
wire length happens to.

How far a series part is from the nearer of its two sides (the nearest
other pad of each of its two nets):

| | 10 % | 25 % | median | 75 % | 90 % | within 3 mm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| designers | 1.00 | 1.36 | 2.27 | 2.82 | 4.88 | 60 of 80 |
| main's layouts | 2.09 | 3.17 | 6.36 | 9.16 | 14.73 | 18 of 80 |

Designers put the series parts at one end of the chain.

How long the pairs between two parts are (the half perimeters of their
nets, per board ours over the designer's), against the board's other nets
with two or three pads:

| | pairs | other nets |
| --- | ---: | ---: |
| pooled over 56 boards, ours / designer's | 1.02 | 0.88 |
| per board, median of (pairs' ratio / other nets' ratio) | 1.10 | |
| boards where the pairs do worse than the other nets by 10 % / better | 28 / 14 | |

Main's placements are 12 % shorter than the designers' on ordinary small
nets and 2 % longer on pairs. Split by what the pair passes through
(527 pairs between two parts, ours over the designers' length pooled):

| | pairs | ours / designer's | median |
| --- | ---: | ---: | ---: |
| through series parts | 67 | 1.27 | 1.23 |
| without series parts | 460 | 0.95 | 1.00 |
| by the pads of the largest net: 2 / 3 / 4 and more | 396 / 49 / 82 | 0.97 / 1.13 / 1.05 | |

The pairs our objective leaves long are the ones through series parts
(1.27 against 0.88 for other nets: they need a factor of 0.7); pairs
without series parts are within a tenth of the other nets already, and
the pad count (a bus against a point-to-point pair) tells nothing. So the
weight is for the chains with series parts; the objective already has one
class of nets designers keep short (by name: switch nodes, feedback,
crystals) at 3.

## What changed

1. **One recognition of pairs with their series parts**
   (`crates/pcb-kicad-route/src/pair_chains.rs`): a pair by name, continued
   through a two-pad part on each line (one kind by the references'
   letters, the same pad on the pair, at most six pads on each net behind
   them, no net there paired by name with a third) to the nets behind
   them, and on. A stage behind series parts needs a part that carries
   both lines, or to lead on to such a stage (a status LED behind a
   resistor on each line of a USB pair is no pair).
2. **The router** (`diff_pairs/detect.rs`, `find_pairs`) takes the stages
   KiCad's name rule does not pair as pairs, with the width, gap and
   layers of their chain's named pair; they come after the named pairs.
3. **The placer's rows** (`board_placer/pair_rows.rs`) are made from the
   chains' series parts and `pair_rows` is on unless set to false. The
   switch that let it follow the router's `diff_pairs` is gone
   (`PAIR_ROWS_FOLLOW_DIFF_PAIRS`, `pair_rows_for`).
4. **The placer's weight** (`board_placer/lower/mod.rs`): the nets of a
   chain with series parts that joins parts count as the nets designers
   keep short (`KEEP_SHORT_WEIGHT`, 3). A first version weighed every
   pair between two parts; RP2040_base (no rows: its USB parts are fixed,
   only its two CAN buses move) lost connections at each of three seeds
   with it (11 -> 48 unconnected), the CAN nets no shorter (129 -> 44, 86
   -> 110, 69 -> 93 mm) and the opens on nets that have nothing to do with
   them: the weight moved the board without a gain to show for it, and the
   census has no gain to ask for there. At 3 the chains of the tester's
   board come to 0.63 to 0.72 of main's length, the census's factor. On the tester's board at placer seed 1 the
   four TMDS chains' ends were 77 mm apart in sum on main, 75 with the
   rows alone, 61 at a weight of 2 and 60 at 3 (the tester's own board:
   38): the weight moves the FPGA, the value hardly matters between 2
   and 3, so the existing class was taken and no number added.

Not built: a relation holding the series parts at one end of the chain.
The census says designers do it (60 of 80 within 3 mm of the nearer
side). On the tester's board the rows ended 3 to 5 mm from the FPGA
without it; a relation at the strength of the other automatic ones (50 mm
of wire a millimetre) around a fine-pitch part is the kind of term that
lost connections before (placer.md, "Tried and rejected", decoupling).

## Judge (2026-12-02, after the nightly, the machine otherwise idle)

Binaries: main `a66acf9a` (with the Sisu launch check, which went in
ahead) and this branch at b9d54b61 with that main merged. Layouts are
`layout-kicad-board` at the default 1500 s of work with `--placement-seed`
1, 101, 201. `measure.py` gives per run the chains between two parts:
their ends' distance, their placed length (half perimeters of their nets,
the mean of the two lines), the series parts' distances and the reports'
pair counts. An earlier judge on 2026-12-01 (main `eb9abe28`, the weight
on every pair between two parts, a loaded machine) is in this file's
history.

### The tester's board

Input: the tester's branch `pcb-maker-case` (c278373),
`board/fructus.kicad_sch` imported with main `a66acf9a` as the tester's
run 1 (`--mechanical-from` and `--footprints-from` the tester's board,
`--layers 4 --near-decoupling`; the FPGA not held), the tester's
`run2/router.json` (the two pours, `diff_pairs`, `diff_pair_give_up`), the
default budget. Main's import now sends no capacitor to the unfitted U5,
so three more go to the FPGA's own pins than on 2026-12-01. The four TMDS
chains, summed:

| | seed 1 | seed 101 | seed 201 | tester's own board |
| --- | ---: | ---: | ---: | ---: |
| FPGA to socket, centres, main (mm) | 25.0 | 25.5 | 24.2 | 14.6 |
| FPGA to socket, centres, branch | 26.7 | 20.9 | 19.5 | |
| chains' ends apart, main (mm) | 77.9 | 79.4 | 88.8 | 37.8 |
| chains' ends apart, branch | 73.2 | 73.2 | 67.4 | |
| chains placed, main (mm) | 149.7 | 145.4 | 119.5 | 212.6 |
| chains placed, branch | 97.8 | 178.8 | 86.0 | |
| chains' track a line, main (mm) | 152.4 | 159.4 | 122.1 | 208.8 |
| chains' track a line, branch | 112.5 | 241.3 | 123.4 | |
| series parts apart, main (mm) | 3.3 to 9.5 | 8.0 to 17.9 | 1.7 to 14.7 | 2.7 to 8.6 |
| series parts apart, branch | 1.5 each | 1.5 each | 1.5 each | |
| pairs found / coupled, main | 7 / 0 | 7 / 0 | 7 / 1 | |
| pairs found / coupled, branch | 11 / 2 | 11 / 3 | 11 / 2 | |
| TMDS links coupled of 8, branch | 0 | 2 (22.5 and 40.9 mm) | 1 (18.3 mm) | |
| unconnected, pairs requested, main | 2 | 2 | 8 | |
| unconnected, pairs requested, branch | 10 | 17 | 16 | |
| unconnected, defaults (no pairs), main | 2 | 2 | 9 | |
| unconnected, defaults, branch | 7 | 11 | 2 | |
| new DRC errors, all runs | 0 | 0 | 0 | |

What it says:

- The rows stand at every seed. That is the one criterion met.
- The FPGA is no longer brought beside the socket: 20 to 27 mm where main
  has 24 to 26 (15 to 18 on 2026-12-01 with the older import). With the
  capacitors main's import now ties to the FPGA's pins the weight of 3 on
  the chains does not move it, and at seed 101 the chains are longer than
  main's (two rows end beyond the FPGA).
- The placement alone costs connections here on this import: 13 open over
  the three seeds on main, 20 on the branch, in opposite directions by
  seed (2 -> 7, 2 -> 11, 9 -> 2).
- **Asking for pairs still costs connections**: 12 -> 43 over the three
  seeds, and above the branch's own defaults at each seed (10, 17, 16
  against 7, 11, 2). Taking a given-up link's copper off the board
  (below) did not change that. Six or seven of ten links are given up a
  run ("no path" 6, 1, 4; "no room" 1, 5, 2), one or two fall back for
  their copper or have no launch.

### A link given up takes its copper with it (854ae514)

A planned link puts copper on the board at each end: its lead in front of
the pads (copper of the link's net), the stubs it carries and the stubs'
ends (copper of the pair's nets), a crossover's tracks and vias. The
router's give-up rewrote the pair's nets back to their pads and left all
of it standing: the lead belongs to a net that routes no more, in front of
the very pads that now have to leave. `GiveUp::dropped_obstacles` names a
link's obstacles (`LinkPlan::obstacles`), `Router::release` takes them off
every layer and builds the maps again (`rebuild_on_board`, split off
`update`, charged to the work clock); such a link is not tried again in
the hard repair. A unit test shows a net walled in by its link's copper
route once the link is given up.

It is right and it was not the cost. What is left of a given-up link is
when its nets start: a link without a path goes after the first round,
one without room after eight to sixteen rounds counted from a price of
100 for sharing, and only then do its two nets enter a negotiation whose
other nets have settled around them. Nets that never were links negotiate
from the first round.

What fixing that would take (not started):

1. Decide before the negotiation which links stand. A link without a
   path is known after one round, cheaply; the links without room are the
   hard part. A probe (the first rounds at low price with every link, as
   the ladder's probes run already) would name the links in conflict
   beyond a bound; the real route then plans only the others, so that the
   rest are ordinary nets from the first round. Cost: one probe's work
   per attempt with pairs (not measured), and the
   plan must be redone without the dropped links (the launches of the
   kept ones stay).
2. Or restart the negotiation's prices when links go: the history and the
   price of sharing back to the first round's for the region around the
   released nets. Cheaper to build, but it disturbs nets that had
   settled, and whether it gives back the connections is not known.
3. Either way the test is the one above: on this board, pairs requested
   not above the defaults at each seed.

### The trial boards, pairs requested (main -> branch)

| | seed 1 | seed 101 | seed 201 |
| --- | ---: | ---: | ---: |
| eis: unconnected | 0 -> 0 | 4 -> 0 | 2 -> 0 |
| eis: pairs coupled of 12 | 4 -> 8 | 0 -> 10 | 0 -> 6 |
| eis: coupled share of the chains' track | 0.35 -> 0.50 | 0 -> 0.74 | 0 -> 0.29 |
| eis: series parts apart (mm) | 1.9 to 7.6 -> 1.0 | 3.4 to 9.5 -> 1.0 | 3.4 to 10.8 -> 1.0 |
| eis: chains placed (mm) | 300 -> 179 | 181 -> 220 | 338 -> 256 |
| hdmi: unconnected | 1 -> 0 | 6 -> 6 | 1 -> 1 |
| hdmi: pairs coupled / partly of 20 | 10 / 5 -> 9 / 7 | 7 / 6 -> 11 / 5 | 11 / 7 -> 11 / 7 |
| hdmi: links coupled of 26 | 16 -> 17 | 13 -> 17 | 19 -> 19 |
| hdmi: coupled share of the chains' track | 0.54 -> 0.63 | 0.47 -> 0.59 | 0.68 -> 0.68 |
| new DRC errors, all runs | 0 | 0 | 0 |

eis is where the rows pay: complete at every seed with six to ten of
twelve pairs coupled, where main leaves 6 connections open and couples
4 pairs once. hdmi-mipi-bridge has no series parts and no weight now; its
seed 201 is the same board on both sides, and seeds 1 and 101 differ as
this board's runs do with the machine's load
([pair-coupling.md](pair-coupling.md), "The tiers").

### The sweep subset's 14 boards (pairs off, the defaults)

All 14 boards that had a pair between two parts, three seeds, both sides
fresh (`experiments/keep-arrangement/judge.py`), main -> branch:

| seed | unconnected | strict passes | first routes' open terminals |
| --- | --- | --- | --- |
| 1 | 294 -> 284 | 8 -> 7 | 387 -> 373 |
| 101 | 291 -> 291 | 6 -> 6 | 301 -> 297 |
| 201 | 282 -> 289 | 8 -> 7 | 428 -> 433 |
| pooled | 867 -> 864 | 22 -> 20 | 1116 -> 1103 |

Eleven boards have the same count at every seed (RP2040_base 5, 5, 1 on
both sides, Batch_1, glasgow, OpenRX, protoesp and six passing ones:
without a chain with series parts free to move a board gets no weight
and no row; that they place byte for byte as main does was not checked
again with this binary). The boards with rows:

| board | seed 1 | seed 101 | seed 201 | strict passes |
| --- | --- | --- | --- | --- |
| laptop power | 17 -> 6 | 8 -> 8 | 10 -> 16 | 0 -> 0 |
| WLED_Matrix | 0 -> 1 | 1 -> 1 | 0 -> 0 | 2 -> 1 |
| OpenAirScope | 0 -> 0 | 0 -> 0 | 0 -> 1 | 3 -> 2 |
| 1337-v4.0 | 0 -> 0 | 0 -> 0 | 0 -> 0 | 3 -> 3 |

Two strict passes lost, one connection each, on two of the four boards
with rows; none gained.

### The short tier's five touched boards (three seeds, a third of the budget)

| seed | unconnected | strict passes |
| --- | --- | --- |
| 1 | 0 -> 0 | 4 -> 4 |
| 101 | 4 -> 5 | 3 -> 3 |
| 201 | 0 -> 0 | 4 -> 4 |
| pooled | 4 -> 5 | 11 -> 11 |

(framework_mobo_lefthalf 1 -> 2 at seed 101; the rest the same.)

### Sisu_SSE-9 in route mode (the designer tier's row)

| designer tier, route mode, budget scale 0.545 | routed | KiCad unconnected | new DRC errors | links coupled |
| --- | ---: | ---: | --- | --- |
| main `a66acf9a` | 189 of 192 | 3 | none | 3 of 6 (74.0, 37.9, 12.0 mm) |
| this branch | 189 of 192 | 4 | skew 2 | 3 of 9 (58.1, 32.1, 12.3 mm) |

The same three USB links couple. The branch finds five more pairs behind
the microphone's and earphone's series parts (14 against 9); none of
their three links couples, and the board ends with one more connection
open and two skew findings on the RP2354's USB pair. One run each. The
cause of the regression main had (the launch check,
`stubs_clear_of_runs`) is described in router.md, "Pair points and
links".

### Fingerprints

The nightly's stage (Castor, k30-SBC, jetson, Sisu in route mode from
`build/github-layout-v16`, scale 0.25, `PCB_ROUTER_FINGERPRINT=1`), main
against the branch: every fingerprint line of the four boards is the same
(8, 7, 7 and 30 lines; none of the four plans pairs there).

## Guards

On the branch's head with main `7ed0485b` merged: `cargo fmt --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `bash
scripts/check.sh --fast` (exit 0) and `cargo test --release --test
agent_walkthrough` (3 passed).

## Against the merge rule

| criterion | result |
| --- | --- |
| tester's board: chains clearly shorter at each seed | no: shorter at two seeds, longer at one |
| tester's board: series parts side by side at each seed | yes |
| tester's board: more pairs coupled | 1 -> 7 pairs over the seeds, 3 TMDS links of 24 |
| tester's board: completion not worse | no: 12 -> 43 with pairs requested, 13 -> 20 with the defaults |
| trial boards not worse | yes; eis much better |
| subset pooled not worse beyond the seed spread | yes (867 -> 864) |
| subset strict not lower by more than one | no: 22 -> 20 |
| boards without pairs identical | yes (place checks on 2026-12-01; 11 of the 14 judged boards the same count at every seed; fingerprints) |
| Sisu not worse | no: one more connection open, two skew findings |

Not ready to merge. What holds by itself: the rows (the census, eis) and
the give-up's copper. What does not: the weight (it no longer moves the
tester's FPGA and its chains are not reliably shorter), the pairs behind
series parts in the router where the links do not couple (Sisu), and the
cost of requested pairs on a dense board.

## Not verified, and what is open

- Whether the two strict passes lost on WLED_Matrix and OpenAirScope are
  the rows' doing or the seeds': each is one connection on one seed, and
  no board gained one.
- Rows without the weight, and the recognition in the placer without the
  router's derived pairs, were not run apart.
- The series parts are side by side but not at an end of their chain; the
  relation for it stays out.
- `stubs_clear_of_runs` has no unit test of its own; the crossed launch
  (`crossed_with`) was not given the same look.
- Derived pairs take their chain's named pair's width and gap; KiCad
  does not check them as pairs.

## Second package, `pair-links` (2026-12-02 and 03)

Branch `pair-links` (on top of `pair-placement`). Binaries: main `a66acf9a`,
the branch at cdbcadde (`pm-p2`: rows on by default, no weight, the link
probe). Outputs: `build/scratch/pair-links/`.

### What changed

1. **The weight is gone** (51c0b279): the chains' nets weigh as any net.
2. **The link probe** (69b9ad77, 71e0b406; docs/router.md, "Giving up on a
   link"): the first rounds of a fresh router's negotiation with links
   give links up by the give-up's rule whatever `diff_pair_give_up` says;
   where links went after the first round the router goes back to a copy
   of itself from before the negotiation, gives them up there and
   negotiates from round one. A unit test shows that route equal, segment
   for segment, to a fresh router's without the link. Its work stays on
   the clock (`diff_pairs.link_probe_seconds`: 16 to 51 s where it ran).
3. **A verdict line** (cdbcadde, `verdict/long_chains.rs`): a pair through
   series parts whose two ends are farther apart than the two parts' half
   sizes together is named with its length and the `near` entry for its
   two parts. On the tester's board: `/HDMI_D2_P and /HDMI_D2_N are
   24.0 mm from J6 to U1 through R69 and R70`.
4. **Rows follow requested pairs** (8bfa63fc): `pair_rows` unset is on
   where the router's `diff_pairs` is on, off otherwise. Measured with
   rows always on (below): the subset lost two strict passes on one board.

### The tester's board

Layouts (unconnected items, placer seeds 1 / 101 / 201; one run each):

| | 1 | 101 | 201 |
| --- | ---: | ---: | ---: |
| main, defaults | 14 | 10 | 9 |
| main, pairs requested | 2 | 2 | 12 |
| branch, defaults (rows on) | 2 | 1 | 12 |
| branch, pairs requested | 16 | 7 | 9 |
| branch, pairs: links coupled of 10 or 11 | 1 | 2 | 4 |
| branch, pairs: TMDS pairs with coupled track, of 8 | 1 | 1 | 3 |

Main's defaults were 2 / 2 / 9 the night before with the same binary and
inputs: a layout of this board is not repeatable to ten connections, so
no row of this table is evidence by itself. Route mode on a fixed
placement is repeatable (six runs each: the same count but for one or
two connections), so the cost of pairs was measured there, on the three
placements of the branch's default layouts, the same router settings
with and without `diff_pairs`:

| route mode, placement of seed | 1 | 101 | 201 |
| --- | ---: | ---: | ---: |
| defaults (six runs) | 2 to 3 | 1 | 10 to 12 |
| main, pairs requested (7 pairs found) | 2 | 0 | 12 |
| branch before the probe, pairs requested (11 found) | 12 | 1 | 18 |
| branch with the probe, pairs requested (six runs) | 6 | 3 to 4 | 13 to 19 |
| links coupled: main / branch with the probe | 1 / 2 | 3 / 4 | 5 / 3 |
| links given up, branch with the probe (no path + no room) | 6 | 4 | 6 |
| probe's work where the route started again (s) | 25 | 27 | none: all six went in round one |

Requested pairs cost nothing on main there and still cost 3 to 7
connections a placement on the branch. The probe is not what decides it:
on the third placement no link went after the first round, so nothing
started again, and the count is 13 to 19 against main's 12. An experiment
that starts the route again after first-round releases too gave 24 and
18 on the first and third placement: when the pairs' nets enter is not
the cost. What differs from main is the plan itself: the four pairs
behind the series resistors at the FPGA (`tmds_*`), whose links have no
path in most runs (the envelope does not leave the balls) and whose
launches stand beside the named pairs' at the resistors. Not diagnosed
further.

### The trial boards, pairs requested, layouts (main -> branch)

| | seed 1 | seed 101 | seed 201 |
| --- | ---: | ---: | ---: |
| eis: unconnected | 0 -> 0 | 0 -> 1 | 0 -> 0 |
| eis: pairs coupled of 12 | 4 -> 10 | 0 -> 6 | 0 -> 5 |
| eis: links given up / probe's work (s) | 1 / 0 | 2 / 21 | 3 / 20 |
| hdmi: unconnected | 0 -> 0 | 2 -> 0 | 1 -> 1 |
| hdmi: pairs coupled / partly of 20 | 9 / 7 -> 9 / 7 | 10 / 5 -> 10 / 5 | 11 / 7 -> 10 / 7 |
| hdmi: links coupled of 26 | 17 -> 17 | 15 -> 15 | 19 -> 17 |
| new DRC errors, all runs | 0 | 0 | 0 |

(Main's eis was 0 / 4 / 2 unconnected in the judge before: these layouts
repeat no better than the tester's.)

### Sisu_SSE-9, route mode (twice each, the same result both times)

| | routed | KiCad unconnected | new DRC errors | links coupled |
| --- | ---: | ---: | --- | --- |
| main | 189 of 192 | 3 | none | 3 of 6 |
| branch | 190 of 192 | 2 | skew_out_of_range 2 | 3 of 9 |

The two skew findings are not on a pair behind series parts. The board's
rule `USB 90 ohm differential geometry on L2 and L5` holds on In1.Cu and
In4.Cu only and its `skew` has no `within_diff_pairs`, so KiCad compares
every USB net on those layers with the longest. Main's route runs the
USB pairs on F.Cu and B.Cu (no track of theirs on the rule's layers, all
lengths 0, nothing to check); the branch's route runs MODEM_USB (53.5 mm)
and RP_USB (28 mm) on In4.Cu, where the rule wants them, each pair within
0.2 mm of itself, and KiCad reports RP_USB 18 mm short of MODEM_USB. Any
route that puts two USB pairs on the rule's layers gets it; the meanders
after the route do not close 18 mm on a coupled pair. The pairs behind
series parts change the route, not the rule: they take no width, gap,
length or skew rule unless named (`with_pairs` reads rules by net name).

### Pairs forced on (`PCB_ROUTER_DIFF_PAIRS=1`)

| | off | main, on | branch, on |
| --- | ---: | ---: | ---: |
| expansion, unconnected (46 boards) | 569 | 649 | 656 |
| expansion, passes / strict | 27 / 28 | 26 / 27 | 26 / 27 |
| fingerprints, unconnected (jetson alone) | 20 (13) | 49 (44) | 72 (66) |
| short (layouts), unconnected / strict passes | 2 / 10 (main 3 / 10) | not run | 3 / 8 |

Forced on is still worse than off on every tier, and the branch is not
better than main with them on (jetson: 5 links went in round one, none
later, 66 against 44). Pairs cannot become the default on this evidence.

### Defaults

- Fingerprints tier (pairs off): every fingerprint line of the four
  boards the same on main and the branch; expansion off 569 on both.
- The 14 subset boards, three seeds, rows on by default (main -> branch):
  unconnected 867 -> 872, strict 22 -> 20. Twelve boards the same count
  at every seed; WLED_Matrix 0 / 1 / 0 -> 2 / 1 / 2 (both strict passes
  lost there, at LDO1, not on its pair), laptop power 17 / 8 / 10 ->
  16 / 10 / 10. Main's counts are the earlier judge's to the item: these
  runs repeat.
- The short tier's five touched boards, three seeds: 4 -> 4 unconnected,
  11 -> 11 strict.
- Place checks (rows on by default): the ten subset boards without rows
  place byte for byte as main does.

With 8bfa63fc the rows are off without requested pairs, so the defaults
are main's; the place checks for it are in
`build/scratch/pair-links/final-tables.txt`.

## Third package, `pair-split` (2026-12-03)

Two branches from `pair-links` (7ee349f2), judged apart
(`build/scratch/pair-split/judge.sh`, tables in `judge-tables.txt` there;
not finished when this was written):

- `pair-split-a`: the pairs behind series parts stay in the router, their
  links are only tried (below).
- `pair-split-b`: the router plans named pairs only (`find_pairs`); the
  chains stay for the placer's rows and the verdict's line.

### What the derived links cost on the first placement

Route mode on the placement of seed 1, the runs of the second package
(`build/scratch/pair-links/route`, six runs each, the same nets open in
every run):

| | open | which |
| --- | ---: | --- |
| defaults | 2 | `i2c_scl`, `tmds_clk_p` |
| main, pairs requested | 2 | `AMP_OUTN`, `tmds_d0_n` |
| `pair-links`, pairs requested | 6 | `tmds_d0_p`, `tmds_d0_n`, `spi_cs0_n`, `blue1`, `hsync_n`, `din` |

All six are pads of the FPGA (a QFN at 0.5 mm). The four derived links
there:

- `tmds_clk` and `tmds_d1` have no path and go after the first round, as
  the probe intends.
- `tmds_d0` has a path and no room. It held pads 31 and 32 until the rule
  let it go (round 22), in the probe or after it; in the selected attempt
  its two nets have no copper at all, and the 0.4 mm `+3V3` track and a
  `+1V2` via stand where they would leave the pads (the fallback finds
  them walled: `no_path_static`, blocked by pads 30 to 33 and that
  copper). Two of the four connections lost.
- `tmds_d2` couples, and that is the other cost. Its pads are 36 and 37,
  the last of the right row and the first of the top row: no two pads
  side by side. The link runs 73 mm coupled for 34 mm between its ends
  (the default routes the two nets in 48 and 52 mm): from R69 and R70 to
  the socket J6 (a pair via at 129.7, 104.4, the corridor of
  `HDMI_D2`, which main couples there in 20 mm and the branch does not),
  along y = 104.5 and back down into the FPGA's corner over F.Cu at
  148.5 to 149, 117 to 119, where the default takes `spi_cs0_n` out of
  pad 38. The stub of `tmds_d2_n` from pad 37 takes three vias over
  B.Cu and In2.Cu above the top row (skew 18.5 mm), beside the vias of
  `blue1` and `blue2`.

So nothing is left behind by a link that went (the give-up's copper does
go); the cost is what a derived link does while it stands: it keeps
fine-pitch pads for the rounds the rule gives it, and where it wins it
wins by a detour through room the named pair and the FPGA's other pins
needed. On the second placement the same pattern: `tmds_d2` couples
5.9 mm with 17.9 mm of skew and `HDMI_D2` (34 mm coupled on main) falls
back. On the third no derived link stands at the end and the count
moves within that placement's spread (13 to 19 against 10 to 12).

Not the placement's doing alone: the rows are 12 to 34 mm from the FPGA
on that placement and nothing leads straight in, but the nets route
without the links.

### `pair-split-a`: links only tried

A link of a pair behind series parts (`Pair::chained`,
`GiveUp::tentative`) gets no rounds to fight in the link probe: the first
round at the rule's price (round 15) that leaves it unsettled gives it
up, and the route starts again without it, its nets ordinary nets from
round one. A link settled in that round stands as any link. A unit test
(`a_link_only_tried_goes_with_the_first_round_that_leaves_it_unsettled`)
shows it. On the first placement with a link trace (a short budget, cut
off by the wall clock, so no count): `tmds_d0` and `tmds_d2` both go
after round 15 where `pair-links` lets `tmds_d0` go after round 22 and
keeps `tmds_d2`; the probe gives up seven links and the route starts
again (23 s of work).

### `pair-split-b`: named pairs only

`find_pairs` returns the pairs KiCad's name rule gives; the loop over the
chains, `board_chains` and the `continues ... through its series parts`
source are gone, and the unit test asserts that the nets behind the
series parts are no pair. `pair_chains.rs`, the rows and the verdict's
line are untouched.

### The rule the judge is read by

A branch merges if requesting pairs costs nothing against the defaults on
the tester's three placements (within the two runs' spread), the trial
boards and Sisu are not worse than main, and the defaults are main's
(the place checks identical).
