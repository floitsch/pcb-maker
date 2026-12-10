# Other commands

Answers: what the remaining commands do: pin swapping without routing, stripping tracks or copper, and the diagnostics and research probes for placements (`ablate-kicad-placement`, `legality-kicad-board`, `area-kicad-board`, `probe-trouble-placement`, `probe-coarse-placement`).

Entry point and cookbook: [../agents.md](../agents.md).

- `pcb-maker swap-kicad-pins <project-dir> <board-id> <out-dir> <pin-swaps.json> [config.json]`
  reassigns interchangeable pins to shorten the ratsnest, board and
  schematic together, without routing ([pin-swap.md](../pin-swap.md)); a
  shorter ratsnest is not shown to route better; the
  layout does the same with `swappable` or `pin_swaps`.
- `pcb-maker strip-kicad-tracks <source.kicad_pcb> <output.kicad_pcb> [--keep-nets <net>[,<net>...]]`
  removes tracks, vias and small zones (copper pours stay): a designer's
  board as the benchmarks hand it to the router. `--keep-nets` (KiCad
  wildcards, the sheet path's leading `/` optional)
  keeps those nets' tracks, arcs and vias, which route mode then keeps
  as pre-routed nets.
- `pcb-maker strip-kicad-copper <source.kicad_pcb> <output.kicad_pcb> [report.json]`
  removes tracks, vias, copper zones and copper graphics: the bare
  placement.

- `pcb-maker ablate-kicad-placement <designer.kicad_pcb> <placed-dir> <board-id> <out-dir> [ablation.json] [router-config.json|auto]`
  (a diagnostic, [placer.md](../placer.md) "Placement ablation"):
  from the designer's board and a placement of the same project (a
  layout's `placed` directory) it writes hybrids into `<out-dir>/<variant>/`,
  each a copy of the placed project with the footprints' poses changed:
  `designer` and `ours` (the two placements), `d-<group>` (the designer's
  placement with one group where ours has it), `o-<group>` (ours with the
  group where the designer has it) and `d-null-N`/`o-null-N` (one passive
  nudged 0.1 mm: the routes' noise). Groups: every footprint with more than
  20 pads alone (`large-U4`), the same with the passives of at most four
  pads that share a net with it and lie within 3 mm of its body in either
  placement (`cluster-U4`), the connectors, the board's quadrants (by the
  designer's positions), and groups of your own (`"extra": {"name":
  ["U4", "U8"]}`). Parts a moved group lands on (pads within 0.1 mm, or a
  body mostly on another) move to the nearest free spot; the report lists
  them. `<out-dir>/ablation.json` has the groups, per variant the
  displaced parts and the signals a placer can read before routing
  (wirelength, escape demand's channel overflow, exits facing a body,
  overlapping parts, ratsnest crossings, also weighted by net size and
  within buses, pins whose row faces away from their net, the global
  route's overflow and soft overflow at 0.5; these are the placer's own
  objective terms and do not predict the routed result: route the
  variants), and per moved part of both placements its escape (demand per
  side, the body it faces, the gap and the channel's capacity, the board
  edge, its connections' distance). Settings: `large_pads` (20),
  `passive_pads` (4), `passive_mm` (3), `repair` (true), `groups` (only
  these), `extra`, `threshold` (0.5), `global_route` (true), `nulls` (2),
  `null_nudge_mm` (0.1), `replicates` (0: every variant again with one
  more passive nudged, for means over the routes' noise). `benchmarks/agent-tasks/ablation.py` routes the
  variants in route mode (run.py, the memory ledger) and attributes the
  open connections per group (`prepare`, `route`, `report --markdown`).

- `pcb-maker legality-kicad-board <project-dir> <board-id> <report.json> [--poses <board.kicad_pcb>] [--drc <drc.json>] [--placer <placer.json>]`
  (a diagnostic, [placer.md](../placer.md) "The legality model against KiCad"): judges a placement by the placer's own legality
  at every relaxation level it walks down (loosest first), without
  placing anything. The board is lowered as `place-kicad-board` lowers
  it (the directory's `constraints.json` unless `--placer` names a
  placer config; its project rules); `--poses` takes every footprint's
  pose from another board first (by uuid, else by reference: a
  designer's placement on a task's prepared board). One line per level
  on stdout (its halos, spacing, grid, edge and courtyard settings, the
  movable parts illegal there); the report has per level the illegal
  parts and their causes, and per part that is illegal at some level
  what it meets at the tightest such level: the other part or obstacle
  (`outline`, a keepout, the board's silkscreen marks), the placer's
  test, the cause measured on the footprints' own shapes (courtyards
  overlap, pads closer than their clearance, courtyards apart but closer
  than the spacing, bodies past their courtyards, the edge margin, the
  far side, ...), the courtyard, body, pad and edge gaps in mm. With
  `--drc` (KiCad's report of the board whose poses are judged, as
  `drc-kicad-board` writes it) each conflict lists KiCad's errors and
  warnings between the two footprints, each part and level counts the
  parts KiCad agrees on (`kicad_agrees`: an error against what it meets)
  and those where the placer is stricter than KiCad (`model_stricter`).
  `benchmarks/agent-tasks/legality_census.py` runs it on
  every task's designer placement.


- `pcb-maker area-kicad-board <project-dir> <board-id> <report.json> [--placer <placer.json>]`
  (a diagnostic, [experiments/designer-area.md](../experiments/designer-area.md)):
  where a board's area goes by the placer's model, at the board's own
  placement and sides, without placing anything. One line per side on
  stdout; the report has the room as the tool counts it (`room`), per
  side what the edge band, the cutouts and the held parts take and the
  movable parts' area by each notion of a body (pads, tight body, body,
  with the copper clearance, with the spacing, on the grid, what they
  cover and where two overlap), per footprint its body, tight body and
  pads' box, its angle, the area it has beyond the outline's box and the
  gap to the nearest other body on its side, and the gaps' quantiles by
  the kinds of the two parts (`chip`: two pads and at most 12 mm2;
  `ic`: eight pads and more; `other`).
- `pcb-maker probe-trouble-placement <placed.kicad_pcb> [router-config.json|auto] (--trouble-from <run-dir|board-router.json|probe.json> | --trouble <names.txt> | --auto)... [--nets N] [--background none|stubs|global|full] [--share 0.05] [--total-seconds 1500] [--work-seconds S] [--stub-mm 1.0] [--global-weight 2.0] [--out report.json]`
  (a research measure, [placer.md](../placer.md)): judges a placed board (a layout's `placed/<board>.kicad_pcb`;
  tracks stripped, planned pours added, the project's rules) by routing
  only its trouble-makers, first and alone, for `--share` of
  `--total-seconds` of work (or `--work-seconds`). The set: from a
  previous run (`--trouble-from` a layout or route directory or its
  board-router.json: the nets it left open, most open terminals first,
  then the nets in conflict when its negotiation ended; or a previous
  probe's report, its `new_trouble`), from a file of net names, or cold
  (`--auto`: the most pins times the largest box); `--nets` from each
  source (15 % of the board's nets of two or more pads, at least 8);
  several sources are joined; pour nets are left out. The other nets:
  `none`, `stubs` (a fixed straight stub of `--stub-mm` out of each of
  their pads towards the nearest pad of the net) or `global` (the global
  route's use of each tile by them, `--global-weight` times their tracks
  over its capacity, as a standing price); `full` is the race's
  whole-board probe for comparison. The report: the set's open terminals
  (plus one per complete net in conflict), nets unfinished and in
  conflict, conflict cells, the negotiation's work per connection and per
  mm of the set's rectilinear spanning trees, corridor misses and wider
  searches, the work (search, build, global route) and wall clock, and
  `new_trouble` (the set's nets still open or in conflict first, then by
  work per mm: the next set). Deterministic at pinned work rates. It
  reserves its memory in the ledger. `experiments/trouble-probe/study.py`
  runs it over the dense boards' seeds and ranks them.

- `pcb-maker probe-coarse-placement <placed.kicad_pcb> [router-config.json|auto] [--pitch-factor 1.0] [--iterations N] [--hard-repair] [--trouble-repair] [--negotiation-share 0.5] [--share 0.05] [--total-seconds 1500] [--work-seconds S] [--out report.json]`
  (a research measure, [placer.md](../placer.md)): routes a placed board (a
  layout's `placed/<board>.kicad_pcb`, lowered as the trouble probe
  lowers it) whole, with the race's and the first route's router
  settings at a reduced fidelity: the router's candidate lattice pitches
  (0.127, 0.125, 0.1 mm) times `--pitch-factor`, at most `--iterations`
  negotiation iterations (the router's 80 without it), all of it within
  `--share` of `--total-seconds` of search work (or `--work-seconds`).
  Without `--hard-repair` the negotiation gets the whole budget and the
  nets still in conflict then lose their conflicted branches (the hard
  repair's rip-up without its searches); with it the negotiation gets
  `--negotiation-share` of the budget and the first route's hard repair
  (and with `--trouble-repair` the trouble repair) the rest. The report:
  the pitch chosen and the lattice's nodes a layer, the iterations and
  the negotiation's stop, its standing (`negotiated_open_terminals`:
  open terminals plus one per complete net in conflict and per pour pad
  off its pour; `unfinished`; `conflicted`), the nets ripped and the
  open terminals after the rip-up, after the repair where it ran,
  `open_terminals` (the repaired count where the repair ran, else the
  ripped one), the work (negotiation, repair, build, pour) and the wall
  clock. Deterministic at pinned work rates. It reserves its memory in
  the ledger. `experiments/coarse-probe/study.py` runs it over the
  trouble study's placements and ranks them.

`pcb-maker <command> --help` gives every command's arguments and
defaults.
