# When the result is incomplete

Answers: what to do when parts find no place, constraints are missed or connections stay open, how `inspect-routing-run` says which pads of which nets are apart, under which rules, and what the evidence is, and what the layout's report `board-layout.json` records per net and pad (`routed.nets[].open`, `dead_pads`, `hot_spots`).

Entry point and cookbook: [../agents.md](../agents.md).

## When it does not work out

- **`placement is not legal (unplaced [...]); hints`.** No position
  satisfies the hard constraints for these parts. The layout stops before
  routing (exit 1) and writes no `board-layout.json`: `verdict.json` has
  `unplaced`, `error` and the hints in `next_actions`. The hints after the
  semicolon say why: a side that is more than 70 % full, or parts held by an `edge`,
  `region` or overhang constraint. Give them
  more room: a larger `outline` (`room.fitted_outline`: the tool has
  placed on larger rectangles already, and the line gives the `"outline"`
  entry, size and corner, on which every part found a place; paste it as
  given, or read there why no size helps), a wider
  `region`, a looser `edge` `max_mm`, parts on the other side, or unfix a
  neighbour. On an outline the input supplies (a board's own Edge.Cuts,
  `--mechanical-from`) the tool keeps the outline and the line numbers the
  edits instead: parts on the back, the held parts by name (remove a
  part's `place` or `fixed` entry and the placer moves it), looser entries,
  and last, where the board's size may change, the `"outline"` entry that
  replaces the supplied Edge.Cuts with the rectangle a placement gave
  every part a place on (`room.fitted_outline`; held parts keep their
  places in it, parts held at two opposite edges keep both edges because
  the rectangle then grows along the other dimension alone, and the line
  names those whose edge moved away).
  `placed/board-placer.json` has the same `hints` and the `utilization`
  per side. "Full" is the room's measure, `room.utilization`: the movable parts' bodies with spacing over the side's
  usable area, the outline less its edge band, its cutouts and the fixed
  parts' bodies (`the front side is 92 % full (room.utilization 0.923:
  the movable parts' bodies with spacing over its 3080 mm2 usable, ...)`). The outline's advice after
  the hints says how full a side is only where no hint said it (`try an outline of 118.0 x 107.5 mm (...; in constraints.json: "outline": {"width": 118.0, "height": 107.5}): the front side
  is 1188 mm2 short of 70 %`).
  Before giving up, the placer shrinks the halos and the spacing (down to
  the copper clearance) and retries legalization with the stuck parts
  first. As a last resort it lets courtyards overlap: bodies shrink to
  their fabrication outline and pads (`"tight_bodies": true` in
  `board-placer.json`). It does that only where the project's DRC does not
  treat a courtyard overlap as an error; `"tight_bodies": false` in the
  placer config forbids it. Parts held at an edge then need only their
  copper on the board (`"edge_copper": true`): a card edge's fingers fill
  a tab of the outline that their courtyard overhangs, key notch and all.
- **A `near` or `relative` constraint is not `satisfied`.** Geometry forbids
  it, or it conflicts with another constraint; `violation_mm` says by how
  much. Relax the distance, or fix the part yourself.
- **Connections stay open.** First ask which pads, under which rules:
  `pcb-maker inspect-routing-run <out-dir> --reference <designer's
  project>` ([below](#which-nets-stayed-open-inspect-routing-run)) names each open net's groups
  of pads, KiCad's pairs, the rules and their sources, and the designer's
  route of the net. `routed.diagnostics` adds `hot_spots` (where nets
  fought longest, with the pads and nets in each tile) and `dead_pads`
  (pads the router's lattice found no way out of; only `access`
  `no_legal_access` and `off_lattice` are walls by the router's rules, the others have a
  legal track end the lattice or the stub rules did not use). When KiCad
  also reports an open at the same pad on the same net, the verdict names
  up to three such pads with their `access` and shows the layer,
  clearance or obstacle from the router's access check. For example, a pad inside a track keepout points to a
  placement or rule-area change. Density is a hypothesis, not a
  finding: when the designer's board routes the same placement under the
  same rules (`reference.connected: true` for the open nets), density is
  not the reason, and a larger outline, more layers or narrower classes
  are not called for. The verdict's next action says the same. The discriminating query is the
  reference's route of the open nets beside the groups the run left;
  `benchmarks/corpus/run.py --shrink` shows how much a design can shrink
  when there is no reference.
- **Pads or copper too close to the edge.** How parts at an edge keep the
  copper-to-edge clearance is described once, under `edge` in
  [constraints.md](../constraints.md); a `copper_edge_clearance` error left in
  drc.json is copper the placer did not hold (a fixed part, a board
  graphic) or a project rule changed after the placement.
  When KiCad identifies a held pad against the board outline, the verdict
  names that pad and gives the measured and required clearance when KiCad
  reports both. Check the source footprint's pad geometry and the held
  interface pose against the outline before rerouting.

## Which nets stayed open: `inspect-routing-run`

```sh
pcb-maker inspect-routing-run <run-dir> [--net <net>] [--terminal <REF:PAD>] [--reference <project-dir>] [--native-check] [--summary] [--output <file.json>]
```

The report starts with `summary`, and `--summary` prints that object
alone (about 3 KB; the whole report of a board with 30 open nets is
200 KB; with `--output` the file gets the whole report and stdout the
summary). In reading order: `verdict` (status and reason), `counts`,
each under a name that says its unit (`kicad_unconnected_items`: the
pairs of items KiCad's DRC lists as unconnected, the verdict's count;
`router_unconnected_terminals`: terminals the router's search left
unjoined; `router_connections_routed` of `router_connections`;
`open_nets`), the first `open_nets` by name,
`parts_with_most_pads_cut_off` (per part the pads outside their net's
largest group of copper, and their nets), `open_links` (the first ten
unconnected items KiCad lists: the net, the two items as KiCad names them
with their places, and `apart_mm` between those places; a small
`apart_mm` at a pad is a connection that lacks only its end there, a
large one a stretch without a way through; the verdict's lines do not
have this), `attempts` (how many the
ladder judged, the selected one, what did not run) and `read_next`.
An attempt's `open` in `attempts.ledger` is the ladder's ranking count:
the router's unconnected terminals and internal violations plus, where
KiCad checked the attempt, KiCad's unconnected items
(`router_unconnected_terminals`, `router_internal_violations`,
`kicad_unconnected_items` beside it). It is a sum of different units
that ranks attempts, so it exceeds the verdict's count
(`attempts.ledger_open` says so in place).

reads what a route or layout run saved (board-router.json, the board it
wrote, drc.json; `<run-dir>` is a route's output directory, or a layout's
output directory or its `result/`: both are taken) and answers, per net the router
left partial or unreachable (or the one `--net` or `--terminal` names),
which pads are apart and under which rules. Nothing is routed: the result
board is lowered as the router lowers a board (any outline the router
reads) and its copper joined as KiCad joins it without zone fill (about a
second; `--reference` lowers the reference too). `--native-check` runs
KiCad's DRC first (cached, into `native-check-drc.json` beside the board)
when the run has none. Exit 0 with the report written, 2 for a directory
without board-router.json or an unknown net or pad.

Use `--near-paths` to measure saved copper for a brief's near-pin pairs,
including on a completed route. It reads `constraints.json` beside the
PCB, or the file supplied by `--near-constraints`. Pass the saved PCB
directly after a fill or a repair that retains no router report.

```sh
pcb-maker inspect-routing-run layout/result --net /TARGET_VREF --near-paths
pcb-maker inspect-routing-run saved/MioLink.kicad_pcb --near-paths --near-constraints constraints.json
```

`near_paths` records the board and brief digests and lists the exact
pad endpoints, shortest planar trace span outside contact copper,
layers, transitions and intermediate pads. Intermediate pad contacts give
their physical UUIDs and positions, including for repeated pin numbers.
The requested endpoints must each identify one physical pad. When an intermediate pad
is farther from the direct line than the terminal spacing and the
saved project netlist identifies a supported decoupling pair,
`recovery.argv` gives a [pad path shortening trial](repairs.md#shorten-a-routed-connection-between-two-named-pads).
The trial checks the live schematic and native rules again. A copper zone, ambiguous endpoint
or unsupported copper produces an unavailable reason. The optional
native measurement requires matching KiCad Python bindings and has a
512-item per-net limit. It does not add a DRC or change route acceptance.

For a selected later ladder attempt, `attempts.strategy_history` identifies
the selected attempt and sums the recorded work of the rows before it.
This sum uses ledger order and can include work inherited from a probe.
It excludes work outside those rows. Use it to budget a separate trial
on a related revision, with wall time and actual savings measured on
that revision.

When a checked plain or exclusive-plane connect rung closes all opens
at a new finer pitch and a matching coarser rung still had opens,
`strategy_history.next_trial` includes `router_config_patch` and the
comparable earlier attempt ID. Merge the provided fields into a copy
of the current router config, including the individual fields under
`tuning`. The patch selects one base rung and pitch with the recorded
plane and pin-line modes. It disables other pitch candidates, probes
and seed retries for this separate trial. Existing rules and any
configured finishing steps still apply. A smaller pitch can cost more
memory and search work. Run the usual router configuration as a control
and compare saved-board KiCad findings. First-attempt winners and runs
without a usable ledger omit `strategy_history`.

On a panel with a native report, `panel_opens.by_piece` groups retained
opens and reported DRC errors by physical board piece. Each row includes
its bounds, the open count, errors by type, up to eight net samples with
endpoint IDs and coordinates, and recorded pad access failures on its open
nets. Errors spanning pieces and errors without a resolved piece have
their own counts. Use a sample's `net` with `--net` to inspect the full
route and the rules on those terminals.
Review the named obstacle before rerouting a part with a recorded pad
access failure. Known retained across-piece pairs, pairs without a
unique physical location, and pairs stored as excluded across pieces
in the run's report are counted separately. The inspection keeps the
run's verdict. A zone requires a unique piece from its stored outline
and UUID because KiCad reports its outline origin in place of the
open island's position.

Per net:
- `components`: the groups of pads its copper joins, each pad with `ref`,
  `number`, `uuid` (the same on the source, result and reference board),
  `at` (mm) and copper `layers`, with the largest group marked.
  `pour_layers` lists ordinary copper zones. A net with a pour shows
  the groups KiCad's pairs name, and `components_omitted` counts the
  others. Supported polygons from saved teardrops are included in the
  copper connectivity model and reported in `teardrop_layers`.
- `counts`: the router's terminals and unconnected terminals (its
  search's state, pads it merged before routing as one), the groups and
  the links missing between them, KiCad's unconnected pairs, and an
  `explanation` of how they relate. They are different quantities: never
  add or compare them as one.
- `native_pairs`: KiCad's pairs with their items and the groups the
  items lie in: a pad by its uuid, a track, arc or via by the group of
  the copper it lies on (`null` where it lies on copper
  that joins no pad).
- `open_pad_findings` links KiCad short and clearance findings to the
  same pad UUIDs and positions as retained native opens. Samples include
  the open pad, the counterpart's saved item UUID, owner and reported
  location, and KiCad's original finding. For two items on one footprint,
  review its source land pattern and pad nets. For different footprints,
  inspect their relative poses and the source geometry of the named
  copper. These findings locate an existing electrical problem at the pad.
- `zone_open_pad` is available with `--net NAME` when the native report
  names two zones for the net's one open and the matching KiCad bindings
  confirm exactly two refilled components, one with a single physical pad.
  The field gives that pad's UUID, position and copper layers, and says
  whether the footprint repeats its number. Inspect the pad and its local
  filled copper at that location. The reported zone origins identify the
  zone objects.
- `footprint_copper_bridges` appears when a native finding at a selected
  open pad leads to a verified same-footprint copper path. The probe uses
  the matching KiCad PCB bindings on the saved board and checks each
  consecutive contact at zero clearance. An active short on another pad
  of the same footprint can supply the native witness when the selected
  open pad touches the same copper path. For a witnessed plated pad the
  probe also checks that the artwork intersects its copper ring outside
  the hole. Each path names the native finding, the copper
  layer, physical pad UUIDs, pin numbers and nets, plus the ordered
  unassigned artwork UUIDs. The verified geometry describes the current
  footprint. Review the intended electrical behavior against the schematic
  before editing it. The probe covers supported planar copper graphics and
  pads, leaves declared net ties to KiCad, and records any probe limits or
  missing native bindings in `skipped`.
- `translated_routed_match` identifies a unique two-pad counterpart on
  the same board when KiCad reports a retained open between the two
  identified pads. The counterpart has matching footprint IDs, pad
  geometry, orientation and side at a common translation. Its copper
  joins both pads and KiCad reports no open on its net. The field gives
  the two pairs of endpoint poses and the translation in millimetres.
  Compare the two pad escapes and neighboring copper to investigate
  congestion around the open connection.
- `rules`: track width, clearance and vias as the run's project resolves
  them, each with its source (the class, the board's minimum with its own
  source, a custom rule), the class's own value where it is below
  (`class_track_width_mm`), the run's `overrides`, and the widths the
  board has on the net (`emitted_track_widths_mm`).
- `reference` (with `--reference`): the designer's route of the net:
  `placement` (whose placement it is on, below), `connected`,
  `components`, segments, vias, layers, widths, length.
  `connected` is `true` when its tracks, arcs, vias and stored
  teardrop copper join every pad. When separate groups remain, it is
  `false` if there is no ordinary pour and `null` if one may join them.
  `connected_reason` and `pour_layers` explain that case. KiCad DRC
  determines connectivity through ordinary pours.
- `open_at`: where KiCad finds the net open, each retained unconnected
  item's two ends (`[[x, y], [x, y]]`, KiCad's places; a zone's item is
  placed at the zone's first outline corner). Look here first.
- `dead_pads` (with `access`, below) and `hot_spots_near`: with KiCad's
  report, the hot spots within 3 mm of an end of the net's open items (a
  pad, a track or a via), the nearest first, each with
  `to_open_item_mm`, its index into the top-level `hot_spots`,
  `nearest_pad_mm` and the nets still in conflict there; without the
  report, those within 3 mm of a pad of the net (`to_open_item_mm`
  `null`). Empty where no hot spot lies near the open item: on a net with
  pads all over the board (GND, a rail) a hot spot near some pad says
  nothing of the open item.
- `access` and `cause`: `unknown` (nothing here measures them; a hot spot
  near a pad is no cause).

With `--reference`, the top-level `reference` says
whose placement those routes are on, in the layout verdict's words:
`placement` is "this placement" where every part of the run's board lies
where the reference has it (route mode's: the designer's route there shows
that the net routes under these rules on this placement), else "the
designer's own placement" (a layout's: `connected` then shows that the
net routes there, not on this placement, and no route of the designer's
on this placement exists); `parts_in_place` of `parts` and
`connected_means` say it in numbers and a sentence. `reference_tracks`
counts the reference board's tracks and arcs: 0 (an unrouted board, such
as a benchmark task's stripped input) makes
every net's `connected` false where no zone joins it, which says nothing
about routing, and `connected_means` says so and asks for the designer's
routed board. For a layout,
`evidence_for_this_placement` points at the layout's own routes of its
placement instead (board-layout.json and verdict.json): its first route
(`first_route_unconnected_terminals`, `first_route_vias`,
`first_route_length_mm`), its footprint moves (`moves`: `routed`, the moves
tried, and `kept`), the result's `unconnected_terminals` and
KiCad's `kicad_unconnected_items`.

At the top: `checks` (`router`; `native`: `not_run`, `passed` or
`failed`, the pairs, `capped` when KiCad's report stopped at 499 items,
the pairs on nets not inspected; `components`) and `attempts`: the
ladder's ledger from board-router.json:
each attempt's name, pitch, pours, open count, vias, iterations, work,
routing seconds, `negotiation_stop` (`conflict_free`, `stalled`,
`work_deadline`, `negotiation_work_limit`, `probe_work_limit`,
`wall_guard`, `past_wall_deadline`, `hopeless`, `iteration_cap`) and the
`selected` one, with the run's `skipped` steps and `cut`. `hot_spots`: the router's hot spots, each with its tile (`box`,
16 x 16 lattice nodes), the pads in it (`ref`, `number`, `net`, `at`;
the twelve nearest the centre, `pads_in_tile` all), the nets whose copper
crosses it on its layer (`nets`) and those of both still in conflict
(`conflicted_nets`); `links_from` says whether the router recorded them
or, for a run before them, this command read them off the result board.
With a DRC report each has `nearest_open_item_mm` and
`nearest_open_item_net`: the distance to the nearest end of any of
KiCad's retained unconnected items (zones' items left out) and that
item's net. They say where nets fought, not why; a hot spot far from
every open item is not where a connection is missing.

`inspect-kicad-terminal-access`, `inspect-kicad-routing-cut` and
`inspect-kicad-route-obstructions` no longer exist: called, they exit 2 with one line naming this
command as the replacement (`--terminal REF:PAD`, `--net`); there is no
access probe or cut today. The commands that read an outline
(`describe-kicad-board`, `score-kicad-board`, `inspect-kicad-board`,
`inspect-kicad-connections`) share the router's lowering (lines, arcs,
rectangles, polygons, circles and curves, the remapper's round corners
included), and this one does not read the outline at all; the test
`the_diagnostic_commands_read_an_outline_with_arcs` runs them all on a
board with round corners.

An example: two nets of a run on jfedor2/hid-remapper (two RP2040s
at 0.4 mm pitch, 0.2 mm tracks and clearances; 19 nets open; KiCad's DRC of it as drc.json; the designer's board
as `--reference`). The run's counts, reconciled at the top: the router's
19 nets and 20 unreached terminals, 39 groups with 20 links missing, KiCad's
20 pairs, one starved thermal. QSPI_SCLK, answering "which
pads, under which rules, and does the designer route it":

```json
{"net": "QSPI_SCLK", "status": "partial",
 "counts": {"router_terminals": 2, "router_unconnected_terminals": 1, "components": 2, "missing_links": 1, "native_pairs": 1,
            "explanation": "the result board's copper (pours not counted) leaves 2 groups of pads, 1 link missing; ..."},
 "components": [
   {"pads": [{"ref": "U3", "number": "52", "uuid": "eae0ab9f-65b2-44d3-aba7-873c3227fba7", "at": [138.9, 130.2625], "layers": ["F.Cu"]}], "largest": true},
   {"pads": [{"ref": "U5", "number": "6", "uuid": "7cd0194c-2aba-437b-a016-5ca4880c9dd2", "at": [136.25, 125.525], "layers": ["F.Cu"]}], "largest": false}],
 "native_pairs": [{"items": [{"description": "Pad 6 [QSPI_SCLK] of U5 on F.Cu", "at": [136.25, 125.525], "uuid": "7cd0194c-..."},
                             {"description": "Pad 52 [QSPI_SCLK] of U3 on F.Cu", "at": [138.9, 130.2625], "uuid": "eae0ab9f-..."}],
                   "components": [1, 0]}],
 "copper": {"segments": 0, "arcs": 0, "vias": 0, "layers": [], "track_widths_mm": [], "length_mm": 0.0},
 "rules": {"track_width_mm": 0.2, "clearance_mm": 0.2, "via_diameter_mm": 0.6, "via_drill_mm": 0.35, "classes": ["Default"],
           "track_width_source": "class Default (net_settings.classes in the .kicad_pro)",
           "project_minimums": {"track_width_mm": 0.2, "track_width_source": "board.design_settings.rules.min_track_width in the .kicad_pro", "...": "..."},
           "emitted_track_widths_mm": []},
 "reference": {"connected": true, "components": 1, "segments": 7, "arcs": 0, "vias": 0, "layers": ["F.Cu"], "track_widths_mm": [0.2], "length_mm": 7.6538},
 "hot_spots_near": [{"hot_spot": 0, "at": [139.375, 129.95], "layer": "F.Cu", "history": 47.09993, "nearest_pad_mm": 0.5686,
                     "conflicted_nets": ["+1V1", "QSPI_SCLK", "QSPI_SD3"]}, "..."],
 "access": {"status": "unknown", "reason": "not measured: this command runs no access probe"},
 "cause": {"status": "unknown", "reason": "not measured: this command reads the run's outputs; a cause needs a discriminating experiment"}}
```

+1V1, a supply with a zone: KiCad's pairs name a track, which lies in
the largest group; the designer's tracks alone leave three groups, and its
F.Cu zone may join them, so `connected` is `null`, not `false`:

```json
{"net": "+1V1", "status": "partial",
 "counts": {"router_terminals": 6, "router_unconnected_terminals": 2, "components": 3, "missing_links": 2, "native_pairs": 2, "explanation": "..."},
 "components": [
   {"pads": [{"ref": "C1", "number": "1", "...": "..."}, {"ref": "C2", "number": "1", "...": "..."}, {"ref": "C13", "number": "1", "...": "..."},
             {"ref": "U3", "number": "45", "uuid": "25e5aa8e-...", "at": [141.7, 130.2625], "layers": ["F.Cu"]}], "largest": true},
   {"pads": [{"ref": "U3", "number": "23", "uuid": "8c1605f9-...", "at": [140.5, 137.1375], "layers": ["F.Cu"]}], "largest": false},
   {"pads": [{"ref": "U3", "number": "50", "uuid": "7afa54c4-...", "at": [139.7, 130.2625], "layers": ["F.Cu"]}], "largest": false}],
 "native_pairs": [
   {"items": [{"description": "Pad 50 [+1V1] of U3 on F.Cu", "...": "..."}, {"description": "Track [+1V1] on F.Cu, length 0.4875 mm", "at": [141.7, 130.2625], "...": "..."}],
    "components": [2, 0]},
   {"items": [{"description": "Pad 23 [+1V1] of U3 on F.Cu", "...": "..."}, {"description": "Track [+1V1] on B.Cu, length 2.4750 mm", "at": [141.175, 135.65], "...": "..."}],
    "components": [1, 0]}],
 "copper": {"segments": 22, "arcs": 0, "vias": 4, "layers": ["B.Cu", "F.Cu"], "track_widths_mm": [0.2], "length_mm": 36.0545},
 "rules": {"track_width_mm": 0.2, "clearance_mm": 0.2, "...": "..."},
 "reference": {"connected": null,
               "connected_reason": "its tracks, arcs and vias leave 3 groups; its zone on F.Cu may join them (zone fill is not modelled here: KiCad's DRC of the reference decides)",
               "components": 3, "pour_layers": ["F.Cu"], "segments": 18, "vias": 4, "layers": ["B.Cu", "F.Cu"], "track_widths_mm": [0.2, 0.4], "...": "..."},
 "hot_spots_near": [{"hot_spot": 8, "at": [140.575, 137.15], "nearest_pad_mm": 0.076, "conflicted_nets": ["+1V1", "+3V3", "SWCLK"], "...": "..."}, "..."],
 "access": {"status": "unknown", "...": "..."}, "cause": {"status": "unknown", "...": "..."}}
```

and the hot spot both nets are near, from the report's `hot_spots`: the
1.2 mm tile above U3's pads 50 to 52, with the nets still in conflict
there:

```json
{"at": [139.375, 129.95], "box": [138.775, 129.35, 139.975, 130.55], "layer": "F.Cu", "history": 47.09993,
 "pads": [{"ref": "U3", "number": "51", "net": "QSPI_SD3", "at": [139.3, 130.2625]},
          {"ref": "U3", "number": "50", "net": "+1V1", "at": [139.7, 130.2625]},
          {"ref": "U3", "number": "52", "net": "QSPI_SCLK", "at": [138.9, 130.2625]}],
 "pads_in_tile": 3, "nets": ["QSPI_SD3"], "conflicted_nets": ["+1V1", "QSPI_SCLK", "QSPI_SD3"],
 "links_from": "the result board (board-router.json predates hot-spot links): the copper written, after the router's finishing steps"}
```

## The layout's report: `<out-dir>/board-layout.json`

| Field | Meaning |
| --- | --- |
| `routed.routed_connections` / `routable_connections` | The router's made and needed connection counts. Accepted reuse counts the remaining work after retaining copper. |
| `routed.unconnected_terminals` | Pads the router could not reach. |
| `routed.native` | KiCad's raw counts: `complete`, `drc_design_violations`, `selected_net_unconnected_items`, `schematic_parity_issues`. They count every finding of any severity, silkscreen warnings included (a layout places the fields itself, `verdict.silkscreen`; `repair-kicad-silkscreen` places them on any board with the layout's scorer and also clips front silkscreen strokes off pads, other silkscreen and the edge; it takes any outline, a `gr_rect` too, and keeps strokes within the bounding box of one that is not a rectangle, noted in `proposal.notes`), so `complete` is often false on a board that passes: `verdict` decides. |
| `routed.vias`, `routed.length_mm` | Cost of the routing. |
| `constraints[]` | Every constraint: `kind`, `part`, `other`, `satisfied`, `violation_mm`. The ones the placer keeps by construction are listed too: `back` and `front` (a part on its side), `rotation` and `opening_outwards` (a part at an allowed angle). |
| `routed.diagnostics.dead_pads[]` | Pads the router's lattice found no way out of (`pad`, `net`, `at`, the objects `near` it). `access` says how open the pad is, the most open of its layers: `no_legal_access` (no point of the pad keeps the clearances for the net's narrowest track: by the router's rules no track can end on it, a wall of the input or of the class), `off_lattice` (no lattice node within 2 mm: the pad lies off the routed area, a part beside the board outline), `no_lattice_node` (a track may end on the pad, but no lattice node within 2 mm admits the class's full width: the lattice's and the neck rule's limit, not the input's), `stubs_blocked` (nodes admit the class's track; items or the edge block the straight stubs to the nearest three), `start_blocked` (a stub from the pad's best point is free, but a plain pad's stubs start at its centre, which is not), `escape_not_kept` (free from the router's own start too: the router did not keep the escape), `unknown` (not measured: a pair's launch). Only the first two are walls by the router's rules, and KiCad is the judge: it has accepted a track at a `no_lattice_node` pad and at a `start_blocked` one. `wall` says what walls it, per layer (by KiCad's name, `B.Cu: ...`): where no point of the pad keeps the clearances for the net's narrowest track, the item nearest to being cleared at the best point (its label, net and place; two footprints may share a reference) with how far it is and what is asked; where a track end fits, what blocks the stubs from there to the nearest nodes the class's track may use, and for a free stub whether the router's own start reaches the node. |
| `routed.diagnostics.conflicted_nets` | Nets still fighting for room when the router gave up. |
| `routed.nets[]` | Per router net (also board-router.json's `nets`): `connection`, `terminals`, `status` (`routed`, `partial`, `unreachable`, `trivial`), `unconnected_terminals`, `vias`, `length_mm`. A `partial` or `unreachable` net has `open`: its open terminals grouped by why the router left them open, each group `reason`, `terminals` (exact) and `pads` (the first 16 labels, `U1.3`). The reasons are what the router decided at that point: `no_access` (the pad has no lattice node: a dead pad), `net_not_routable` (the net was never searched: fewer than two of its pads have access), `no_path_static` (the negotiation's board-wide search from the net's tree found no path to the pad even through other nets' copper: what never changes during the negotiation is in the way. The group's `pads` are the pads the tree did not reach; the wall may be at the pads the tree started from. `walled` names the pads the wall is at where the router finds it at a pad, a pad of the net whose pocket is closed on the lattice within 1 mm of it: a pad of `pads`, or the tree's pads when every one of them is so closed; `wall` says whose copper bounds the pocket: `input` (the board's own pads, copper, rule areas, holes or edge), `router` (vias the router planned before it routed: a BGA's fan-out, vias in pads) or `input_and_router`, and `blocked_by` lists up to 8 of the obstacles; a group's `walled` and `blocked_by` are those of its pads with a located wall, so a pad of `pads` that is neither in `walled` nor reached by a tree in `walled` has none located; without `walled` the router located no wall at a pad: a region cut off farther away, a pad on several layers), `no_lattice_exit` (as `no_path_static` with `walled`, but a 5 µm raster search shows the rules leave a way out of the walled pad's pocket for the net's track: the wall is the routing lattice's pitch, not the board; a finer `tuning.pitches` may pass it. Decided only for nets that end open; it changes no route), `repair_skipped:<why>` (open when the negotiation stopped, and the hard repair did not search the net again: `work_deadline`, `budget` or `hopeless`), `no_path_hard:<scope>` (the hard repair searched with every other net's copper as a wall and found no path, within its `corridor`, `window` or the whole `board`), `lost:<phase>` (joined after the hard repair, then a later phase left it open: `hard_repair`, `trouble_repair`, `clean_up`, `via_reduction`, `bends`, `thermal_spokes`, `straighten`, `compaction`, `pour_stitching`, `manual_spokes`; `pour_stitching` only for a pad the stitching's first look found on the pour's main piece), `pour_apart_before_stitching` (the negotiation's pour model counted the pad joined, but the pour stitching's first look, before it changes anything, found it off the pour's main piece, and the stitching did not join it), `copper_check` (the router counted it joined, but the copper it writes leaves it apart), `unknown` (nothing recorded; also the rest where the router recorded fewer terminals than `unconnected_terminals`). An unreachable net lists all its terminals. `open_repair` (a net whose copper from the open repair after the router KiCad accepted, in route mode and in a layout): `status` `closed` (KiCad finds no unconnected item on the net: the net is `routed` with no `open`) or `improved` (KiCad still finds `kicad_unconnected_items`; the net's count and `open` are the router's from before the repair, because KiCad's items do not say which pads are apart afterwards: an item names the two nearest objects of two parts of the net, a track as often as a pad, and not the parts' other pads; `kicad_unconnected_pads` lists the pads the items do name, each at an end of a connection still missing), `unconnected_terminals_before` and `open_before` (the router's count and reasons before the repair), `added_vias` and `added_length_mm` (the repair's copper, counted in the net's `vias` and `length_mm`). `repair` (an open net the hard repair took up): `complete` and `in_conflict` when the negotiation ended, `skipped`, and where it was in conflict, `conflicted_with` (the nets whose copper covered its first conflicting nodes, up to four) with `conflict_at` and `conflict_layer` (`via` for a via). Where the router keeps several nets of one name (a panel's sub-boards or cells), each has `copy` (its index among them in `nets` order) and `pads` (all its terminals' labels). |
| `routed.diagnostics.hot_spots[]` | Where they fought longest (`layer`, `at`, `history`, the tile's `box`), worst first, with what was there when the router stopped: `pads` (`ref`, `number`, `net`, `at`; `pads_in_tile`), `nets` (copper crossing the tile on that layer) and `conflicted_nets`. Observations, not a cause. |
| `constraint_warnings` (in `placed/board-placer.json`) | Inputs accepted but not acted on; the verdict's `next_actions` repeat them. |
| `placement_digest` | A sha256 of everything the steps after the placement read from it (the placed board, the lowered placement problem with the placer settings it carries, the race's other placements, the pin swaps, the work the placement booked), also printed on stderr as `layout: placement digest <sha256>` before the race: two layouts of one binary, task, settings and rates with the same digest route alike (benchmarks/agent-tasks/run.py `--reuse` keys on it). |
| `stopped_after_first_route` | With the layout option `stop_after_first_route` (a measurement mode, off by default): the layout ended with its first route's board, KiCad's check and the report, skipping the moves, the polish, the final ladder and the neck repair. |

When the layout selects another placement seed, keeps a footprint move,
or restores prior poses, the placement report and view in `placed/` and
`result/` show the selected poses. `selected_placement` records the source
(`layout` or `route_reuse`), the seed's pool index for layout, and the
number of kept layout moves. `initial_placement_report` links to the
original report beside its board and animation in `initial-placement/`
or `reuse/initial-placement/`. Final wirelength, constraints and room use
the selected placement. `seed_kept`, global metrics and the pre-move
wirelength stages describe the base solver seed, when one applies. Pool
work still covers the original placement run. Solver diagnostics tied to
the original placement remain in its archived report when they do not
apply to the selected placement.

The placer's own numbers do not predict whether the board routes: board-placer.json's
`wirelength_source_mm`, `wirelength_global_mm`, `wirelength_legal_mm`,
`wirelength_final_mm`, `global_iterations`, `global_overflow` and
`skeleton_race.skeleton_wirelength_mm`, board-layout.json's `congestion`
(RUDY `scores`, ratsnest `crossings`; the race's pre-ranking, also in
layout.log) and place-kicad-board's "wirelength source" line are the
placer's objective. The routed probes and KiCad's native checks decide.
