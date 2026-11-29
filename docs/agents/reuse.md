# Change requests: continue a previous board

Answers: how `--reuse-routes` continues a finished board after a change (which poses and which copper are kept, when the attempt is accepted, when the tool falls back to a fresh layout), and what `route_reuse` in the verdict and the reports says about it.

Entry point and cookbook: [../agents.md](../agents.md).

## Reuse verified routing after a revision

Pass a previous KiCad PCB to `--reuse-routes` when the revised board's
unchanged parts are still at the same coordinates.

```sh
pcb-maker route-kicad-board revised-project board-id revised-routing auto \
  --reuse-routes previous-layout/result/board-id.kicad_pcb
```

**A change to a finished board** (one part moved, a rule added, a part
added by a schematic edit): give `layout-kicad-board` the changed project
and constraints and the previous result as `--reuse-routes`. The layout
then continues the previous board instead of starting over:

```sh
pcb-maker layout-kicad-board changed-project board-id changed-layout auto layout.json \
  --reuse-routes previous-layout/result/board-id.kicad_pcb
```

- **Poses.** Every part with a counterpart on the previous board (same
  schematic instance or unique reference, same footprint and side, an
  angle the constraints still allow) keeps its previous pose, except:
  a part whose constraints that pose misses (by the one tolerance of
  [constraints.md](../constraints.md#what-comes-back): a limit missed by up
  to 0.05 mm is kept, here as in the verdict); a part that a part held by
  the request (`fixed`, `place`, locked) now collides with, or that lies
  off the board or outside its region now; and a part that carries board
  marks the input placed for another pose. Those parts, and the parts the
  previous board lacks, are placed anew by the placer around the kept
  ones, with all its rules, and off the copper that stays: the previous
  board's tracks and vias on the outer layers, grown by the board's
  clearance, keep the pads of the parts placed anew out (the copper of
  copper that hung on a pad of a part placed anew excepted, since it
  goes with the pad; a body may lie over a track). Where that costs a
  constraint or leaves a part without a place, the parts are placed
  again without the copper as an obstacle and that placement is taken if
  it misses less: a rule of the request outranks a track, and the copper
  under a pad then gives way (next point). The log says so. The parts the request holds stay where the
  request puts them. A previous pose that misses a rule costs that part
  its pose and no other part anything.
- **Copper.** A net none of whose pads moved keeps its previous tracks
  and vias (the eligibility rules below). A net some of whose pads moved
  keeps what does not hang on a moved pad: the copper from that pad up to
  the first junction, via with other copper, pour or pad that stayed is
  taken away, the rest stays (`partial_nets`, with the moved pads as
  `pruned_terminal`), and the router joins the moved pads to it. This
  holds for any shape of copper, in `route-kicad-board --reuse-routes`
  too; the single moved leaf of a straight-segment tree is still spliced. Likewise a net whose pads all stayed but whose copper now
  lies under a pad of another net (a part moved or placed onto a track)
  loses the pieces under that pad and what then hangs, and keeps the
  rest (`pruned_terminal` then reads `(a pad of another net lies on its
  copper)`). KiCad then checks the board
  with that copper before anything is routed: a net whose track or via it
  names in a finding the board without the copper does not have gives
  its copper up and is routed anew (`withheld_nets`; the nets of the pads
  and pours such a finding also names are not blamed). The
  router routes the nets without copper and whatever the previous board
  left open, with at most a fifth of the work that is left.
- **Kept when** KiCad finds no new error on the routed board (new
  warnings, such as a dangling stub at a connection left open or a fill
  island, are counted in `route_reuse.new_findings` and do not refuse it;
  the layout's verdict judges the board as any other) and no net that
  kept its copper has more unconnected items than on the
  previous board (KiCad counts both boards; the kept copper is in the
  result unchanged, so a net the change did not touch is as it was). A
  previous board that was complete needs a complete result. On a previous
  board that was not, the nets routed anew may stay open where the router
  finds no way among the kept copper: `route_reuse.added_unconnected`
  names them with their counts, `unconnected` and `previous_unconnected`
  give the totals, and the verdict is `incomplete` as it was before the
  change. The layout then ends: it does not spend the rest of the budget
  on connections the previous board already left open (lay the board out
  without `--reuse-routes` for a new attempt at the whole board).
- **Otherwise** (the placer finds no legal place for a part among the
  kept ones, new findings stay, a kept net is more open than before, a
  complete board would become incomplete, schematic parity findings
  about footprints or nets in the input, a project without a schematic for KiCad's parity check (`schematic parity is unavailable for the current board`), too little budget) the board is laid out from nothing with the work that is left,
  as without the flag, and `route_reuse` says why; the refused attempt's
  files are in `<out-dir>/reuse-attempt/`. In that layout a trial as in
  route mode still keeps the copper between parts the new placement left
  in place if the whole board then closes.

The log says each decision when it is made, on lines starting
`layout: reuse:`: how many parts keep their poses and which are placed
anew and why, the nets offered, the nets KiCad withheld, the unconnected
counts, and `accepted` or `fallback` with the reason. `board-layout.json`
has the same under `route_reuse_placement.incremental` (`status`,
`kept_poses`, `moved_to_previous`, `held_by_request`, `replaced[]` with
`part` and `why`, `work_seconds`), and the verdict under
`route_reuse.incremental`.

Both commands compare the trial's KiCad report with the input's without
the items KiCad names for a narrow connection (`connection_width`): which
tracks of a joint it names follows the checked file's path, so the same
finding in two directories names other items (`net_witness`, as at fill
publication).

A schematic parity finding that only compares a footprint's text fields
with its symbol's (`footprint_symbol_field_mismatch`: a description
spelled differently) does not stop reuse, in either command: it says
nothing about a pad's net. Every other parity finding in the current
input does.

The placer and router identify renumbered footprints by their unique KiCad
schematic instance paths. A legacy KiCad timestamp matches its
zero-padded UUID form at any level of the path. The router then matches pad numbers and checks pose,
shape and layers. KiCad versions may write a pad's mask and paste layers
in a different order. The router checks layer membership, so reordering
the same entries preserves eligibility. Adding or removing a layer makes
that contact ineligible for full reuse. A unique unchanged reference can match an older unlinked
board when there is no conflicting instance path. Recycled references and
ambiguous links leave affected copper for ordinary routing. Update any
reference-based mechanical brief to name the parts meant by the revised
schematic. If a numbered pin has several
physical lands, all must still belong to one net and every contact must match.
An eligible net can be renamed or gain terminals. The router uses the current project's
schematic, layout and rules, and keeps any copper already on the current
board. Reused tracks and vias use the current routing dimensions.
An older protected-escape segment can qualify at its historical neck
width when its generated UUID matches its exact geometry, net and
originating pad. This compatibility check requires matching pad
contacts, the same board setup and native project rule files, and
the project's Default width settings. An explicit class or custom width
rule keeps its own dimensions. The independent native check still
decides whether the trial can be kept.
An exact replay can also keep the previous board's copper item order
and UUIDs when all donor tracks qualify and their IDs are unique.
Nets with active length, skew or coupled-pair routing use ordinary routing.
A net can keep the connected portion of a proven segment tree when one
terminal moves or leaves the net. For a short compatible move, the trial
replaces the leaf's first segment with a connection to its original
neighbor. A terminal that leaves the net has its old leaf branch removed.
Where a branch joins the middle of a straight trunk at an exact tee, the
connectivity check can split that line internally and retain the whole
original trunk segment on the board.
KiCad checks the trial against the current board.
Before trying prior copper, the router checks straight-sided rule areas
that forbid tracks or vias on the relevant layers. A confirmed overlap
withholds that prior net for rerouting. The detailed report and verdict
name it in `keepout_skipped_nets`. KiCad checks the full copper geometry,
including curved rule areas and overlaps the preliminary check cannot resolve.

In route mode the trial gets 10% of the modeled budget, up to 30 seconds. KiCad
checks the trial against the current input with all track findings enabled.
An accepted trial has no new DRC findings, opens or schematic parity issues.
If the trial fails, routing resumes from the current board with the
remaining budget. `board-router.json` records provenance, reuse eligibility,
the decision, the work charged, and the native comparison time under
`route_reuse`.

`shared_final_drc: true` means one fresh all-track KiCad report served both
final board verification and comparison against the current input. The
input gets its own check. Sharing requires matching board, schematic,
rules, library inputs and report contents. The first model-complete
attempt can share an all-track report with zero opens and parity findings
and only optional footprint library warnings. It can have pours if the
regular KiCad check can refill them without repairing the board first.
Findings that need ordinary verification keep their separate report. The
fresh raw report can serve the reuse comparison while the checked inputs
still match.

Read the reuse outcome in `verdict.json` for either command. [Reuse outcome fields](#route-reuse-in-the-verdict)

## Route reuse in the verdict

`route_reuse` is present after an opt-in routing decision, including when
an illegal initial placement stops a layout before routing. Ordinary
runs omit the object.

When exactly one terminal moves or leaves a net, reuse can keep its
straight-segment tree. The moved pad must be a leaf with a short direct
escape to its previous joint on the same layer. A removed terminal's
branch is trimmed back to the first surviving pad or joint. The tree
must connect every old terminal through exact track joins and plated
through-hole pads, with its tracks on layers separate from any copper
zone on the net. The trial uses current zones and rules and requires a
fresh native connectivity, schematic parity and all-severity DRC check.

| Field | Meaning |
| --- | --- |
| `status` | `accepted` means the returned board contains the verified prior copper (a layout continuing a board that was not complete may still have that board's open connections: `unconnected`). `skipped` means reuse ended before the trial. `fallback` means the warm candidate was set aside and ordinary routing continued. |
| `reason` | Why reuse was skipped or fell back. |
| `retained_nets`, `retained_segments`, `retained_arcs`, `retained_vias` | Counts of copper retained from the previous board. All four are zero after a skip or fallback. |
| `partial_nets` | Accepted branch reuse, keyed by current net name. Each entry gives the `pruned_terminal`, counts of retained and pending terminals, and counts of retained and pruned segments. `spliced_segments` counts new segments that reconnect a moved terminal. The detailed report also records branches offered in a rejected trial. |
| `pending_routed_connections`, `pending_routable_connections` | Accepted reuse only. The router's counts for work left after keeping copper. Both are zero when the retained copper already completes the board. |
| `saved_routable_nets` | Accepted reuse with zero KiCad opens and schematic parity findings. An inventory of named nets with multiple electrical contacts on the saved board. A retained net can also need pending routing. |
| `renamed_references` | Previous to current reference for unique matching schematic instances on an accepted trial. Detailed route reports also list proposed matches after fallback. |
| `restored_poses` | Layouts only. The number of footprints moved back to their previous positions on the returned board. |
| `keepout_skipped_nets` | Current net names withheld from reuse because their previous copper would encounter an explicit current copper keepout. Ordinary routing handles these nets. |
| `withheld_nets` | Layouts continuing a previous board, accepted only. Current net names whose previous copper KiCad found in conflict with the current board before anything was routed (a part moved onto a track). They were routed anew. |
| `unconnected`, `previous_unconnected` | Layouts continuing a previous board. KiCad's unconnected items on the trial's board and, where it left any, on the previous board. |
| `added_unconnected` | Layouts continuing a previous board that was not complete. The nets with more unconnected items than on the previous board, each `[before, now]`: nets the change touched, routed anew and left open. Every net that kept its copper has at most as many as before. |
| `incremental` | Layouts only. What the layout continuing the previous board did with the parts: `status` (`accepted`, `fallback`: laid out from nothing, with `reason`; `skipped`: no part could keep its pose), `kept_poses`, `moved_to_previous`, `held_by_request`, `replaced[]` (each `part` placed anew with `why`) and the attempt's `work_seconds`. |
| `baseline_schematic_parity_by_type` | KiCad schematic parity findings on the current input that prevented the reuse trial from starting, counted by type. |
| `new_findings` | Counts by KiCad finding type when the reuse comparison found new violations on the rejected candidate. |
| `new_finding_examples` | Up to six of those findings, favoring different types. Each shows the native severity and description, a named rule when available, and up to three items with their native descriptions, net names, and anchors where available. |

The examples describe the rejected trial. An item's `anchor_mm` is
the position KiCad reported for it, such as a track endpoint. The
conflict can occur elsewhere along that item. Long descriptions may be
shortened. The top-level findings and verdict describe the returned board.
For trial eligibility, provenance and work, read `board-router.json`
in the route output or `result/board-router.json` in the layout output.
