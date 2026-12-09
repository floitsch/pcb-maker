# Sides chosen by the tool

Builds on the diagnosis `docs/experiments/two-sided.md` (branch
`two-sided`): the placer never chose a side; `allow_back` moved the
permitted parts largest first, read no net and stopped when the front
reached 70 %.

Scripts: `experiments/side-assign/` (`judge.sh`, `table.py`,
`make_tasks.py`, `free-sides.json`, `prepare_task.py`, `measure.py`,
`least-move.patch`). Outputs: `build/scratch/side-assign` (first judge),
`side-assign-2` (second), `side-assign-3` (third, with `census.py` for
the table below).

## What the tool does

`place/side_assign.rs`, described in `docs/placer.md`, "Sides chosen by
the tool". No setting.

- **When.** The room says the front lacks area for its parts
  (`room.utilization` over `room.target_utilization`, 0.7) and no free
  surface-mount part is on the back. The choice has no level of its own.
- **Who.** Free front-side surface-mount parts; connectors, switches and
  ICs of 32 pads and more stay (`placer.allow_back` names other
  candidates).
- **How much.** Both sides end equally full, the pins of the front's
  through-hole parts counted as the back's.
- **Which.** A two-way partition by the netlist that leaves the fewest
  small nets with pads on both sides.
- **Said.** One `next:` line and `sides` in `board-placer.json`, also
  when a side is over the target and no part moved.

An outline the tool sizes is sized for one side and stays one-sided (the
front is under the target there). A smaller outline for a board on two
sides is another package's question.

## What the second judge showed (the level at 0.65)

The second judge ran the mechanism with its own level, 0.65, chosen so
that cynthion from the schematic (68 %) would use both sides. Per board,
from its stored runs (`build/scratch/side-assign-2/judge`, main 71cba8fa,
three placer seeds; `census.py`): what the choice saw, what it did and
KiCad's unconnected items, main to branch, summed over the seeds (nets
on both sides here as `measure.py` counts them on the seed-1 board).

| Set | Board | Layers | Front before | SMD moved | Front / back after (+ pins) | Nets on both sides, of all | main | branch | Sum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| free | vaio_re | 4 | 72 % | 178 of 283 | 36 / 37 % | 43 of 272 | 81 / 17 / 64 | 2 / 1 / 1 | 162 to 4 |
| free | ecad-viewer video | 4 | 70 % | 126 of 144 | 57 / 11 % (+17) | 113 of 371 | 6 / 0 / 129 | 0 / 0 / 1 | 135 to 1 |
| free | eurorack-pmod | 6 | 99 % | 87 of 140 | 37 / 34 % | 19 of 133 | 21 / 5 / 15 | 0 / 0 / 1 | 41 to 1 |
| free | OpenFC | 6 | 73 % | 75 of 162 | 44 / 41 % | 37 of 82 | 16 / 6 / 13 | 0 / 0 / 0 | 35 to 0 |
| free | pico-ice | 4 | 118 % | 24 of 83 | 86 / 25 % | 32 of 95 | 32 / 32 / 41 | 30 / 17 / 32 | 105 to 79 |
| free | SUMEC | 4 | 82 % | 60 of 83 | 48 / 37 % | 27 of 71 | 9 / 7 / 7 | 5 / 4 / 5 | 23 to 14 |
| free | 4in1-mini | 6 | 170 % | 73 of 190 | 90 / 82 % | 14 of 152 | no placement | 127 / 107 / 104 | none to 338 |
| free | 4in1 | 6 | 177 % | 112 of 221 | 86 / 83 % | 7 of 152 | no placement | 135 / 111 / 131 | none to 377 |
| free | MIDAS-MK2.1 | 4 | 86 % | 118 of 198 | 43 / 36 % (+4) | 39 of 154 | 0 / 0 / 0 | 0 / 0 / 0 | 0 to 0, work 839 to 371 s |
| free | glasgow revC3 | 4 | 80 % | 184 of 239 | 45 / 34 % (+9) | 45 of 227 | 98 / 96 / 80 | 98 / 93 / 112 | 274 to 303 |
| free | cynthion, 56 x 56 | 6 | 121 % | 245 of 328 | 50 / 44 % | 95 of 337 | 112 / 76 / 114 | 125 / 138 / 100 | 302 to 363 |
| from schematic | eis, 75.5 x 50.5 | 4 | 68 % | 92 of 103 | 52 / 15 % (+10) | 51 of 138 | 0 / 0 / 0 | 8 / 10 / 3 | 0 to 21 |
| from schematic | cynthion, 92.5 x 61.5 | 6 | 68 % | 274 of 328 | 41 / 27 % (+7) | 198 of 337 | 4 | 67 | 4 to 67 |
| from schematic | kit-dev-coldfire | 4 | 68 % | 117 of 119 | 53 / 14 % (+18) | 33 of 209 | 0 / 0 / 0 | 0 / 0 / 0 | 0 to 0 |
| designer's sides | USB_Keypad | | 69 % | 66 | | | place check only: the board differs from main's | | |

No part moved, the boards equal main's: jetson-nano-baseboard (57 %),
Sisu (63 %), poly_kb_molecule (a panel, no candidate) and the other
twelve from-schematic projects (36 to 64 %).

What separates the boards:

- **The front's fill, at the room's own target.** Every board the choice
  helped has its front at 70 % and more, with the designer's outline;
  the two clear losses and the one unexpected difference are the boards
  between 65 and 70 %: two outlines the tool had sized for one side (main
  completes eis on it at every seed and leaves 4 open on cynthion) and
  USB_Keypad. There is no further step higher up: the largest gains are
  at 70 to 73 % (vaio_re, video, OpenFC), so a level of 85 % would give
  them away.
- **Not the share of parts moved** (75 to 89 % on the losses, 46 to 88 %
  on the gains; video gains most with 88 % moved) **and not the nets on
  both sides** (20 to 59 % of the nets on the losses, 14 to 45 % on the
  gains).
- **Glasgow and cynthion on the designer's outline** are within their
  seeds' spread (main 91 +- 10 against 101 +- 10 and 101 +- 21 against
  121 +- 19 over three seeds). No choice of sides completes either; with
  the designer's own sides glasgow has 65 open.

Hence the trigger: the room's target, where the room itself says the
front lacks area. It is 0.7 because the room is; the choice adds no
level. On an outline the tool sizes the front is under it (1 / 1.5 of
the board on more than two layers, before the edge band), so the three
projects at 68 % stay as on main.

## How much moves: balancing against moving the least (2026-12-09)

Tried (`least-move.patch` on the branch's code): only the area that
brings the front to the room's target must move; from there to the equal
level a part moves only if that costs no net (decoupling between rails,
a part whose neighbours went before it); among choices with equally many
nets on both sides the more balanced one. A further variant held every
part that shares a small net with a part staying on the front (a large
IC, a connector) and balanced the rest; it chose nearly the same parts,
because on these boards most small parts hang on such a part.

The choice it makes (place check) and the layout at placer seed 1
(`build/scratch/side-assign-3/ab/v`, two threads); main and balancing
from the second judge's seed 1:

| Board | Balancing: moved, front / back, nets on both | Least move: moved, front / back, nets on both | main | Balancing | Least move |
| --- | --- | --- | --- | --- | --- |
| vaio_re | 178, 36 / 37 %, 44 | 74, 60 / 14 %, 19 | 81 | 2 | 9 |
| OpenFC | 75, 44 / 41 %, 41 | 34, 62 / 24 %, 24 | 16 | 0 strict (506 s) | 3 (1423 s) |
| eurorack-pmod | 87, 37 / 34 %, 38 | 42, 69 / 17 %, 29 | 21 | 0 strict (498 s) | 4 (1391 s) |
| MIDAS-MK2.1 | 118, 43 / 36 %, 47 | 61, 69 / 16 %, 41 | 0 strict | 0 strict (372 s) | 1 (1239 s) |
| video | 126, 57 / 11 %, 138 | 29, 68 / 2 %, 9 | 6 | 0 strict | 0 strict |
| SUMEC | 60, 48 / 37 %, 37 | 25, 69 / 20 %, 12 | 9 | 5 | 6 |
| glasgow revC3 | 184, 45 / 34 %, 63 | 87, 66 / 14 %, 13 | 98 | 98 | 61 |
| cynthion, 56 x 56 | 245, 50 / 44 %, 113 | 191, 70 / 32 %, 53 | 112 | 125 | 85 |
| Sum, strict passes | | | 343, 1 | 230, 4 | 169, 1 |

Moving the least halves the nets on both sides and leaves fewer open on
the two boards nothing completes; on the boards that balancing completes
it keeps a few connections open at three times the work, and MIDAS, which
main completes on one side, loses its pass. A front at the room's target
can be placed, but it is not yet easy to route: the designers' fuller
side sits at a median of 59 %, within 0.15 of the equal level on 9 of 12
two-sided boards. Balancing stays, because a board that completes counts
for more than fewer open connections on one that does not. One seed; the
third judge runs the variant as a third arm on the tasks where parts
move.

## Rules from the earlier rounds that stand

- **The pins of the front's through-hole parts are the back's**
  (`pin_fields`), and **a large IC stays on the front** (`LARGE_IC_PADS`,
  32 pads; 46 of 54 such ICs on the designers' two-sided boards are on
  the front). Both from ecad-viewer video in the first judge: its back
  read as empty although 800 pins pierce it, every surface-mount part
  went there, five QFPs among them, and 196 to 269 connections stayed
  open against 0 to 75.
- **Designers' boards** (the diagnosis's census, 103 boards with ten
  surface-mount parts and more): where all parts on one side of the
  designer's outline would pass 70 %, 22 of 24 use both sides; below, 20
  of 79.
- **No rule by kind of part** and **no term for a net that spans the
  sides** in the placement (no stage moves a part between sides).
- **One-sided assembly** costs an agent one edit: the `front` entries the
  line prints (`sides.front_only`).

## The free-sides benchmark

`run.py --free-sides [BINARY]` flips every free back-side surface-mount
part of a layout task to the front before the layout (the lab command
`front-kicad-footprints`; the parts the task holds, keeps at an edge,
places or gives a side keep theirs) and records `sides_freed` in the
row. It is an option, not a tier of the nightly.

`experiments/side-assign/free-sides.json` (`make_tasks.py`): the 12
two-sided boards of the diagnosis as their v7 tasks, cynthion (the
trial's import with the designer's outline and 33 parts held) and
pico-ice (the trial's project).

## Short checks of the final code (2026-12-09)

`build/scratch/side-assign-3/checks` (`short.sh`: place checks with 20 s
of placement work against `build/bin/pcb-maker-main-9e43def3`) and
`ab/final` (layouts at placer seed 1). The four layouts repeat the second
judge's branch results to the via (the level is the only change, and it
does not touch a board whose front is over 70 %).

| Check | Result |
| --- | --- |
| eis from the schematic | the placed board is main's byte for byte (front 68 %, no part moved) |
| cynthion from the schematic | the placed board is main's byte for byte (92.5 x 61.5 mm, front 68 %, no part moved) |
| kit-dev-coldfire from the schematic | the placed board is main's byte for byte |
| USB_Keypad with the designer's sides | the placed board is main's byte for byte (front 69 %) |
| OpenFC, free sides, seed 1 | 0 open, strict, 506 work seconds (main in the second judge: 16) |
| eurorack-pmod, free sides, seed 1 | 0 open, strict, 498 work seconds (main: 21) |
| vaio_re, free sides, seed 1 | 2 open (main: 81) |
| glasgow revC3, free sides, seed 1 | 98 open (main: 98) |

## The third judge

`experiments/side-assign/judge.sh`, main
`build/bin/pcb-maker-main-9e43def3`, table
`build/scratch/side-assign-3/judge/table.md` (rewritten after every
unit), marker `.done` beside it:

1. identity: place checks of the tasks with the designer's sides (the
   short tier, the two-sided boards, byrantech power). Expected: all
   identical but byrantech power (front 96 %, every free part on it).
2. cynthion from the schematic. Expected: main's board.
3. the 14 free-sides tasks at placer seeds 1, 101 and 201.
4. the least-move variant on the 11 of them where parts move.
5. the 15 from-schematic projects at three seeds. Expected: main's
   boards, none of their fronts passes 70 %.
6. the branch's choice per board.

## Not verified

- Everything the third judge measures beyond the short checks above.
- Balancing against moving the least beyond one seed.
- The layout's growth by probe with sides chosen at each size.
