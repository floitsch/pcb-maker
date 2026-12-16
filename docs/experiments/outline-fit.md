# Parts without a place on the designer's own outline (2026-12-16)

Trial 6 (`build/scratch/trial-1210/findings.md`) gave the tool eight
boards on their designers' outlines and got parts "without a legal
place" on boards whose designers had placed every one of them.
[designer-area.md](designer-area.md) changed what a footprint denies to
others; this package counted what still stops a part on a given outline
and built the two causes that could be built as general rules. No board
places completely that did not before: UPduino, the board both rules
apply to, went from two parts without a place to one, and that one is
stopped by the cause this record ranks first among what is left.

Scripts: `experiments/outline-fit/` (`prep.py`, `queue.py`, `pc.sh`,
`q.sh`, `sum.py`, `legality.sh`, `legsum.py`). Outputs:
`build/scratch/outline-fit` (`in/` the imports, `in-a/` path A's
projects with the template written again, `runs/<tag>/` the place
checks, `legality/before/` the designers' placements by the placer's
model). Before: `build/bin/pcb-maker-main-e18ea68e`; after: this branch
at cd959e40 (`bin/pcb-maker-of3`; later commits change documents).

## The boards

- **C, 22 boards:** the 22 projects of
  [compact-outline.md](compact-outline.md) (the schematic tier's 12,
  trial 6's eight, trial 5's kolibri and aioc), imported again with
  `import-kicad-netlist --outline-from <the designer's board>`: the
  designer's Edge.Cuts and mounting holes, every part unplaced and
  movable, the import's own constraints (the plug-in connectors on
  `"edge": "any", "flush": true`) and nothing else.
- **A, 8 boards:** trial 6's path A projects as the trial left them (the
  designer's board, the unedited constraints template of the trial's
  binary 8ded3bf6).
- **A2, the same 8** with the template written again by the base binary
  (`describe-kicad-board --constraints-template`): the template no
  longer writes a flush `edge` entry for a locked connector.

One `place-kicad-board` each at 2 threads, a cold cache, defaults.

## The census

Before, 38 checks: every part has a place in 31 (C 18 of 22, A 6 of 8,
A2 7 of 8); 16 parts are without a place in 7 checks of 4 boards. Path
A's other failures are the template's `near` entries (irtoy, xESC2, Bus
Pirate 6 with the trial's template; none with the template of today),
not parts without a place.

| Board (checks) | Parts without a place | Cause |
| --- | --- | --- |
| UPduino C | J2, J3 | Two pin headers whose courtyard (61.97 mm) is as long as the board (62.0 mm, corners rounded at 0.7 mm): a body no edge entry holds had to lie inside the outline on a board with constraints, and the courtyard's corners reach into the corner arcs. Behind it: the connector J1 on `"edge": "any"` takes a long edge, where a header must lie; at the designer's short edge the outline has a 1 mm notch for the plug, where `flush` (0 mm from the outline's box) has no pose |
| UPduino A (the trial's template) | J1 | The trial's template held the locked J1 flush at an edge it is 2.1 mm from. Fixed on main before this package: A2 places every part |
| nrfmicro A, A2, C | U4, J1, J4 (A); U4, J4 (C) | The two pin rows of the board's form factor (U4, 16.5 x 29.2 mm on 18.1 x 33.3 mm) with every other part between them; the import's flush entries for J1 and J4 are missed by 0.1 mm beside the rows, and the designer has J4 3.3 mm from the edge. Trial 6's finding 6, [designer-area.md](designer-area.md)'s "left" |
| kolibri C | PMOD1, SW1, U1, U3 | 32 x 16 mm with a connector of 14.3 x 22.8 mm (J1) that the designer lets reach 10.8 mm over the edge with its pads; held flush inside the board it takes the board (the front is 257 % full) |
| OpenFC C | USB1 | The import's flush entry: USB1 ends 1.6 mm from the edge the tool chose; the designer's own pose misses the entry by 0.95 mm |

By cause, over the 5 failing board-and-path cases of today's inputs
(UPduino C, nrfmicro A2 and C, kolibri C, OpenFC C):

| Cause | Cases | Parts |
| --- | --- | --- |
| An `edge` entry the import (or the template) wrote for a connector has no pose: `flush` asks 0 mm from the outline's box, and the edge of `any` is taken by something else | 4 (UPduino C, nrfmicro A2 and C, OpenFC C) | 5 |
| A body no edge holds may not pass the edge although its copper keeps the clearance (a header as long as the board) | 1 (UPduino C) | 2 |
| A footprint that spans the board with the parts inside it | 2 (nrfmicro A2, C) | 2 (U4), and the parts beside it |
| A part larger than the board that the designer hangs over the edge with its pads | 1 (kolibri C) | 4 |

No check failed for the side choice or the spacing floor: where the
front is over the target the tool moved parts to the back and every part
found a place (path C: irtoy 25, OtterPill 34, aioc 37, xESC2 74,
slab-pcb-left 76, Bus Pirate 6 206 parts on the back; that is trial 6's
finding on routing and assembly, not on a place).

### The designers' placements by the placer's model

`legality-kicad-board <import> --poses <the designer's board>` judges
the designer's own poses by the placer's legality at its last level
(`legsum.py`; 21 of the 22, irtoy's report failed). The counts of
overlaps are not usable as they stand (the tool chooses sides again
before it judges, and on boards where it moves parts to the back most
parts then overlap), the counts against the edge are:

- **A body over the edge whose copper keeps the copper-to-edge
  clearance: 20 parts on 11 of 21 boards.** By 0.50 to 5.8 mm, median
  0.83 mm: switches (0.5 to 3.2 mm; a key switch's courtyard is wider
  than its body), pin headers and connector rows (0.83 and 0.87 mm,
  UPduino and xESC2), test points, a radio module (5.8 mm).
- **An `edge` entry of the import not met at the designer's pose: 22 of
  the 25 entries, on 14 of the 17 boards that have one.** The import
  writes `"flush": true` (0 mm from the outline's box) for every plug-in
  connector; the designers' poses miss it by 0.9 to 3.3 mm on the
  boards that fail (OpenFC's USB 0.95 mm, UPduino's 2.4 mm, nrfmicro's
  J4 3.3 mm; nrfmicro's USB meets it).
- Pads nearer to the edge than the copper-to-edge clearance, or past
  it: 51 parts on 7 boards, and 30 on RP2350 Duel. Connectors, switches and LEDs that reach the edge by
  design (Duel's board in the repository is unfinished, its parts lie
  outside the outline); they need an `edge` entry with `overhang` or
  the edge-copper level, as before.

## What was built

1. **A body no edge entry holds may pass the edge**
   (`Component::free_edge_margin`, `legal::on_board`,
   `legal::pads_keep_edge`, `misfit`). From the level on that lets
   bodies near the edge, the body may pass the outline as far as its
   copper keeps the level's edge margin from it, at KiCad's legality as
   far as each pad keeps the project's copper-to-edge clearance, and by
   0.5 mm at most (`COURTYARD_MARGIN`: the most a courtyard keeps around
   a part in KiCad's libraries, so what passes the edge is the room the
   courtyard keeps for a neighbour, not the part). Before, that held
   only on a board without any placement constraint or for a part at an
   odd angle (there without the 0.5 mm); with any `edge`, `region` or
   `near` entry on the board the body had to touch the outline at most,
   so one connector's edge entry decided whether a header could lie
   along the edge. A part whose pads reach its courtyard's side (inset
   under the margin) is judged exactly as before; a part an `edge`
   entry holds follows that entry.
2. **`"edge": "any"` leaves out an edge the part cannot have**
   (`board_placer/edges.rs`, `open_edges`). The edge is the one nearest
   to where the part settles in a placement without the entry, as
   before, but not an edge along which that placement has a part too
   long to share it with (its length and the part's smaller side
   together exceed the edge: a header as long as the board), and not an
   edge where the parts held in place leave no stretch of the part's
   smaller side in the strip that deep along it (mounting holes near a
   short edge). Both are necessary conditions on a rectangular outline;
   on a polygon and where no edge is left the choice is as before.

On UPduino C the first seats both headers along the long edges (each
0.4 mm past a short edge, its pads 0.5 mm inside), the second sends J1 from the top edge (taken by a
header) past the left edge (two mounting holes 6.5 mm from it, 6.0 mm
free between their courtyards for a connector 6.13 mm deep) to the
right edge, where the designer has it.

Not built: a default for the import's `flush` (below, first).

## Before and after

`sum.py before after`; wall seconds at 2 threads, four checks side by
side, on a machine with other work. "Identical": the placed board is the
same file.

| Board | Path | Before (e18ea68e) | After | Placed board |
| --- | --- | --- | --- | --- |
| bp6 | A | exit 1, 45 constraints missed, 104 s | exit 1, 45 constraints missed, 84 s | identical |
| diybms | A | pass, 39 s | pass, 41 s | identical |
| duel | A | pass, 18 s | pass, 20 s | identical |
| irtoy | A | exit 1, 1 constraints missed, 17 to the back, 133 s | exit 1, 1 constraints missed, 17 to the back, 125 s | differs |
| nrfmicro | A | exit 1, 3 without a place (J1, J4, U4), 2 constraints missed, 804 s | exit 1, 3 without a place (J1, J4, U4), 2 constraints missed, 830 s | identical |
| otterpill | A | pass, 22 to the back, 131 s | pass, 22 to the back, 122 s | identical |
| upduino | A | exit 1, 1 without a place (J1), 515 s | exit 1, 1 without a place (J1), 477 s | identical |
| xesc | A | exit 1, 7 constraints missed, 96 s | exit 1, 4 constraints missed, 102 s | differs |
| bp6 | A2 | pass, 91 s | pass, 95 s | identical |
| diybms | A2 | pass, 36 s | pass, 42 s | identical |
| duel | A2 | pass, 16 s | pass, 18 s | identical |
| irtoy | A2 | pass, 17 to the back, 120 s | pass, 17 to the back, 125 s | differs |
| nrfmicro | A2 | exit 1, 3 without a place (J1, J4, U4), 2 constraints missed, 823 s | exit 1, 3 without a place (J1, J4, U4), 2 constraints missed, 827 s | identical |
| otterpill | A2 | pass, 22 to the back, 105 s | pass, 22 to the back, 118 s | identical |
| upduino | A2 | pass, 156 s | pass, 170 s | identical |
| xesc | A2 | pass, 90 s | pass, 103 s | differs |
| 0xcb-static | C | pass, 162 s | pass, 128 s | identical |
| aioc | C | pass, 37 to the back, 27 s | pass, 37 to the back, 31 s | identical |
| bp6 | C | pass, 206 to the back, 404 s | pass, 206 to the back, 361 s | identical |
| bumwings_v001R64_rp2040zero_sd | C | pass, 66 s | pass, 61 s | identical |
| coco2 | C | pass, 271 s | pass, 208 s | identical |
| diybms | C | pass, 67 s | pass, 75 s | identical |
| duel | C | pass, 37 s | pass, 42 s | identical |
| homebrew_486 | C | pass, 212 s | pass, 210 s | identical |
| irtoy | C | pass, 25 to the back, 130 s | pass, 25 to the back, 143 s | differs |
| kolibri | C | exit 1, 4 without a place (PMOD1, SW1, U1, U3), 64 to the back, 195 s | exit 1, 3 without a place (SW1, U1, U3), 64 to the back, 236 s | differs |
| main | C | pass, 91 s | pass, 103 s | identical |
| MokyaLora | C | pass, 289 s | pass, 253 s | identical |
| nrfmicro | C | exit 1, 2 without a place (J4, U4), 1 constraints missed, 557 s | exit 1, 2 without a place (J4, U4), 1 constraints missed, 549 s | identical |
| OpenFC | C | exit 1, 1 without a place (USB1), 1 constraints missed, 88 to the back, 1833 s | exit 1, 1 without a place (USB1), 1 constraints missed, 88 to the back, 1573 s | differs |
| otterpill | C | pass, 34 to the back, 188 s | pass, 34 to the back, 189 s | differs |
| slab-pcb-left | C | pass, 76 to the back, 765 s | pass, 76 to the back, 729 s | identical |
| spell_tome_bottom | C | pass, 10 s | pass, 10 s | identical |
| stm32_chiffre_36keys | C | pass, 442 s | pass, 419 s | identical |
| TelemetryOnboard | C | pass, 100 s | pass, 85 s | identical |
| upduino | C | exit 1, 2 without a place (J2, J3), 77 to the back, 766 s | exit 1, 1 without a place (J1), 77 to the back, 617 s | differs |
| USB_Keypad | C | pass, 25 s | pass, 25 s | identical |
| xesc | C | pass, 74 to the back, 84 s | pass, 74 to the back, 119 s | identical |

- before: 38 checks, 31 with every part placed, 16 parts without a place
- after: 38 checks, 31 with every part placed, 14 parts without a place

Parts without a place: UPduino C 2 to 1 (the headers are seated, J1 is
at the designer's edge and stopped by `flush` at its notch), kolibri C
4 to 3 (PMOD1 is seated); the others as before. No board gained or lost
a complete placement.

29 of the 38 placed boards are the same file. The 9 that differ:

- UPduino C, OtterPill C: both rules (OtterPill's J5 went from the top
  to the left edge, the wirelength the placer reports from 649 to 467
  mm; UPduino's J1 from the bottom to the right edge).
- irtoy A, A2 and C, kolibri C, xESC2 A and A2: rule 1; their walks
  reach the level that lets bodies near the edge and they have no part
  on `"edge": "any"` whose edge changed. irtoy A ends at that level
  where it needed KiCad's legality before; on xESC2 the race over seeds
  keeps a seed placed one level earlier.
- OpenFC C (parts without a place before and after, the same part at
  the same edge): the kept placement is of a level before the one rule
  1 acts at, in both runs; the cause of the difference was not found
  (the last attempt for the parts left over runs with every relaxation
  and is the candidate).

Every check that passed before passes after, with the same count of
parts on the back.


## Tried and removed

Nothing was removed. The first form of the `any` rule (long parts only)
sent UPduino's J1 to the left edge, between the mounting holes; the
rule for parts held in place was added to it, not put in its place.

## What is left, ranked by the cases it stops

1. **The import's `flush` on every plug-in connector** (4 of the 5
   failing cases; 22 of 25 entries are not met by the designers' own
   poses). `flush` is 0 mm from the outline's box: at a notched or
   chamfered edge (UPduino's plug notch, OpenFC's corners) no pose
   exists, and beside a part that needs the edge too (nrfmicro's rows)
   0.1 mm decides. What would be general: the import writes the entry
   without `flush` (the default `max_mm` of 1) or with the opening
   outwards alone, and `flush` measures to the outline where the part
   stands, not to the box. It changes every import's placement, so it
   needs the schematic tier as its judge; not done here.
2. **The 0.5 mm of rule 1.** Designers pass the edge by a median of
   0.83 mm where the copper allows (20 parts, 11 boards); UPduino's
   own headers lie 0.83 mm over the long edges. Without the bound the
   rule is the one a board without constraints already has; a part
   whose pads lie deep inside a large courtyard (a radial capacitor)
   would then hang over the edge by millimetres. Which bound is right
   is a question for boards as wide as their two header rows; none of
   the 22 is one.
3. **A footprint that spans the board** (nrfmicro, trial 5's helios):
   unchanged from [designer-area.md](designer-area.md).
4. **A part larger than the board** (kolibri's J1): the designer's
   answer is the footprint over the edge by 10.8 mm, pads and all; the
   tool needs the agent's `overhang` or `place` entry for it, and the
   place check's line names the size (`J1 is 14.3 x 22.8 mm`), not the
   entry.
5. A failing check is slow: 10 to 30 minutes at 2 threads against 10 s
   to 3 minutes for one that passes (it places on larger rectangles).
   Trial 6's documentation gap 8, unchanged.

## Not verified

- No layout was run: no board places completely that did not before.
- The benchmark tiers were not run (the nightly is the judge). Rule 1
  changes the legal set of a board with constraints whose placement
  reaches the inset level and has a part with its copper more than the
  margin inside its body; rule 2 changes the edge of a part on
  `"edge": "any"` where the placement without the entry has it nearest
  to an edge it cannot have. The table says which of the 38 checks
  changed.
