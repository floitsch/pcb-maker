# The tool's own outline, compact first (2026-12-10)

Trial 6 (`build/scratch/trial-1210/findings.md`) found the boards the
tool sizes itself (`"outline": {}`, the start from a schematic) at 1.6 to
3.4 times the designer's area, and
[designer-area.md](designer-area.md) measured why: the sizing rule is the
median board of the benchmark's designers (2 times the parts' area with
spacing on two copper layers, 1.5 on more), and the trial's designers sit
at 0.73 to 0.85, on both sides. A user whose first board comes out 2.5
times too large shrinks it by hand, a run per size. This package measured
how small the tool's own outline can be and still route, and made the
tool try that size first by itself.

Scripts: `experiments/compact-outline/` (`prep.py` the schematic tier's
imports as a first user gets them, `boards.py` the 22 boards, `lay.sh`
one layout, `q.sh` the queue, `table.py` and `tables.sh` the tables,
`short.sh` and `shortsum.py` the short tier). Outputs:
`build/scratch/compact-outline` (`in/` the imported projects, `runs/<tag>/`
the layouts, `short/<binary>/`, `tables.md` every table as its rows
arrived, `bin/` the binaries).

## The boards

22 projects whose outline the tool sizes, every part movable, the
import's own `constraints.json` (`"move_all": true`, `"outline": {}`,
the plug-in connectors on `"edge": "any"`) and nothing else:

- the schematic tier's 12 (`benchmarks/agent-tasks/schematic.json`),
  imported with `import-kicad-netlist --layers N --footprints-from <the
  designer's board>` as the tier does (`prep.py`). The tier itself draws
  the designer's outline and moves the task's constraints onto the
  import; here neither is done: the tier as it runs brings its own
  outline and is not changed by this package;
- trial 6's eight path B projects (`build/scratch/trial-1210/work/<board>/b/proj`);
- trial 5's kolibri (its `proj2` with the pinned size replaced by `{}`)
  and aioc (imported again without `--mechanical-from`).

"Area / parts" below is the outline's area over the parts' area with
spacing (the sizing rule's unit); "Area / designer" over the designer's
board. For the keyboards and the boards an enclosure sizes (spell_tome,
urchin `main`, 0xcb-static, the keypads, homebrew_486, coco2) the
designer's area is the form factor's, not the parts'.

## The frontier

`layout-kicad-board` at the rule's factor (`default`: 2 on two layers,
1.5 on more) and at 1.5, 1.25 and 1.0, the sides chosen by the tool. The
factor was set by a switch of the measurement binary
(`PCB_PLACER_AREA_FACTOR`, commit 44b2637b, removed with the mechanism):
unlike the user's `area_factor` it keeps the room's raise for what the
parts need beside area, as the mechanism does. All runs at 2 threads, at
most four side by side, `PCB_MAKER_LEDGER_SHORT=1` and a cold cache each,
on a machine at a load of 50 to 110 (wall seconds say little; work is the
reference machine's seconds). The six smallest boards ran at the default
budget of 1500 s of work; the others at a third of the budgets
(`total_seconds` 500, as the schematic tier runs), because a layout that
does not complete uses its whole budget: Duel's two compact sizes at the
full budget were stopped after 25 minutes each and run again at a third.
The 1.0 rung was dropped for the nine largest boards for the same reason,
and the 1.25 rung of the last seven is the mechanism's own attempt below.

At the default budget (1500 s of work; base 2f382fd9 with the switch):

| Board | Factor | Outline mm | Area / parts | Area / designer | Back | First route open | Verdict | Open | Vias | mm | Work s | Wall s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| nrfmicro | default | 55.5 x 37 | 2.01 | 3.74 |  | 0 | complete | 0 | 11 | 690 | 110 | 243 |
| nrfmicro | 1.5 | 48 x 32 | 1.50 | 2.80 |  | 0 | complete | 0 | 11 | 622 | 116 | 226 |
| nrfmicro | 1.25 | 44.5 x 30 | 1.31 | 2.43 | 14 | 0 | complete | 0 | 16 | 620 | 142 | 297 |
| nrfmicro | 1.0 | 44.5 x 30 | 1.31 | 2.43 | 14 | 0 | complete | 0 | 16 | 620 | 142 | 295 |
| spell_tome_bottom | default | 50.5 x 34 | 2.03 | 0.26 |  | 0 | complete | 0 | 3 | 225 | 26 | 58 |
| spell_tome_bottom | 1.5 | 44 x 29.5 | 1.53 | 0.20 |  | 0 | complete | 0 | 5 | 222 | 17 | 31 |
| spell_tome_bottom | 1.25 | 40 x 27 | 1.28 | 0.16 | 17 | 0 | complete | 0 | 6 | 173 | 60 | 91 |
| spell_tome_bottom | 1.0 | 39 x 26 | 1.20 | 0.15 | 17 | 0 | complete | 0 | 5 | 230 | 77 | 101 |
| irtoy | default | 55 x 37 | 2.02 | 2.23 |  | 0 | complete | 0 | 3 | 367 | 65 | 112 |
| irtoy | 1.5 | 48 x 32 | 1.53 | 1.68 |  | 0 | complete | 0 | 2 | 303 | 77 | 113 |
| irtoy | 1.25 | 43.5 x 29 | 1.25 | 1.38 | 25 | 0 | complete | 0 | 1 | 409 | 43 | 56 |
| irtoy | 1.0 | 40 x 27 | 1.07 | 1.18 | 25 | 0 | complete | 0 | 3 | 377 | 56 | 126 |
| otterpill | default | 53 x 35.5 | 2.02 | 2.48 |  | 0 | complete | 0 | 46 | 936 | 96 | 130 |
| otterpill | 1.5 | 46 x 30.5 | 1.51 | 1.85 | 34 | 1 | complete | 0 | 59 | 845 | 201 | 246 |
| otterpill | 1.25 | 42 x 28 | 1.27 | 1.55 | 34 | 5 | complete | 0 | 50 | 877 | 650 | 396 |
| otterpill | 1.0 | 41 x 27.5 | 1.21 | 1.48 | 34 | 1 | complete | 0 | 65 | 891 | 161 | 167 |
| duel | default | 57.5 x 38.5 | 2.32 | 0.52 | 35 | 0 | complete | 0 | 76 | 712 | 131 | 168 |
| aioc | default | 42.5 x 28.5 | 2.03 | 2.00 |  | 0 | complete | 0 | 24 | 583 | 80 | 124 |
| aioc | 1.5 | 37.5 x 25 | 1.57 | 1.55 |  | 0 | complete | 0 | 40 | 527 | 92 | 133 |
| aioc | 1.25 | 33.5 x 22.5 | 1.27 | 1.24 | 37 | 0 | complete | 0 | 31 | 639 | 86 | 139 |
| aioc | 1.0 | 30 x 20 | 1.01 | 0.99 | 37 |  | incomplete | 3 | 30 | 577 | 287 | 286 |

At a third of the budgets (500 s of work):

| Board | Factor | Outline mm | Area / parts | Area / designer | Back | First route open | Verdict | Open | Vias | mm | Work s | Wall s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| duel | default | 57.5 x 38.5 | 2.32 | 0.52 | 35 | 1 | incomplete | 1 | 103 | 889 | 459 | 281 |
| kolibri | default | 52 x 35 | 1.52 | 3.58 |  | 1 | complete | 0 | 170 | 1467 | 238 | 219 |
| kolibri | 1.25 | 47.5 x 32 | 1.27 | 2.99 | 64 | 0 | complete | 0 | 139 | 1221 | 169 | 176 |
| kolibri | 1.0 | 43 x 29 | 1.04 | 2.45 | 64 | 0 | complete | 0 | 130 | 1104 | 175 | 179 |
| main | default | 186 x 124 | 2.01 | 1.50 |  | 0 | complete | 0 | 39 | 1915 | 91 | 79 |
| main | 1.5 | 161 x 107.5 | 1.51 | 1.12 |  | 0 | complete | 0 | 39 | 1847 | 80 | 71 |
| main | 1.25 | 147 x 98 | 1.26 | 0.94 |  | 0 | complete | 0 | 36 | 1859 | 90 | 80 |
| main | 1.0 | 131.5 x 87.5 | 1.00 | 0.75 |  | 0 | complete | 0 | 39 | 1734 | 63 | 55 |
| USB_Keypad | default | 56.5 x 38 | 2.03 | 0.95 |  | 0 | complete | 0 | 53 | 951 | 98 | 108 |
| USB_Keypad | 1.5 | 49 x 33 | 1.53 | 0.72 |  | 0 | complete | 0 | 68 | 947 | 80 | 90 |
| USB_Keypad | 1.25 | 45 x 30 | 1.27 | 0.60 | 68 | 0 | complete | 0 | 32 | 999 | 439 | 337 |
| USB_Keypad | 1.0 | 40.5 x 27.5 | 1.05 | 0.49 | 68 | 1 | complete | 0 | 46 | 673 | 326 | 268 |
| diybms | default | 158.5 x 105.5 | 2.00 | 1.58 |  | 0 | complete | 0 | 54 | 2694 | 196 | 281 |
| diybms | 1.5 | 137.5 x 91.5 | 1.51 | 1.19 |  | 0 | complete | 0 | 55 | 2995 | 143 | 210 |
| diybms | 1.25 | 125.5 x 83.5 | 1.26 | 0.99 |  | 0 | complete | 0 | 64 | 3281 | 143 | 198 |
| diybms | 1.0 | 100 x 83.5 | 1.00 | 0.79 |  | 0 | complete | 0 | 71 | 2730 | 150 | 203 |
| upduino | default | 63 x 41 | 1.56 | 1.89 |  | 14 | incomplete | 7 | 169 | 2180 | 364 | 337 |
| upduino | 1.25 | 63 x 37.5 | 1.43 | 1.73 | 77 | 16 | incomplete | 16 | 177 | 2331 | 227 | 165 |
| upduino | 1.0 | 63 x 33.5 | 1.28 | 1.54 | 77 | 20 | incomplete | 18 | 155 | 2125 | 277 | 236 |
| 0xcb-static | default | 168.5 x 112.5 | 2.01 | 0.79 |  | 0 | complete | 0 | 1 | 3071 | 54 | 135 |
| 0xcb-static | 1.5 | 145.5 x 97 | 1.50 | 0.58 |  | 0 | complete | 0 | 12 | 4077 | 154 | 215 |
| 0xcb-static | 1.25 | 133 x 89 | 1.26 | 0.49 |  | 0 | complete | 0 | 5 | 2661 | 178 | 190 |
| 0xcb-static | 1.0 | 100 x 94.5 | 1.00 | 0.39 |  |  | 35 without a place | None |  | 0 | 203 | 380 |
| xesc | default | 65 x 43.5 | 1.52 | 1.97 |  | 0 | complete | 0 | 132 | 1657 | 81 | 130 |
| xesc | 1.25 | 59 x 39.5 | 1.26 | 1.62 | 74 | 0 | complete | 0 | 125 | 1794 | 75 | 112 |
| xesc | 1.0 | 53 x 35.5 | 1.01 | 1.31 | 74 | 0 | complete | 0 | 114 | 1476 | 99 | 104 |
| stm32_chiffre_36keys | default | 181 x 120.5 | 2.00 | 1.34 |  | 0 | complete | 0 | 76 | 4200 | 299 | 393 |
| stm32_chiffre_36keys | 1.5 | 156.5 x 104.5 | 1.50 | 1.01 |  | 0 | complete | 0 | 80 | 4155 | 289 | 443 |
| stm32_chiffre_36keys | 1.25 | 143 x 95.5 | 1.25 | 0.84 |  | 0 | complete | 0 | 83 | 4102 | 308 | 732 |
| stm32_chiffre_36keys | 1.0 | 130.5 x 85.5 | 1.03 | 0.69 |  |  | 16 without a place | None |  | 0 | 206 | 1283 |
| slab-pcb-left | default | 196.5 x 131 | 2.01 | 1.74 |  | 0 | complete | 0 | 99 | 3244 | 218 | 599 |
| slab-pcb-left | 1.5 | 170 x 113.5 | 1.51 | 1.31 |  | 0 | complete | 0 | 111 | 2997 | 228 | 495 |
| slab-pcb-left | 1.25 | 155.5 x 103.5 | 1.26 | 1.09 | 76 | 0 | complete | 0 | 75 | 2887 | 326 | 378 |
| slab-pcb-left | 1.0 | 152.5 x 101.5 | 1.21 | 1.05 | 76 | 3 | complete | 0 | 81 | 2863 | 366 | 371 |
| homebrew_486 | default | 178 x 119 | 1.50 | 0.94 |  | 0 | complete | 0 | 1224 | 23482 | 497 | 765 |
| homebrew_486 | 1.25 | 162.5 x 108.5 | 1.25 | 0.78 | 75 | 0 | complete | 0 | 904 | 19896 | 458 | 678 |
| bumwings_v001R64_rp2040zero_sd | default | 211 x 140.5 | 2.01 | 0.92 |  | 2 | incomplete | 1 | 91 | 4143 | 468 | 579 |
| bumwings_v001R64_rp2040zero_sd | 1.5 | 182.5 x 122 | 1.51 | 0.69 |  | 0 | incomplete | 0 | 80 | 4173 | 123 | 202 |
| TelemetryOnboard | default | 94 x 62.5 | 1.51 | 0.68 |  | 1 | complete | 0 | 160 | 2279 | 186 | 575 |
| coco2 | default | 250 x 167 | 2.01 | 1.09 |  | 0 | complete | 0 | 333 | 20061 | 226 | 753 |
| coco2 | 1.5 | 216.5 x 144.5 | 1.50 | 0.82 |  | 0 | incomplete | 1 | 334 | 18069 | 268 | 815 |
| OpenFC | default | 57.5 x 38.5 | 1.53 | 1.80 |  | 1 | incomplete | 1 | 174 | 922 | 451 | 635 |
| bp6 | default | 98.5 x 66 | 1.51 | 1.80 |  | 3 | complete | 0 | 503 | 4768 | 353 | 505 |
| MokyaLora | default | 98 x 65.5 | 1.51 | 0.93 |  | 0 | complete | 0 | 403 | 4799 | 383 | 361 |

What it says:

- **1.25 loses no board.** Every board that completes at the rule's
  size completes at 1.25 where it was run: 14 of 14 (the six at the
  full budget, eight at a third), on 0.62 to 0.65 of the rule's area on
  two layers and 0.83 on more. UPduino completes at neither.
- **1.0 loses three of 13**: aioc (3 open on 30 x 20 mm, the designer's
  own area), 0xcb-static and stm32_chiffre (35 and 16 parts without a
  place: keyboards whose switches need the area). Ten complete, on
  about half the rule's area.
- **The rule's size is not the safe end either**: coco2 completes at 2.0
  and leaves one connection open at 1.5; bumwings is incomplete at 2.0
  (1 open) and at 1.5 (none open, DRC errors); OpenFC and Duel are
  incomplete at the rule's size on a third of the budget. One
  connection on such a board is the noise docs/handover.md describes,
  not a size effect.
- **The room's raise sets the size of three boards**, whatever the
  factor: nrfmicro (the pin-row frame as a body: 44.5 x 30 at 1.25 and
  at 1.0), Duel (57.5 x 38.5, 2.3 times the parts' area on four layers)
  and UPduino (63 mm for its headers: 63 x 41, 37.5 and 33.5).
- **A compact board is a two-sided board** unless its parts are
  through-hole or held on the front: at 1.25 the front is over the
  room's 70 % and the tool sends 14 to 77 surface-mount parts to the
  back (the "Back" column; the keyboards and diyBMS stay on one side).
  (Since 2026-12-16 the compact size is laid out with every part on the
  front first, and 12 of 14 such boards complete so:
  [sides.md](sides.md).)
- **The work is the same order, with outliers upward**: at 1.25 against
  the rule's size 142 s for 110 (nrfmicro), 60 for 26, 43 for 65, 86
  for 80, 169 for 238, 90 for 91, 143 for 196, 75 for 81, 308 for 299,
  458 for 497, but 650 for 96 (OtterPill, at the full budget), 439 for
  98 (USB_Keypad), 178 for 54 (0xcb-static) and 326 for 218 (slab).
- **The first route does not predict the outcome**: of the complete
  layouts, OtterPill's had 5 terminals open after the first route at
  1.25 and 1 at 1.5 and 1.0, kolibri's 1 at the rule's size, bp6's 3.

## The mechanism

Candidate (a), a smaller default factor alone, cannot go below the size
every board completes on, and nothing in the frontier says where that is
for the next board. Candidate (c), shrinking after a complete layout, pays
a second layout on every board. Chosen: (b), compact first and grow on
evidence, with the layout itself as the evidence.

- **The compact size** is `COMPACT_AREA_FACTOR` = 1.25 times the parts'
  area with spacing, with the same raise as the designers' size
  (`settle_outline`: a row, an edge's parts, the longest part, held
  parts) and the sides chosen at that size: at 1.25 the front is over
  the room's 70 % unless the parts are through-hole or held there, so
  the tool uses both sides, as the trial's designers do
  (`place/compact_outline.rs`).
- **It is tried where it is worth it**: where its area is at most 0.9 of
  the designers' size's (`compact_outline`, two lowerings and no
  placement). Where the room's raise sets both sizes (UPduino's 62 mm
  headers, Duel's radio module) nothing is tried and the run is the one
  it was.
- **The place check** (`place_kicad_board_compact_first`) places on the
  compact size; where parts find no place it places on the designers'
  size as before (with the search for a larger rectangle there, not at
  the compact size) and says what the compact placement left.
- **The layout** (`src/agent_cli/compact_outline.rs`) lays the board out
  on the compact size with a third of its budget (500 of the default
  1500 s of work). A complete verdict is the run's result: the same
  code path as any layout, on a smaller board. Anything else (parts
  without a place, an open connection, a new DRC error, a missed
  constraint, the wall guard) and the layout runs again as given on the
  designers' size with the budget that is left, at least two thirds: a
  process of its own that writes the same output directory and ends the
  run with its exit code, inside the first one's memory reservation. The
  attempt's files stay in `<out>/compact-attempt/`.
- **The verdict says the size and why**: `sized_outline.compact` (the
  board is on the compact size), `sized_outline.compact_attempt` (on the
  designers' size after an attempt: its size, outcome, work, files), the
  summary line with both, and `pin` as before. The first stderr line of
  the run names both sizes and the attempt's budget.
- **Not a setting.** `"outline": {"width", "height"}`, `area_factor`
  and `shrink` are the user's and none of this runs with them
  (`sized_by_tool`); nor for `--reuse-routes` (the previous board's
  outline) or a free dimension. Nothing was added to the agent contract
  but the two report fields.

Why 1.25 and one size: it is the smallest rung of the frontier at which
no board that completes at the rule's size fails. At 1.0 three boards of
the 13 measured do not complete (aioc 3 open; 0xcb-static and
stm32_chiffre without a place for 35 and 16 parts), each after 200 to
290 s of work that a ladder 1.0, 1.25, designers' would spend before the
size that works.

Why the whole layout and not a probe: the layout's first route was the
candidate for a cheap test. On the frontier it does not separate: OtterPill
completes at 1.25 with 5 terminals open after the first route and at 1.5
and 1.0 with 1; kolibri completes at the rule's size with 1; a rule "grow
unless the first route is clean" would send OtterPill to 2.5 times its
designer's area for nothing, and
[sized-outline.md](sized-outline.md) had measured the same of the 60 s
probe (its open count not monotonic in the size, different by seed). The
verdict is the one signal that is what the user wants, and the budget
share bounds what asking it costs.

The cost: a board that completes on the compact size pays that layout
alone (on the 17 boards that kept it, 4404 s of work together for the 5070 s their layouts at the
rule's size took; single boards up to five times theirs: aioc 394 s for
80, USB_Keypad 428 for 120). A board that does not has spent at most a
third of the budget there (500 s of work at the defaults, more where
KiCad's checks at its end run past it: the layout after it keeps at
least two thirds) and then gets the layout it got before, on two thirds
of the budget and more. A place check pays the compact placement where
it fails.

## Evidence

### The mechanism on the 22 boards

`layout-kicad-board <project> <board> <out> auto <project>/layout.json`
at the default budget (1500 s of work), 2 threads, four side by side, a
cold cache each (`lay.sh`): main's binary of the night of 2026-12-15
(6a7e9f8a, the code of main 99b39de5; `runs/main5`) and this branch
with main merged (4931e3a0, `bin/pcb-maker-m5`; `runs/mech5`), on a
machine at a load of 10 to 50.

| Board | Parts | main5: outline mm | / designer | verdict | work s | mech5: outline mm | / designer | verdict | work s | Area after / before | The compact size |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| nrfmicro | 24 | 55.5 x 37 | 3.74 | complete | 110 | 44.5 x 30 | 2.43 | complete | 144 | 0.65 | kept |
| spell_tome_bottom | 25 | 50.5 x 34 | 0.26 | complete | 26 | 40 x 27 | 0.16 | complete | 18 | 0.63 | kept |
| irtoy | 35 | 55 x 37 | 2.23 | complete | 65 | 43.5 x 29 | 1.38 | complete | 38 | 0.62 | kept |
| otterpill | 43 | 53 x 35.5 | 2.48 | complete | 96 | 53 x 35.5 | 2.48 | complete | 448 | 1.00 | 42 x 28 left incomplete: 12 unconnected items in KiCad (346 s) |
| duel | 45 | 57.5 x 38.5 | 0.52 | complete | 131 | 57.5 x 38.5 | 0.52 | complete | 131 | 1.00 | not tried (the room's raise sets the size) |
| aioc | 49 | 42.5 x 28.5 | 2.00 | complete | 80 | 33.5 x 22.5 | 1.24 | complete | 394 | 0.62 | kept |
| kolibri | 69 | 52 x 35 | 3.58 | complete | 231 | 47.5 x 32 | 2.99 | complete | 226 | 0.84 | kept |
| main | 80 | 186 x 124 | 1.50 | complete | 132 | 147 x 98 | 0.94 | complete | 90 | 0.62 | kept |
| USB_Keypad | 81 | 56.5 x 38 | 0.95 | complete | 120 | 45 x 30 | 0.60 | complete | 428 | 0.63 | kept |
| diybms | 91 | 158.5 x 105.5 | 1.58 | complete | 141 | 125.5 x 83.5 | 0.99 | complete | 191 | 0.63 | kept |
| upduino | 111 | 63 x 41 | 1.89 | incomplete, 17 open | 1170 | 63 x 41 | 1.89 | incomplete, 17 open | 1170 | 1.00 | not tried (the room's raise sets the size) |
| 0xcb-static | 112 | 168.5 x 112.5 | 0.79 | complete | 89 | 133 x 89 | 0.49 | complete | 233 | 0.62 | kept |
| xesc | 114 | 65 x 43.5 | 1.97 | complete | 209 | 59 x 39.5 | 1.62 | complete | 170 | 0.82 | kept |
| stm32_chiffre_36keys | 117 | 181 x 120.5 | 1.34 | complete | 317 | 143 x 95.5 | 0.84 | complete | 309 | 0.63 | kept |
| slab-pcb-left | 126 | 196.5 x 131 | 1.74 | complete | 303 | 155.5 x 103.5 | 1.09 | complete | 395 | 0.63 | kept |
| homebrew_486 | 127 | 178 x 119 | 0.94 | complete | 747 | 162.5 x 108.5 | 0.78 | complete | 458 | 0.83 | kept |
| bumwings_v001R64_rp2040zero_sd | 129 | 211 x 140.5 | 0.92 | incomplete, 1 open | 493 | 211 x 140.5 | 0.92 | incomplete, 1 open | 947 | 1.00 | 166.5 x 111 left incomplete: 2 unconnected items in KiCad; new DRC errors: copper_edge_clearance 3, invalid_outline 2 (454 s) |
| TelemetryOnboard | 140 | 94 x 62.5 | 0.68 | complete | 152 | 86 x 57.5 | 0.57 | complete | 260 | 0.84 | kept |
| coco2 | 156 | 250 x 167 | 1.09 | complete | 333 | 209 x 139.5 | 0.76 | complete | 283 | 0.70 | kept |
| OpenFC | 164 | 57.5 x 38.5 | 1.80 | incomplete, 3 open | 1300 | 52.5 x 35 | 1.50 | complete | 309 | 0.83 | kept |
| bp6 | 227 | 98.5 x 66 | 1.80 | complete | 626 | 98.5 x 66 | 1.80 | complete | 905 | 1.00 | 90 x 60 left incomplete: 26 unconnected items in KiCad (387 s) |
| MokyaLora | 443 | 98 x 65.5 | 0.93 | complete | 714 | 89.5 x 60 | 0.78 | complete | 457 | 0.84 | kept |

```
complete: main5 19 of 22, mech5 20 of 22; lost: 0, gained: 1
area after / before: median 0.76, sum 0.74
area / designer, median: main5 1.54, mech5 0.96
work s: main5 sum 7587, median 180; mech5 sum 8005, median 296
compact kept on 17 (work 4404 s for 5070), grown on 3 (work 2299 s for 1215, 1187 s of it the attempts)
```

- **Completions: 19 of 22 before, 20 after; none lost.** OpenFC, which
  leaves 3 connections open on the rule's 57.5 x 38.5 mm after 1300 s,
  completes on the compact 52.5 x 35 mm in 309 s (one board, one
  placement: not a claim that smaller routes better). UPduino and
  bumwings complete on neither side.
- **17 boards keep the compact size**, on 0.62 to 0.70 of the area on
  two layers and 0.82 to 0.84 on more. Over all 22 the area is 0.74 of
  before in sum (median 0.76), and the median area over the designer's
  goes from 1.54 to 0.96. Against the designer's on the trial boards:
  nrfmicro 3.7 to 2.4, irtoy 2.2 to 1.4, aioc 2.0 to 1.2, diyBMS 1.6 to
  1.0, xESC 2.0 to 1.6, kolibri 3.6 to 3.0.
- **Three boards grow back** and end as before: OtterPill (12 open on
  42 x 28 mm after 346 s; complete on 53 x 35.5), Bus Pirate 6 (26 open
  on 90 x 60 after 387 s; complete on 98.5 x 66) and bumwings (2 open
  and new DRC errors on 166.5 x 111 after 454 s; then 1 open, as
  before). OtterPill completes on 42 x 28 with more work (650 s in the
  frontier at the full budget): the attempt's third is what it is cut
  by, and the two boards trial 6 named for their area stay at 2.5 and
  1.8 times the designer's.
- **Two boards have nothing to try** (Duel, UPduino: the room's raise
  sets the size) and their runs are the same to the second of work.
- **Work**: 8005 s for 7587 over the 22 (+6 %). The 17 kept boards 4404
  for 5070; the three grown ones 2299 for 1215, of which the attempts
  1187: that is the price of the mechanism where it does not pay, 350
  to 450 s a board here and bounded by the third of the budget.
- The 22 rows repeat the verdicts, the outlines and the work of the
  same runs on the base (d1066baf, before main was merged, at a load of
  50 to 110, `runs/mech`): the results do not depend on the load, and
  nothing merged since changed these boards.

### The fallback

`runs/m3tiny` (the base's binary; aioc with `total_seconds` 9, so that the attempt cannot
complete): the attempt on 33.5 x 22.5 mm ends "incomplete: 1 unconnected
items in KiCad" after 9 s of work, its files move to `compact-attempt/`,
and the layout on 42.5 x 28.5 mm with the 6 s left completes (exit 0, 18 s
of work in all in the verdict, `sized_outline.compact_attempt` with the
size, the outcome, the work and the directory).

The three boards above are the fallback at the default budget: each
verdict has `sized_outline.compact_attempt`, the attempt's own verdict
and board are in `runs/mech5/<board>-default/compact-attempt/`, and the
work reported is the attempt's and the layout's together.

### The short tier

The short tier's tasks bring their own outline (none of the 12 has an
`outline` entry in its constraints: `compact_outline` returns before
anything is changed). One layout each from the prepared inputs of the
night of 2026-12-15 at a third of the budget (`short.sh`, as
designer-area.md's), with the same two binaries (`short/main5`,
`short/m5`):

| Board | main5: verdict, open, new errors, vias, mm | m5: verdict, open, new errors, vias, mm | Routed board |
| --- | --- | --- | --- |
| 0xCB-dev__0xCB-1337__1337-v4.0 | complete, 0, 0, 65, 1450 | complete, 0, 0, 65, 1450 | identical |
| CDFER__Business-Cards__USB_Cable_Tester__PCB | complete, 0, 0, 85, 1889 | complete, 0, 0, 85, 1889 | identical |
| CDFER__Business-Cards__USB_Keypad | incomplete, 0, 6, 155, 1981 | incomplete, 0, 6, 155, 1981 | identical |
| CDFER__Business-Cards__WLED_Matrix | incomplete, 3, 0, 139, 2672 | incomplete, 3, 0, 139, 2672 | identical |
| CRImier__MyKiCad__framework_mobo_lefthalf | incomplete, 0, 6, 105, 1330 | incomplete, 0, 6, 105, 1330 | identical |
| ISSUIUC__ISS-PCB__MIDAS-MK1.1__MIDAS-MK1.1-revA | complete, 0, 0, 277, 4108 | complete, 0, 0, 277, 4108 | identical |
| OpenDrone-hw__OpenFC-Lite__OpenFC | complete, 0, 0, 174, 1479 | complete, 0, 0, 174, 1479 | identical |
| Seeed-Studio__OSHW-reCamera-Series__reCamera_S101_v1.1 | complete, 0, 0, 72, 696 | complete, 0, 0, 72, 696 | identical |
| bitshiftcrazy__spell_tome__spell_tome_bottom | complete, 0, 0, 7, 258 | complete, 0, 0, 7, 258 | identical |
| duckyb__eternal-keypad__eternal-keypad | complete, 0, 0, 32, 3069 | complete, 0, 0, 32, 3069 | identical |
| duckyb__urchin__main | incomplete, 0, 8, 40, 2609 | incomplete, 0, 8, 40, 2609 | identical |
| tomunderwood99__CharlieBoard__Blue_Line | complete, 0, 0, 26, 230 | complete, 0, 0, 26, 230 | identical |
| sum | 8 complete, 3 open, 1177 vias, 21771 mm | 8 complete, 3 open, 1177 vias, 21771 mm | |

The twelve routed boards are byte-identical. (The same pair on the base
at a load of 100 differed on WLED_Matrix by one connection, 3 open
against 4 from the same placed board, `short/f0` and `short/m4`: a
load-dependent step at the end of a layout that uses its whole budget,
not this change; on the quieter machine both sides give the same file.)

### Gate

At 4931e3a0 (main 99b39de5 merged; later commits change this record
alone): `cargo fmt --check` clean; `cargo clippy --workspace
--all-targets -- -D warnings` clean; `bash scripts/check.sh --fast`:
"all checks passed (fast) on 4931e3a0"; `cargo test --release --test
agent_walkthrough`: 3 passed (its keyboard has an outline of a given
size in every step: nothing in it changed, no expectation was touched).
`docs/config-reference.md` and the environment index in
`docs/handover.md` were regenerated for `PCB_MAKER_COMPACT_ATTEMPT`
(set by the layout for the process it starts; listed as a switch, not in
`--help`).

## Not verified, and left

- **The place check's fallback on a real board.** The unit test
  (`the_tools_outline_is_tried_at_the_compact_size_first`) covers the
  compact placement and the sizes; no board of the 22 leaves parts
  without a place at 1.25, so `place-kicad-board` going on at the
  designers' size was not seen outside the code path the layout's
  fallback shares. `place-kicad-board` itself was not run on the 22.
- **The budget split under a small budget.** A layout whose attempt
  fails has two thirds of its budget for the board it got with all of
  it before. At the default 1500 s every board that completed before
  still does (the three grown ones need 96, 626 and, incomplete, 493 s
  of 1000). At a third of the budget, where the schematic tier runs,
  the attempt would have 167 s and 13 of the 17 boards need more
  than that on the compact size: more boards would grow back, on 333 s.
  Not run. The schematic tier itself draws the designer's outline and
  is not touched.
- **The projects of sized-outline.md** (eis, cynthion and the other
  from-schematic projects, `build/from-schematic`): at a level of 0.65
  side-assign.md saw eis and cynthion lose when sent to two sides. Here
  they would get an attempt and, failing it, the board they got before
  on two thirds of the budget. Not run.
- **One compact size.** 1.0 completes on ten of 13 boards on about half
  the rule's area; a ladder 1.0, 1.25, designers' was not built: its
  failures cost 200 to 290 s each before the size that works. Raising
  the attempt's share (OtterPill needs 650 s at 1.25) was not tried
  either: it is one board's number.
- **Two sides by default.** The compact board has most surface-mount
  parts on the back where the designers' size had none (trial 6's
  finding 5.3, "most parts on the back"). The verdict says so and gives
  the `front` entry; with it the outline is sized for one side and no
  attempt is smaller than that.
- **`layout-kicad-schematic`** runs `layout-kicad-board` as a process
  and so gets the attempt in each of its layouts; not run.
- Not run: the designer, expansion and held-out tiers (their tasks bring
  an outline: `compact_outline` returns `None` before anything changes,
  as on the short tier), Windows (the second layout is a child process
  of the same executable), a run killed between the attempt and the
  layout after it (the attempt's files are then in
  `<out>.compact-attempt` beside an output that does not exist).
- **Documents outside this package's files** still describe one size
  for the tool's outline: docs/constraints.md (the `outline` row and
  "An outline the tool sizes"), docs/agents/layout.md (the skeleton
  paragraph), docs/agents/verdict-fields.md and docs/agents/contract.md
  (`sized_outline.compact`, `compact_attempt`), README.md ("larger than
  a dense designer's board").
