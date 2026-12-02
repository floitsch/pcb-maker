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
