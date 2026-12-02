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

## Judge

Binaries: main `eb9abe28` and this branch with main merged. Layouts are
`layout-kicad-board` at the default 1500 s of work with `--placement-seed`
1, 101, 201. `measure.py` gives per run the chains between two parts:
their ends' distance (per chain the farthest two pads of the positive line
that are not its series parts'), their placed length (half perimeters of
their nets, the mean of the two lines), the series parts' distances, and
the reports' pair counts.

### The tester's board

Input: the tester's branch `pcb-maker-case` (c278373) of the public
repository, `board/fructus.kicad_sch` imported with main as the tester's
run 1 (`import-kicad-netlist ... --mechanical-from board/fructus.kicad_pcb
--footprints-from board/fructus.kicad_pcb --layers 4 --near-decoupling`;
the constraints come out as the tester's `run1/constraints.json`, the FPGA
not held), the tester's `run2/router.json` (the two pours, `diff_pairs`,
`diff_pair_give_up`), the default budget (the tester's run 2 had 3000 s
and the FPGA held). The four TMDS chains, summed:

| | seed 1 | seed 101 | seed 201 | tester's own board |
| --- | ---: | ---: | ---: | ---: |
| chains' ends apart, main (mm) | 77.0 | 97.6 | 72.7 | 37.8 |
| chains' ends apart, branch | 50.7 | 58.8 | 45.0 | |
| FPGA to socket, centres, main (mm) | 21.4 | 29.6 | 20.7 | 14.6 |
| FPGA to socket, centres, branch | 15.0 | 18.0 | 17.6 | |
| chains placed, main (mm) | 115.3 | 154.6 | 105.1 | 212.6 |
| chains placed, branch | 82.7 | 96.9 | 74.3 | |
| chains' track a line, main (mm) | 128.7 | 153.8 | 120.6 | 208.8 |
| chains' track a line, branch | 85.4 | 105.0 | 75.4 | |
| series parts apart, main (mm) | 2.8 to 16.8 | 2.8 to 8.6 | 3.6 to 17.7 | 2.7 to 8.6 |
| series parts apart, branch | 1.5 each | 1.5 each | 1.5 each | |
| series part to its nearer side, branch (mm) | 2.8 to 6.1 | 2.9 to 9.1 | 4.0 to 5.8 | |
| pairs found / coupled, main | 7 / 0 | 7 / 0 | 7 / 0 | |
| pairs found / coupled, branch | 11 / 2 | 11 / 1 | 11 / 2 | |
| TMDS links coupled of 8, branch | 0 | 0 | 0 | |
| unconnected, pairs requested, main | 3 | 10 | 3 | |
| unconnected, pairs requested, branch | 10 | 11 | 9 | |
| unconnected, defaults (no pairs), main | 3 | 12 | 3 | |
| unconnected, defaults, branch | 7 | 6 | 4 | |
| new DRC errors, all runs | 0 | 0 | 0 | |

(The tester's own board has its series resistors in a block 25 mm from
the FPGA, which is why its chains are long although its FPGA is beside
the socket.)

What it says:

- The placement does what was asked: the resistors of a pair are side by
  side at every seed, the FPGA ends 15 to 18 mm from the socket where
  main had 21 to 30 and the tester 14.6, the TMDS chains are a third
  shorter placed and routed. The rows end 3 to 9 mm from the FPGA, not at
  it.
- The placement alone costs no connection: with the defaults 18 open
  over the three seeds on main, 17 on the branch.
- **No TMDS pair couples, and asking for pairs now costs connections**
  (16 to 30 over the three seeds). On main the request was free because
  no pair had a link; on the branch ten links are planned and six or
  seven are given up in the negotiation ("no room", "no path"), one or
  two find no launch, and what they leave behind routes worse than
  nets that never were links. The pairs that couple are the amplifier's
  (through its ferrites, 3 to 31 mm). Between the socket and the FPGA
  sit the four rows, the VGA resistors and the decoupling on two signal
  layers; the pair's envelope (0.65 mm, the class's 0.2 mm tracks and
  0.25 mm gap, out of 0.5 mm pitch pins) does not get through. This is
  the router's known cost of coupling on a dense board
  ([pair-coupling.md](pair-coupling.md), "Should named pairs couple by
  default?"), now reached by this board too. Not fixed here.

### The trial boards, pairs requested

hdmi-mipi-bridge (`build/scratch/trial-1129/work`, `{"diff_pairs":
true}`; 20 pairs, no series parts: only the weight acts) and eis
(`build/scratch/trial-1130/t1b/work`, `cfg/router-diffpairs.json`; 12
pairs, 6 chains through series capacitors):

| | seed 1 | seed 101 | seed 201 |
| --- | ---: | ---: | ---: |
| eis: unconnected, main -> branch | 0 -> 0 | 0 -> 0 | 1 -> 0 |
| eis: pairs coupled of 12 | 0 -> 9 | 0 -> 10 | 0 -> 6 |
| eis: coupled share of the chains' track | 0 -> 0.61 | 0 -> 0.71 | 0 -> 0.48 |
| eis: series parts apart (mm) | 3.2 to 21.8 -> 1.0 | 2.5 to 28.1 -> 1.0 | 2.5 to 10.2 -> 1.0 |
| eis: chains placed (mm) | 400 -> 159 | 301 -> 226 | 211 -> 284 |
| hdmi: unconnected | 4 -> 1 | 1 -> 3 | 6 -> 3 |
| hdmi: pairs coupled / partly of 20 | 10 / 5 -> 10 / 6 | 9 / 7 -> 11 / 6 | 10 / 6 -> 11 / 7 |
| hdmi: links coupled of 26 | 16 -> 17 | 16 -> 18 | 17 -> 19 |
| hdmi: coupled share of the chains' track | 0.54 -> 0.67 | 0.45 -> 0.64 | 0.60 -> 0.62 |
| hdmi: chains placed (mm) | 523 -> 559 | 507 -> 413 | 384 -> 399 |
| new DRC errors, all runs | 0 | 0 | 0 |

On eis the rows are what the router needed: no pair coupled on main, six
to ten of twelve on the branch, the board complete at every seed.

### Every board: which place differently

The change acts in the lowering and says so (`placer: pairs kept short`,
`placer: pair rows`). Of the 25 boards of `sweep-subset.json` 14 have a
pair between two parts and 4 of those series parts in rows (power,
1337-v4.0, WLED_Matrix, OpenAirScope); the other 11 have neither line,
and place checks (`place-kicad-board`, one thread, main against the
branch) give the same placed board byte for byte on those tried
(ten of the eleven: Blue_Line, BAGEL-MK1, 4in1-mini, 4in1, MegaDrive,
eurorack-pmod, poly_kb_molecule_4x4, SNSP-CPU-01, mackerel-10-v1,
bumwings; SmartSpin2k_Panelized was not run to its end). Of the short tier's 12 boards five more are touched (MIDAS,
USB_Keypad, reCamera, USB_Cable_Tester, framework_mobo_lefthalf).
Layouts were run for the touched boards only.

### The sweep subset's 14 touched boards (pairs off, the defaults)

`experiments/keep-arrangement/judge.py`, KiCad's unconnected items and
strict passes, main -> branch:

| seed | boards | unconnected | strict passes | first routes' open terminals |
| --- | ---: | --- | --- | --- |
| 1 | 14 | 285 -> 258 | 8 -> 7 | 372 -> 253 |
| 101 | 14 | 260 -> 298 | 6 -> 6 | 277 -> 318 |
| pooled | | 545 -> 556 | 14 -> 13 | 649 -> 571 |

Seed 101 ran one board at a time in three parts (the seven failing
boards, then the passing ones; jiran-ble-lite's row, 0 -> 0, is from a
part that was stopped after it). Seed 201 was not run but for
RP2040_base (below). Main's spread over all 25 boards is 645 to 683 a
seed; the two seeds here differ by 27 and 38 in opposite directions.

Seed 101 per board: Batch_1 106 -> 114, glasgow 68 -> 71, OpenRX 71 ->
71, power 8 -> 4, RP2040_base 5 -> 36, protoesp 1 -> 1, WLED_Matrix 1 ->
1, the other seven 0 -> 0. RP2040_base carries the seed (no rows on it:
the weight alone); at seed 201, run alone on four threads, it went 1 -> 5:
worse at each of its three seeds (11 -> 48), the one board where the
weight costs connections every time. Its six pairs are 14 % shorter
placed at seed 1 (251 -> 216 mm); what they displace was not looked at.

Seed 1 per board: Batch_1 127 -> 111, glasgow 65 -> 52, OpenRX 70 -> 70,
power 17 -> 15, RP2040_base 5 -> 7, protoesp 1 -> 2, WLED_Matrix 0 -> 1
(its strict pass lost), the other seven 0 -> 0. The pairs between two
parts are 11 % shorter placed over the 14 boards (2144 -> 1905 mm), and
every row stands (the series parts 0.9 to 1.7 mm apart where main had 2.5
to 25.7).

### The short tier's five touched boards (one seed, a third of the budget)

| | main | branch |
| --- | ---: | ---: |
| unconnected | 0 | 1 |
| strict passes of 5 | 4 | 3 |

MIDAS-MK1.1 lost its pass with one connection open (the board the tier
keeps because it had connections open in every round); the other four
are as before.

### Sisu_SSE-9 in route mode (the designer tier's row)

The one harvested board whose rules turn the pairs on. Since the
pair-coupling merge its two USB pairs fell back ("its copper is 0.100 mm
from" the partner), and the uncoupled routes broke the board's own gap
rule. The cause is the second launch search of that merge (the run's
line beside the pads' middle, either net on either side): a stub the
link carries was checked against the other stub up to the stubs' ends
(`ends_offset` from the centreline), but the copper written goes on from
each end by a jog onto its track of the run (`offset`), 0.025 mm nearer
here, and a stub that passes the other net's end on its way came 0.100 mm
from that track where the rule's gap is 0.11 to 0.13. Launches from
between the pads never pass there. `stubs_clear_of_runs` (launch.rs)
checks each carried stub against the other net's jog and the start of its
run, so such a launch is not taken and the search goes on.

| designer tier, route mode, budget scale 0.545 | routed | KiCad unconnected | new DRC errors | USB pairs coupled |
| --- | ---: | ---: | --- | --- |
| before the merge (`2647b74a`, the coordinator's run) | 189 of 192 | 1 | skew 3 | both |
| main `eb9abe28` | 188 of 192 | 2 | gap out of range 5, uncoupled 1, skew 2 | neither |
| main with the launch check alone (branch `pair-placement-sisu-fix`) | 189 of 192 | 3 | none | both, and the RP2354's (74.0, 12.0 and 37.9 mm) |
| this branch | 189 of 192 | 4 | skew 2 | both (58.1 and 12.3 mm) |

On this branch Sisu also has five more pairs (its microphone and
earphone lines behind their series parts, 14 found against 9, 9 links
against 6); none of their three links couples, and `POWER/GAS_SENSE`
(6 mm coupled on main) is refused for its copper. One run each.

## Guards

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, `bash scripts/check.sh --fast` (exit 0, with the router's
  fingerprint test and the config reference) and `cargo test --release
  --test agent_walkthrough` (3 passed) on the branch.
- Fingerprints: no route of the fingerprint boards plans pairs, and
  nothing outside the pairs' plan changed in the router.

## Not verified, and what is open

- The subset has two seeds of its 14 touched boards (the machine was
  shared four ways); the brief asked for three. RP2040_base loses at
  each seed it ran.
- The short tier has one seed for its five touched boards.
- No TMDS pair of the tester's board couples; with pairs requested that
  board loses connections. The links' cost on a dense board is the open
  problem, in the router.
- The series parts are side by side but not at an end of their chain (3
  to 9 mm on the tester's board); the relation for it was not built.
- `stubs_clear_of_runs` has no unit test of its own (Sisu's route is its
  test); the crossed launch (`crossed_with`) was not given the same
  look.
- Derived pairs take their chain's named pair's width and gap; KiCad
  does not check them as pairs.
