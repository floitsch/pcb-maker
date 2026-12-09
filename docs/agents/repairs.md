# Repairs on a routed board

Answers: which verified, additive repairs exist for a board that is routed but has a few open connections or findings left (`repair-kicad-opens`, `repair-kicad-necks`, `repair-kicad-via-short`, `repair-kicad-dangling`, `shorten-kicad-pad-path`, `add-kicad-parallel-feed`), which of them a layout already tries by itself, and how each is checked by KiCad before it is kept.

Entry point and cookbook: [../agents.md](../agents.md).

**Which directory.** Every repair command, and `drc-kicad-board`,
`score-kicad-board` and `fab-kicad-board`, read the routed project: the
directory that holds `<board-id>.kicad_pcb`, which is a layout's
`<out-dir>/result` or a route's `<out-dir>`. A layout's `<out-dir>` itself
is taken as its `result/` (a `note:` on stderr says so).
`inspect-routing-run` takes either.

## Retry an open plane pad with protected escapes

When a dense footprint has a surface pad still open to a copper plane,
one local escape can take room needed by a nearby pad on another plane.
An opt-in layout can reserve part of its modeled budget to reroute the
same placement with both short plane escapes held:

```sh
pcb-maker layout-kicad-board project board layout auto layout.json --plane-escape-budget 150
```

For example, with `"total_seconds": 390` in `layout.json`, ordinary
layout uses its usual 240-second budget and the retry has up to 150
modeled seconds. The retry is eligible when the selected native result
has one open and clean schematic parity. It needs an identifiable
surface pad on a plane net and a nearby pad on a different plane net
with an exact short connection to a through via in the first route.
The staged search holds both escapes while routing the rest of the board.
A fresh all-track KiCad check must find zero opens and no new errors,
warnings or exclusions. The retry never moves footprints or edits rules.

`plane_escape` in `board-layout.json` and `verdict.json` records the
outcome, reserved and measured work, both terminal paths, native check
counts and raw errors. The physical statistics of the selected layout
include the held tracks and vias. If the retry is skipped or rejected,
`result/` retains the ordinary layout. A successful layout uses the
standard verified zone-fill publication if enabled and within budget.
Inherited footprint errors remain visible in the native reports.

To retry an existing layout without rerunning placement:

```sh
cat > retry.json <<'JSON'
{"ladder_budget_seconds": 150}
JSON
pcb-maker repair-kicad-opens layout/result board --plane-escape repaired layout/placed retry.json
pcb-maker drc-kicad-board repaired board repaired-filled-drc.json --save-filled repaired-filled
```

The standalone repair assumes matching project and original copper-free
placement. It writes `plane-escape.json` with native comparisons after
refill. The separate handoff saves and reopens the zone copper so KiCad
can verify stored connectivity.

## Verify an additive repair for open connections

After selecting a partial layout, `layout-kicad-board` uses any remaining
modeled work to try additive local repairs on up to four native open nets,
the shortest native witness first. The final ladder and the neck repair
leave work for it. The stage reserves work for its native checks and for
requested zone-fill publication. `route-kicad-board` runs the same repair
after its ladder (`open_repair` in `board-router.json` and `verdict.json`).
In both commands the result then describes the board written: a net on
which KiCad finds no unconnected item after the repair is `routed`, the
repair's vias and track length are in the net's and the result's totals,
and `nets[].open_repair` keeps what the router had left (so
`routed_connections`, `unconnected_terminals`, the verdict's
`open_connections` and a benchmark row agree with KiCad's count for those
nets). A net the repair improved without closing keeps the router's count
and `open` from before; its `open_repair.kicad_unconnected_pads` are the
pads KiCad's remaining items name. Library-only
findings (`lib_footprint_issues`, `lib_footprint_mismatch`, `text_height`,
`text_thickness`) do not count as a capped report that blocks the repair,
and the repair is not refused for adding them. It uses the layout's routing rules. A net that
is one of a pair only by its name (`_P`/`_N` and the like) is searched as
a net of its own when coupling is off for the pair and neither member
has an applicable coupling, length or skew rule, on any layer stack and
in `repair-kicad-opens` as in a layout; otherwise the search is refused
(`single_net_search_cannot_certify_pair_coupling`). The local report gives the companion in
`name_inferred_pair_partner`. The main router handles coupled pairs and
length-constrained nets. The native trial checks both nets and the rest
of the board.
Verified additions leave the selected placement and its
existing copper intact. `local_open_repair` in `verdict.json` gives the
outcome, the `nets` that got copper and the `added_copper` objects where
it is `accepted`, work, report path and a standalone retry command as an
argument array when standalone repair could do more. `same_board_search_complete`
means a completed search covered every native open on the selected board
and would repeat with the standalone rules. Check the native witnesses
or the suggested alternate placement in `next_actions` for a different
approach. The search metrics (`searches`, `expansions`, `iterations`,
`attempts`) are the router's from before the repair. The result's
`model_precedes_additive_repair` is set only where a repair's copper is
not in the nets and their totals: a terminal-launch retry's local trial,
the same-hatch width repair, or an open repair whose `reason` says
`nets not accounted` (use KiCad's check and `saved_copper` for the board
then).

On a routed board, search from the copper already connected to the endpoints
of KiCad's opens.

```sh
pcb-maker repair-kicad-opens routed board --local repaired
```

The search starts at a 0.025 mm pitch and can land on reachable tracks
and vias elsewhere on the same connected component. Larger windows use
the finest pitch up to 0.127 mm that fits 4.5 million copper-layer cells.
It holds existing copper and footprint poses fixed and keeps the original
project and rules. It tries up to four nets with identifiable native opens.
Repeat `--net "/NET_NAME"` after the output directory to restrict the
search to exact net names. Names copied from KiCad's DRC report work
when they identify one board net. `unmatched_requested_nets` lists
requests without an unambiguous native open, even when other requested
nets can be tried. `local_search` in `open-repair.json`
records the window, pitch, modeled components and search work. When a
component has no legal launch, `blocked_terminals` records the affected
pads, layers and nearby obstacles identified by the router.
When local search cannot reach a single native open, it can try one
straight bridge to a nearby same-net surface pad of the same footprint.
The pad centres must be within 1.5 mm on the same copper layer. The
bridge respects the project's track-width floor, and each end lands
inside its pad copper. Coupled and length-constrained nets stay with
their own routing. KiCad must prove the bridge joins the two components
behind the open without adding findings or changing other components.
With zones, the repair also checks stored copper. If KiCad changes
the remaining stored ratsnest witnesses, the repair verifies their
connectivity partitions. `local_search.same_footprint_pad_bridge`
records the pad UUIDs, geometry and stored verification.

For a poured net with multiple opens, KiCad's filled connectivity can
identify witness endpoints already in one electrical component.
`refilled_components` reports the number of distinct native groups when
local repair used them to select fewer targets. KiCad still checks each
proposed repair.
When KiCad names two zones without reporting a physical endpoint, a
named local repair can report `zone_open_pad` from its baseline native
copper partition. Use the pad UUID, position and layer to inspect the
open, especially when one footprint repeats its pad number.
When an explicitly named net's native open ends at a generated teardrop,
local repair can use a same-net track inside the uniquely matched refill
polygon. `teardrop_contacts` gives the layer, witness location, and kept
track UUID and contact point. An accepted repair must improve the stored
and refilled native checks. This search applies to single boards and
leaves coupled or length-constrained nets to their dedicated routing.
On a two-layer board, a named local repair that finds no route can also
try one smaller through-via size listed in Board Setup. It keeps the
board's diameter, drill and annular ring minimums and leaves the default
net-class size intact. `preset_via_mm` records the size tried. KiCad
checks the candidate as stored and after refill before it is accepted.
On stacks with more than two copper layers, the search excludes dedicated
foreign plane layers from new track paths. It reports them as
`reserved_plane_layers` and applies the board's via span and layer rules.
Standalone `--local` can find an isolated surface pad with a native open
near a same-net solid plane. Nets with a candidate that reaches actual
refilled copper get priority within the existing four-net limit. Use
`--net` to restrict the search to specific rails if needed. This recovery
is available through the layout verdict's `local_open_repair` retry. If
the ordinary search finds no route, the plane escape uses the active
track width and the normal through-via size or a listed smaller preset.
The ring stays
off the pad and the drill stays outside its mask opening. The report's
`plane_landing` entry gives the pad UUID, plane UUID and layer, route
geometry, and number of filled islands checked. KiCad's Python bindings
must prove the pad joins the named plane through the added copper,
preserves every other component and
original island's attachments, and adds no native findings. This is a
refilled result. Use the printed `--save-filled` command to deliver a
reopened, verified copy.
On a single board, standalone local repair can try one recognized pair
with two pads and a native open on each conductor, with neither
conductor already routed. If using `--net`, select both names. The two
conductors are routed and checked together with the original rules.
`paired_search` names both members and their pads. It records the
router's geometry measurements or the reason the attempt declined.
An unmatched end can include its spacing and the planner's ordinary span.
The repair requires both opens to close with no new findings in KiCad's
refilled and stored-board checks. On a panel, the command reports opens
per physical piece and checks that all copper
of an accepted trial stays on the piece whose open count decreased. If
KiCad changes the endpoint it reports across the gap, the repair can
accept a newly added track at the same copper contact with the original
net, layer and peer. `panel_witness_replacements` records the track and
original endpoint UUIDs. For a plane escape, the component and island
proof compares raw opens by net, including cross-piece items.
KiCad refills zones for the checks when the board contains zones. On a single
board, if the trial closes an open and the only new findings are narrow
joints between new track tips and existing straight tracks, the repair can
retry once with those tips on the existing centerlines. The
`contact_refinement` report lists both native checks and the adjusted
contact coordinates. The retry must pass the same native checks as the
original trial. In both local and alternate-board repair,
`drc_refilled_zones` records whether the
open counts include a refill. After adding copper in that mode, the CLI
reads the repaired project's PCB. With fillable copper zones, it prints
a `drc-kicad-board --save-filled` command to save those fills in a new
project and verify its connectivity after reopening it. If the board
has no fillable copper zones, the command uses `--no-refill` to check
the repaired PCB as stored. Rule areas alone require no fill handoff.
For a net named with `--net` that has more than eight disconnected
components, the local command tries up to four short branches from the
native ratsnest within one 20-second search window. It submits at most one
branch per net for native verification. The report lists the searched
endpoint pairs in `local_search.attempted_branches`.
If the project's native DRC disables copper-to-edge clearance,
`native_edge_clearance_ignored` records that gap in verification.

For a cold layout with a few tightly spaced open pads, reserve work for a
single retry on the chosen placement.

```sh
pcb-maker layout-kicad-board project board layout auto layout.json --terminal-launch-budget 190
```

The flag reserves 190 modeled seconds within the layout's existing
`total_seconds`. The ordinary layout uses the rest. The retry looks for
one or two pads that KiCad names in its open findings and the router
identifies as blocked, on one compact two-row surface-mount footprint.
KiCad checks the provisional outward tracks against the same placement
before rerouting. The reroute has up to eight native checks and can
finish with bounded local repair. The work reserve also covers the
comparison checks and saved-fill publication. It keeps the
first board unless KiCad confirms that all opens closed with no new
findings or schematic parity issues. The verdict's `terminal_launch_retry`
records the pads, geometry, modeled work and outcome. Its `local_trials`
list gives the net, trial open counts, decision and report path relative
to the layout directory. The retry's top-level counts describe the board
the layout selected. Wall time depends on the machine and its native checks.

To select the pads yourself, add `"terminal_launch_pads": ["U1:7", "U1:8"]`
to the layout JSON and use the same reservation flag. Choose one or two
native open witnesses on the same surface-mount footprint of the selected
placement. This retry starts from a placement without authored tracks or
vias. It proposes short outward traces on rectangular, rounded rectangular
or oval pads with a clear tip, then checks those traces under the original
KiCad project rules. The detailed router must use each tip and close every
remaining open. The retry replaces the first board only after the native
checks reproduce those results on the saved PCB without new rule findings
or schematic parity issues. `terminal_launch_retry.requested_pads` and its
decision explain which selection was tried.
On a suitable ordinary layout, `terminal_launch_advice` gives the JSON
patch, the reservation flag and candidate geometry. Its minimum reserve
is the modeled work needed to start the trial. A full reroute can need
more. KiCad verifies the proposed tracks in the actual retry.

For an open between two nearby surface pads on opposite faces, give the
inspector the original placed project with its `board-placer.json`.

```sh
pcb-maker inspect-routing-run routed --terminal TP1:1 --escape-placement placed
```

`placement_escape` checks the exact native pad pair against the original
placement. It screens short straight traces with one through via, using
KiCad's pad shapes and the project's default or resolved class sizes.
If a short escape already fits in the sample, it leaves the poses alone.
If one movable front footprint accounts for the obstruction, the probe
tests shifts of up to 1 mm on that face and reports a witness and a
`constraints_patch` when a shift clears the sampled geometry. The patch
holds every other pose. Nearby footprints without a native courtyard
are listed in the result. Keep the original face declarations and
mechanical constraints, run ordinary placement with the patch, then
reroute and compare the native findings on the saved result.

If one local open remains in a channel too narrow for its via, the retry
can detour one short generated track between its original endpoints.
It compares the native finding identities and copper component membership
before retrying the net. `track_detour` records the track and the proposed
coordinates when this step runs.

For an open surface pad fully covered by an authored track-and-via
keepout, give the routed project and the exact pad number.

```sh
pcb-maker repair-kicad-opens routed board --rule-area repaired --pad C90:2
```

The command confirms the pad's UUID in the native open report. It searches
within 3 mm of the original pose and can reseat up to two movable neighbors.
It routes only nets of the moved footprints and preserves all existing
tracks and vias. The staged repair must reduce stored and refilled native
opens, close the named pad, and preserve native DRC and schematic parity.
When KiCad reports a different witness for a remaining open, its native
connectivity partition must show that no existing component split.
Exit 0 saves the verified filled PCB. Exit 1 leaves the original board in
the output project. `rule-area-open-repair.json` lists the moves, work and
checks. The source project is read only.

When an authored rule area prohibits tracks and allows zone fill at an open
surface-mount pad, ask KiCad to try a local pour on the pad's copper layer.
`inspect-routing-run` lists these pads under `nets[].local_pour_retries`.

```sh
pcb-maker repair-kicad-opens routed board --local-pour repaired --pad PNT1:MP
```

Both native reports must identify the same physical open pad. The command
tries one rectangle around that pad's copper and the nearest retained
through via in a different component of the same net, with a 0.30 mm
margin. The trial keeps existing copper and rule-area geometry. It publishes
the filled board only if KiCad confirms the selected pad-to-via join and
one fewer open in both stored and refilled checks, with the same other
findings and all other electrical components preserved. Exit 1 leaves the
original PCB in the copied project. `local-pour-repair.json` records the
selected pad and via UUIDs, layer, bounds, and native checks.

When retained copper blocks a route, prepare a candidate PCB with the same
footprint placements and keep every original track and via UUID. Submit the
candidate with the native open's exact net name.

```sh
pcb-maker repair-kicad-opens routed board --relocate repaired candidate.kicad_pcb --net /SIGNAL
```

This checks one proposed edit with up to eight relocated unlocked straight
tracks or through vias, at most 0.25 mm from their original geometry, and
up to 128 added copper items. Existing track widths, layers, via sizes, drills
and net names must match. Preserve each outer segment endpoint. A bend
shared by two moved segments can move with both, and an endpoint attached
to a relocated via can follow that via. New segments on
other nets must stay within the same limit of a relocated original segment.
The command takes only the copper edit from the candidate and checks it under
the source project's board, footprint and design rules.

KiCad must confirm fewer opens on the requested net in the stored and
refilled board. Native findings and schematic parity must match, and every
other original electrical component must retain its membership. The native
checks have a 150-second wall limit and require matching KiCad Python
bindings. The report `relocated-open-repair.json` records the candidate
UUIDs, counts, the native connectivity proofs and the decision. Exit 0 saves
the verified fill. Exit 1 publishes a byte-identical copy of the original PCB.

For a two-layer board with a listed through-via preset, the same command can
search small bends in the router's generated tracks. Supply the original
placed project to identify which copper must be kept.

```sh
pcb-maker repair-kicad-opens routed board --relocate repaired --generated-from placed --net /SIGNAL
```

The search tries small shifts of neighboring three-track chains and a
short branch on the requested net. Tracks in the placed input stay fixed.
The same stored and refilled DRC and connectivity proof gate
publication. `automatic_search` records the variants and candidates.

On multilayer boards this command can also try moving one router-generated
filled and capped via up to 2 mm inside its original large land to open an
escape on the other face. The full ring stays on the land. The via
dimensions, fabrication flags, original tracks and footprint poses stay
fixed. A new trace reconnects the via to its original junction.
`automatic_search.filled_pad_via` records the pad, via, old and
proposed positions, and the retained junction. Both native checks must
verify the repair. Any resolved centering warnings at that via are recorded
in stored and refilled order under `resolved_via_centering_warnings`.
If KiCad selects different objects for an existing connection-width warning,
the tool can replay that exact warning on unchanged source copper.
`reproduced_width_warning` identifies which check needed this proof.
An ordinary layout verdict and its `inspect-routing-run` report can list
`generated_pad_via_retries` for an exact native open beside such a via.
Each entry gives both pad UUIDs, the via and junction geometry, and a
`retry_argv` command using that layout's original placed project.
A normal layout with verified stored fill and enough remaining work tries
one eligible generated pad-via repair before writing its verdict. The
layout charges the local routing work, native checks and connectivity
proofs to its budget. See `generated_pad_via_recovery` for the outcome and
`saved_copper` for the published board's geometry. The retry remains
available when the layout runs short of work.
If a native finding type that copper can change hits KiCad's report cap,
the repair leaves the board alone and identifies the evidence limit. The
library and text findings (`lib_footprint_issues`, `lib_footprint_mismatch`,
`text_height`, `text_thickness`) at their cap do not stop it, and they are
not compared between its checks.

Automatic layout repair tries locally short native opens first and
submits at most one ordinary trial to native DRC. On a single board it
can then try one branch of a larger open net. It routes against any
copper just accepted in the ordinary trial. The branch needs remaining
work for its search, native DRC and two native component checks. Layout
also reserves additional checks to verify the saved fill when needed.
When the reports differ only in which
endpoints KiCad chose to show an open, two further native connectivity
checks can certify the repair within the remaining budget. The selected
net may merge connected components. Every other net must keep the same
copper components. `trials[].connectivity_proof` records the merge and
the verified copper counts in `open-repair.json`. The native DRC and
parity findings must still agree for this check to run.

`verdict.json.via_cost_retry` can propose a controlled comparison on
a multilayer board with many verified opens and existing routed vias.
Apply `router_config_patch` to a copy of the current router JSON, keeping
its other keys, and use the same placement and project rules. An `auto`
run can use the patch as its router JSON, including any effective seed
count. This suggestion is omitted when the current router settings
specify a via cost. Compare saved and refilled opens, findings and via
count before choosing the resulting route.

Use `--compare-incumbent` on `route-kicad-board` for a fixed-placement
trial against a routed incumbent. Start with the layout's `placed/`
project and write the alternate route to a fresh directory. Supply a
router JSON with an explicit `ladder_budget_seconds` and the strategy
changes you want to test.

```sh
pcb-maker route-kicad-board run/placed board-id alternate alternate-router.json \
  --compare-incumbent run/result
```

The comparison checks the complete placement, board design, locked and
grouped copper, project rules and schematic inputs. Four private KiCad
checks use the work left in the budget to compare the two saved boards
and both native refills. `verdict.json.fixed_route_comparison` lists
new findings and each open net's before and after counts. A result can
improve the total while opening a previously connected net. Review each
tradeoff before choosing a route. The ordinary route exit code still
describes the candidate, and both PCB files stay available. With too
little work to finish the native comparison, its verdict is
`inconclusive` and reports the required work.

When only the saved pad/via teardrops differ, the refilled check also
saves a private copy and verifies that KiCad regenerates the exact
stored shapes. The verdict records the count for each verified board in
`verified_regenerated_teardrops`. Authored zones and locked or grouped
copper remain part of the fixed design comparison.

Local repair can verify a capped `silk_overlap` warning on KiCad 10.0.8
when the project uses implicit silkscreen rules and the reported pairs
resolve to unchanged artwork on the same silkscreen face. The native
reports retain every warning they emitted. `verified_invariant_native_caps`
records this proof in the accepted repair report. Other capped categories,
including `silk_over_copper`, still prevent this acceptance.

If a routed board has a few native opens, try a different router pitch or
seed while keeping the copper already on the board. For example:

```sh
cat > retry.json <<'EOF'
{"existing_tracks":"keep","seeds":1,"ladder_budget_seconds":40,"tuning":{"pitches":[0.075]}}
EOF
pcb-maker route-kicad-board routed board alternate retry.json
pcb-maker repair-kicad-opens routed board alternate/board.kicad_pcb repaired
```

You can use the alternate board if its reroute wrote the board and kept the
placement. The command selects up to four nets with native opens and
matching additions in the alternate file. To target a particular open,
append `--net '+3V3'` after the output directory. Repeat `--net` for
other names exactly as KiCad reports them. Both modes make a copy of
`routed` in a new directory outside the source project and accept up to 256
copper objects per net. The checks use the source schematic, project and
custom rules.
KiCad must report fewer opens and no new findings at any severity, including
schematic parity when available. Native reports with unstable item IDs or
truncated findings can prevent acceptance.

When missing footprint libraries cause KiCad to hit its reporting limit,
`open-repair.json` lists the library nicknames and the number of visible
warnings for each in `reported_missing_footprint_libraries`. Restore the
source project's `fp-lib-table` beside the PCB and copy the libraries to
the paths in that table. Set `PCB_MAKER_KICAD_USER_LIBS=1` if the
project depends on installed user libraries. Retry the same repair in a
fresh output directory.

`unstable_native_copper_ids` means the trial's unmatched findings differ
only in native IDs at legacy copper coordinates. The `native_identity`
field reports the trial's open count, the number of unmatched findings
and how many source tracks, arcs or vias lack a persistent ID. On a fresh
copy of the entire source project, use KiCad to persist the IDs before
retrying the same candidate:

```sh
cp -a routed upgraded-routed
kicad-cli pcb upgrade --force upgraded-routed/board.kicad_pcb
pcb-maker repair-kicad-opens upgraded-routed board alternate/board.kicad_pcb repaired-upgraded
```

The retry compares the upgraded copy with a fresh native report and
applies the same strict acceptance check.
At least 199 findings of most DRC types or 499 opens can indicate truncated
output and prevent acceptance. KiCad 10.0 also uses 499 for clearance
findings. A local trial on a capped report can collect evidence in the
output, and the published board retains its original copper.
`capped_schematic_parity_types` identifies
possibly truncated inherited parity. Repairs still compare all reported
parity identities and keep the source schematic and pad assignments.

Exit 0 means an improvement was verified. Exit 1 means that the copy retains
the original board. Exit 2 indicates invalid input and exit 4 indicates a
failed check or write. Read `open-repair.json` for identified nets, attempts
and their native reports, and `drc.json` for the result in the output. An
improvement can leave inherited findings or other opens.

## Shorten a routed connection between two named pads

Use this command when placement is settled and two pads on the same net
need a shorter copper path. For example, to shorten the connection from
a capacitor's supply pad to a module pin, run

```sh
pcb-maker shorten-kicad-pad-path layout/result board shortened --pads C3:1 U5:16
```

Use the board's file stem for `board` and a fresh directory for `shortened`.
The command works on a private copy. It can replace a leaf of a routed
net with a direct track while retaining the junction that serves the
rest of the net. It checks the original and proposed copper with KiCad
both as saved and after refilling zones.

Read `shortened/pad-path.json` for the outcome. Exit 0 publishes the
shortened path. Compare its estimated pad-to-pad span with the change in
total track length. Preserving a branch can shorten the selected path
while increasing total copper. Exit 1 keeps the original copper in the
copy and records why the command stopped. When KiCad rejects a trial,
inspect its entry in `rejected` for the layer, affected rule types, and
the path to the native report that identifies the items.

Native verification refusals name the stored or refilled check and link
to its report when the output retains one. If footprint
library warnings reach KiCad's report limit, restore missing footprint
libraries or retry with `PCB_MAKER_KICAD_USER_LIBS=1` when the correct
libraries are already configured in KiCad. If the project disables a
required copper check, the reason names the setting to enable before
retrying. These checks also apply to parallel feeds.

For a capacitor-to-supply detour through other branches or layers, add
`--decoupling-shortcut` after the two pad names. KiCad's current schematic
must identify the two-pin capacitor, its grounded return, and the
selected power-input pin on the same supply net. The search retains the
old copper and tries a direct local route with at most one via. It uses
the KiCad Python bindings to measure the planar trace span outside the
pad and via copper. Read `path-before.json` and `path-trial.json` in the
reported native checks directory. If a new via intersects stored fill,
the command can save regenerated fill after both native modes pass.

## Add a separate feed between connected pads

Use this command when a completed board needs an additional current path
between two known pads. Select the endpoints, copper layer and trace width
from the electrical brief.

```sh
pcb-maker add-kicad-parallel-feed routed board reinforced \
  --pads J1:1 U5:22 --layer B.Cu --width-mm 0.513593
```

Supply the current schematic and a fresh output directory. Both uniquely
named pads must belong to the same net and expose copper on the chosen
layer. The search adds straight tracks of the requested width on that
layer, with electrical contact to existing copper confined to the two
pads. It keeps the existing tracks, vias, footprints, rules and zones in
the copy. Selected nets with coupling or length requirements, enabled
teardrops on that layer, and selected layers with same-net or unassigned
copper zones are outside this command's scope.

Exit 0 publishes the feed after stored and refilled KiCad checks confirm
zero opens, unchanged schematic parity and no new DRC findings. Exit 1
publishes a copy with the original PCB. Read `parallel-feed.json` for the
selected net, exact width and layer, added track length, search outcome,
and native evidence. The router gets one bounded search with a 20-second
wall limit and at most 128 segments per candidate. The native checks have
a separate 60-second wall limit.

If the only new stored findings are clearance violations between the new
tracks and existing zone fill, the command tries the native refill. When
that check passes, it copies the verified fill payload to the private
board and reopens it for another stored check. `fill_publication` records
the outcome. The original zone outlines, allocation, and rules stay in
the board. If the refill creates an open, a starved thermal, or another
new finding, the output copy retains the original PCB.

Ask for the load and allowable drop when the electrical objective is
unspecified. Use the board's layer thickness and actual loads to measure
the voltage drop after adding a feed. The path length is a geometry
measurement.

## Widen a narrow join between repair tracks

After a neck repair that wrote `track_ids` in `necks.json`, run
`pcb-maker repair-kicad-necks routed board --widen-supplemental widened`.
The command checks the original again and tries widening pairs of its
recorded repair tracks that KiCad identifies in the same width finding.
It keeps all track centrelines, authored zone settings and design rules.
It publishes a separate project in the fresh output directory outside
the source. The copy keeps the original copper if widening fails to
reduce the width errors or KiCad reports any new finding. Read
`supplemental-neck-repair.json` for the counts and `drc.json` for the
result, including any remaining zone width findings.

### Repair width while preserving hatch settings

Ordinary layout tries the same-hatch repair after its usual neck repair
and fill publication when KiCad names a hatched zone in a connection
width error on a fully connected board. The trial can widen recorded
generated tracks and add local bridges or small solid copper patches.
It keeps the selected board unless the trial removes native width
errors, preserves the original hatch and other authored geometry, and
passes both refilled and stored-board verification without adding a
finding. `unchanged_hatch_width_repair` records the outcome, work and
supporting report.

If the repair did not fit in the layout's remaining work but the original
fill was verified, the report includes `retry_argv`. The standalone
command starts from the verified filled project and writes a new copy.

```sh
pcb-maker repair-kicad-necks routed board --preserve-hatch repaired
```

The standalone repair handles one unsmoothed hatch. Its solid patches can
change the copper area after refill, even though the hatch spacing,
orientation and hole-area fraction stay the same.

The repair publishes changes only when KiCad reports fewer width errors
and identical other findings, opens, and schematic parity in fresh
refilled and reopened checks. Use `unchanged-hatch-width-repair.json`
for the exact widened track IDs, added track and zone IDs, and native
verification. `drc.json` records the refilled result and
`drc-saved-fill.json` records reopened copper. Exit 1 leaves the source
copper intact in the output copy.

### Retain copper at clipped hatch holes

If the project's hatch policy permits a higher minimum hole area,
specify the new fraction for a verified repair on a separate copy.

```sh
pcb-maker repair-kicad-necks routed board --retain-clipped-hatch 0.6 repaired
```

A larger fraction leaves copper where KiCad clipped a hatch hole to
less than that fraction of its full area. The option applies to one
unsmoothed hatched zone named by a KiCad width error. The new fraction
must exceed the zone's current value and be below 1. The check keeps the
zone outline, hatch pitch and orientation, footprints, and design rules.
It may widen recorded repair tracks and add one short bridge at a
remaining narrow connection. A multilayer zone shares its minimum hole
area across its layers, so this option can change copper on each of them.

The repair keeps changes that reduce width errors without adding a native
finding, including opens and schematic parity. Exit 0 requires the saved
PCB to reproduce the repaired findings when reopened without a refill.
The saved PCB carries KiCad's zone fill and generated pad/via teardrops.
Read `hatched-neck-repair.json` for the selected zone, remaining width
errors, `as_refilled` and `as_stored` counts, and elapsed time. An
unimproved copy retains the original copper. If the repair improves
refilled DRC and fill publication fails, exit 1 and the
`fill_publication.retry_argv` describe how to verify a separate saved
fill. `drc.json` reports the PCB as stored and
`drc-refilled-after-hatch-repair.json` records the refill check.

When new width errors name an eligible hatched zone, the verdict reports
its UUID and current minimum hole-area fraction. The suggested repair
command is for designs that permit retaining copper at clipped holes.

## Repair a via-to-track short

```sh
pcb-maker repair-kicad-via-short layout/result board layout/placed repaired
```

Supply the matching pre-route `placed/` directory so the repair can exclude
existing copper. The repair can jog one freshly generated, straight track
away from a different-net through via. It keeps the track width, layer and
endpoints as well as the via and all other board items. Tracks belonging to
differential pairs, length rules or KiCad groups are outside this repair's
scope. Ordinary `layout-kicad-board` can try the same repair automatically
when a native short identifies these items and its remaining budget covers
the checks and any requested fill publication.

The command checks the original and trial both as stored and after refill.
It requires closed refilled connectivity, zero schematic parity findings
and no new native finding. If KiCad changes the witnesses for the same
stored opens, the repair requires identical native copper components after
substituting the jog for the old track. Exit 0 publishes the repair. Exit 1
keeps the original PCB in the new project. Read
`via-detour.json` in the new project for the outcome, native check count and
track geometry. A successful standalone repair moves the old routing and
verification reports to `via-detour-input-evidence/` and writes current
KiCad reports beside the PCB. A normal layout also records the outcome in
`board-layout.json` under `via_detour`.

## Remove a generated dangling track

Run `pcb-maker repair-kicad-dangling routed board repaired` on the output
of a completed route or a layout's `result/` directory. The router records the IDs of
short, generated pad stubs in `board-router.json`. The repair tries
removing at most one such track when a fresh KiCad `track_dangling`
error identifies it. It verifies the trial with a second native check,
including zone refill and schematic parity when applicable. It keeps
the change only when the trial removes a dangling-track error without
introducing a native finding or open. The source board, authored zone
settings, and all other copper are preserved.

The command publishes a separate project. Exit 0 means it verified a
repair. Exit 1 means the copy retains the original copper. Older route
reports without the track IDs yield no eligible repair. Read
`dangling-repair.json` for the track, removed length, native check count,
and elapsed time. The published project's `drc.json` includes any
remaining findings.

For a dangling branch in a layout's own generated copper, add
`--generated-from <layout-dir>/placed` to the same command. Use that
layout's `result/` as the routed project. The placed project must match
the routed design rules and footprint geometry, and any copper supplied
by placement must be intact. Both native modes must name the same sole
dangling track. The repair checks that every surviving copper object's
net and connected group are identical both as stored and after refill.
If KiCad changes which endpoints it shows for existing opens, the
repair also verifies that the open count for each net stays the same.
A changed width-warning witness on untouched copper requires a replay of
the complete finding on the original design.
The command keeps the original copper if these checks fail and gives
the reason in `dangling-repair.json`.
The layout verdict and `inspect-routing-run` publish `generated_dangling_retry`
when KiCad names a generated leaf. It includes the measured track, its UUID,
and `retry_argv` with the exact placed project.
