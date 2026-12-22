# The pairs' pass on a complete layout (2026-12-22)

Package `pair-pass-layout`, on main ee92758e. A layout's differential
pairs come from the pass after its routes ([pairs-default.md](pairs-default.md)):
the complete board is routed again with the recognised pairs planned, and
that second route replaces it only where it is no worse. This package asked
what that judgement compared where it refused, and made the second route
follow route mode's rules ([pairs-first.md](pairs-first.md),
[pairs-race.md](pairs-race.md)).

Tools and outputs: `build/scratch/pair-pass-layout/` (`run.sh`,
`table.py`, `skews.py`, `skew.py`; runs under `runs/try2/` and
`runs/after/`). The base's runs are `build/scratch/pairs-layout/runs/before/`.

## Where a layout routes

(From the record of the branch `pairs-layout`, which is not merged.) A
layout has three kinds of route:

1. **The routes in place** (`board_layout/race.rs`, `moves.rs`,
   `polish.rs`): the placement race's probes, the first route of the
   placement kept, the move trials and the polish. They are one router's
   state carried on, and the board written is that state. They cannot plan
   the pairs first: that needs the board without the pairs as the
   fallback, and there is no point to restart from short of a second first
   route with its moves and polish. With `"diff_pairs": true` they plan
   the pairs without a fallback, and jetson's first route left 60 open
   against 2.
2. **The final ladder** (`board_layout/ladder.rs`), only where the board
   written has anything open. `pairs-layout` let it plan pairs first; of
   thirteen boards it ran on one with pairs, and its board was not kept.
3. **The pass after the routes** (`board_layout/pair_pass.rs`,
   `couple_pairs_after_route`). For a layout whose board is complete (nine
   of these ten boards with pairs) it is the pairs' only chance.

## What the judgement compared

The board routed again must pass, in this order: no more unconnected items
and no more errors of any type by KiCad; at least one pair coupled by the
pair router with 25 points more of its track side by side; no less side by
side over all pairs; and no coupled pair with its two nets' lengths further
apart than before and than 3.8 mm. The three refusals this package was
given:

- **MIDAS-MK2.1** (11.3 mm apart, 5.2 before) and **Quanta75 stamp**
  (5.8 against 1.7) failed the last test, on a number that is no skew.
  It was the difference of the nets' *whole track*, and `/D+` and `/USB3+`
  each reach two pads of a USB-C receptacle (A6 and B6) and one of a
  second part: the branch to the second row is in the sum. Measured from
  part to part, MIDAS' `/D+` and `/D-` run 17.70 and 13.38 mm on the board
  the layout had and 18.78 and 18.06 mm on the board refused: 4.3 mm apart
  before, **0.7 mm** after, inside USB's 1.1 mm.
- **0xCB-1337 v4.0** was refused rightly: no pair ran more side by side.

**The length pass would not have repaired either refusal.** It lengthens
only a pair whose nets each join the same two parts by two pads, and says
of all others that "their track lengths are no path lengths". No second
route of this set was refused for the skew of a pair it could lengthen, so
a judgement that anticipates it, or runs after it, has no case here and is
not in.

## What changed

- **The skew is judged from part to part** (`path_skew.rs`): the shortest
  way along each net's tracks between every two parts both nets join, the
  largest difference of the two. Where a way cannot be followed on both
  boards, or each net ends at a series part of its own, the whole track
  counts as before. The bound is unchanged, and so is the rule that KiCad
  may report nothing worse. The commit of single pairs uses the same
  measure.
- **The second route races** (`first_or_race`, shared with route mode).
  It plans the pairs as route mode does, and on a board whose ladder
  probes its rungs the leading rung is probed with and without the pairs.
  Where the pairs lose, the ladder ends there (`Ladder::pairs_lost`): the
  board without them is the board the layout has.
- **Stale length patterns do not block it** (`tuned`). A board with KiCad
  tuning patterns was never routed again, and nothing said so. On
  zpn_devboard, framework and reCamera those were the patterns of the
  designer's source, whose tracks a layout takes off: they name no track
  of the board. Only a pattern that tunes a track that is there keeps the
  board from being routed again now.

**Not taken: the early end on boards without probes.** Route mode ends the
route with the pairs at a first attempt with an unconnected item, to leave
its budget to the route without them. The pass has no such other route. With
the rule in, Quanta75 stamp's second route ended at a first attempt with
one item open and the board kept 2 coupled pairs; without it a later
attempt is complete, for the pairs in the table. (The same rule was tried
and removed in [pairs-budget.md](pairs-budget.md).)

No setting was added.

## Before and after

`layout-kicad-board` from the inputs of the night of 2026-12-19, 1500 s, 2
threads. Before is `build/bin/pcb-maker-main-16b17766`. Pairs are
recognised / coupled / partly coupled; work is the layout's work in all.
KiCad's unconnected items and errors by type are the same before and after
on every board. The race is the nets the probe with the pairs left
unfinished against the leader's.

| board | status | unconnected | pairs before | after | largest skew of a coupled pair (tolerance), after | work s before | after | second route, after |
| --- | --- | ---: | --- | --- | --- | ---: | ---: | --- |
| MIDAS-MK2.1 | complete | 0 | 2 / 1 / 0 | **2 / 2 / 0** | `/D+` 11.33 mm of whole track, 0.72 from part to part (1.1) | 644 | 481 | race 0 v 0, kept |
| Quanta75 stamp | incomplete | 0 | 9 / 2 / 0 | **9 / 6 / 0** | `USB1_D+` 3.16 mm, 5.90 before (1.1) | 729 | 505 | no probes, kept |
| Quanta75 bare | incomplete | 5 | 10 / 3 / 0 | 10 / 3 / 0 | `/USB2+` 1.78 mm (1.1) | 1412 | 1412 | none: items open |
| zpn_devboard | complete | 0 | 12 / 1 / 2 | 12 / 1 / 2 | `ESP_D+` 0.00 mm (1.1) | 917 | 908 | race 121 v 0: ended |
| framework_mobo_lefthalf | incomplete | 0 | 11 / 0 / 2 | 11 / 0 / 2 | - | 366 | 474 | race 9 v 2: ended |
| koeg-board-pcb | complete | 0 | 2 / 0 / 1 | 2 / 0 / 1 | - | 1045 | 874 | race 6 v 2: ended |
| jetson-nano-baseboard | incomplete | 0 | 76 / 4 / 11 | 76 / 4 / 11 | `/CSI/CSI_A_CLK_P` 0.08 mm (0.15) | 1269 | 1226 | race 201 v 79: ended |
| reCamera S101 v1.1 | complete | 0 | 5 / 1 / 0 | 5 / 1 / 0 | `CAM_RX0_CLKP` 0.08 mm (0.15) | 247 | 584 | race 0 v 0, refused: clearance 4 to 5, shorts 12 to 13 |
| 0xCB-1337 v4.0 | complete | 0 | 2 / 0 / 1 | 2 / 0 / 1 | - | 605 | 605 | no probes, refused: no pair gained |
| hackrf-one | complete | 0 | 2 / 0 / 1 | 2 / 0 / 1 | - | 887 | 887 | none: the pair fails at its pads |
| DSP-ADAU1452 (no pair) | incomplete | 15 | - | - | - | 1247 | 1247 | - |
| BAGEL-MK1 (no pair) | incomplete | 0 | - | - | - | 1422 | 1422 | - |
| bumwings_v001 (no pair) | complete | 0 | - | - | - | 261 | 261 | - |

Every board but two is the base's board byte for byte, the three without
pairs (DSP-ADAU1452, BAGEL-MK1, bumwings) among them.

The after column is the branch's binary (`runs/after/`) for MIDAS, both
Quanta75 boards, 0xCB and bumwings. The other eight ran on the build before
it (`runs/try2/`), which differs in the early end only (and in scratch
output): that rule cannot apply on a board that probes, and hackrf and the
boards without pairs have no second route. MIDAS, 0xCB, bumwings and
Quanta75 bare, run on both, are the same bytes on both.

Quanta75 stamp's refused board of the base run was not kept, so its
`/USB3+` was not measured from part to part. Its second route is also
another one now (a link in trouble goes in the route), so its gain is the
two changes' together; `/USB3+` itself ends single-ended. MIDAS' new
board has the refused one's 11.3 mm of whole track and is kept by the new
measure.

zpn_devboard, 8 coupled pairs in route mode on the nightly's placement, is
no miss of the pass: on *this* placement route mode's own race (base
binary, `--strip`, 400 s) leaves 86 nets unfinished with the pairs against
0, so route mode routes it without them too.

## What it costs

- Where the pairs lose the probes the second route is cheaper than the
  ladder it replaces (koeg 1045 to 874 s in all, jetson 1269 to 1226).
- framework and reCamera pay for a second route they did not have, since
  their stale patterns no longer block it: 108 s for lost probes, and 337 s
  on reCamera, where the pairs lead at the probes and KiCad then finds one
  clearance error and one short more than on the layout's board. The
  pass's bound (400 s, out of the layout's budget) is what holds that.

## What is left

- **The verdict still reports whole tracks.** `track_skew_mm`, the length
  pass's tolerance check and its `skew_note` count the branch: MIDAS' `/D+`
  is reported 11.3 mm apart and over its tolerance where its ways are
  0.7 mm apart, and Quanta75 stamp's `/USB4+` 0.0 mm where its ways are
  1.8 mm apart. `path_skew` could serve them; that changes the review and
  the next actions and was not done here.
- **The bound of 3.8 mm** is the review's old limit, not an interface's
  tolerance.
- **0xCB-1337 v4.0's ladder runs on for a starved thermal.** Its attempts
  are complete with the routed board's errors and one starved thermal more,
  which the steps after the ladder repair; so none counts as no worse
  (`pair_target`) and the pass spends its whole ladder, 367 s, as before.
- A probe refuses close boards ([pairs-race.md](pairs-race.md)); the pass
  inherits that.
- The change is in the pass route mode shares. Route mode was not measured.
