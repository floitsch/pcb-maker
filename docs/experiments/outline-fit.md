# Parts without a place on the designer's own outline (2026-12-16)

Trial 6 (`build/scratch/trial-1210/findings.md`) gave the tool eight
boards on their designers' outlines and got parts "without a legal
place" on boards whose designers had placed every one of them.
[designer-area.md](designer-area.md) changed what a footprint denies to
others; this package counted what still stops a part on a given outline
and built two general rules that are kept and a third, for the cause
that stops the most boards, that was removed again. With the two kept
rules no board places completely that did not before (UPduino goes from
two parts without a place to one, kolibri from four to three). With the
third UPduino and OpenFC place on their designers' outlines, but neither
then completes its layout with the rule's final form, and one board
that completed before (slab-pcb-left) has keys without a place.

Scripts: `experiments/outline-fit/` (`prep.py`, `queue.py`, `pc.sh`,
`q.sh`, `sum.py`, `legality.sh`, `legsum.py`). Outputs:
`build/scratch/outline-fit` (`in/` the imports, `in-a/` path A's
projects with the template written again, `runs/<tag>/` the place
checks, `legality/before/` the designers' placements by the placer's
model, `edges/` the edge entries at the designers' poses). Before:
`build/bin/pcb-maker-main-e18ea68e`; after: this branch at cd959e40
(the place checks, on the same base) and, for the schematic path, at
its merge with main ce1f3512 against
`build/bin/pcb-maker-main-ce1f3512`. The removed rule: c18935d0
(`bin/pcb-maker-of4`) and 12b403d0 (`bin/pcb-maker-of7`).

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
| kolibri C | PMOD1, SW1, U1, U3 | 32 x 16 mm with a connector of 14.3 x 22.8 mm (J1) that the designer lets reach 15.6 mm over the left edge, its pads 1 mm inside; the tool holds it at the top edge and it takes the board (the front is 257 % full) |
| OpenFC C | USB1 | The import's flush entry: USB1 ends 1.6 mm from the edge the tool chose; the designer has it 0.95 mm inside an edge that is cut back 1.5 mm from the box there |

By cause, over the 5 failing board-and-path cases of today's inputs
(UPduino C, nrfmicro A2 and C, kolibri C, OpenFC C):

| Cause | Cases | Parts |
| --- | --- | --- |
| An `edge` entry the import (or the template) wrote for a connector has no pose: `flush` asks 0 mm from the outline's box, and the edge of `any` is taken by something else | 4 (UPduino C, nrfmicro A2 and C, OpenFC C) | 5 |
| A body no edge holds may not pass the edge although its copper keeps the clearance (a header as long as the board) | 1 (UPduino C) | 2 |
| A footprint that spans the board with the parts inside it | 2 (nrfmicro A2, C) | 2 (U4), and the parts beside it |
| A part larger than the board that the designer hangs over the edge | 1 (kolibri C) | 4 |

No check failed for the side choice or the spacing floor: where the
front is over the target the tool moved parts to the back and every part
found a place (path C: irtoy 25, OtterPill 34, aioc 37, xESC2 74,
slab-pcb-left 76, Bus Pirate 6 206 parts on the back; that is trial 6's
finding on routing and assembly, not on a place).

### The designers' placements by the placer's model

`legality-kicad-board <import> --poses <the designer's board>` judges
the designer's own poses by the placer's legality at its last level
(`legsum.py`; 21 of the 22, irtoy's report stops at an edge the tool
chose that is shorter than its connector). The counts of overlaps are
not usable as they stand (the tool chooses sides again before it
judges, and on boards where it moves parts to the back most parts then
overlap). Against the edge:

- **A body over the edge whose copper keeps the copper-to-edge
  clearance: 20 parts on 11 of 21 boards** (switches, pin headers and
  connector rows, test points, a radio module); their pads lie 0.50 to
  5.8 mm inside the outline, median 0.83 mm. How far the bodies pass the
  edge the census does not say; UPduino's headers, pads 0.83 mm inside
  and 0.92 mm inside their courtyard, pass it by 0.09 mm.
- Pads nearer to the edge than the copper-to-edge clearance, or past
  it: 51 parts on 7 boards, and 30 on RP2350 Duel. Connectors, switches
  and LEDs that reach the edge by design (Duel's board in the repository
  is unfinished, its parts lie outside the outline); they need an `edge`
  entry with `overhang` or the edge-copper level, as before.

### The import's edge entries at the designers' poses

The import writes `{"edge": "any", "flush": true}` for every plug-in
connector: 25 entries on 17 of the 22 boards. `edges.py` measures each
at the designer's pose against the edge nearest to it
(`legality-kicad-board`'s `edge_entries`; negative: the body passes the
edge):

| Board | Part | Nearest edge | Body to the box's edge | Body to the outline's side | Pads to the outline |
| --- | --- | --- | --- | --- | --- |
| 0xcb-static | J1 | top | -3.24 | -3.24 | -2.74 |
| stm32_chiffre_36keys | J1 | top | -2.85 | -2.87 | -2.35 |
| slab-pcb-left | J3 | left | -2.50 | -2.50 | 0.45 |
| slab-pcb-left | J4 | right | -2.60 | -2.60 | -0.70 |
| coco2 | CN1 | right | 0.97 | 0.13 | 0.38 |
| homebrew_486 | J13 | top | -1.36 | -1.36 | -0.70 |
| OpenFC | USB1 | right | 2.47 | 0.95 | 0.95 |
| MokyaLora | J1 | bottom | -1.41 | -1.41 | -0.91 |
| MokyaLora | J3 | left | 16.40 | 16.40 | 19.50 |
| TelemetryOnboard | J1 | bottom | -1.92 | -1.92 | -0.12 |
| TelemetryOnboard | J2 | bottom | -1.92 | -1.92 | -0.12 |
| TelemetryOnboard | J3 | left | 43.38 | 43.38 | 43.65 |
| TelemetryOnboard | J4 | right | 26.38 | 26.38 | 26.65 |
| TelemetryOnboard | J5 | top | -1.06 | -1.11 | -0.07 |
| nrfmicro | J1 | top | 0.10 | -5.40 | -0.00 |
| nrfmicro | J4 | bottom | 3.31 | 3.31 | 3.31 |
| irtoy | J1 | left | -9.11 | -9.11 | 0.59 |
| otterpill | J1 | left | 0.47 | 0.47 | 0.47 |
| otterpill | J5 | right | -6.54 | -6.54 | -5.62 |
| diybms | J10 | bottom | 1.85 | 1.85 | 3.70 |
| upduino | J1 | right | 0.27 | -0.73 | -0.48 |
| bp6 | J202 | top | -2.08 | -2.08 | -1.83 |
| duel | J1 | top | -1.26 | -1.26 | -1.01 |
| kolibri | J1 | left | -15.55 | -15.55 | 0.96 |
| aioc | J1 | top | -2.73 | -2.73 | -2.23 |

- 17 of the 25 connectors pass the edge with their courtyard or touch it
  (by 0.7 to 15.6 mm, median 2.5 mm), measured to the outline's side
  where they stand; 15 measured to the outline's box. The two that
  differ are the two whose edge has a notch for the plug (UPduino,
  0.27 mm inside the box and 0.73 mm past the notch; nrfmicro).
- 3 lie within 1 mm inside the side (coco2 0.13, otterpill J1 0.47,
  OpenFC 0.95 mm; measured to the box OpenFC's is 2.47 mm inside: its
  edge is cut back there). 2 lie 1.9 and 3.3 mm inside, 3 are not at an
  edge at all (16 to 43 mm).
- So the entry itself (`flush`: the body no farther than 0 mm inside)
  is met by 17 of 25 designers' poses when it is measured to the
  outline's side, and by 15 measured to the box. In 13 of the 17 the
  designer's pads pass the outline too or come nearer than the
  clearance, which the tool does not do: it holds a connector's pads
  the copper-to-edge clearance inside, so its connectors pass the edge
  by less than the designers'.
- The first version of this record said "22 of 25 entries are not met".
  That number counted the placer's whole legality at an edge the lab
  tool had chosen itself for `any` (by a placement), not the entry at
  the designer's edge, and is withdrawn.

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
0.4 mm past a short edge, its pads 0.5 mm inside), the second sends J1
from the top edge (taken by a header) past the left edge (two mounting
holes 6.5 mm from it, 6.0 mm free between their courtyards for a
connector 6.13 mm deep) to the right edge, where the designer has it.
There `flush` to the outline's box has no pose for it.

## Before and after

### The place check

`sum.py before after`; wall seconds at 2 threads, four checks side by
side, on a machine with other work. "Identical": the placed board is the
same file.

| Board | Path | Before (e18ea68e) | After (cd959e40) | Placed board |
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
a complete placement, and every check that passed before passes after
with the same count of parts on the back.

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
  the same edge): two resistors lie 0.2 mm elsewhere, one refinement
  pass kept 174 moves for 172. The kept placement is of a level before
  the one rule 1 acts at. The before binary repeats byte for byte
  (`runs/before-r`), so the difference is the branch's and not chance;
  the same parts are left over in both runs, so it is not the seating
  of leftovers by the log. Not traced further: a seed or attempt at a
  later level shares the work budget with the kept one.

### The schematic path

Rules 1 and 2 can change any layout from a schematic that reaches
their levels or has a connector on `"edge": "any"`. The 22 projects of
[compact-outline.md](compact-outline.md) (the tool sizes the outline),
`experiments/compact-outline/lay.sh` and `compare.py`, default budget,
2 threads; before main ce1f3512, after this branch merged with it:

| Board | Parts | of-before: outline mm | / designer | verdict | work s | of-after: outline mm | / designer | verdict | work s | Area after / before | The compact size |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| nrfmicro | 24 | 44.5 x 30 | 2.43 | complete | 436 | 44.5 x 30 | 2.43 | complete | 436 | 1.00 | kept |
| spell_tome_bottom | 25 | 40 x 27 | 0.16 | complete | 51 | 40 x 27 | 0.16 | complete | 51 | 1.00 | kept |
| irtoy | 35 | 43.5 x 29 | 1.38 | complete | 54 | 43.5 x 29 | 1.38 | complete | 54 | 1.00 | kept |
| otterpill | 43 | 42 x 28 | 1.55 | complete | 272 | 42 x 28 | 1.55 | complete | 430 | 1.00 | kept |
| duel | 45 | 57.5 x 38.5 | 0.52 | complete | 475 | 57.5 x 38.5 | 0.52 | complete | 475 | 1.00 | not tried (the room's raise sets the size) |
| aioc | 49 | 33.5 x 22.5 | 1.24 | complete | 274 | 33.5 x 22.5 | 1.24 | complete | 274 | 1.00 | kept |
| kolibri | 69 | 47.5 x 32 | 2.99 | complete | 492 | 47.5 x 32 | 2.99 | complete | 492 | 1.00 | kept |
| main | 80 | 147 x 98 | 0.94 | complete | 90 | 147 x 98 | 0.94 | complete | 90 | 1.00 | kept |
| USB_Keypad | 81 | 45 x 30 | 0.60 | complete | 473 | 45 x 30 | 0.60 | complete | 473 | 1.00 | kept |
| diybms | 91 | 125.5 x 83.5 | 0.99 | complete | 243 | 125.5 x 83.5 | 0.99 | complete | 243 | 1.00 | kept |
| upduino | 111 | 63 x 41 | 1.89 | incomplete, 18 open | 1284 | 63 x 41 | 1.89 | incomplete, 17 open | 1429 | 1.00 | not tried (the room's raise sets the size) |
| 0xcb-static | 112 | 133 x 89 | 0.49 | complete | 242 | 133 x 89 | 0.49 | complete | 242 | 1.00 | kept |
| xesc | 114 | 59 x 39.5 | 1.62 | complete | 200 | 59 x 39.5 | 1.62 | complete | 200 | 1.00 | kept |
| stm32_chiffre_36keys | 117 | 143 x 95.5 | 0.84 | complete | 504 | 143 x 95.5 | 0.84 | complete | 504 | 1.00 | kept |
| slab-pcb-left | 126 | 155.5 x 103.5 | 1.09 | complete | 256 | 155.5 x 103.5 | 1.09 | complete | 256 | 1.00 | kept |
| homebrew_486 | 127 | 162.5 x 108.5 | 0.78 | complete | 623 | 162.5 x 108.5 | 0.78 | complete | 623 | 1.00 | kept |
| bumwings_v001R64_rp2040zero_sd | 129 | 211 x 140.5 | 0.92 | incomplete, 1 open | 947 | 211 x 140.5 | 0.92 | incomplete, 1 open | 947 | 1.00 | 166.5 x 111 left incomplete: 2 unconnected items in KiCad; new DRC errors: copper_edge_clearance 3, invalid_outline 2 (454 s) |
| TelemetryOnboard | 140 | 86 x 57.5 | 0.57 | complete | 452 | 86 x 57.5 | 0.57 | complete | 452 | 1.00 | kept |
| coco2 | 156 | 209 x 139.5 | 0.76 | complete | 206 | 209 x 139.5 | 0.76 | complete | 206 | 1.00 | kept |
| OpenFC | 164 | 52.5 x 35 | 1.50 | complete | 775 | 52.5 x 35 | 1.50 | complete | 775 | 1.00 | kept |
| bp6 | 227 | 90 x 60 | 1.49 | complete | 418 | 90 x 60 | 1.49 | complete | 418 | 1.00 | kept |
| MokyaLora | 443 | 89.5 x 60 | 0.78 | complete | 493 | 89.5 x 60 | 0.78 | complete | 493 | 1.00 | kept |

- complete: of-before 20 of 22, of-after 20 of 22; lost: 0, gained: 0
- area after / before: median 1.00, sum 1.00
- area / designer, median: of-before 0.96, of-after 0.96
- work s: of-before sum 9259, median 427; of-after sum 9563, median 433
- compact kept on 19 (work 6709 s for 6554), grown on 3 (work 2345 s for 2345, 1186 s of it the attempts)

No completion is lost and none gained (20 of 22 on both sides, UPduino
and bumwings incomplete on both sides), and every outline has
the size it had. Two boards differ at all (OtterPill, complete on both
sides, and UPduino, 18 open to 17). The after side was run with the
branch while it still had the removed rule's first form
(`bin/pcb-maker-of5`); the three boards whose result differed from the
before side's were run again with the final code (`bin/pcb-maker-of8`,
`runs/of-after8`): OtterPill's and UPduino's boards are the same files
as in the table, USB Keypad's is the before side's file (the removed
rule had changed it; its row shows the final code's run). The other 19
have the before side's work seconds to the second and were not run
again.

## Tried and removed

**An `edge` entry measured to the outline's side where the part
stands.** The cause that stops the most cases is the import's `flush`
at an edge that is not the box's: UPduino's plug notch, OpenFC's
cut-back edge, nrfmicro's notch. On a board whose own outline is not
its box and that has an edge entry, the entry's distance was taken to
the outline's side facing that way where the part stands, by the
machinery a `polygon` outline of the constraints has
(`Constraints::sides`, `side_lines`): first the nearest such side
(c18935d0), then the outline's outer boundary over the body's stretch,
so that the wall of a slot cut in from another side is no edge
(12b403d0). The import kept `flush`.

| | Nearest side (c18935d0) | Outer boundary (12b403d0) |
| --- | --- | --- |
| UPduino C, place check | every part placed (2 without a place before) | every part placed |
| UPduino C, layout | 42 open | 49 open |
| OpenFC C, place check | every part placed (1 without a place before) | every part placed |
| OpenFC C, layout | complete | 3 open |
| nrfmicro A, A2, C: parts without a place (3, 3, 2 before) | 2, 2, 2 | 1, 1, 1 (U4, the pin rows) |
| slab-pcb-left C, place check (every part placed before; its layout on e18ea68e is complete) | 1 key without a place | 3 keys without a place |
| All 38 checks: every part placed (31 before) | 33 | not all run: 13 of 13 that the rule touches, of them 9 (7 before) |

So the rule does what it was built for on the three boards with a
notched or cut-back edge, and it costs slab-pcb-left, a split keyboard
of 34 keys whose outline has steps: with the connector allowed against
a step 2.5 mm under the box's top edge the keys' placement ends with
three of them without a place (none of them beside the connector). An
intermediate form placed it. With the final form a completion is lost
(slab-pcb-left C) and none is gained (OpenFC C ends 3 open), so the
rule is removed; the first form's one for one (OpenFC complete) rests
on a measure that takes a slot's wall for the board's edge (it put
slab's J3 "at the left edge" 130 mm inside the board).

What would be worth trying next is the rule as a fallback only: the
box's edge where the outline reaches it over a stretch as long as the
part, and the outline's outer boundary where it nowhere does. That
leaves slab-pcb-left's entries as they are and gives UPduino's and
OpenFC's connectors a pose. Not built: each trial is an hour of place
checks.

The first form of the `any` rule (long parts only) sent UPduino's J1 to
the left edge, between the mounting holes; the rule for parts held in
place was added to it, not put in its place.

## What is left, ranked by the cases it stops

1. **`flush` at an edge that is not the box's** (UPduino C, OpenFC C,
   nrfmicro's connectors: 3 of the 5 failing boards and paths). See
   "Tried and removed" for the measure that places them and what it
   cost.
2. **A footprint that spans the board** (nrfmicro on every path, trial
   5's helios): unchanged from [designer-area.md](designer-area.md).
3. **A part larger than the board** (kolibri's J1): the designer's
   answer is the body 15.6 mm over the left edge with the pads 1 mm
   inside it; the tool takes the top edge for it (the nearest in the
   placement without the entry) and three parts stay without a place.
   The place check's line names the size (`J1 is 14.3 x 22.8 mm`), not
   an entry; an edge for `any` chosen by how far the body can pass each
   edge with its pads inside is the general form, not built.
4. **Connectors pass the edge by less than designers let them.** 17 of
   25 designers' connectors pass the edge by a median of 2.5 mm; the
   tool's stop where their pads keep the copper-to-edge clearance.
   Which pads of a connector may pass the edge (shell tabs in slots,
   a mid-mount's pads) the footprint does not say in a way the tool
   reads.
5. **The 0.5 mm of rule 1** is a bound chosen from the libraries'
   convention, not measured: the census counts bodies over the edge
   but not by how much.
6. A failing check is slow: 10 to 30 minutes at 2 threads against 10 s
   to 4 minutes for one that passes (it places on larger rectangles).
   Trial 6's documentation gap 8, unchanged.

## Not verified

- No layout was run with the kept rules on the designers' outlines: no
  board places completely that did not before.
- The benchmark tiers were not run (the nightly is the judge). Rule 1
  changes the legal set of a board with constraints whose placement
  reaches the inset level and has a part with its copper more than the
  margin inside its body; rule 2 the edge of a part on `"edge": "any"`
  where the placement without the entry has it nearest to an edge it
  cannot have.
- The 38 place checks compare e18ea68e with cd959e40 on that base; they
  were not repeated after the merge with main ce1f3512.
