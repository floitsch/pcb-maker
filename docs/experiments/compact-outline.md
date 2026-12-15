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

FRONTIER_TABLES

What it says:

FRONTIER_FINDINGS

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
  headers, nrfmicro's frame at more than two layers' factor) nothing is
  tried and the run is the one it was.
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
MEASURED_AT_1 do not complete (aioc 3 open; 0xcb-static and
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
alone (MECH_WORK_SUMMARY). A board that does not has spent at most a
third of the budget there (500 s of work at the defaults, more where
KiCad's checks at its end run past it: the layout after it keeps at
least two thirds) and then gets the layout it got before, on two thirds
of the budget and more. A place check pays the compact placement where
it fails.

## Evidence

### The mechanism on the 22 boards

`layout-kicad-board <project> <board> <out> auto <project>/layout.json`
with the binary of d1066baf (`bin/pcb-maker-m4`), the default budget,
2 threads; "today" is the frontier's row at the rule's factor (the six
smallest at the same budget, the others at a third of it).

MECH_TABLE

MECH_FINDINGS

### The fallback

`runs/m3tiny` (aioc with `total_seconds` 9, so that the attempt cannot
complete): the attempt on 33.5 x 22.5 mm ends "incomplete: 1 unconnected
items in KiCad" after 9 s of work, its files move to `compact-attempt/`,
and the layout on 42.5 x 28.5 mm with the 6 s left completes (exit 0, 18 s
of work in all in the verdict, `sized_outline.compact_attempt` with the
size, the outcome, the work and the directory).

FALLBACK_ROWS

### The short tier

The short tier's tasks bring their own outline (none of the 12 has an
`outline` entry in its constraints: `compact_outline` returns before
anything is changed). One layout each from the night's prepared inputs
at a third of the budget (`short.sh`, as designer-area.md's), with the
measurement binary of the base (44b2637b: main 2f382fd9 and the switch,
unset) and with d1066baf:

SHORT_TABLE

### Gate

GATE

## Not verified, and left

NOT_VERIFIED
