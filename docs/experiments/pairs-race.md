# The pairs' race at the probes (2026-12-19)

Package `pairs-race`, on main 578ea339. Since
[pairs-first.md](pairs-first.md) route mode plans the recognised
differential pairs as coupled runs from the first round, but not on a
board whose ladder probes its rungs (four copper layers and 120
connections): its leader takes the rest of the budget, so nothing is left
to route the board without the pairs where their runs cost connections.
Those are the boards with the most pairs. Routing the pairs first on all
of them helped zpn_devboard, framework and reCamera and cost jetson 26
connections. This package lets the ladder's own probes decide.

Tools and outputs: `build/scratch/pairs-race/` (`scripts/route1.sh`,
`all.sh`, `table.py`, `boards.txt`; runs under `runs/<tag>/`).

## The mechanism

`Ladder::pairs_probe` (`board_router/ladder.rs`), route mode only, on a
board routed from nothing with a recognised pair, where the ladder probes:

- The rungs are probed as before and the leader is chosen as before (the
  fewest unfinished nets, the earlier rung at a tie, then the probe with
  lines at the pin rows where that leads).
- The leader's rung is then probed once more with the recognised pairs
  planned as coupled runs: the leader's own settings (its rung, its
  lines), the same search limit as every probe. It runs where its work
  fits a third of what is left under the bound (the rule of the probe with
  lines). Its work is charged on top of the probes' share.
- **The pairs lead where their probe leaves fewer nets unfinished than
  the leader's, or none.** A coupled run is a net of the route, so an
  unfinished run counts as an unfinished net does. A tie with nets
  unfinished goes to the rung without the pairs, as a tie between rungs
  goes to the earlier one. No board of the table has such a tie once
  katia is out (next but one point); the rule is the ladder's own.
- Where the pairs lead, the continuation and the rest of the ladder (seed
  rounds, other rungs, the narrow-signal step) plan them, and the report
  is the route's with the pairs. The ladder runs as any ladder does: the
  rule of the unprobed boards (end at a first attempt with an unconnected
  item, route the board again without pairs on what is left) is not
  applied. Tried first and removed: on zpn_devboard the first attempt
  leaves one unconnected item with the pairs and without; the second
  route, on 144 s, probed again, left 2 and the board ended with 1, where
  the ladder going on ends complete.
- Where they do not lead, the ladder is the one without them, less the
  probe's work; the pass after the route tries the pairs as before, and
  an incomplete board's `skipped` names the two counts.
- Where no coupled run is planned on the placement (no pair has two parts
  that hold its pads side by side, or the planner refuses the runs at the
  pads: katia's six) the board with the pairs is the leader's own board:
  no probe, no charge, the route as before. The first version probed it
  all the same: katia's two probes were the same probe (5 and 5), the tie
  went to the pairs, and the route with the settings of a board with
  pairs ended with 11 unconnected items against 6.

No setting was added. `PCB_LADDER_PAIR_RACE=take` is an experiment's hook
that continues the pairs' probe whatever it left (the `forced` column
below).

## Before and after

Route mode, `--strip`, the placements of the night of 2026-12-19
(`build/nightly/2026-12-19/sweep/<board>/layout/placed`), 400 s of ladder
budget, 2 threads, at most ten side by side, cold cache. Before is
`build/bin/pcb-maker-main-578ea339`; after is the branch. Unconnected is
KiCad's count on the board written; pairs are recognised / coupled /
partly coupled by the copper; the race is the nets the probe with the
pairs left unfinished against the leader's. `forced` is the board with
the pairs' probe continued although it lost.

| board | before: unconnected | pairs | work s | the race (pairs v leader) | after: unconnected | pairs | work s | board | forced: unconnected | pairs | work s |
| --- | ---: | --- | ---: | --- | ---: | --- | ---: | --- | ---: | --- | ---: |
| jetson-nano-baseboard | 3 | 76 / 4 / 6 | 481 | 157 v 19: without | 3 | 76 / 4 / 6 | 484 | the same bytes | | | |
| zpn_devboard | 0 | 12 / 3 / 3 | 436 | 0 v 0: pairs | 0 | 12 / 8 / 3 | 450 | | | | |
| framework_mobo_lefthalf | 0 | 11 / 1 / 1 | 268 | 9 v 2: without | 0 | 11 / 1 / 1 | 291 | the same bytes | 0 | 11 / 1 / 0 | 425 |
| reCamera S101 | 0 | 5 / 0 / 1 | 404 | 4 v 3: without | 0 | 5 / 0 / 1 | 393 | the same bytes | 0 | 5 / 3 / 0 | 341 |
| hackrf-one | 0 | 2 / 0 / 0 | 254 | 1 v 0: without | 0 | 2 / 0 / 0 | 310 | another | 0 | 2 / 2 / 0 | 305 |
| MIDAS-MK2.1 | 0 | 2 / 2 / 0 | 381 | 0 v 0: pairs | 0 | 2 / 2 / 0 | 201 | | | | |
| koeg-board-pcb | 0 | 2 / 0 / 0 | 241 | 2 v 0: without | 0 | 2 / 0 / 0 | 261 | the same bytes | 1 | 2 / 2 / 0 | 437 |
| katia | 6 | 6 / 0 / 0 | 482 | no run planned: no probe | 6 | 6 / 0 / 0 | 482 | the same bytes | | | |
| Quanta75 stamp (no probes) | 0 | 9 / 3 / 0 | 297 | - | 0 | 9 / 3 / 0 | 297 | the same bytes | | | |
| Quanta75 bare (no probes) | 13 | 10 / 1 / 1 | 607 | - | 13 | 10 / 1 / 1 | 607 | the same bytes | | | |
| DSP-ADAU1452 (no pair, probed) | 16 | - | 403 | - | 16 | - | 403 | the same bytes | | | |
| BAGEL-MK1 (no pair, probed) | 0 | - | 203 | - | 0 | - | 203 | the same bytes | | | |

The after column is the binary of 294b4be5 (every tie to the pairs, a
probe also where no run is planned); the later commits change the route
only where no run is planned and at a tie with nets unfinished, which
among these boards is katia. katia's row is the tip's (01cea3f2).

No board loses its completion and none has more unconnected items. Two
boards route with their pairs: zpn_devboard, 3 to 8 coupled pairs of 12,
and MIDAS-MK2.1, the same two pairs coupled in the route for 180 s less
work (before, the pass after the route routed the board a second time for
them). Five boards keep the route without the pairs after the race; four of
them end on the base's board byte for byte, hackrf on another complete
board (the probe's 50 s are missing from its leader). katia is not
raced and is the base's board. The two probed boards without
a pair and the two unprobed Quanta75 boards are the base's boards byte
for byte, for the same work.

zpn_devboard, plainly: its ladder with the pairs ended with one
unconnected item by KiCad (the first attempt 1, the narrow-signal step 2;
the base's narrow-signal step closes the base's one). The board written
is complete because the pairs' commit after the route closed it. So the
completion held, but not by the ladder.

## What the probe shows

The probe's count separates the clear cases and not the close ones:

- **jetson** 157 against 19: the board that lost 26 connections with the
  pairs routed first is told apart at the probe, for 50 s of work, and
  ends on the base's board.
- **framework** 9 against 2: forced, it completes with one pair coupled
  where the route without has one coupled and one partly, for 134 s more
  work. **koeg** 2 against 0: forced, it couples both pairs and leaves one
  unconnected item. The probe was right on both.
- **reCamera** 4 against 3 and **hackrf** 1 against 0: forced, both
  complete, with 3 of 5 and 2 of 2 pairs coupled (0 and 0 before). The
  probe refuses them by one net. A probe's count moves by more than that
  between rungs that end alike (hackrf's own rungs: 3 and 0), so one net
  is inside its noise; nothing in the probe tells these two from koeg,
  which is refused by two nets and rightly.
- **katia** has no run to race (above) and is routed as before.

So the race as it is never took a board that then lost connections, and
it leaves the pairs of two boards uncoupled that would have coupled. It
is not the case feared (a probe that looks fine and loses later) but the
opposite: the probe is too coarse to admit a close board. A margin of a
net or two would admit reCamera and hackrf and, at two, koeg's lost
connection; it would be a threshold read off these boards and is not in.

## What is left

- **The close boards.** What would tell reCamera and hackrf from koeg is
  the first attempt, not the probe: both routes continued to their first
  attempt and judged by KiCad, fewer unconnected first. That is two
  continuations out of one budget (the leader's takes a third of what is
  left, so it would fit on boards whose first attempt ends early, which
  these three are, and not on jetson, which the probe already settles).
  The ladder keeps one router alive besides the one that runs, so the
  memory rule is the probes'.
- **A ladder with the pairs that ends one item short** (zpn) has no way
  back: its seed rounds and steps vary the attempt with the pairs. The
  rung without them could be the next attempt there, from its probe's
  state, if its router were kept.
- **The probe's work on a board that keeps the route without** is 50 s of
  400 here (hackrf's board changes for it; framework and koeg take about
  20 s more, reCamera 11 s less, and end the same). A board without a planned run
  pays nothing.
- A layout's routes still do not plan pairs first, probed or not.
- jetson's pairs stay where they were: 4 coupled of 76.
