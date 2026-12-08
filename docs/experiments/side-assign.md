# Sides chosen by the tool (2026-12-03)

Builds on the diagnosis `docs/experiments/two-sided.md` (branch
`two-sided`): the placer never chose a side; `allow_back` moved the
permitted parts largest first, read no net and stopped when the front
reached 70 %. On cynthion that left 203 nets with pads on both sides
against the designer's 127, and a schematic import (everything on the
front) needed 2.3 times the designer's area.

Scripts: `experiments/side-assign/` (`judge.sh`, `table.py`,
`make_tasks.py`, `free-sides.json`, `prepare_task.py`, `measure.py`).
Outputs: `build/scratch/side-assign/`. Main is
`build/bin/pcb-maker-main-a66acf9a`; every run pins
`PCB_WORK_RATE=3.15e6,150e6`.

## What changed

1. **The sides are said.** Whenever a side is over the room's target the
   place check and the layout print one `next:` line, also when every
   part found a place: how full each side is, both sides pooled, and what
   the tool did (the parts it moved, or why it moved none).
   `board-placer.json` has the numbers in `sides`.
2. **The tool chooses the sides** (`place/side_assign.rs`, described in
   `docs/placer.md`, "Sides chosen by the tool"), before the placement,
   with no setting, when the front is over the target and no free
   surface-mount part is on the back. Through-hole parts, held and
   constrained parts, connectors and switches stay. Enough parts move for
   both sides to end equally full; which ones is a two-way partition that
   leaves the fewest small nets with pads on both sides, so a part moves
   with the parts it shares small nets with. `move_to_back`'s choice by
   area is removed. `placer.allow_back` stays as the restriction of the
   candidates, `front`/`back`/`fixed` as before.
3. **Sizing.** An outline the tool sizes starts at the designers' size
   (1.5 or 2 times the parts' area). The sides are now chosen at that
   size before the room is asked, so a board that does not fit one side
   there is laid out on two sides instead of growing. The growth itself
   is untouched. No area input changed: the designers' factor is over all
   parts of boards of both kinds, and cynthion's designer is at 1.5
   times the parts' area with both sides used.

Not built: capacitors under a ball field (item 4 of the diagnosis), a
cost for a net that spans the sides (below), a change of side inside the
placement's search.

## The rules and what the data says

From the diagnosis's census of 109 designers' boards
(`build/scratch/two-sided/census-sweep.json`; 101 boards with at least
10 surface-mount parts, 40 of them with 10 to 90 % of the parts on each
side).

**When two sides are used.** Asked of what a schematic alone gives, the
census separates poorly: 150 parts and more, 29 of 48 boards use both
sides; fewer, 11 of 53. Asked of the density, it separates well: where
all parts on one side of the designer's outline would pass the tool's 70 %
target, 20 of 22 designers use both sides; where they would not, 20 of
79. The tool has that density whenever it has an outline, also one it
sized itself at the designers' median size. Hence one rule for both
cases: two sides when the front is over the target at the outline in
hand.

| One-sided `room.utilization` at least | Boards using both sides | Below |
| --- | --- | --- |
| 0.5 | 27 of 39 | 13 of 62 |
| 0.6 | 24 of 28 | 16 of 73 |
| 0.7 | 20 of 22 | 20 of 79 |
| 0.8 | 15 of 16 | 25 of 85 |

**How much moves.** Both sides end equally full. On the 12 boards of the
free-sides tier the designers' fuller side is within 0.15 of the level
at which both sides are equally full on 9 (median 0.11 above it; three
boards stay one-side-heavy by 0.3 to 0.5). Stopping at the target, as
`allow_back` did, leaves the front at 0.7; the designers' fuller side is
at a median of 0.59. Balancing is the rule without a constant between
the two; it is not tested against stopping at the target.

**Which parts.** No rule by kind: on the two-sided boards the minority
side holds a quarter of the decoupling capacitors, a sixth of the other
passives and a quarter of the ICs. The partition counts the nets of 2 to
8 parts without a pour; a decoupling capacitor between two rails is
free.

**What one-sided assembly costs an agent.** One edit: the `front` entries
the line prints (`sides.front_only`: patterns that match the free parts
and nothing else). The board then grows to the one-sided size as before
this change (cynthion: 103.5 x 69 mm).

**A term for nets that span the sides: not added.** No stage moves a
part between sides, so the term could not hold a cluster on one side; a
part's place on its side is pulled by the planar wirelength to its net's
other pads whatever side they are on. The evidence that would call for
one is a tier result where the branch's boards carry more vias and more
open connections than the fixed-side boards at equal nets on both sides;
the judge's second table has the columns.

## Short checks (place checks, one seed)

`build/scratch/side-assign/checks/` (`short.sh`, `table.py`).
"Free": every free surface-mount part on the front (cynthion: the
trial's import; the others: `prepare_task.py --free-sides`).

| Board | Sides by | `room.utilization` F / B | SMD on the back | Nets on both sides | Half perimeter mm |
| --- | --- | --- | --- | --- | --- |
| cynthion (56 x 56) | designer | - | 251 of 328 | 127 | 3792 |
| | main, `allow_back` passives (T2a) | 0.70 / 0.32 | 196 | 203 | 5739 (seed 101: 6184) |
| | branch | 0.49 / 0.44 | 225 | 100 | 6447 |
| glasgow revC3 | designer (main and branch: identical boards) | 0.71 / 0.10 | 89 of 239 | 28 | 3658 |
| | main, nothing set | 0.80 / 0.01 | 15 | 11 | 3679 |
| | main, `allow_back` `*` | 0.70 / 0.10 | 25 | 43 | 3654 |
| | branch | 0.40 / 0.38 | 212 | 69 | 3567 |
| OpenFC | designer (main and branch: identical boards) | 0.39 / 0.47 | 70 of 162 | 39 | 1042 |
| | main, nothing set | 0.73 / 0.13 | 6 | 15 | 832 |
| | main, `allow_back` `*` | 0.61 / 0.25 | 7 | 49 | 860 |
| | branch | 0.44 / 0.41 | 81 | 37 | 875 |

- The choice by nets leaves far fewer nets on both sides per part moved:
  cynthion 100 with 225 parts on the back against 203 with 196; glasgow
  69 with 212 against 43 with 25 (ten parts moved by area).
- Cynthion's branch place check places all 315 parts without the
  tight-bodies level in 239 work seconds; all on the front (the trial's
  T2a place check) it needed that level and 1246.
- The half perimeter does not follow: cynthion's is no shorter than
  main's (6447 against 5739 and 6184) and far from the designer's 3792.
  The placement's wirelength is planar and the sides do not enter it; the
  tier's completion is the judge, not this column.
- Glasgow and OpenFC with the designer's sides: the branch places the
  same board byte for byte; on glasgow it prints "the front side is 71 % full and the back 10 %
  ... the tool moved no part: the input has free parts on the back".

## The free-sides benchmark

`run.py --free-sides [BINARY]` flips every free back-side surface-mount
part of a layout task to the front before the layout (the lab command
`front-kicad-footprints`; the parts the task holds, keeps at an edge,
places or gives a side keep theirs) and records `sides_freed` in the
row. `BINARY` is the pcb-maker that has the command when `--binary` is
an older one. It is an option, not a tier of the nightly.

`experiments/side-assign/free-sides.json` (`make_tasks.py`): the 12
two-sided boards of the diagnosis as their v7 tasks, cynthion (the
trial's import with the designer's outline and 33 parts held) and
pico-ice (the trial's project). References: the stored fixed-side rows
of `build/nightly/2026-12-03/sweep`; for pico-ice main on the same task
with its sides; cynthion has no fixed-side run.

What the choice does on the 14 flipped tasks (the placer's first line,
`build/scratch/side-assign/probe/`): it moves parts on 11. Parts freed
to the front, then parts the branch puts on the back: vaio_re 98 / 178,
glasgow 74 / 197, ecad-viewer video 91 / 131, MIDAS-MK2.1 130 / 122,
4in1-mini 134 / 73, 4in1 148 / 112, OpenFC 64 / 75, eurorack-pmod 8 /
87, SUMEC 28 / 60, pico-ice 27 / 24, cynthion - / 219. On three the
branch and main get the same board: jetson-nano-baseboard and Sisu
(the front is under the target once the free parts are on it, 0.57 and
0.63, because the held parts stay on the back) and poly_kb_molecule_4x4
(a panel: every reference is shared by its 16 copies, and a part with a
shared reference is no candidate).

## The judge

`experiments/side-assign/judge.sh` (queued 2026-12-03; it waits from
00:45 until the night's `summary.md` exists). Table:
`build/scratch/side-assign/judge/table.md`, rewritten after every unit;
marker `build/scratch/side-assign/judge/.done`.

1. **Identity.** Place checks of 25 tasks with the designer's sides (the
   short tier, the 12 two-sided boards, byrantech power), main against
   the branch, the placed boards compared byte for byte. Expected:
   identical, except byrantech power: its front is 96 % full with no part
   on the back, so the tool now chooses its sides. It is the one task of
   the 109 the census marks so; any other difference is a fault.
2. **Cynthion from the schematic on defaults** (the trial's T1 project):
   outline, sides, unconnected. Main's stored result: no placement on
   defaults, then 103.5 x 69 mm and 8 unconnected.
3. **Free sides.** The 14 tasks at placer seeds 1, 101 and 201, main
   against the branch on the same flipped task: KiCad's unconnected items
   and strict passes per cell, pooled over the cells both finished; nets
   on both sides, track length, vias and work per task.

Read it by the merge rule: pooled unconnected clearly below main's on
the flipped tasks and approaching the fixed-side column; cynthion from
the schematic on a clearly smaller board than 103.5 x 69 mm with no more
open; identity as expected above.

## Not verified

- Everything the judge measures: no layout of the branch has been routed.
- The schematic tier and the from-schematic benchmark: with four and more
  layers the designers' size is 1.5 times the parts' area, where the
  front is usually over 70 %, so most such boards now become two-sided by
  default. Only cynthion is judged.
- Balancing against stopping at the target: chosen from the designers'
  boards, not from an A/B.
- The layout's growth by probe with sides chosen at each size (a board
  that grows past the one-sided size goes back to one side).
- The merge with `sized-outline`: its `settle_outline` must ask the room
  after the sides are chosen (use `lower_with_sides` for both of its
  lowerings in `prepare.rs`), else it raises the outline to the one-sided
  size first and no part moves.

## Second round (2026-12-08): the judge's findings, and the merge with `sized-outline`

The first judge (`build/scratch/side-assign/judge/table.md`, main
a66acf9a): large wins on vaio_re, OpenFC, eurorack-pmod and cynthion
with the designer's outline, one loss (ecad-viewer video, 7 / 0 / 75
unconnected to 269 / no placement / 196) and no effect on cynthion from
the schematic. Both have a cause, and main has since merged
`sized-outline` (one computed size, `settle_outline`).

### Video: the back was not empty, and the QFPs went there

The board is a card of sockets: 45 through-hole parts (two PLCC sockets,
eight SIMM sockets, DIPs, connectors) and 143 surface-mount ones. From
the stored runs (`judge/free/*/Huaqiu-Electronics__ecad-viewer__video`):

- `sides.given` was `[0.703, 0.0]`: the room counts a through-hole part
  on its own side only, so the back of a board pierced by some 800 pins
  read as empty. The equal level then asked for 8900 mm2 on the back
  where all candidates together have 7100: **every** free surface-mount
  part went to the back (131), the three QFP-160, the QFP-100 and the
  TQFP-100 among them. The designer has 103 parts on the back, the
  passives and three SOICs, and all five QFPs on the front.
- The open connections gather at the QFPs on the back:
  `open_pad_concentration` names U11, U24 and U22 with 98 concentrated
  nets (main at its worst seed: 41). The placement suffers before the
  route: the skeleton fell back to a plain placement at all three seeds,
  seed 101 left three SIMM sockets without a place (their pin rows
  against the parts already on the back), and the wirelength at seed 1
  is 38.8 m against main's 26.0.
- Not the cause: the number of copper layers (four, pours on the inner
  two, both outer layers routed) and the nets across the sides (vias
  went down, 1595 to 1502).

Two rules follow, neither names the board:

1. **The pins of the front's through-hole parts are the back's**
   (`pin_fields`): the box around a movable part's holes and plated pads
   on its far side, at most its body, counts in the side's share when
   the tool balances. Video's back is 17 % pins.
2. **A large IC stays on the front** (`LARGE_IC_PADS`, 32 pads and
   more), as connectors and switches do. The diagnosis's census
   (`large_ics` in `build/scratch/two-sided/census-sweep.json`): on the
   designers' boards that use both sides, 46 of 54 such ICs are on the
   front. `placer.allow_back` still moves a part it names.

Video's place check now puts 126 parts on the back (all passives, seven
SOICs), keeps the five QFPs, front 58 %, back 11 % and 17 % pins.

### Cynthion from the schematic: 68 % is under 70 %

The outline was not raised to a one-sided size first, as the first
round's note guessed: 92.5 x 61.5 mm is the plain area size (1.5 times
the parts' 3765 mm2), and on it the front is 68 % full, under the
trigger. An outline the tool sizes on more than two copper layers gives
one side 1 / 1.5 = 67 % by construction, before the margin: at a trigger
of 70 % such a board falls on either side of the line by its margin. The
census (`room` of the 103 boards with ten surface-mount parts and more):

| One-sided `room.utilization` at least | Boards using both sides | Below |
| --- | --- | --- |
| 0.6 | 26 of 30 | 16 of 73 |
| 0.65 | 23 of 26 | 19 of 77 |
| 0.7 | 22 of 24 | 20 of 79 |

The trigger is now 0.65 (`TWO_SIDES_ABOVE`), for given and sized outlines
alike. In effect: an outline the tool sizes on more than two layers is
laid out on both sides; a two-layer board (twice the parts' area, one
side at 50 %) on one, with the back for tracks.

**The size.** `prepare` chooses the sides at the area's size and then
asks the room (`settle_outline` after `lower_with_sides`), so the size is
the two-sided one: the area's size stands unless a row, an edge or a
large part needs more, and then the sides are chosen again at the size
the board gets. The front retry's exclusion of one part stays out of the
size. `sized_outline`, its `pin` and the fixture test
(`the_sized_outline_is_the_same_at_every_seed_and_its_pin_repeats_it`)
are as on main: a pinned width and height give the same choice of sides,
which depends on the outline in hand and the netlist only.

**Not done: a smaller size for a board on two sides.** Cynthion keeps
92.5 x 61.5 mm (the designer: 56 x 56, 0.83 times the parts' area, both
sides near 60 %). The factor 1.5 is the median over designers' boards of
both kinds; by the census the two-sided ones sit near 1.0 to 1.1 and the
one-sided near 1.5 (the sum of both sides' `utilization`, medians 0.94
and 0.67). A second factor for two-sided boards would shrink every
multi-layer schematic project by a third at once; it wants its own judge
after this one shows what two sides at the present size give. An agent
has `"outline": {"area_factor": 1.0}` today.

### Short checks (place checks, 20 s of placement work, 2026-12-08)

`build/scratch/side-assign-2/checks/` (`short.sh`, `again.sh`).

| Check | main 71cba8fa | branch |
| --- | --- | --- |
| cynthion from the schematic, defaults | 92.5 x 61.5 mm, front 68 %, 0 parts on the back, 19 parts without a place | 92.5 x 61.5 mm, 274 of 328 surface-mount parts on the back (the designer: 251), front 41 % / back 27 % and 7 % pins, 234 nets on both sides, every part placed |
| video, free sides | 12 held parts on the back, 16 parts without a place | 126 moved (131 before), the five QFPs on the front, 8 without a place |
| video, free sides, the default placement budget | every part placed, wirelength 26.3 m | every part placed, the skeleton kept (the first judge's runs fell back at all seeds), wirelength 20.9 m (the first judge's seed 1: 38.8 m) |
| MIDAS-MK1.1, OpenFC, reCamera with the designer's sides | | placed boards identical byte for byte |

### The second judge

`experiments/side-assign/judge.sh` (now at the binaries' own work rates,
main built from 71cba8fa), table
`build/scratch/side-assign-2/judge/table.md`, marker `.done` beside it:
identity place checks (the short tier, the two-sided boards, byrantech
power), cynthion from the schematic, the 14 free-sides tasks at three
seeds, and the 15 from-schematic projects of `sized-outline`
(`build/scratch/sized-outline/proj`, a place check and three seeds per
binary: outline per arm, parts on the back, unconnected, complete).

Expected differences in the identity section: byrantech power (front
96 %, as before) and any task whose free parts are all on the front with
the front between 65 and 70 % (the census has one such one-sided board).
