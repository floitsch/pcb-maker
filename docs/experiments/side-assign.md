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
