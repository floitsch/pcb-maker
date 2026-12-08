# Change requests: continue a previous board

Answers: how `--reuse-routes` continues a finished board after a change (which poses and which copper are kept, which board is returned, when the board is laid out from nothing instead or as well, what `reuse-attempt/` holds), and what `route_reuse` in the verdict and the reports says about it.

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

`changed-project` is either the project the previous layout was made from
(an import's output, with the change made in its schematic or its
`constraints.json`) or a copy of `previous-layout/result/` with the change
made there. Both continue the same board: the previous board is the state
the request starts from, and the request changes what it names.

- **Outline.** Where the constraints give no outline (an import's starter
  has `"outline": {}`: sized from the parts; or no `outline` entry and a
  board without one), the outline is the previous board's, as drawn there,
  and nothing sizes it again. The log says `layout: reuse: the outline is
  the previous board's, W x H mm`. An `outline` entry with `width` and
  `height` that are the previous outline's size, and no `x`/`y`, keeps
  the previous outline's corner (`... (the constraints give its size, so
  it stays where it is)`): the outline does not move under the kept parts
  and copper. An `outline` entry with another size, with `x`/`y`, a
  polygon, pieces, `area_factor`, `aspect`, `shrink` or cutouts is the
  request's, and so is the outline a project's board has when the
  constraints have no entry. A layout from nothing of the same request
  (below) keeps the previous outline in the same two cases and does not
  size it again (`layout: reuse: the layout from nothing keeps the
  previous board's outline, W x H mm`).
- **Edges.** A part on `"edge": "any"` that the previous board has stays
  at the edge it lies nearest to there (`layout: reuse: parts on any edge
  stay at the previous board's: J1 bottom, ...`); only a part the previous
  board lacks settles to an edge of the placer's choice.

- **Poses.** Every part with a counterpart on the previous board (same
  schematic instance or unique reference, same footprint and side, an
  angle the constraints still allow) keeps its previous pose, except:
  a part whose constraints that pose misses (by the one tolerance of
  [constraints.md](../constraints.md#what-comes-back): a limit missed by up
  to 0.05 mm is kept, here as in the verdict); a part that a part held by
  the request (`fixed`, `place`, locked) now collides with, or that lies
  off the board or outside its region now; and a part that carries board
  marks the input placed for another pose. Of those, a part that only
  lost its place (a held part now lies where it was, its pose is off the
  board now, its footprint changed on the same side) moves the least
  distance that makes it legal among the parts and the copper that stay,
  at the placer's tightest spacing (the level its collision was judged
  at), at its previous angle where it may still take it, within 10 mm
  (twice its longer side for a longer part); it stays where it was when
  that is legal (a footprint of the same size). A part that finds no such
  pose or whose nearest pose misses a constraint, a member of a row, and the other
  parts (a constraint missed, an angle no longer allowed, a part the
  previous board lacks) are placed anew by the placer around the kept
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
- **What moved is said.** The verdict's `next:` line `--reuse-routes moved
  N part(s), every other part is where the previous board has it: ...`
  names every part of the returned continued board that is not where the
  previous board has it, the farthest first, with the distance and why
  (`the request holds it there`, `J2 is now where it was`, `another
  footprint or side than on the previous board`, ...);
  `route_reuse.incremental.moved[]` has them all (`part`, `distance_mm`,
  `turned`, `why`). No such line: no part moved.
- **Copper.** A net none of whose pads moved keeps its previous tracks
  and vias (the eligibility rules below). A pad of a pour net whose kept
  stub ends in a via on the plane is connected and gets no second via. A net some of whose pads moved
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
  and pours such a finding also names are not blamed, and only a finding
  a verdict counts against a board withholds copper: an error that is
  not excluded and not of a type that is never counted. A warning (a
  dangling stub the previous board has, silkscreen over a via under a
  custom rule) comes back with the kept copper and is listed in
  `new_findings`). The
  router routes the nets without copper and whatever the previous board
  left open, with at most a fifth of the work that is left.
- **The route goes on while it gains.** Where KiCad still finds
  connections open, the board just routed is routed on with all its
  tracks kept (the ladder's other pour modes, finer pitches and seeds),
  each pass with a fifth of the work then left, as long as a pass leaves
  less open than before (the router's open terminals and KiCad's
  unconnected items together, as a layout's final ladder compares its
  boards). The first pass without gain ends it. The layout's repairs from KiCad's report then run on the board
  as on any layout ([repairs.md](repairs.md)).
- **What is returned.** The continued board, with what it leaves open
  named: `route_reuse.unconnected` and `previous_unconnected` give KiCad's
  totals, `added_unconnected` the nets with more unconnected items than on
  the previous board (the nets routed anew that stayed open, and a net
  that kept its copper where a pad of it moved or lost its contact; the
  log says which), and the verdict is `incomplete` while any is open.
  Open connections alone do not start a layout from nothing: it has the
  same room to route in, takes the whole budget and gives up every kept
  part and track. Of the three requests laid out both ways so far, it ended
  with more unconnected items in two (9 against 2 on a four-layer board
  with two BGAs whose previous board was complete; 52 against 41 on
  pico-ice, whose previous board had 29) and with fewer in one (36
  against 41 on pico-ice, with an earlier state of the continuation that
  now ends at 31 to 34 there). For that layout run the command without
  `--reuse-routes`. New warnings (a
  dangling stub at a connection left open, a fill island) are counted in
  `route_reuse.new_findings`; the verdict judges the board as any other.
- **Laid out both ways** where KiCad finds new *errors* on the continued
  board (they come from what was kept, and a layout from nothing would
  not have them): the board is then also laid out from nothing with the
  work that is left, and the better of the two is returned by the
  verdict's order: a complete board first, then fewer unconnected items,
  then fewer errors, and the continued board where they stand alike.
  `route_reuse.incremental.compared` has both standings. The other
  board's whole output directory stays inside the returned one:
  `reuse-attempt/` (the continued board, when the layout from nothing was
  returned) or `from-nothing/`.
- **Laid out from nothing only** where no continued board exists to
  return: schematic parity findings about footprints or nets in the input
  (below), a project without a schematic for KiCad's parity check
  (`schematic parity is unavailable for the current board`), no part that
  can keep its pose, no prior copper to offer, kept copper that came out
  of the route changed, too little budget for the route and its checks,
  a finding type copper can change at KiCad's cap of findings in the
  check of the input or of the routed trial (the first is said before
  anything is routed), or the wall guard. `route_reuse.reason` says
  which. The work that is left goes to that layout, without a second
  trial on its new placement. A refused attempt's files are in
  `<out-dir>/reuse-attempt/`. The verdict then prints, among its first
  `next:` lines, `--reuse-routes: not continued (N s of work lost, every
  part and track is new): <reason>`.

KiCad's findings that copper cannot change (`lib_footprint_issues`,
`lib_footprint_mismatch`, `text_height`, `text_thickness`) are not
compared and their cap refuses nothing, here as in the open repairs: the
checks run without the user's libraries, so a board of 199 footprints or
more has the library warnings at the cap in every report.

`route_reuse.incremental.decision` (and the log's last `layout: reuse:`
line) says in a sentence which board was returned and why.

**`reuse-attempt/` and `from-nothing/` are whole layout outputs.** Where
the attempt was routed, `reuse-attempt/reuse/trial/` is a complete KiCad
project (board, schematic, rules, libraries) with the continued board:
`route-kicad-board <out-dir>/reuse-attempt/reuse/trial board-id next auto`
routes on it with its tracks kept, and `repair-kicad-opens` or
`drc-kicad-board` take it as they take any project. The same holds for
`reuse/input/` (the placement with only the kept copper) and for
`result/` of a returned board.

**Schematic parity blocks a continued board, and is said first.** The
layout asks KiCad for the input's schematic parity before it places
anything. Findings that say the board's footprints, pads or nets differ
from the schematic (every type but `footprint_symbol_field_mismatch`)
block the continuation: the log says `layout: reuse: blocked before the
run:` with the types and the fix, and the board is laid out from nothing.
Every verdict of a layout or route whose board has such findings carries
the action `schematic parity findings block --reuse-routes (...)` among
its first `next:` lines, also when the run had no previous board: a board
that will not be continued says so when it is made, not when the change
request comes. The fix for `footprint_symbol_mismatch` is to give the
Footprint field of the symbol KiCad names the footprint the board has,
in every unit of a multi-unit symbol; for the other types, correct the
schematic or update the board from it. `pcb-maker drc-kicad-board` lists
the findings under `schematic_parity`.

The log says each decision when it is made, on lines starting
`layout: reuse:`: how many parts keep their poses and which are placed
anew and why, the nets offered, the nets KiCad withheld, the unconnected
counts, each further route pass with what it left, and `accepted` or
`fallback` with the reason. `board-layout.json`
has the same under `route_reuse_placement.incremental` (`status`,
`decision`, `compared`, `kept_poses`, `moved_to_previous`,
`held_by_request`, `replaced[]` with `part`, `why` and, for a part moved
to the nearest free place, `moved_mm`, `outline` and `edges` where the
previous board gave them, `moved[]`, `work_seconds`),
and the verdict under `route_reuse.incremental`.

A layout from nothing that takes the previous poses all at once (no part
could keep its pose one by one, so no continuation was planned) judges
them with the spacing and halos its new placement was made with. A
previous board placed with smaller halos fails that wholesale; the log
then says how many parts are too close at that spacing and how many
also at the placer's tightest (`the previous poses are not taken
together (...)`), and the trial keeps only the copper between pads the
new placement left in place.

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
board. Reused vias use the current routing dimensions. A reused track
has the net's class width or its supply width, or any width the previous
board has it at (a neck at a fine-pitch pad, a supply narrowed back, a
pair's width) while the request leaves the width rules as the previous
board's project has them: `net_settings` and
`board.design_settings.rules` of the two `.kicad_pro` files and the
`.kicad_dru` files are the same, the router config adds no `net_classes`,
and the width is not under the narrowest track the request allows.
Otherwise a net with another width is not offered
(`incompatible_track_width` in the log's `not offered:` and in the route
report's `route_reuse.skipped_nets`) and is routed anew. The log's `not
offered:` gives per reason the count, the first four nets (`and N more`;
all of them in `route_reuse.skipped_net_names`) and the one thing the
request can do: `incompatible_track_width 102 (/A, /B, /C, /D and 98
more): a track's width is not the net's class or supply width now; to
keep these, leave the width rules as the previous board's project has
them ...`.
An older protected-escape segment can qualify at its historical neck
width when its generated UUID matches its exact geometry, net and
originating pad. This compatibility check requires matching pad
contacts, the same board setup and native project rule files, and
the project's Default width settings. An explicit class or custom width
rule keeps its own dimensions. The independent native check still
decides whether the trial can be kept.
An exact replay can also keep the previous board's copper item order
and UUIDs when all donor tracks qualify and their IDs are unique.
Nets with an active length or skew rule use ordinary routing. A
differential pair under `diff_pairs` keeps its previous copper as a
unit, both nets or neither: when the previous run routed its pairs as
pairs too (its `board-router.json` beside the previous board says
`diff_pairs.on`), the change touches neither net (their pads and all of
their copper as they were) and the width rules are the previous
project's. Otherwise both nets are listed under `differential_pair` and
the pair is routed anew.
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
| `status` | `accepted` means the returned board contains the verified prior copper (a layout's continued board may leave connections open: `unconnected`). `skipped` means reuse ended before the trial. `fallback` means the warm candidate was set aside and ordinary routing continued. |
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
| `added_unconnected` | Layouts continuing a previous board. The nets with more unconnected items than on the previous board, each `[before, now]`: nets the change touched, routed anew and left open, and nets that kept their copper where a pad moved or lost its contact. |
| `incremental` | Layouts only. What the layout continuing the previous board did: `status` (`accepted`: the continued board is the returned one; `fallback`: the returned board was laid out from nothing, with `reason`; `skipped`: nothing was continued, because no part could keep its pose or the input's schematic parity blocks it), `decision` (which board was returned and why, in a sentence), `compared` (where the board was laid out both ways: `continued` and `from_nothing`, each `complete`, `unconnected`, `errors` by KiCad), `kept_poses`, `moved_to_previous`, `held_by_request`, `replaced[]` (each `part` that did not keep its pose with `why`; `moved_mm` where it was moved to the nearest free place instead of placed anew), `outline` (present where the previous board's outline was taken), `edges` (the parts on `"edge": "any"` and the previous board's edge they stay at), `moved[]` (on the returned continued board, every part that is not where the previous board has it: `part`, `distance_mm`, `turned`, `why`, the farthest first) and the attempt's `work_seconds`. |
| `baseline_schematic_parity_by_type` | KiCad schematic parity findings on the current input that prevented the reuse trial from starting, counted by type. |
| `new_findings` | Counts by KiCad finding type when the reuse comparison found new violations on the rejected candidate. |
| `new_finding_examples` | Up to six of those findings, favoring different types. Each shows the native severity and description, a named rule when available, and up to three items with their native descriptions, net names, and anchors where available. |

The examples describe the rejected trial. An item's `anchor_mm` is
the position KiCad reported for it, such as a track endpoint. The
conflict can occur elsewhere along that item. Long descriptions may be
shortened. The top-level findings and verdict describe the returned board.
For trial eligibility, provenance and work, read `board-router.json`
in the route output or `result/board-router.json` in the layout output.
