# Run a layout

Answers: how `layout-kicad-board` and `place-kicad-board` are run, what the layout config holds (budget, work rates, threads, pin swapping, a free dimension), how to check constraints quickly, how to follow a running layout (`status.json`), where the outputs are, and when zone fills are saved in the result.

Entry point and cookbook: [../agents.md](../agents.md).

## Run

```sh
echo '{"placer": {"constraints": "constraints.json"}}' > layout.json
pcb-maker layout-kicad-board <project-dir> <board-id> <out-dir> auto layout.json
```

- **Class clearance warnings.** Route and layout verdicts expose active
  KiCad netclass warnings in `class_clearance_warnings`, with the
  configured and measured gaps, exact item IDs, available net names, and
  locations from `drc.json`. A report can show these warnings with a
  `complete` status under the project's configured severity. Inspect
  track and via examples for a legal route at the configured gap. Review
  pad-pair examples in the footprint and placement.

- **`auto`** takes the design rules (net classes, clearances, widths,
  vias) from the project's `.kicad_pro`.
- **Try another placement.** When KiCad finds open connections and the
  movable placement and its constraints otherwise pass, `next_actions`
  can give a command to try a different placement in a sibling output
  directory. `--placement-seed N` sets the starting seed for the placer.
  Reuse the original project, router and layout files, and any `--reference`
  option. The retry uses the same constraints, design rules and work budget.
- **Only routing?** When the placement is already final, use
  `pcb-maker route-kicad-board <project-dir> <board-id> <out-dir> auto`.
  The board's own tracks and vias stay ([pre-routed nets](routing.md#pre-routed-nets-keep-what-is-routed));
  `--strip` routes from nothing.
- **A designer's board as the reference.** When the board comes from a
  finished design, `--reference <its-project-dir>` makes its own DRC
  errors pre-existing ([verdict.md](verdict.md#the-reference-board)). It also tells a panel of different boards
  which board each part belongs to where the nets cannot (`sub_boards`,
  in `place-kicad-board` too), and its vias in a footprint's small pads
  admit vias into that footprint's enclosed pads (`via_in_pad`, [routing.md](routing.md)).

- **Router options.** Pass a JSON file instead of `auto`; the rules still
  come from the project. In a layout the same file goes in the router
  config position:
  `pcb-maker layout-kicad-board <dir> <id> <out> router.json layout.json`.
  Every key: [routing.md](routing.md).
- **Panels.** `--check-sub-boards` checks the outline and which board each
  part belongs to before the placement and routing search:
  [panels.md](panels.md#check-the-assignments-before-a-layout---check-sub-boards).
- **A side that may be any length.** `free_dimension` in the layout
  config names the edge that moves and the sizes to try (`"edge":
  "bottom", "min": 34, "max": 60, "step": 2`, optional `prefer_below`
  price thresholds and `band_mm`, what moves with the edge): the layout
  runs at a third of a third of `total_seconds` per size, several sizes
  side by side, from the smallest upward, then gives everything left to
  a smaller size that came close (results are not monotone) or to the
  first clean size again, and returns the smallest clean layout as its
  result, with `free-dimension.json` listing every size tried
  ([constraints.md](../constraints.md#a-free-dimension-free_dimension)).
  `total_seconds` is then the whole search's budget: give it several
  layouts' worth (the fence board: 6000).
- **Pin swapping.** `"swappable": [{"part": "U1", "pins": ["GPIO*"],
  "except": ["GPIO0"]}]` in the layout config lets pcb-maker reassign
  interchangeable pins (pad functions or numbers, globs); `"pin_swaps":
  "pin-swaps.json"` takes the full format (resistor networks, groups
  across parts, restrictions). The schematic is rewritten to match
  ([pin-swap.md](../pin-swap.md)). `describe-kicad-board` lists
  `swap_candidates`: parts (not connectors) with three or more connected
  general-purpose pins (`GPIO12`, `IO5`, `PA3`, `P0.13`) and the globs for
  them (`by: function`). A part whose pads name no function on the board
  (a generated board: the names are in the schematic only) is listed by
  its pins' electrical types instead (`by: electrical type`, with its
  symbol `unit`): bidirectional or passive pins of one symbol unit, on
  signal nets (not ground or a rail) that reach another part, three or
  more on three nets, the type from the pad's `pintype` or else from the
  schematic's symbol, and the pad numbers as the globs. Not diodes,
  transistors, switches, crystals and the like by their passive pins. A
  resistor network's elements are listed pin by pin; in `pin-swaps.json`
  they swap as pairs (units). Ask whether the firmware can use any of them for any signal (a
  GPIO matrix, PIO, bit-banged buses) and which pins are special (boot
  straps, a UART the bootloader uses, ADC-only pins): those go in
  `except`.
- **Decoupling.** Nothing to write for it: the placement pulls each
  capacitor between a supply rail and ground to the first supply pin of
  an IC on the rail, whichever IC suits, and turns it so that its pad on
  the rail faces the pin. It does not see to it that every IC gets one,
  nor every supply pin of an IC with several: for that, write `near`
  entries (`pin_of`) in `constraints.json`. The verdict's
  `decoupling_at_pins` says per IC how many ended there and how far
  ([verdict.md](verdict.md), [../placer.md](../placer.md), "Constraints
  and automatic relations").
- **Protection.** Nothing to write for it either: the placement pulls
  an ESD protector (by its value: `USBLC6`, `PRTR5V0`, `TPD4E`, `TVS`,
  ...) to the connector whose lines it guards. An entry in
  `constraints.json` that names the part replaces this. The review's
  `emc.esd-far` says where one still ended far.
- **Differential pairs.** Nothing to write for them: a layout's routes
  do not plan the recognised pairs; once the board is complete it is
  routed again with them coupled where that can gain, and that board is
  kept only where KiCad finds it no worse and the pairs run more side by
  side ([routing.md](routing.md), `diff_pairs`; the verdict's
  `diff_pairs.pairs[].why` says what kept a pair from it).
- **Output.** `<out-dir>/result/` holds the finished project, copied, with
  the placement and the copper. `<out-dir>/placed/board-placer.json`
  describes the placement in the adjacent board. Each footprint row
  records its `at` coordinates, mounting `side`, and UUID when available.
  `placement.html` animates the placement or shows the selected layout
  poses when the layout changed them.
- **At the edge of a given outline.** A part no `edge` entry holds may
  lie with its courtyard up to 0.5 mm past the board edge where its pads
  keep the copper-to-edge clearance (a pin header as long as the board).
  `"edge": "any"` skips an edge a longer part needs or mounting holes
  block ([constraints.md](../constraints.md), `edge`).
- **Iterate quickly.** Work in three steps:
  1. Check the constraints alone, without routing:
     `pcb-maker place-kicad-board <dir> <id> <out> <dir>/layout.json`
     (`--reference <project-dir>` on a panel of different boards, as for
     the layout) places as the layout of that layout config does:
     its `placer` object, the placement's 40 % of `total_seconds` (600 s
     of work by default), the race's 16 seeds and the escape demand
     measured with the router config the layout will take (`--router
     <router.json>`, default `auto`: the project's rules); a file holding
     only the placer object works too. It places at the reference
     machine's work rates, as the layout does (`work_rate_source`
     `reference`), so its answer repeats on a loaded machine. Its
     placement is the one the layout starts from
     (`<out-dir>/initial-placement/`) where the outline is given; the
     layout's race and its moves can end on another. Where the tool sizes
     the outline the layout places on the compact size with a third of
     the budget and the check with all of it, so the two can differ from
     the start. The check takes what the layout's placement takes (the
     seeds' pool), about a minute to several on a large board. What cannot fit is said at once, with exit
     2: a `region` smaller than its part, a `row` longer than the outline
     (as it may turn), a `row` whose pitch puts two of its parts' pads on
     each other, parts held at one edge that need more length than
     the edge has. Parts that need more area than a side has even with
     their tightest bodies, or that cannot lie side by side in strips of
     the board, are a no in seconds (exit 1, `"overfull": true` in
     `board-placer.json`). Either way `verdict.json` has `room`: what is
     missing, and an outline to try. Constraints missed on a side fuller
     than the target (70 %) while the other holds under half of it add
     both sides' shares and the `back` (or `front`) lever to their action. A board that is merely crowded is
     the slow case: the placer tries looser levels before it reports
     parts as unplaced, up to the layout's placement budget (600 s of
     work per seed by default); `PCB_PLACER_WORK_SECONDS=60` gives a
     quicker answer (placed plain: see the race over skeletons below).
     **The race over skeletons** (on by default;
     docs/placer.md, "A race over skeletons" and "The skeleton's budget"):
     each seed places the skeleton first (every part but the free
     two-pad resistors, capacitors, inductors, ferrites and fuses), then
     the passives around it, held. It runs where a seed's placement work
     is at least `min_work_seconds` (500 s): the layout's default budget
     gives the placement 600, so a layout on a given outline and every
     place check at the defaults place by skeleton. A layout whose outline
     the tool sizes (`"outline": {}`, the import's starter) gives each
     attempt on the compact size a third of the budget, so 200 s of
     placement at the defaults: those attempts place plain, and the
     larger size after them places by skeleton only where they used
     under 250 s of work together (`total_seconds` of 3750 or more gives
     every attempt its 500). The size is computed from
     the project and takes none of the placement's work (`sized_outline`
     in `board-placer.json` and the verdict says the size, what set it,
     how full it is and the `outline` entry that pins it. The compact
     size is tried first, with every part on the front: a place check
     that passes on it does not promise that the layout stays on it,
     since a layout that does not complete there runs again on the same
     size with parts the tool chooses on the back, and after that on the
     larger size, and says so in `sized_outline.compact_attempt`). Only `"outline": {"shrink": true}`
     sizes by trial placements, whose work comes out of those 600 s
     first. A layout
     with `total_seconds` under 1250 or a place check with
     `PCB_PLACER_WORK_SECONDS` under 500 places plain too, as with the
     race off (a quick check then answers for the plain placement, not
     the layout's). The summary and the verdict's action name what took
     the work and the lever (the outline given, or the larger budget). `board-placer.json`'s `skeleton_race` says what ran,
     first in one line, `summary` (also on
     stderr as `placer: skeleton race: ...`): `not run: each seed's
     placement had 200 s of work, under min_work_seconds (500 s), so all
     3 seeds placed plain, ... a layout's total_seconds of 1250 or more
     ...`, or `ran: the kept seed placed its skeleton of 68 parts first
     (level 3) and its 129 passives around it (level 3); 12 of 12 seeds
     placed by skeleton (0 fell back to a plain placement); ...`, or `ran without a skeleton: none of
     the N passives was free (a constraint the user wrote names each, or
     it is fixed), ...` where every passive is held by a constraint (a
     region the tool gives an outline's piece does not count); on a
     panel of copies or sub-boards
     the race does not run and the block is absent (the stderr line says
     so). The summary is also the verdict's `skeleton_race` (place check
     and layout), and a layout left with open connections whose placement
     ran plain for want of budget gets a next action naming the
     `total_seconds` that places by skeleton (a lever to try, not a rule). Then `budget_ok` (false: every seed plain, and the level fields
     below 0 for that reason, not full halos), `work_seconds` (the seed's
     placement work) and `min_work_seconds`; for the kept seed
     `skeleton_parts`, `absent` (the passives left out), `held`,
     `fitting_level`, `skeleton_level` and `level` (the relaxation levels
     its skeleton and its passives seated at: 0 is full halos, 7 and later
     tight bodies), `fallback` and `fallback_kept` (the skeleton or the
     passives left parts without a place and the seed was placed plain);
     over the kept seeds `seeds_fallback` and each phase's work. Turn it
     off with `"skeleton_race": null` in the placer settings (layout:
     under `placer`), e.g. to compare with the plain placement.
     `<out>/board-placer.json` reports every constraint, `unplaced`,
     `hints`, `utilization` and `room`; `unplaced_parts` has each
     unplaced or illegal movable part with what holds it (`held_by`) and,
     for an illegal one, `reason`: the first part it
     meets and the test, at the placement's level, such as `bodies
     overlap (no courtyard) with SW15` (two footprints without a
     courtyard whose pads, copper and fabrication outlines overlap: a
     key on a key), `a slot of one meets the other` (a footprint's own
     Edge.Cuts hole under another part, its copper or a board cutout),
     `bodies overlap`, `shaped or hollow boxes`, `pads in a cutout or
     pad keepout`, `far side`, or `the outline or a hard constraint`.
     `local_diagnosis` gives the side and relaxed body bounds, then the
     conflicting footprints or board features at the retained pose. For
     a part held to a region, `region.by_rotation` gives its body size
     and the permitted center rectangle at each allowed rotation. If one
     retained body blocks the entire region, `region.blocked_by` names it.
     Where a rectangular-body bound proves the pair cannot fit anywhere on
     their current sides, `region.packing_conflict` gives the available
     width left, above, right and below the region-constrained part and
     the other part's minimum projected width and height. The verdict
     leads with the applicable change to review.
     If the selected seed found room by searching farther across the
     board, its placement report includes `sparse_legalization.seated`
     and `sparse_legalization.work_seconds`. The search uses the
     supplied outline, placement grid and constraints. In a layout run,
     read `result/board-placer.json` for the seed used by the routed board.
     With the placer's `pad_exits` on (off by default;
     `{"placer": {"pad_exits": {}}}` or `PCB_PLACER_PAD_EXITS=1`) it also has `pad_exits`: `closed` lists the pads of the
     placement that no track of their class can leave (the router's
     lattice, on the fixed copper alone, has no path out of the pad's
     pocket at the class's width; a narrower rung of the router may still
     reach one), each with `reason` (`pad U1.21 has no way out (blocked by
     C29.1, U1.20, U1.22, U1.57)`), `blocked_by` (other parts' items
     first) and `footprint_only` (its own footprint walls it in: only a
     via in the pad or another footprint helps); `moves` the parts the
     placer moved or turned after each seed to open such pads. A place
     check with a pad another part or the edge closes is `incomplete`
     (`N pads without a way out (...)`) and its next actions name the
     parts to turn or move; a layout's next actions name a closed pad
     whose net is left open. `pcb-maker pad-exits-kicad-board <dir> <id>
     [router.json|auto] [--repair] [--out <report.json>]` gives the census
     of a board as it is placed (and with `--repair` what the placer's
     repair would move). Its first line counts parts:
     `placed 37 of 38 parts (1 kept where they are; 14 board marks and
     rule areas kept clear of), 29 nets` (a row's other parts count as placed, with their row). A directory holding only the
     verdict of such an input error is taken again by the retry.
  2. Make a draft: `{"moves": 0, "placer": {...}}` in `layout.json` places
     and routes once, skipping the router-driven part moves. Those moves
     take most of a layout's time.
  3. Make the final run with the defaults. It makes up to 40 moves, for
     at most 600 s while connections are open and 60 s
     (`polish_seconds`) once everything is routed.
  - **The budget.** `total_seconds` in `layout.json` (default 1500) is
    the layout's whole budget in seconds of work: search expansions and
    placement units at the reference machine's rates (a Ryzen 5950X,
    idle), so 1500 is the work that machine does in 1500 s, the same
    amount on every machine and under any load. It is a ceiling, not
    the expected run time: the layout ends when the board is done. What
    all of it would take here is said at the start (`layout: the budget
    is a ceiling of 1500 s of work ...: All of the budget, one thread's
    work at a time, would take about 2100 to 3900 s of wall clock ...`,
    and `predicted_wall_seconds` in `status.json`), from the machine's
    speed measured in the run's first second, with the wall guard's
    figure to plan a timeout from ([machine.md](machine.md)); a busier
    machine takes longer and lays out the same board. The placement
    race stops at 40 % of it, the moves at 65 %, the final route gets
    the rest. A small board needs far less: `"total_seconds": 30` lays
    out a 68-net keyboard in about 15 s. The wall clock only stops a
    run that is stuck: at `wall_guard` times the budget (default 8),
    times how much slower than the reference the machine measured at
    the start (up to 4). A run it stops says so loudly (`wall guard: the
    wall clock cut the run short ...`, exit 3, `cut` in the verdict):
    its result depends on the load and is not the one another run would
    give. `PCB_ROUTER_NO_WALL_GUARD=1` leaves it to the work alone.
  - **The work rates.** The first line on stderr is `work rate: ...`: the
    rates applied (the reference's, `3.15e6,150e6`, `work_rate_source`
    `reference`) and what the machine measured at the start (about a
    second; `work_rate_measured` in the verdict). The measurement only
    predicts the wall clock and stretches the wall-clock guard; the
    result does not depend on it, so there is nothing to pin to repeat
    a run. `PCB_WORK_RATE=<expansions/s>,<placer units/s>` and the
    router settings `work_rate` and `placer_work_rate` apply other
    rates for an experiment (less or more work for the same budget); a
    run's verdict records them.
  - **The threads.** `RAYON_NUM_THREADS=<n>` caps the router's search
    threads and the placer's seed pool (default: every core), for a
    machine shared with other work; the result does not depend on it (the
    budgets count work), only the wall clock does.
  - **Progress.** While a layout runs, `<out-dir>/status.json` says where
    it is; a route's and a place check's output directory appears only at
    the end, so their file is `<out-dir>.status.json` beside the output
    and moves to `<out-dir>/status.json` when the run is done. It holds `state`
    (`running`, `done`, `failed`), `phase` and `phase_started`, `step`
    (what the phase is doing: `size 2: the outline at 1.2 times the
    parts' area: placing` (an outline with `shrink`), `move trial: U4 at pose 3, rerouted and
    judged (2 open so far)`, `polishing the routes: clean-up, then via
    reduction`, the ladder's `3 rungs side by side`), `placement` (while
    placement seeds run: `seeds_finished` of `seeds` in the pool that
    runs, and `stage`, the stage the seed that last entered one is in:
    `global`, `legalise, level 3 of 8`, `legalise, level 8 of 8 (tight
    bodies)`, `refine`, with `skeleton: ` before it while a seed places
    its skeleton first; `null` when no seed runs), `waiting` (what the run waits
    for outside its work: the machine's memory ledger while other runs
    hold the memory; `null` otherwise), `work_seconds` of
    `work_budget_seconds` (work units, as the budgets; `work_seconds`
    never runs back), `predicted_wall_seconds` (a layout: from and to,
    the wall clock the whole budget would take on this machine, one
    thread's work at a time, as measured at the start; the ceiling's
    wall clock, neither the expected run time nor a limit) and
    `work_seconds_counted`, `attempts_judged`, `first_route_router_open_terminals`,
    `best_attempt` (the ladder's best so far: `kicad_unconnected_items`
    where KiCad checked it, `router_unconnected_terminals`,
    `ranking_count`, `counted_by`), `started`, `updated` and `pid`. The
    file is rewritten whole at each phase change, each step and each
    attempt judged, and every 30 s otherwise (a file whose `updated`
    stopped moving is a run that stopped). `work_seconds_counted` is the
    work the run last counted (at a phase's or a step's boundary, at an
    attempt judged); `work_seconds` moves on with the routers' search
    work and the placer's work as it is done (a seed tells its work at
    each stage and about every second of work inside one), so it moves
    while a placement or a route runs for minutes inside one step and
    while rungs run side by side. While the run runs it is
    an estimate (a probe that is thrown away counts in it; it never runs
    back, and the search work alone never lifts it above the budget); the
    finished run's file has the counted work in both. A placement's work is
    counted when its seeds end; until then `work_seconds` moves by the
    seeds' work as the run counts a pool (side by side). A place check's
    `work_budget_seconds` is one seed's budget. The log has
    a `layout:` or `route:` line at the same points; `grep '^layout:'`
    follows a layout. A `free_dimension` search writes no status file.

## Saved zone copper on layouts

When a selected layout has fillable copper zones and enough work remains,
KiCad fills a private copy, then checks the returned PCB with its fill as
stored. The returned PCB keeps its original items, zone outlines and rules.
KiCad may round outline coordinates to its integer nanometre grid when it
saves the private copy. The handoff checks the vertices on that grid and
keeps the original outline coordinates in the returned file. It expands
copper layer aliases against each board's stack and checks that each
zone still covers the same layers. The copies in a panel can share their
zones' UUIDs: net, layers and outline tell them apart. The two checks'
findings are compared without the identifiers the board does not store
(KiCad makes one up at each load, for example for the outline a layout
draws): such an item is told by its description and position.
`fill_publication` in the layout report and verdict records the outcome,
both PCB hashes, filled zone and polygon counts, and the native check cost.
The stored-board report is `result/drc-saved-fill.json`.
When the routing budget expires before the save and reopen checks,
`fill_publication.retry_argv` gives the standalone command to create a
verified filled project in a sibling of `result/`. The CLI puts this
handoff first in `next_actions` when the layout otherwise completes.
When a layout with copper pours already connects its modeled terminals,
optional footprint moves and polishing reserve work for the final native
checks and saved fill. A layout with open connections can use that work
to seek a route.

`route-kicad-board` also saves and verifies fills on newly routed projects
that complete native verification and have fillable zones. The two checks
use the routing budget that remains after search. The expected refill,
staged refill and reopened PCB must reproduce the same native findings.
The route verdict records `fill_publication` and links `drc-saved-fill.json`
when the handoff succeeds. A budget deferral leaves the route's completion
scoped to the refilled check and gives a `retry_argv` for a filled sibling
project. Boards without fillable zones incur no handoff checks. Existing
copper kept byte-for-byte still uses its separate `input_connectivity`
report and fill command.

On KiCad 10.0, a capped set of warnings no copper fill can change can
accompany published fill: `lib_footprint_issues` and the text checks
(`text_height`, `text_thickness`, `nonmirrored_text_on_back_layer`,
`mirrored_text_on_front_layer`), and, when every physical zone is on
copper only, the silkscreen checks (`silk_overlap`, `silk_over_copper`,
`silk_edge_clearance`). Publication still compares
every reported finding by identity and records the capped types under
`fill_publication.saved_as_stored.possibly_capped_types`. Other caps
block publication, including caps on opens, parity, `isolated_copper` or
electrical findings (`hole_clearance`): the cap can hide a finding on the
stored fill. [KiCad silkscreen check](https://github.com/KiCad/kicad-source-mirror/blob/10.0/pcbnew/drc/drc_test_provider_silk_clearance.cpp) · [KiCad footprint library check](https://github.com/KiCad/kicad-source-mirror/blob/10.0/pcbnew/drc/drc_test_provider_library_parity.cpp)

Set `"save_zone_fills": false` in the layout config for a faster routing
iteration. The normal native check still refills in memory. The verdict
records that the stored fill was skipped. To save and check the fill later,
use `drc-kicad-board --save-filled` with a new output directory.

Near the work limit, the ordinary final layout check can save its refill
in scratch when KiCad's isolated settings are established. The receipt
binds the selected board, project inputs, native tool and exact DRC
report. Publication still reopens the stored board with an all-track
native check and compares the complete findings. A reused receipt is
reported as `fill_publication.refill_source: "fresh_layout_drc"` and
charges one additional check.

When an incremental layout keeps a route that already closes the board,
the fresh all-track reuse check can capture the fill on a private copy.
Publication then uses that fill and runs a fresh as-stored check.
`refill_source: "fresh_route_reuse_drc"` and `native_checks: 1` identify
this case. The project, board and native inputs must still match the
checked snapshot.

Equivalent inputs can reuse verified stored fills from the local
`verified-fills/` cache. The key includes the selected PCB and project
design files, library paths, and the KiCad executables, settings and
check policy. Caching requires a flat schematic and contained KiCad
libraries. Unsupported projects still run the fresh checks. A hit
reports `cache_status: "hit"` and `native_checks: 0`. It retains two
`native_checks_charged` so a hit and a miss use the same modeled budget.
`PCB_MAKER_NO_CACHE=1` runs a fresh check without using or updating the
cache. Choose a new `PCB_MAKER_CACHE_DIR` to start a fresh cache.
