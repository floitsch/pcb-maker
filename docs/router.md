# The router

The router turns a placed KiCad board into a routed one. It is two crates:

- `crates/pcb-router` is the format-free core: the lattice, the negotiated
  search, the repairs, the pour model and the exact verifier. Its input is
  a `pcb_router::Board` (`board.rs`), its output a `RoutingResult` of
  branches per net. `router/` has one file per part of `impl Router`.
- `crates/pcb-kicad-route/src/board_router/` is the KiCad side: it lowers a
  `.kicad_pcb` and its project rules into a `Board`, runs the attempt
  ladder, writes the copper into the board, runs KiCad's checks and writes
  `board-router.json`.

```sh
pcb-maker route-kicad-board <source-directory> <board-id> <output-directory> [config.json|auto]
```

`route-kicad-board` is *route mode*: it routes the placement it is given.
`layout-kicad-board` places the board and routes it with the same ladder
inside a layout's work budget ([placer.md](placer.md)); where the two
differ, this document says so.

Every key of the router config, with type, default and doc comment, is in
the generated [config-reference.md](config-reference.md); environment
variables are indexed in [handover.md](handover.md). The settings an
agent sets stand at the top level; the tuning of the machinery stands in
the `tuning` group ([architecture.md](architecture.md#settings)), whose
`core` keys are the router core's fields of the same name: a cost below
such as `via_cost` is set as `{"tuning": {"via_cost": 4}}`. The project's rules
are the base of every run: a config file's key replaces the project's
value of that key, and a file setting `connection_rules` or
`default_rules` replaces the project's classes
(`project_rules::router_config_over_project`). A file asking for widths or
clearances below the project's is refused (exit 2) unless it sets
`allow_below_project_minimum`. `tuning.frame_directory` writes the board after
every negotiation iteration (`docs/images/animate.py routing` makes a GIF).

## A run in order

1. **Preparation** (`route.rs`, `route_kicad_board`). Requested net
   classes (`net_classes`), the width floor, pin swaps (`pin_swaps`,
   [pin-swap.md](pin-swap.md)), added pours (`add_pours`) and
   `existing_tracks: strip` go into a copy of the project. Differential
   pairs (`with_pairs`) and length rules (`with_lengths`) adjust the
   config. The via-in-pad plan is made once.
2. **The ladder** (`ladder.rs`, `Ladder::run`). Each attempt lowers the
   board (`lower.rs`), builds a `Router`, negotiates, repairs and polishes
   (`pcb-router`, `router/finish.rs`), writes the attempt (`attempt.rs`,
   `write_attempt`) and, where it could win, checks it with KiCad. The
   ladder keeps the best board.
3. **Finishing the kept board** (`route.rs`). Pads KiCad finds starved are
   set solid in rounds, connection-width findings get neck tracks, the
   pours are measured and `board-router.json` is written. The board lives
   in a hidden staging directory beside `<out>` until then; one rename makes it the output, so a
   killed run leaves no result.

## Lowering a KiCad board

`lower()` in `board_router/lower/` turns the parsed board, the attempt's
config and whether pours connect into a `Board`: outline, clearances, rule
classes, the neck width, obstacles, nets with terminals, planes, the
via-in-pad lists, pin-row gaps and terminal copper. A board beyond the maps
(65,533 nets or 32 copper layers, `grid::check_capacity`) or a lattice that
does not fit memory is an input error. The board is read in canonical order
(`canonical_order::parse_board`), so two saves of one board route alike.

### Project rules

`crates/pcb-kicad-route/src/project_rules.rs` and `project_rules/dru.rs` read the
`.kicad_pro` and `.kicad_dru`.

- Board-setup minimums the project omits take KiCad's defaults
  (`KICAD_MINIMUMS`), reported in `rules.kicad_defaults`. Class vias are
  floored by growing the diameter, never by shrinking the drill.
- A net takes every class assigned to it; each value comes from the
  highest-priority class that has one, else Default. Two nets keep the
  larger of their clearances.
- Custom rules are evaluated three-valued (a condition holds, fails or may
  hold). Per net the router keeps the largest value of every rule that may
  match, never below the class (`apply_custom`, `Resolved::new`), so it
  never makes a KiCad error from a rule it cannot decide; the price is
  that it may refuse room a designer opened by loosening a clearance in an
  area. Lowered: clearances, `track_width` (per layer where
  layer-qualified), `connection_width` as a width floor, via and hole
  sizes, annulus, edge (`edge_clearance_mm`), hole clearance
  (`hole_clearance_mm`), hole to hole, and a `disallow
  track` that surely holds. Rules below error severity are not lowered.
- An all-layer clearance condition made of
  `A.memberOfFootprint('J1')` or `B.memberOfFootprint('J1')` calls joined
  by OR supplies a minimum clearance at the identified pads, including
  pads without a net. Reference matching is case-sensitive and supports
  KiCad's wildcard patterns. A later all-layer rule that definitely covers
  a footprint takes precedence. Stronger local and net-class clearances
  still apply for approximate matches. A rule naming only literal references
  can replace the net-class clearance between a fixed pad and routed copper
  when every later clearance rule is known to be inapplicable to that pair
  of objects. The project minimum, explicit pad overrides and explicit
  router class settings still apply. Zone-fill clearances and spacing
  between routed items use their existing rules.
- A net-pair clearance with matching negated footprint conditions on
  both item sides exempts the identified fixed pads. Tracks and vias of
  the same nets still keep the pair clearance. A later all-layer
  footprint clearance can take precedence at its pads. More general
  footprint conditions remain visible in the custom-rule report.
  Every rule is reported in `rules.custom_rules` with a status.
- The minimum connection width floors class widths, the narrow-signal
  width and the neck width at error or warning severity
  (`min_connection_mm`; `PCB_MIN_CONNECTION_FLOOR=errors|off`).
- Where the project rates `solder_mask_bridge` an error (KiCad's default;
  `solder_mask_bridge_severity`), mask openings become keepouts of their
  net and other nets keep `solder_mask_to_copper_mm` from apertures.

### Rules beyond the classes

`pcb-router/src/rules.rs` (`NetRules`, `ClassRules`) carries what a class
cannot: per-net width floors, per-layer widths, clearances per pair of net
groups, item kind (track, via, pad, plated pad) and layer, and same-net
hole to hole. `Router::with_neck_classes` splits the classes by these rules
and adds a neck class for every class wider than the board's neck width.
`Config::net_rules` of `None` routes as if the module did not exist. A rule
on `isPlated()` items does not wall SMD pads (`rules::PLATED`).

### Board edges, texts and copper of no net

Unplated slots count as board edge; Margin-layer graphics are keepouts at
the edge clearance. Copper of no net keeps the larger of its neighbour's
and the Default class's clearance (`no_net_clearance`). Dimensions, text
boxes, cached TrueType texts and knockout plates are lowered by their drawn
shapes (`board_router/geometry.rs`). Padstacks give per-layer copper; a
plated through-hole pad is copper on every layer. Net-tie pads stay
terminals of their own nets and the bridge is copper of no net carved
around them (`carve_net_tie`).

### Pad copper

`copper_geometry::lower_pad` (`pcb-kicad-file`) gives each pad's copper in
board coordinates, turned by the pad's absolute angle and shifted by its
drill offset: a rectangle, a circle, an oval as a capsule, a rounded
rectangle with its arcs and its chamfered corners (`roundrect_pad`), a
trapezoid as its four corners. A custom pad is its anchor and every
primitive (polygons, with arcs flattened; lines, arcs, rectangles and
circles with their stroke widths), exact shapes in one obstacle, never
a bounding box; the pad editor's number box (`gr_bbox`) is no copper. Whether a
primitive is filled is the file's `fill` form, and without one KiCad's rule
for old files (`primitive_filled`): a polygon is filled, a rectangle or a
circle when its stroke has no width. A library footprint last saved by
KiCad 5 has no `fill` forms, and until 2026-12-09 its polygons were read
as no copper: smartknob's SK6812 LEDs (a 1 x 0.55 mm anchor and a
0.55 x 1.2 mm polygon per end pad) got tracks of other nets across them,
8 shorts and 8 mask bridges in a layout that the fab gate refused. Of the
109 task boards and the 7 trial boards, 58 have custom pads (711
footprints, 2958 pads) and only smartknob had such primitives. An anchor
drawn as a circle is taken as the rectangle of the pad's size, which
holds it (27 of those boards, 1288 pads). A track connects to a custom pad
at its anchor (`Terminal::contact`); the primitives are the pad's copper
for every other net's clearance. The pad's own clearance, or its
footprint's, replaces the class's (`local_clearance::pad_clearance`), and
its `zone_connect`, or its footprint's, decides how a pour joins it. The
placer takes a custom pad's box from the primitives' points whatever
their fill (`footprint_bodies::custom_pad_points`).

### KiCad's connectivity

Terminals are the items KiCad counts, so the router's unconnected count
agrees with KiCad's: same-number pads that overlap on a shared layer are one
terminal, footprint jumpers are one terminal, a net-carrying copper graphic
is a terminal unless it lies on a terminal of its net. The board's own
tracks and vias (`existing_tracks`, default `keep`) are fixed copper of
their net, and the pads a piece of them joins merge into one terminal
(`board_router/kept.rs`); new routes join such a group at its first pad.
On a net whose pour connects its pads, a pad reaches the whole kept piece
it is on (`Board::terminal_copper`): a kept stub that ends in a via on the
plane has the pad on the plane, and no second via is dropped beside it.

### Hole clearance

Other nets' tracks and vias keep `hole_clearance` from every via drill and
plated pad drill, which binds where rings are thin. The router reads
positive kept-via drill diameters from the PCB and checks their physical
layer span. A track can still join its own via. Where the project rates
hole to hole an error,
a new via also keeps the drill spacing from its own net's holes.

### Vias in pads

No via goes into an SMD pad except the exposed pad (the largest SMD pad, at
least twice any other, inside the box of three other pads): an open hole
wicks the solder and KiCad does not flag it. The lowering lists the SMD
pads in `Board::no_via_pads` and every via asks `via_allowed`, so the rule
holds in every phase. A touch electrode may hold its net's vias inside its
mask opening. `via_in_pad: true` drops the list (for filled, capped vias).

`via_in_pad: false` lists every SMD pad, the exposed pad (whole or in
pieces) and the electrode too: for a board reflowed with open vias. The
rule is the listed pads' own (another net's via keeps its clearance beyond
the copper, the pad's net's may touch it from outside), so a via may stand
between the pieces of a split pad where it fits. The pad is then connected
like any pad, by tracks and the pour on its layer; nothing replaces its
thermal vias. The local repairs and the passes over a routed board lower it
with `plan_no_pad_vias` (no new via planned into a pad), which leaves the
setting itself readable. The two searches off the lattice (`Pocket`: the
plane escape and the plane landing) ask the list themselves. The report
says `vias_in_pads.forbidden` with the exposed pads; a repair command and
the design review of the result read it there
(`native_report::keeps_vias_out_of_pads`; a repair, which drops
board-router.json, keeps it in run-settings.json). An exposed pad left open
under it is named in the verdict's reason.
(experiments/via-in-pad-false.md)

### Vias in BGA pads

`board_router/via_in_pad.rs` (`plan`) puts vias into enclosed pads of
admitted footprints. A footprint is admitted when the designer's board (or
the `--reference` board) has vias in its SMD pads (`designer_entries`),
when the config lists it (`via_in_pad: ["U106"]`), or with `true`. A pad
gets a via when a fine flood finds no track or class via that leaves it;
the via takes the designer's size in that footprint, else the largest that
keeps every clearance, and is written capped and filled. Reported in
`vias_in_pads`. The designer's vias are read as the designer's statement
about the fab: MIDAS-MK1.1 went 5 to 0 unconnected and nothing else moved.

The enclosure flood indexes the edges of a pad polygon with at least 256
vertices. Each raster cell still uses the same track and via distance
comparisons. The index limits those queries to nearby edges and is built
locally for the pad being stamped.

### Nets split by sub-board

On a panel, same-named nets of different boards share no copper.
`outline_pieces.rs` (`Pieces`; `sub_boards.rs` holds the placer's half)
finds the outline's pieces (mouse-bite rows and V-cuts cut it, and so do
necks under 2 mm where the parts on their two sides are copies of one
board: more than half of the smaller side's parts repeat a reference
of the other side, which KiCad's annotation makes only for copies; with
a side without parts, where most of the board's parts are copies. A
neck with different parts on its sides, such as RS485M's between its
LEGO holes, is a waist of one board: it cuts nothing, the verdict lists
it in `outline_waists` and says how to mark a tab if it is one), and
`split_router_nets` gives each piece
its own net unless a terminal or pour joins two pieces; `excuse_across`
moves KiCad's cross-piece items to `unconnected_across_sub_boards`. A
panel's cells the placement found on one outline (repeated references)
split the same way, and there an item end's cell is that of the pads its
copper joins, not the box it lies in: a cell's tracks may run through
another cell's box.
Setting `tuning.sub_board_nets` (on).

## The lattice

`Grid::choose` (`pcb-router/src/grid/mod.rs`; the static maps are built in `grid/build.rs`) picks a pitch and phase per axis
from `pitches` (0.127, 0.125, 0.1 mm; setting `tuning.pitches`). Pad
centres vote (only pads narrower than 0.35 mm, when there are any), and so
do tight channels: gaps between fenced-in pads that the narrowest track
fits with less than half a pitch to spare. All channels together weigh
twice all pads, because one missed channel walls in a BGA's inner balls
(ngdevkit's 0.75 mm BGA leaves 0.01 mm of slack: 0.125 mm reaches its
balls, 0.1 mm does not). Moves are the eight directions on a layer and a
via between any two layers.

**Static maps** (`StaticMaps::build_with_rules`, one set per rule class,
shared by routers of the same inputs: `share_static_maps`). Per layer and
node: free, blocked, or the one net allowed. Nodes near an obstacle get
exact per-edge checks instead of a blanket margin.

**Occupancy.** A routed net stamps, for each class that queries it, the
zone where another net's centreline or via may not be. The radii are exact
and a disc covers the cells strictly closer, so two tracks at exactly their
clearance are legal, as in KiCad (0.4 mm pitch, 0.2 mm tracks and
clearance). Every node also stamps the start cells of the diagonal steps
that would pass it too closely; the two stamps together are exact, and only
parallel diagonals stay quantised (to pitch/√2). Stamps are
reference-counted per net, so rip-up is an exact decrement. A net's search
ignores its own stamps (`mask_own`).

### Lattice lines at pin rows

An exact-fit 0.4 mm row (0.2 mm tracks and clearance) can only be left
along a line through the pad centres. `crates/pcb-router/src/pin_lines.rs`
lists the exit lines a straight track of each row pad's class can take and
those the regular lattice misses (`missed_exit_pads`). `warp` places them
per axis: a part whose exits share a phase gets that phase over its rows
plus 1 mm (a band, which the narrow pads in it must vote for), other exits
get a line added or a regular line moved onto them. The lattice then holds
per-axis coordinate tables (`Grid::warp`); a step costs the regular step
whatever its length, so the heuristics stay admissible. Bands beat single
lines because a single line makes the whole column irregular (RP2040_base:
21 open with single lines, 5 with bands).

The router's `pin_lines` is off by default; the KiCad key `pin_lines`
(true: every attempt, false: never, unset: the ladder decides) sets it. Lines for every attempt are not the default
because any lattice change moves routes by chance on boards near their
limit (+3 −2 strict on the designer tier); the ladder takes them where open
pads sit at missed rows ("The rows decided at the probes").
`PCB_ROUTER_PIN_LINES_PROBE` prints what the pins ask for.

### Fine-pitch escapes

A pad gets the legal nodes well inside its contact (`router/prepare.rs`). A
pad too narrow for any gets escape nodes (`escape_nodes`,
`router/escapes.rs`): up to 12 legal nodes within 2 mm, each reached by a
straight or bent stub from the pad centre, checked exactly
(`stub_is_clear`), at the track width else the neck width. With
`exact_escape_stubs` (on) a stub along a lattice
line stamps as lattice nodes and others stamp their measured footprint;
straight stubs are preferred. Discs grown by the snapping error made
adjacent 0.4 mm stubs conflict for ever: exact stubs took hid-remapper 33
to 0 unconnected and the expansion tier 589 to 557.

### Corridors of pocketed pads

When a pad's escape nodes lie in a pocket the lattice closes,
`Router::corridor_escape` (`router/corridors.rs`) searches a 5 µm raster for
a path the track keeps its clearances on (margins 10 down to 0.5 µm) to a
legal node outside the pocket, and keeps it as a polyline escape stub.
`corridor_escapes` (on; `PCB_ROUTER_CORRIDOR_ESCAPES`). A two-dimensional
pocket (OpenFC's U10.5) cannot be opened by a phase per axis; on 15 OpenFC
placements the stubs took 9 to 13 strict passes, every tier identical.
`PCB_ROUTER_CORRIDOR_CENSUS` prints one line per escape pad. A custom pad
whose anchor centre is not clear starts its stubs from up to four clear
points of its contact (`contact_starts`; Hub 12 to 4 open).

**What walls a pad.** A pad no path reaches is a *dead pad*.
`Router::dead_pad_wall` names, per layer, the nearest item at the contact's
best point, or what blocks stubs from there; it changes no route and is
written as `diagnostics.dead_pads[].wall`, with `access`, the most open of
the pad's layers (`DeadPadAccess`): `no_legal_access` (no point of the pad
keeps the clearances for the net's narrowest track), `off_lattice` (no
node within 2 mm: the pad lies off the routed area), `no_lattice_node` (a
track end fits, no node within the escape's 2 mm admits the class's
width), `stubs_blocked`, `start_blocked` (a stub from the best point is
free, not from where the router starts: a plain pad's centre,
`escape_starts`) and `escape_not_kept`. Only the first two are walls by
the router's rules.

**Where a static wall is.** `no_path_static` is recorded on the terminals
a board-wide search from the net's tree did not reach, which are not the
walled ones when the tree started at the walled pad. When the result is
made, `Router::static_walls` (`router/open.rs`) looks for the wall at a
pad, for the nets that end open with such a terminal: the terminal's own
pocket on the lattice (`pocket`, within 1 mm of the pad), else the
pockets of the tree's terminals when each is closed
(`Router::static_wall`, `router/corridors.rs`). The open terminal then
names those pads (`nets[].open[].walled`). The corridor's 5 µm raster
search runs for them as a test only: where the net's track keeps its
clearances to the pocket window's edge or to a node with an open pocket,
the rules leave a way out and the reason is `no_lattice_exit` (the
lattice's wall); else the obstacles that bound the raster region are the
wall (`blocked_by`), and `wall` tells the input's (`input`) from vias the
router planned before it routed (`router`: a fan-out's stub, via and
hole, a via in a pad; `board_router/result.rs`, `router_planned`). No
stub is kept, nothing is searched again, and its counts are not the
run's work: routes and work units are the same with and without it.

**A pad walled by its own footprint's copper.** To KiCad 10 a copper
graphic of a footprint that is not a net tie is copper of no net, also
where it touches or covers a pad of that footprint: it never conducts
(two pads joined only by it stay unconnected), the pad it touches has a
clearance finding against it from the start (the footprint's own), and any
track or via that touches it is a `shorting_items` or a `clearance` at
0 mm (kicad-cli on hand-made boards; `board_router/lower/own_copper.rs`
has the rule in full). An inverted-F antenna's feed inside its polygon
(osprey, WLED_Matrix, Batch_1, nrf24_remote) or a microphone's ground pads
on its ring (reCamera's MIC1) therefore cannot be connected without a
finding, and the designers' boards carry it. The lowering keeps the
graphic copper of no net and gives a pad it walls (no point of the pad
keeps a track's clearance from it, on every copper layer of the pad) up
to four straight exits from the pad's centre through it
(`own_copper_exits`): corridors of the pad's net wide enough for its
class's track, fenced so that the track crosses along the axis, the
graphic and the footprint's own mask opening over it cut back around
them, every via kept off the whole graphic, the net's pours kept out of
the corridors. A graphic over pads of two nets gives each walled pad exits
of its own net, never one near the other net's pad, and stays no net's
between them. Pads with a free point change nothing, nor does a pad
another item's copper of its net already joins: another part's pad (the
keyboard's C10.2 over its antenna's feed) or a board graphic of its net
(Batch_1's feed and ground rectangles on its antenna's pads, at the
designer's placement: wired anyway, the redundant crossings and corridors
cost it 0 to 3 connections over four router seeds). `walled_pad_exits: false` leaves walled pads unwired
(dead pads, as before 2026-11-11).

**A pad walled by another pad of its footprint.** Two pads of one
footprint and of two nets whose copper touches are joined by the footprint
itself: a net tie's pads, a Kelvin sense resistor's sense pads (cynthion's
`R_0603_1608Metric_Current_Sense`: 0.15 mm strips inside the solder pads,
`net_tie_pad_groups "1, 2" "3, 4"`). Where the inner pad has no point that
keeps its track's clearance from the outer one, it gets the same exits:
straight corridors from its centre across the outer pad, fenced so that
its track crosses along the axis. The outer pad's copper is cut back by
the corridors in the model only: it stays that pad's terminal, its own net
passes the fence, no copper of the inner pad's net is laid in the
corridors, and every via keeps out of them. Declared a net tie or not
makes no difference to the lowering; it does to KiCad (undeclared, the two
pads are a `shorting_items` from the start and so is every track that
crosses). kicad-cli 10.0.8 reports the crossing track of a declared tie
against a rounded-rectangle outer pad as `shorting_items` at random, from
run to run on one file, and never against a rectangular one
(docs/experiments/net-ties.md); the verdict sets those findings apart with
the walled pads' (`graphics` of kind `pad <number>`, `tie_declared`). The
via-in-pad plan does not count such a pad as closed. Touching pads that
each keep a free point (a bridged solder jumper) change nothing.

What KiCad then reports there is the footprint's, not the route's: the
verdict lowers the written board again without its routed copper
(`walled_pads_of`), takes each walled pad's corridors and the written
tracks and vias of its net in them, and sets apart exactly the findings
between such a graphic (by uuid) and such a crossing (by uuid); any other
contact with the graphic stays the run's. They are listed in
`verdict.walled_pads` with the pad, its net and the graphic, on stdout's
`walled pad: ...` lines, and in a next action that offers to accept them
or to rework the footprint: a net tie of the pads the graphic touches
(`net_tie_pad_groups`), or the graphic as a custom pad's primitive where
it touches one pad (KiCad 10 accepts both cleanly; a net tie
group of one pad does not). run.py's strict rule (rule 5) takes such a
finding as the designer's when the designer's board pairs the graphic
with a pad of the track's net, or with another pad of that footprint while
the run's verdict lists the track's pad as wired through it; an excluded
pairing in the designer's project counts too (nrf24_remote). Route reuse
(`--reuse-routes`) admits copper only when the seeded trial adds no KiCad
finding, so a board whose walled pads are wired keeps none of its copper
by reuse and is routed afresh. The open repairs lower the routed board: a
walled pad its route reached is joined by that track and gets no second
corridor, one still open gets its corridors, and a repair track in one is
set apart like any crossing; the same-footprint pad bridge never crosses the graphic (its
own clearance check against the graphic's copper, and its native check,
which refuses any new finding).

## The negotiated search

### Costs

`Router::search` (`router/search/`) is an A* over (layer, node). A trace
step costs the pitch times the layer's direction cost (even layers prefer
horizontal, odd vertical; across costs `against_direction`, 1.6) times (1 +
history) and (1 + present price × occupancy). On top come
`thermal_guard_cost` (10) on another net's spoke corridors, `plane_cut_cost`
(3) on another net's pour (impassable on an exclusive plane) and
`layer_preference_cost` (10) off a net's preferred layers; plus
`pin_row_cost` (2 mm) in another net's pin-row gap and `bend_cost` (0.1 mm
per 45°; setting `tuning.bend_cost`). A via costs `via_cost` (8) with the same factors
(of the plane cut only the outer layers': its hole does not cut an inner plane, [supply-planes](experiments/supply-planes.md)), `plane_via_cost`
(2) toward a pour. The heuristic is an octile bound aware of layer
directions for up to 12 targets and an exact distance transform for larger
trees. In *hard* mode (the repairs) any occupied cell is a wall.

### Pin-row cost

`footprint_pin_row_gaps` (lower.rs) marks the gaps between adjacent SMD
pads of a part. A step into a gap by another net costs `pin_row_cost`
(2 mm; `tuning.pin_row_cost`; 0 builds no marks).
Gaps up to 1.5 mm are charged everywhere, gaps from 1.5 to 2.6 mm only in
the clean-up and the bend round. At 2 mm the expansion tier went 625 to 592
unconnected; at 3 mm a gap costs more than a thermal guard and starved
thermals appear.

### Two-level search

Every search in the negotiation and the hard repair first plans on a graph
of (layer, tile) nodes, each tile 16×16 lattice nodes
(`Router::plan_corridor`, `router/planner.rs`): a tile costs more as it
fills, with its history and under another net's pour. The A* then searches
the planned tiles grown by 1 + reroutes/6 tiles (at most 10, retried once
three wider), then the window (the terminals' box grown with the
iteration), then the whole board (`route_net.rs`). Setting `corridors`
(router, on). Widening every six reroutes rather than three saved 10 % CPU
and took SNSP-CPU-01 171 to 98 unconnected; a fixed cap left it
unconverged. Window and board fallbacks are 0.5 to 10 % of the work, so
wider searches are not the bottleneck. The verdict's `corridors` counts the
searches per mode (`pcb_router::search_counts`).

### Pads no path reaches

A board-wide search that fails proves its open terminals unreachable for
the rest of the negotiation (only fixed things stop it), and they are left
out of the net's later searches. `apart_trees` (on) joins them among
themselves, so KiCad finds
one unconnected item instead of one per pad. Without the rule one miss
froze a net: SNSP-CPU-01 went 178 to 5 KiCad unconnected with it.

### The negotiation

`negotiate_from` (`router/negotiate.rs`). Pour nets route first, then nets
of up to eight terminals, then by window span; a seed jitters the order and
the history. Before negotiating, the driver fixes escape stubs and, where
the rung asks, the plane skeleton and plane stubs. Each iteration splits
the pending nets (all, then the conflicted ones) into batches of up to 64
whose windows do not overlap, rips up their conflicted branches, routes
them in parallel and stamps them; batches depend only on windows and merge
in order, so routes do not depend on the thread count. A net in conflict
for eight iterations running is ripped up whole, because its kept branches
may box the other net in. Fixed branches are never ripped up.

Each conflict adds `history_increment` (0.3) to its node and tile. The price
of sharing starts at `present_factor` 0.5 and grows by 1.5 an iteration to
`present_cap` 1e4. From iteration 2, pour pads the signals cut off are
routed to their pour's main piece (`pour_islands`, on). The negotiation
stops conflict-free; stalled (25 iterations without a new low of
conflicted nets, or 12 at the price cap: Sisu spent 54 % of its expansions
after stalling); at its work limit, deadline or wall guard; hopeless
(`abandon_hopeless`: over a quarter of the nets blocked with no path); or
at 80 iterations. `Router::probe(seconds)` negotiates under a work limit
and keeps its state; `resume` continues at the probe's history and price.

## Repairs

`Router::finish` (`router/finish.rs`) runs, in order: the hard repair, the
trouble-makers' repair, the clean-up, the length repair, the via
reduction, the bend round, the thermal spoke repairs, straightening,
compaction, stitching per pour net and manual spokes. A layout's move
trials skip the trouble repair and the polishing.

### The hard repair

`resolve_remaining` (`router/resolve.rs`) runs after every negotiation. A
net in conflict loses only its conflicted branches; an incomplete net
without conflicts keeps its tree. Pair links go first. Each net is then
routed hard within max(negotiation work, 60 s), and `force_connect` routes
a net through what is in its way and reroutes the nets it hit, kept only if
all end complete. Ripping nets up whole was worse: searched again from one
pad among copper that no longer gives way, MegaDrive left 19 signal nets
with no copper.

### The trouble-makers' repair

`Router::repair_trouble` (`router/trouble.rs`; `trouble_repair`, on).
Each net still open, most open terminals first, is
routed through other copper at a price of 20; the nets it overlaps lose the
crossed branches and are routed again hard, their corridors first. The
exchange is kept when the open terminals of all of them drop, or tie with
fewer nets open; refused when it displaces more than max(12, 2 × open
terminals) nets or meets a pour net or fixed copper; undone as soon as it
can no longer pass. Up to three rounds within max(half the negotiation's
work, 30 s). It is skipped in move trials
because OpenFC then fit 5 trials instead of 11 and ended at 12 unconnected
instead of 2.

### The crossing census

`PCB_ROUTER_TROUBLE_WHY` prints every exchange's verdict and, when signal
nets stay open, the crossing census (`router/dive.rs`, no work charged):
every open pad of a fine-pitch row (`Router::fanout_plan` in
`router/fanout.rs` lists dense pads and their straight ways out), what
closes each way, and whether a row neighbour's target crosses its own. Both
modules are diagnostics; the steps they fed lost ("Tried and rejected").

### Clean-up and via reduction

`clean_up` (`router/cleanup.rs`) reroutes each complete net alone at a
geometric cost (no axis preference, no history, `cleanup_via_cost` 25, an
exact search), kept only if strictly cheaper and no pour pad is stranded
(`pour_aware_polish`); `cleanup_passes` 4.

`reduce_vias` (`router/vias.rs`) runs on a complete board: up to three
rounds renegotiate the nets with vias at a via cost doubled each round, kept
only if nothing opens, vias drop and no pour pad strands. A via comes out
only here, because renegotiation lets neighbours move.

### The bend round

`reduce_bends` (`router/bends.rs`; `bend_round`, on). On a complete
board each signal net with a jog
(two bends returning within 2 mm) or staircase (three or more) is rerouted
alone by the clean-up's search at `bend_round_cost` (1.0 mm per 45°), kept
if still complete with no extra via, at most 1 % longer, no extra staircase
or pin-row crossing, and fewer jogs plus staircases; growth of pour islands
or starved pads is traced by halving and undone. Budget 5 % of the route's
work. Renegotiating at a raised bend cost always failed (CyberKeeb vias 134
to 239); alone, the round took the designer tier's jogs from 2.59 to 2.27
times the designer's.

### Straightening

`straighten` (`router/straighten.rs`; on). The
search keeps no arrival direction and closes a node at first arrival, so
among equal shortest paths it often keeps zigzags, and the clean-up keeps
only strictly shorter reroutes. Straightening tries the two shortest
octilinear paths over spans of up to 8 corners and 15 mm of each one-layer
run and keeps the one with fewer bends, then fewer stair-steps. Every step
must be free by the hard search's rules and may not enter more guards,
spoke corridors, pin-row gaps or pour than before.

### Pin-row gaps and compaction in the clean-up

Gaps from 1.5 to 2.6 mm are charged in the clean-up and the bend round
only: in the negotiation they cost 46 unconnected on the expansion tier, in
the via reduction's clean-up 14 vias on CyberKeeb; in the clean-up alone
they took crossings 64 to 57 on 23 complete boards. `compact`
(`router/compact.rs`) runs inside the straightening's branch (so
`straighten` off turns it off too): the middle segment of a Z
slides toward other copper with length, bends and ends unchanged, kept
where it hugs other copper more. It raised bundling on 18 of 26 boards.

## Copper pours

A zone covering at least a tenth of the board is a *pour* (`POUR_SHARE`,
`board_router/geometry.rs`). The KiCad key `pours` (`auto`, `connect`,
`tracks`) and the ladder's rungs decide whether pour nets connect through
their pours or route as tracks. Connected, a pad inside its pour joins it;
a pour-net pad off its pour gets a stub and a via to the nearest free pour
node. `PourMap::build` (`pcb-router/src/pour.rs`) labels the pieces where
the pour's brush fits; `router/pour_analysis/` names the main piece.
Other nets' tracks pay `plane_cut_cost` on a pour, scaled by the layer's coverage
relative to the least covered layer; their vias pay it for the pours of the two outer layers
only (`via_cut`; until 2026-12-04 a via paid the product over all the pours it pierced, nine
times its cost through two planes, and the connect rungs of a six-layer board lost their
probes to `pours=tracks`; free on every layer, the two-layer boards of the expansion tier
lost two passes to vias among the signal tracks). An *exclusive* rung (`exclusive_planes`) keeps one
inner plane (two from six layers) free of other nets' tracks. `add_pours` adds
zones (`pour_plan.rs`; entries name `net` and `layers`). Without it and without a pour
on the board, `planned_pours` plans the board's pours (`automatic_planes`): on two
layers the ground of the most pads on both (52 of 58 designers' two-layer boards have a
ground pour, [power-copper](experiments/power-copper.md)); on a multilayer board its
planes and no outer pour (41 of 55 designers' boards have one, but with it the trial's
bitaxe lost a connection that it keeps without): the ground of the most pads on the
first inner layer, the supply of the most pads
(`supply_widths::supply`: a rail's name or a power-input pin) on the last, and on that
layer a pad region of priority 1 for each further supply of `SPLIT_PADS` (8) pads whose
box, or whose largest cluster's (`SPLIT_LINK_MM` 4), holds no pad of the supplies
planned before it, meets none of their regions and covers at most a third of the board
(`split_region`). Zones of several nets on one layer are within the pour model: the
lowering cuts a higher-priority zone out of the plane (`lower/planes.rs`). Set
`thermal_bridge_width_mm` per generated pour to set its thermal relief
spoke width. The default is 0.30 mm and the minimum is the generated
zone's minimum width of 0.25 mm.
`plane: true` keeps every net's tracks off the layer and `keep_whole`
keeps other nets out of named parts or boxes. After the
repairs, `stitch_pours` (`router/stitch.rs`) joins island pieces holding
pads to the main piece by vias.

Set `region` on an `add_pours` entry to bound the generated zone to named
pad centres on the current placement. For example, this adds a zone on
In2.Cu around three pads of `rail` with a 2 mm margin.

```json
{
  "add_pours": [{
    "net": "rail",
    "layers": ["In2.Cu"],
    "region": {"pads": ["J1:1", "J1:2", "U1:5"], "margin_mm": 2}
  }]
}
```

Pads must belong to uniquely named footprints and to the requested net.
Where one logical pad number names several physical pads, the box includes
each centre. The router recomputes its generated outline when an anchor
moves. Bounded pours use `plane: false` and are written with priority 1, above a
whole-board zone of another net on their layer. Distinct anchor sets can add
separate regions on the same net and layer, alongside existing authored
zones. The native checks after fill still verify that the copper connects
the terminals.

### Thermal spokes as KiCad counts them

`Router::kicad_spokes` (`router/spokes/`; `kicad_spokes`, on) reproduces
KiCad 10's zone filler and starved-thermal check per pad, layer and zone. A
spoke runs from the pad centre in the pad's frame at the zone's spoke width
and counts where its end lies in fill (tested off the lattice by
`FillProbe`, `router/fill.rs`) and a brush fits from the pad's ring to it.
Spokes into an island touching nothing but this pad do not count; hatched
zones, merged pads, zone priority, reclaimed fill and island removal are
modelled. Required spokes come from the project's `min_resolved_spokes`.

Three rules of KiCad's fill that decide whether a pad joins at all:

- A pad's zone connection is its own (else its footprint's, else the
  zone's), not its label's (`zone_connection`, `pour_analysis/mod.rs`): a
  label can name pads of both kinds (split72_left's H5.1, a thermal 6 mm
  pad and eight solid ones around its hole; read as solid, the fill ran
  over the large pad and joined C2_29.2, whose spoke ends in its relief).
- In a hatched zone a via's spoke is kept, as a pad's, only where its end
  lies in the fill before spokes or inside another item's spoke
  (`cut_via_reliefs`, `manual_spokes.rs`; zone_filler.cpp's two tests): a
  dropped spoke's corridor joins nothing (capybully's SW48.3, a 0.4 mm
  solid strip whose tip pokes out of its footprint's keepout beside a GND
  via whose spoke towards it ends in the keepout). A via that another
  item's thermal ring overlaps keeps every corridor: KiCad adds the rings
  after the reliefs, and the lattice holds no rings (le_chiffre's vias
  beside their capacitors' pads).
- In the measurement, a pad merged into its terminal that is solid by its
  own setting joins the pieces its own copper touches, an item of each
  (`join_solid_merged_pads`; capybully's SW39.3, two overlapping strips of
  which the fill touches only the second). Not in a solid pour's routing
  model: there it lost two passes (MIDAS-MK1.1, laptop power) though the
  finished boards agree with KiCad either way.

`experiments/pour-fidelity/agreement.py` compares the model's connected
pads (`dump-pour-map`'s `<net>.terminals`) with KiCad's connectivity after
its refill, per pour-net pad, over routed boards.
The model's starved count equals KiCad's on the expansion tier, the
fingerprints and the dense boards. Repairs, all on:

- Thermal guards (`router/guards.rs`): other nets pay `thermal_guard_cost`
  on the four spoke corridors of every pad joining a pour by spokes.
- `free_thermal_spokes` and `free_lost_spokes` reroute nets crossing a
  starved pad's corridors or spokes, kept only if complete with fewer
  starved spokes.
- `add_manual_spokes` (`router/manual_spokes.rs`; `manual_spokes`) gives a
  pad the model finds short straight tracks into the main piece, kept when
  the model then counts them; a pad reaching only islands gets a via to
  the main piece. It ignores the work deadline, because starved thermals
  must be repaired however the budget went.

### Thermal vias, custom pads and necks

The *measured* model (`measured_thermals`, off while routing) adds what
the measurement of a written
board needs: thermal vias in an exposed pad use their own zone connection,
custom pads KiCad's spoke frame, and pieces joined through a neck the
lattice misses count as kept. It stays off while routing because the
routing model's caution is what the repairs rely on (exact in routing cost
the tier 7 unconnected and 2 passes). `measured_board`
(`board_router/pour_quality.rs`) measures the kept board and reports
`pour_quality` and `predicted_starved_thermals`.

### The solid step in rounds

On a checked board `solidify_starved_thermals` (`route.rs`;
`solid_starved_thermals`, on unless false) sets the pads KiCad finds starved
to a solid connection (matched by position) and checks again, up to
`SOLID_ROUNDS` (4) rounds while only starved thermals change; the best
board KiCad saw is kept. Rounds, because a solid pad changes its
neighbour's fill: k30-SBC's J1.39 and ghoul's RN3.3, then RN3.1 and RN3.2,
starve only after a round, and both boards pass with the loop. On an
unchecked board the model's starved pads are set solid. The step trades the
designer's thermal relief for a clean check.

### KiCad's connection width (necks)

KiCad's refill makes necks the model does not know (hatched thermal rings,
borders around teardrops). When the final check reports `connection_width`
errors, `repair_connection_width` (`crates/pcb-kicad-route/src/necks.rs`, via
`repair_necks`) has kicad-cli refill a copy, finds narrow passages on a
4 µm raster and lays minimum-width tracks across them, kept while necks
drop and nothing else gets worse; skipped past the deadline or without
KiCad. `pcb-maker repair-kicad-necks` runs it alone. The router's own
necks at narrow pads are the next section's.
In route mode its KiCad checks count as no work. Where a check counts as
work (a layout: its final ladder and the board it keeps), the repair makes
only the checks the work left pays for: inside the ladder its budget or
its work deadline, whichever is nearer (`Ladder::checks_left`; the log
says `ladder: ... what is left pays for N KiCad checks`), after it the
layout's work less the open repair's
reserve after it; with fewer than three it does not run and its note
says so.

For a connection-width warning at a circular SMD pad and a nearly
tangent same-net via, the repair can try one short radial track. It
requires an existing track path between the two centres. Fresh KiCad
checks must show the warning gone and all other findings unchanged in
both stored and refilled modes. If stored ratsnest witnesses change,
native connectivity must still show exactly the same components with
the added track attached to the existing branch. The check budget covers
these runs. See `necks.json.round_contact` for the native item UUIDs,
measured width and track. The repair needs complete native reports.
Use `PCB_MAKER_KICAD_USER_LIBS=1` when the project's installed footprint
libraries are needed for complete checks.

### Repairs from KiCad's report

Some repairs after routing start from KiCad's report on the routed board
rather than from the router's own model: in a layout the local open
repair (`board_layout/additive_repair.rs`, from KiCad's open
connections), the via detour (`via_detour.rs`, from a via/track short),
the generated pad-via move (`generated_pad_via.rs`, from an open next to
a generated via) and the same-hatch width repair (`unchanged_hatch.rs`,
from width errors), in route mode the open repair after the ladder
(`board_router/route_open_repair.rs`, from KiCad's open connections;
`board-router.json`'s `open_repair` says `skipped`,
`post_route_repairs_off` when it is off), and in both commands the neck
repair's round pad-to-via bridge above. They are on by default; the router setting
`tuning.post_route_repairs: false` (or `PCB_KICAD_NO_POST_ROUTE_REPAIRS`
set, where the settings do not give it) skips them and their KiCad
checks. The neck repair proper, the solid step, the fill hand-off
(`save_zone_fills`) and the verdict's retry suggestions still run.

A repair's copper is kept when KiCad's check of the board with it has
fewer missing connections and no finding more often than the check
before (`open_repair.rs`, `preserved_findings`; otherwise the trial says
`new_or_incomparable_native_findings`). A violation is compared as the
whole finding with its items. A missing connection is compared by what
it means: the finding without its items, with its net
(`open_witness::open_meanings`). KiCad names a missing connection by
any item of either piece, a zone when the item touches its fill, and
by another on the next check of the same board; a net in n pieces has
n - 1 of them whatever the names, so no net may have more than before.
Until 2026-12-10 the names counted, and the same remaining connection
under another name read as a new finding (the trial was then refused,
or kept only after two more KiCad checks of the components,
`connectivity.rs`).

When KiCad accepts an open repair's copper, in a layout as in route
mode, the result's nets, counts and totals describe the repaired board
(`route_open_repair.rs`, `account_open_repair`) and `nets[].open_repair`
says what the router had left. A net improved but not closed keeps the
router's count and `open`: KiCad's items name the two nearest objects of
two parts of a net, not the pads of each part, so they do not say which
terminals are apart afterwards; the pads they do name are in
`kicad_unconnected_pads`.

### Plane skeleton

`plane_skeleton` routes each pour net first as a fixed tree on its main
pour layer (`skeleton_bias` 6; `route_skeletons`, `router/fixed.rs`), later
trimmed where solid pour covers it. It helps two-layer boards whose pours
the signals shred and costs room elsewhere, so it runs by default only as a
rung of a two-layer ladder after a connect attempt left pour pads open.
`pour_integrity` (0, off; two layers, `router/sever.rs`) prices steps whose
cut would split a pour; it did not keep the fence's pour whole.

## The attempt ladder

`board_router/ladder.rs` holds the ladder as explicit steps on a `Ladder`;
what routes, checks and measures memory is a `LadderRunner` (`route.rs`
`KiCadRunner`, or a scripted runner in `ladder_tests.rs`). `Ladder::run`:
`probes`, then `leader_ladder` in route mode or `rungs` otherwise, then
`seed_rounds`, then `steps`.

**Rungs** (`ladder_rungs`) are (connect pours, plane skeleton, exclusive
planes, plane stubs). No pours, or `pours: tracks`: one tracks rung.
`auto` on two layers: connect, connect with skeleton, tracks. On four or
more: connect with exclusive planes, connect, connect with plane stubs
(`fixed_plane_stubs`), tracks. Skeleton and stubs rungs run only when the
plain connect attempt left pour pads open. Exclusive planes come first
because ColdFire needs them whole (13 open against 43); video needs the
room (9 against 110).

**Pitches** (`ladder_pitches`): the regular lattice, then each of
`tuning.refine_pitches_mm` (0.075, 0.05 mm). A finer pitch is skipped when the
slowest attempt's work times the squared pitch ratio exceeds
`refine_budget_seconds` or the work left, or when one router would not fit
the process's own memory limit or 0.4 of the machine's memory.

**Seeds.** A seed perturbs the net order and the history; seed 0 is the
deterministic order. A rung that leaves connections open gets an immediate
retry of `tuning.retry_seeds` (4) seeds when it fits, and up to three seed rounds
of the best rung follow. `seeds` routes every attempt that many ways, from `tuning.first_seed`.

**Ranking and KiCad's checks.** An attempt's open count is the router's
unconnected terminals plus internal violations plus KiCad's unconnected
items; the rank is (open, starved thermals), vias, length. Attempts route
without KiCad; `judge` checks the first board, every board the router
finishes and any other whose router count could beat the best checked one
(`could_win`). An unchecked board never becomes the best. The ladder stops
at the first clean board, or after `ladder_budget_seconds` (1200 s; a
layout's work left).

**The ladder in code, and its faults.** Every attempt runs isolated
(`isolate`): a panic is logged and listed in `attempts_failed`, and the
ladder goes on with its best board; the run fails only when no attempt
produced a board (exit 4). `PCB_MAKER_TEST_PANIC_ATTEMPT` makes an attempt
panic for tests. Every attempt is recorded in `attempts`; `skipped` lists
what did not run.

### The probe ladder

No fixed split of the budget suits every large multilayer board: one needs
600 s of negotiation in its first rung, another the last rungs. On a board
of at least three rungs, four layers and 120 connections (`tuning.probe_ladder`,
on, with no `tuning.negotiation_seconds` supplied), the ladder probes its
rungs for `probe_seconds` (75 s of search). Standalone routing limits the
requested search per probe to target half of `ladder_budget_seconds` across
the probes. It runs one probe first because the router can spend more than
the requested search to finish its first negotiation pass. It uses that
measurement and the work already charged to decide how many more probes
can fit. It builds static maps only for the admitted probes and reports
when another probe is estimated to exceed the remaining work. A single
compulsory pass can still take the run over budget.

The fewest unfinished nets lead, with ties going to the earlier rung.
Admitted probes run side by side as memory and the available work allow.
The leader resumes negotiation from its existing state with the remaining
budget. In route mode a board with recognised differential pairs has its
leader probed once more with the pairs planned as coupled runs ("Pairs
first"): that probe leads where it leaves fewer nets unfinished, or none.

### The leader first

In route mode on two or more rungs (`tuning.leader_first`, on) the ladder
spends its work on the leader's kind
first: a seed round of the leader, the leader on the finer pitches, then
the other rungs on the regular and finer pitches, each only if its probe
left at most twice the leader's unfinished nets (`LEADER_GATE_FACTOR`). A
layout's ladder keeps every pour mode per pitch. The kept attempt used a
median 15 % of the ladder's work while 28 % went to rungs that ended far
worse, and every extra pass came from another try of the best rung's kind:
on the designer tier 68 to 71 strict, none lost, 5 % less work.

### The rows decided at the probes

When the leader's probe leaves pads unfinished at rows the regular lattice
misses, `Ladder::lines_probe` probes its rung again with pin lines (at most
a third of what is left). The lines lead with at least 10 % fewer
unfinished nets (`LINES_PROBE_MARGIN`) and the rest of the ladder takes
them. Without the margin jetson took lines at 241 against 240 and ended at
60 open instead of 27.

**Lattice lines where the rows are open.** Without probes (two layers or
under 120 connections), `Ladder::pin_lines_from_here` decides after the
leader's run: if KiCad's open pads lie in parts with missed rows, the rest
of the ladder uses pin lines. RP2040_base went 36 to 5 open.

### A layout's rows decided by its probe's open pads

A layout decides at the race's kept placement (`race_lines_probe`,
`board_layout.rs`): when its probe left pads at missed rows, it probes again
with lines and every later route takes them. It decides by the pads, not
the count (RP2040_base counted 82 with lines against 75, yet its first
route ended at 11 against 38). On the 28 sweep boards the race can change:
13 to 14 strict, none lost. The verdict's `pin_lines` says why.

### The narrow-signal and minimum-clearance steps

When the project's narrowest predefined width is narrower than some
Default-class net, the last step reroutes the best attempt with the
Default class's signal nets at that width (`narrows_class_of`); named
classes, custom-width nets, pour nets, grounds and rails keep theirs. Where
the project rates clearance findings as warnings the step also routes at
the relaxed clearance; otherwise a minimum-clearance step may follow.
`use_narrow_signals: false` turns it off. Work is kept back for it once
the first attempt leaves connections open (a layout:
`tuning.narrow_reserve_share` 0.75 of the first attempt's work, 240 to 600 s).
Narrowing named classes narrowed impedance classes KiCad does not check
and completed no board, so it was dropped.

## Determinism and the wall clock

Every budget is *work*, not wall time, so a busy machine routes the same
way. A second of work is `expansions_per_second()` search expansions
(`REFERENCE_EXPANSIONS_PER_SECOND` 3.15e6, a 5950X core) unless an
experiment pins another rate; placement has its own rate (150e6). Results depend on the board,
config, seeds and work rates. The thread count only changes how many
routers run side by side: probes, rungs and seeds are judged and charged in
order as if run one after another, and a rung the order never reached
charges nothing. Free memory decides only how many run at once; fixed
limits gate probes and finer pitches. A debug flag only prints
(`debug_flags_change_neither_the_route_nor_its_work`).

### The machine's rates

`crates/pcb-kicad-check/src/work_rate.rs`: every run applies the reference
rates (`work_rate_source` `reference`), so a budget is the same work on
every machine and under any load. Place, route and layout runs still
measure the machine at start-up (a canned search, five rounds, the fastest
counted because other jobs' bursts halve a round; a canned placement): the
measurement is printed, predicts the wall clock (`wall_seconds`, a
layout's `predicted_wall_seconds` in `status.json`) and stretches the
wall-clock guards (`wall_stretch`, at most 4), and decides nothing else.
From 2026-10-21 to 2026-12-03 the measured rates were applied, and the
load of the first second decided how much work a budget bought.
`PCB_WORK_RATE=<exp/s>[,<placer/s>]` pins other rates over the settings
`work_rate` and `placer_work_rate` (an experiment's).

The wall clock is a safety stop: `GUARD` (8) times a route-mode phase's
work, a layout's `wall_guard` (8) times its budget, both times the
stretch; fixed caps of single steps go through `safety_cap` (4 times the
idle allowance, times the stretch). A cut by a router's deadline or guard
is noted (`note_wall_cut`: the log, the verdict's `cut`, exit 3).

### All the work charged

Route mode's ladder stays within 1.05 × its budget. It charges search,
pour analyses and fill probes, lattice builds and lowerings, each by a
fitted model in reference nanoseconds (`BUILD_*_NANOS`, `POUR_*_NANOS` in
`router.rs`), plus the pair fallback and the length reroute; it charges no
KiCad checks. A router's limits are given in search work (a share times the
search's fraction of all work); the first attempt, with no fraction known,
stops on all its work (`limits_count_all`). A layout's ladder charges
search and KiCad's checks (`check_work.rs`).

**The probes' overhead.** Routers of the same inputs share static maps, and
the ladder charges the shared part once per phase in judging order
(`hold_static_maps`), so the charge does not follow free memory. Probes
keep search-only limits: with all work counted ducktop2's leader went 1 to
7 open. From its second iteration a probe's limit binds between batches, so
a probe cannot overshoot by an iteration.

### The guards stretch for pinned rates

Wall-clock guards catch a run the work model misses: in route mode a
negotiation stops at 4 × its limit in wall time, a phase at 4 × its budget,
and a layout at `wall_guard` (2) × `total_seconds`. With a pinned rate
faster than the machine they stretch by the pinned over the measured rate,
at most 4 (`wall_stretch`), so they do not become budgets in disguise.
`deadline_seconds` sets a hard wall deadline; `PCB_ROUTER_NO_WALL_GUARD`
drops the guards, the deadline of `deadline_seconds` and the repairs'
safety stops with them. Wall-clock stops are reported in `cut` (exit 3):
the router's and the ladder's, and since 2026-12-10 those inside the
repairs (`repair`: the run's deadline read before a KiCad check, a
proof or a trial; a local search's safety stop) and around kicad-cli
(`kicad`: its timeout, a probe's or an input check's safety stop).
Until then a repair that ran into the deadline tried or accepted less
without a word: Wonkle's fifth trial was refused ("remaining layout
work does not cover two native connectivity checks") whenever the 90 s
deadline of its 30 s budget passed during the repair's seven KiCad
checks, and the board had 358, 359 or 363 unconnected items by the
load. A repair's connectivity proof, a terminal launch's check and a
detour's checks no longer share fixed 20, 60 and 40 s of wall clock
(kicad-cli's timeout bounds each check), and the standalone local
repair's search ends at 20 s of work, not of wall clock.

### Memory

A router's maps grow with nodes × layers × classes; `memory: N MB in maps`
is an upper bound and `PCB_ROUTER_MEM_PROFILE=1` prints the profile.
`MemoryLimits` (`board_router/memory.rs`) takes the tightest of RLIMIT_AS,
the cgroup, `PCB_MAKER_MEMORY_MB` or `memory_mb`, and half of MemAvailable.
A router's peak is estimated as (maps + 600 MB) × 1.25: what sits beside
the maps is roughly constant, and a ratio sized large boards three times
too big.

## Differential pairs

`board_router/diff_pairs/`. `diff_pairs` (or `PCB_ROUTER_DIFF_PAIRS`)
turns pairs on or off for the whole route; unset, route mode turns them on
where a custom rule with `diff_pair_gap` or `diff_pair_uncoupled` surely
holds for a pair (`diff_pairs_choice`), and otherwise route mode plans the
recognised pairs' coupled runs with the board where it can route the
board without them afterwards ("Pairs first" below), and a route and a
layout couple the recognised pairs after routing, keeping the board they
had unless the coupled one is no worse ("The default: a pass after the
route" below). The class's pair width
and gap never turn them on: KiCad checks the class gap only as a minimum and
most projects carry its defaults. Always on cost the expansion tier 556 to
576 unconnected; on the seven rule boards pairs took errors from 601 to 186,
mostly from the rule width and allowed layers. A custom track-width rule on
`inDiffPair()` applies to ordinary routing even when coupling is off. Each
layer uses its winning track-width rule, subject to the board setup minimum
and any independent connection-width floor.

A pair is two nets KiCad's name rule pairs (`_P`/`_N`, `+`/`-`, `P`/`N`).
Its width and gap per layer come from the custom rule, else the class's
pair values, else the net's width and clearance; it uses only the layers
sharing its first layer's width and gap (`with_pairs`).

The nets behind a pair's series resistors or capacitors (`/tmds_d2_p`
and `/tmds_d2_n` behind the resistors of `/HDMI_D2_P` and `/HDMI_D2_N`)
are ordinary nets to the router whatever the chain (`pair_chains.rs`
names it for the placer's rows: docs/placer.md, "Pair chains"). Planned
as pairs they cost connections on a dense board and coupled by detours
(docs/experiments/pair-placement.md, "Third package").

When two ordinary nets happen to follow KiCad's pair naming convention,
list their exact pad net names together in the router JSON. This applies
to direct routing, layout routing and inferred placement rows.

```json
{
  "diff_pairs": true,
  "diff_pair_exclusions": [["/Ethernet/V+", "/Ethernet/V-"]]
}
```

Each entry must identify both existing complementary nets. The router
omits their coupled links, and the placer skips inferred rows through
the excluded pair. `diff_pairs.excluded_pairs` lists the exact names
and any authored electrical rules resolved for them. KiCad still checks
the routing against those rules.

### Pairs first

`pair_pass::pairs_first`, `route_pairs_first`
(docs/experiments/pairs-first.md has the cause and the measurements). A
pair routed as two nets first is rarely given room afterwards (jetson: 33
pairs find no path between the kept tracks), so route mode's default route
plans the recognised pairs as coupled runs from its first round, as
`"diff_pairs": true` plans KiCad's pairs, with what that mode lacks:

- **A link in trouble goes in the route too** (the rule of "Giving up on
  a link" beyond the link probe): its pair's nets are ordinary nets of the
  same attempt.
- **The board without the pairs is the fallback.** The ladder of the
  route with the pairs ends with its first attempt where KiCad finds an
  unconnected item on it (`Ladder::pair_gate`, `first_open`); the board is
  then routed as it is without pairs (`pairs_first` off: today's route)
  with the work that is left, 30 s at least, and that board is kept
  unless it has more unconnected items than the first. A first attempt
  without an unconnected item is the route's first attempt and the ladder
  goes on from it as always. So a board that completes without pairs in
  its first attempt completes, for that attempt's work more.
- **Only where that fallback has work.** Not beside kept copper (a board
  with its tracks, a repair's route), not with pin swaps, not without
  KiCad's check, not in a layout's routes: there the pass after the route
  is the pairs' chance.
- **A probed ladder races them** (`Ladder::pairs_probe`,
  docs/experiments/pairs-race.md). A board whose ladder probes its rungs
  (`Ladder::probes`: four copper layers and 120 connections) gives its
  leader the rest of the budget, so nothing would be left to route the
  board without the pairs. There the leading rung (with its lines at the
  pin rows, where they led) is probed once more with the pairs planned,
  for the same search as every probe, where that fits a third of what is
  left under the bound, and where a coupled run is planned at all. The
  pairs lead where their probe leaves fewer nets unfinished than the
  leader's, or none; any other tie goes to the rung without them. A
  board on which no run is planned (katia) is not probed again. Where the
  pairs lead, the
  continuation and the rest of the ladder plan them and the ladder runs
  as any ladder does (no end at its first attempt, no second route: a
  second route would probe again on what is left, and zpn_devboard, whose
  first attempt leaves one item either way, stayed open that way). Where
  they do not, the ladder is the one without them, less the probe's work,
  and the pass after the route is the pairs' chance; an incomplete
  board's `skipped` names the two counts. jetson's probe with the pairs
  leaves 157 nets unfinished against 19.

`diff_pairs.default` is `recognised` either way; a pair's `why` names the
route's reason first (`in the route: ...`) and the pass's after it. Tried
and removed: giving a *settled* link up for a net left open in its
neighbourhood (a box of 2 mm around the open connection), in the
negotiation's last round and after the hard repair. It never fired on the
boards where a settled link cost a connection (their open nets were the
pairs' own, or not near the link) and on jetson it gave 28 links up late
without closing the nets (docs/experiments/pairs-first.md).

### The default: a pass after the route

`pair_recognition.rs`, `board_router/pair_pass.rs`
(docs/experiments/pairs-default.md has the measurements). Coupled links
negotiated with every other net cost connections (above, and on three of
fifteen boards of the 2026-12-15 survey), so nothing is planned in the
route itself but where "Pairs first" above holds. After the route (route mode: after the ladder; a
layout: before its fill is saved) the board is the incumbent and the
recognised pairs are tried on it:

1. **Recognition** (`recognised_pairs`). Two nets with complementary names
   (KiCad's rule, USB's `DP`/`DM`, a net KiCad named after a pin) whose name
   says a differential interface in a word (`USB`, `ETH`, `TMDS`, `LVDS`,
   `CSI`, `PCIE`, `CAN`, `TX`, `CLK`, ..., or `D`/`DATA` alone), or two nets
   on a part's complementary pins where the pins say it: a connector's, pins
   with a word of their own, or two parts saying the same of the same nets.
   A supply, crystal, sense, speaker, microphone or LED name is never one. KiCad's name
   rule alone is not enough: on 219 designers' boards 258 of the pairs it
   finds are displays' charge-pump capacitor nets (`C1P`, `C1N`).
   `describe-kicad-board` lists the recognised pairs (`diff_pairs`).
2. **The probe.** A copy of the routed board loses the recognised pairs'
   copper and the pair router routes them coupled with every other track
   kept, with no KiCad check (at most 30 s of work, usually a few; on a
   board whose route used its budget, half the pass's reserve, below). It
   says which pairs have two parts that hold their pads side by side (a
   link) and which couple between the tracks that are there. Without a
   link on any pair nothing more is tried.
3. **The board again** (`WHOLE_LEAST_WORK`), only where that can gain
   (`open_to_another_route`; docs/experiments/pair-rows.md): the routed
   board has no unconnected item (pairs negotiated with every net cost
   connections; none of nine such boards routed again was kept), and a
   pair has a link that coupled in the probe or failed between the other
   tracks. A link the planner refuses at the pair's own pads ("no launch
   clear of the pads", "the launches are too close", "a launch leads
   away", "the pin between its pads would be walled in") is refused in any
   route of the placement; the summary says why the board was not routed
   again. With 30 s of work or more left,
   and where the caller knows the route's work no more than that, a copy
   of the routed board without its tracks is routed from nothing with the
   recognised pairs as negotiated links (`pair_filter`) and checked by
   KiCad; one that leaves a coupled pair's lengths too far apart is
   routed once more without those pairs, where the work is left. That
   route plans the pairs as route mode does ("Pairs first": a link in
   trouble goes in the route), and on a board whose ladder probes its rungs
   the pairs race the leading rung (`first_or_race`): where they lose, the
   ladder ends at its probes (`Ladder::pairs_lost`), since the board
   without the pairs is the routed board itself. Else its ladder ends early
   (`Ladder::pair_gate`, from the routed board's KiCad report in
   `pair_target`): at the first attempt KiCad finds no worse than the
   routed board (the judgement asks no more of it; an ordinary ladder goes
   on while KiCad reports any error). Length patterns that tune tracks of
   the routed board keep it from being routed again; the patterns of a
   source whose tracks were taken off do not (`tuned`).
   (Ending it after its first attempts where they left more unconnected
   than the routed board has, or coupled nothing new, was tried and
   removed twice: a later attempt wins such boards back, Quanta75's stamp
   board with six coupled pairs.) Where the board routed again is not kept,
   **the commit**: the pairs the probe coupled lose their copper and are
   routed coupled between the other tracks, the others keeping the
   copper they had; KiCad checks it. A commit that is not kept is tried
   once more without the pairs KiCad's report of it names in an
   unconnected item or an error (`named_in`), or without those that
   gained too little. The commit does not ask for a
   complete board: on a board with connections open the pairs that are
   routed are coupled between its tracks under the same judgement.
4. **The judgement** (`no_worse`, `not_worth`). A candidate of 3 replaces
   the board only where KiCad reports no more unconnected items and no
   more errors of any type than on the board it had, and the pairs gain
   by the copper: a pair's coupled route must run at least 25 points more
   of each net's track beside the other than the board had (`GAIN`; the
   share is measured on the same layer, within 20 degrees of parallel, the
   copper at most max(0.3 mm, 1.5 widths) apart), with the two
   lengths no further apart than before or than 3.8 mm. The lengths are the nets' ways from part to part where the tracks of both
   boards can be followed (`path_skew.rs`: the branch to a USB-C
   receptacle's second row is no skew;
   docs/experiments/pair-pass-layout.md), else their whole track. The
   board routed again must also not lose
   side-by-side share over all recognised pairs. Else the board stays as
   routed: a board that completes without pairs completes with the default.

The board is routed again only out of the route's own budget (what the
ladder left, half the budget at most; a layout: what its budget has left,
400 s at most). The probe and the commit have a reserve of their own
(`pair_reserve`: 5 % of the budget, `ladder_budget_seconds` or a layout's
`total_seconds`, between 8 and 40 s of work; the probe half, the commit
the rest): a board whose route used its whole budget has its pairs tried
between its tracks all the same, and may end that much work past the
budget (a layout's fill keeps its checks, `WorkLedger::pairs_beyond`).
Until 2026-12-16 nothing was tried on such a board, and they are the
boards with the most pairs (docs/experiments/pairs-budget.md). Nothing is
tried without KiCad's check of the board (`skip_native_verification`); the
pairs' `why` says so. A board without
a recognised pair is not touched and its report says nothing new.
Measured yield and cost: docs/experiments/pairs-default.md (on the tool's
own placements a pair's series parts often stand apart and few pairs
couple; the placer's `pair_rows` helps and is not on by default: as a
default for the recognised pairs it left more connections open on two
boards, docs/experiments/pair-rows.md).

`diff_pairs` in board-router.json and the verdict then has `default`
`recognised`, per pair `interface`, `recognised_by`, `outcome` (by the
copper, whoever routed it: `coupled` from half of each net's track beside
the other, `partly coupled` from a fifth, else `single-ended`),
`coupled_share`, `track_skew_mm`, the width, gap and their source, and
`why` where the pair router's coupled route was not taken;
`summary` is the verdict's one line and `impedance` says that it is not
controlled (the width and gap are the project's rule or class values, else
the net's width and clearance; there is no stackup solver). The review's
`emc.pair-skew`, `emc.pair-apart` and `emc.pair-crossed-ends` judge the
same recognised pairs: the skew of a pair that runs side by side against
the same tolerance (`skew_within`), and a pair of a fast interface that
is `single-ended`.

### Pair points and links

A *pair point* is where P and N pads sit side by side: on one part within
3 mm with nothing between, or on two two-pad parts side by side (series
capacitors, ESD parts). A spanning tree joins the points; each edge between
parts is a *link*, a net of the route whose track is the envelope 2w + g,
whose via is a disc for two vias, and whose terminals are two *launches*: the
first run starts from between the pads (turned up to ±90°, out to 4 mm)
where stubs, a straight lead and the envelope keep every clearance. A
launch whose straight stubs keep the clearances wins, and the link carries
them. Where none does, a second search (`LaunchSearch::beside`) looks
along the directions in which one pad lies behind the other: it admits
stubs with one bend (pad, knee, then along the run to the stub's end:
`bent_stubs`), moves the run's line sideways from the pads' middle and
lets either net take either side, the closest start first and with a
bound on the bent stubs tried: a ball behind another on a grid's edge
leaves through the gap beside the front ball, and the order that matches
the link's other end is taken (`launch_on`). A stub the link carries also
keeps the pair's gap from what the link writes for the other net at the
launch, the jog from its stub's end onto its track and the run's start
(`stubs_clear_of_runs`): a stub from between the pads never comes near
them, one that passes the other net's end on its way does, and its copper
was refused after the route (Sisu's two USB pairs fell back with 0.100 mm
between a stub and the other net's run, and the uncoupled routes then
broke the board's gap rule). At a pair point with two
links (a part the pair passes through), a link whose launch there leads
away from its other end (more than 120 degrees off the line to the other
launch, `AWAY_COSINE`) makes no run and its nets route as ordinary nets:
on one pad row both links leave on the row's open side, the second
across the first. `plan_pairs` adds
the links after each lowering; the router routes the other stubs as
ordinary connections. Links are negotiated with everything
else, because pre-routed coupled runs took room the board needed; the hard
repair routes them first, even on a hopeless attempt, because a link left
open costs its pair a whole fallback.

**A pair point across a pin.** P and N of one part with another net's pin
between them make a pin point. The planner tries these when a pair has no
other link, or when the same two nets occupy opposing pad rows on one
part and leave an unused endpoint. This lets a flow-through protection
array carry paired links on both sides. A pin point still needs space
for the intervening pad to leave past the stubs (`walled_pin`). Without
that check MSign went from 73 to 107 unconnected items.

### Polarity

A crossed end has its pads against the run's order. Where the link carries
the stubs, a crossover goes into the lead: one net dives through a via,
crosses on the nearest other pair layer and comes back two offsets beside,
keeping room from neighbouring launches (`neighbour_room`). On with the
pairs (`CROSSOVERS_BY_DEFAULT`). Where the router routes the stubs it
crosses them itself, and the launch keeps `CROSSING_ROOM` (via + 2c + w)
beyond the stubs. A failed link leaves no crossover copper.

**Pads in opposite orders.** Two lines side by side on one layer keep
their order, so whether a pair can run coupled from one part to the other
without a crossing is told by the pads alone: the positive pad on the
left of the way out of one part has to be on the right of the way out of
the other, wherever the parts stand and however they are turned (a
pair's series parts side by side pass the order on). With the pairs on,
the verdict names the pairs between two parts whose pads ask for a
crossing, with the pins to exchange (`verdict/pair_order.rs`; the next
action starts with "differential pairs reach their two parts in opposite
orders"): surface pads at an edge of their part's pads, side by side
across their way out; plated holes, a part of the two pads alone, pads
inside a grid and pads one behind the other tell no order. The tester's
FPGA board has it on all four TMDS pairs
(docs/experiments/pair-source.md).

**A pair's stubs in the plan.** A crossover goes only where the link
carries the stubs: one whose stubs the router routed walled in a pad
(ch32v003's D+). With that rule and the crossing room, jetson's designer
placement went 21 to 27 coupled links.

**A paired layer change at surface pads.** A pair with an authored
uncoupled-length limit can use one through via per conductor near the
surface pads and run together on the opposite outer layer to two plated
through-hole pads. The planner checks both exits against the pad, hole and
copper geometry. The run inherits both conductors' scoped clearance rules,
including their layer, item and pad exceptions. When the run has no room
for skew tuning, the tuner also tries the generated pad approaches.

The RetroCastX `eth2_1_P/N` replays used the same fixed placement, project
rules, seed, work rate and two routing threads. KiCad 10.0.8 checked every
track after refill.

| Replay | Prior binary | Paired transition |
| --- | --- | --- |
| Retained board with only `eth2_1_P/N` copper removed | Trial closed both opens with 45.9469 mm uncoupled against 10 mm allowed | Both opens closed with zero electrical DRC findings. Added 60 segments and two 0.45/0.25 mm through vias on the pair. All 2,590 retained copper objects and both rules files matched the input. |
| Fresh board, 90 modeled seconds requested | `eth2_1_P/N` had 45.5926 mm uncoupled against 10 mm allowed. The board had 8 clearance, 8 uncoupled-length and 3 skew errors, with zero opens. | `eth2_1_P/N` passed after refill and after reopening the saved fills. The router measured 53.672 mm coupled, 8.384 mm uncoupled and 0.100 mm skew. The rest of the fresh board still had 1 power open, 9 clearance, 5 uncoupled-length and 1 skew error. Modeled work was 105.924 → 103.888 s. |
| OCuLink M.2 holdout | 9 coupled pairs, 21 vias, 20.170 modeled s | Byte-identical routed PCB. KiCad's stored and refilled reports matched the corresponding baseline reports, including a shared copper-edge finding. |

For a two-terminal pair with a surface pair point and an authored
uncoupled-length limit, the two remaining plated pads of one footprint
can yield a second pair point beyond the usual 3 mm span. These pads use
a jointly checked approach. If the paired transition to the opposite
outer layer cannot find a plated approach and both ends share an outer
layer, the router tries a fixed surface launch and short paired bent
stubs at the plated end on their common layer. A crossover's search
terminal must also clear that crossover's tracks and holes. The partner
pad keeps its pad clearance, while paired tracks and vias can use the
pair gap.

The fresh RetroCastX replays below used `--strip`, a 90 s modeled setting
and the same fixed placement and rules. KiCad's independent refill and
reopen each reported the electrical errors shown. KiCad can cite
different representative tracks for the same net-wide measurement.

| Fresh routing case | Coupled pairs | Opens | Clearance | Uncoupled | Skew | Excessive vias | Router vias |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Opposite-layer launch with plated endpoints and scoped tuning | 8 | 0 | 0 | 3 | 4 | 2 | 202 |
| Same settings with a shared-layer plated approach available | 8 | 0 | 0 | 1 | 2 | 0 | 198 |
| Shared-layer approach and a wider skew-placement search on fixed approaches | 8 | 0 | 0 | 1 | 1 | 0 | 198 |
| Fixed planar escape with the plated mate-pad gap | 8 | 0 | 0 | 0 | 1 | 0 | 183 |
| Fixed planar escape and a tune sized for the uncoupled limit | 8 | 0 | 0 | 0 | 0 | 0 | 183 |
| Earlier settings with `tuning.via_cost` of 0.5 | 3 | 0 | 0 | 5 | 2 | 0 | 296 |

The shared-layer approach cleared six errors on `eth2_3` and `eth2_4`.
The wider meander search reduced `eth1_4` skew from 3.3975 to 0.1000 mm.
`eth1_3` still measured 14.5893 mm uncoupled and 12.2072 mm skew against
limits of 10 and 0.5 mm. The independent saved/refilled and reopened
KiCad checks both found the two remaining errors and no opens. Routing
the shared-layer case from the designer board with all 2,626 copper
items stripped reproduced the result of stripping the 2,590 items from
the retained replay input. The saved retained replay opened with zero
errors, adding 62 copper items on `eth2_1` while preserving the original
2,590 items. The M.2 holdout remained byte-identical with both changes.

At the `eth1_3` connector, the designer's short approach passes the
mate's plated pad at 0.3100 mm. Renaming that conductor alone with its
class unchanged made KiCad apply the ordinary 0.4000 mm clearance at
that pad. Where the first launch choices would leave an independently
routed escape, the planner now tries a fixed paired approach with the
mate's gap for track-to-plated-pad copper. It searches the original
surface layer first, tests both legs together, and includes short doglegs
to match their lengths. The scoped layer, item and local pad clearances
still apply. A replay with only `eth1_3` removed from the preceding fresh
board passed KiCad after refill and reopen, adding 26 tracks without
changing any of the 3,672 retained copper objects. The fully fresh
planar replay also cleared `eth1_3`, with one remaining skew finding on
`eth2_4` where its route changed. The unchanged M.2 holdout had nine
coupled pairs and matched all PCB and rule-file bytes.

Skew tuning uses the kept pair's mate-track clearance when checking
anchors on an already coupled run. KiCad also counts the lost coupling
where a meander replaces part of that run. The tuner uses the replaced
span plus the added length to screen candidates against the authored
uncoupled-length allowance, while still trying the pad approaches.
On `eth2_4` the broad tune used 7.2 mm of run and produced 15.6572 mm of
native uncoupled length against the 10 mm limit. The accepted tune used a
0.4 mm span, added 4.1455 mm, and left 0.1000 mm of model skew. The full
fresh result passed KiCad with 196 of 196 connections, eight coupled
pairs, 191 vias on disk and zero internal or native errors. An independent
refill and a subsequent reopen both reported zero unconnected items and
zero severity-error findings. The binary used 95.780 modeled seconds
and left both authored rule files byte-identical.

The crossover-only fresh trial and the earlier 0.5-via-cost trial had
equal selected attempt counts (four internal violations, zero opens,
zero starved thermals, tracks mode). Ranking by vias would put 198
ahead of 296, with eight and seven native electrical errors respectively.
The native summary's broader design finding counts were 14 and 16.
The attempt ledger's `native_candidate_errors` uses KiCad severity
`error` after excluding cosmetic and pre-existing findings in the route
verdict's scope. At the same open and starved counts it ranks before
pours, vias and copper length. A tying router count can warrant a native
check where an error count can improve within the existing budget.

### Stubs and copper

`finish_pairs` (in `write_attempt`) turns each routed link into copper: the
path offset by (w + g)/2 either side with a via of each net at a layer
change, trying simpler candidates in turn (hairpins removed, vias off turns,
jogs straightened), each checked by `verify`. A link is kept only when both
stubs reach its run (`stub_joined`); missing stubs of a kept link are routed
afterwards (`repair_stubs`). Failed links lose their stubs and the fallback
(`route_fallback`) routes the pair's nets as ordinary nets within 5 % of the
ladder's budget. Ordinary launches and fallback routes keep the authored
pair track-width bounds on each layer, including when they neck down.
The copper check tracks the exact segment and via on each side of a
clearance finding so a conflict with a coupled via can reject the link
regardless of the nets' order.
The final model check uses the gap for tracks of identified mates with a
kept link, including where one track is represented as fixed copper.
Explicit scoped clearances and local track floors, pad clearances, and
via and hole rules still hold. In the fresh RetroCastX replay KiCad
accepted four 0.375 mm track separations on `eth1_3` that the old model
compared to a 0.400 mm floor. Renaming one conductor in a copy so that it
had no matching mate produced all four native clearance findings at those
tracks, with the geometry and class unchanged. The matched replay with
the corrected model emitted the same PCB bytes and reduced its internal
violation count from four to zero. KiCad's two remaining `eth1_3`
measurements were unchanged.
On the OCuLink port's 0.1712 mm outer-layer rule, matched route runs with
a 30-second setting removed all 22 KiCad width errors with coupling enabled
and all 199 with coupling disabled. The coupled run still kept six of nine
links. The saved board still had unconnected items when KiCad refilled it.

Stub checks use the emitted pair copper's landing layer. Replacing a
launch can leave a short piece of its old path attached by edge overlap.
Before skew tuning, the router removes a generated tip at the cut when
the replacement keeps the same copper connectivity. The report counts
these in `obsolete_launch_tips_removed`. A retained pair with one link
can also shed a redundant generated path on a two-terminal net. The
bounded cleanup keeps the coupled copper and checks that both
pads and all remaining copper stay connected. It skips nets with authored
copper, pours or non-through vias. On a partly coupled pair, a generated
fallback leaf can also go when its centreline is inside a longer
parallel generated track and the removal preserves the copper components.
`parallel_branches_removed` gives the count in the differential-pair report.
The prunes of failed stubs and dangling tracks never take a track whose
removal splits the net's copper (the fallback's route may end on a stub's
middle), and at the end every routed pair net is checked again as the
router's finish checks it (`verify::copper_components`): one its copper
leaves apart is partial, its terminals open by `copper_check`.

**Skew and length.** After the fallback `match_skew` meanders the shorter
net of each kept pair, measured with vias at stackup height
(`copper_heights`), to the rule's `skew` (else the pair's gap), or both
nets to a `length` minimum, written as a KiCad tuning pattern, which
KiCad's gap check skips.
The ordinary and paired length tuners check each generated pattern
against the project's resolved layer, item and pad clearance rules. On the fresh
RetroCastX comparison this removed nine KiCad clearance findings between
one `eth2_3_P` tuning pattern and the plated `eth2_ct` pad at J11.1.

**Return vias.** Beside each via of a kept link goes a via of the reference
net (`diff_pair_return_net`, else `GND`, else the poured `*GND` net with
most pads) that joins its pour on two layers (`place_return_vias`;
`diff_pair_return_vias`, on). Placed after the route, because reserving
room costs the links room.

### Giving up on a link

With `diff_pair_give_up` (off; `PCB_ROUTER_DIFF_PAIRS_GIVE_UP`), a link in
conflict at a high price whose conflicts stop falling, or with no path, is
given up during the negotiation (`router/give_up.rs`; the rule's rounds
`min,stall,pathless,max,present` are 8,4,1,16,100), and its pair routes uncoupled in the same attempt. Off
because ducktop2's left_io lost 3 of 6 coupled pairs while jetson stayed
above its unplanned count. The hook is `Attachment::give_up` (`board.rs`).

**The link probe.** Whatever `diff_pair_give_up` says, the first rounds
of a fresh router's negotiation with links are a probe (`LinkProbe`,
`link_probe_round`): the rule above names the links without a path (after
the first round) and without room (eight to sixteen rounds from a price of
100, about round 22 to 30). The probe ends with the first round at that
price in which every link still standing is settled, and sixteen rounds
after the price was reached at the latest. Where links went after the
first round, the router goes back to what it was before the negotiation
(`restart_without`: a copy taken then, an empty history), gives those
links up there and negotiates from round one: their pairs' nets are
ordinary nets of that route from its first round, where a net given up in
the route joins a negotiation whose other nets have settled around it.
A probe that gives nothing up, or only links without a path in its first
round (their nets join in round two at the lowest price), is the route's
own beginning and costs nothing; a restart costs the probe's work, which
stays on the work clock (`diff_pairs.link_probe_seconds` in the report),
and is taken only where the negotiation has that much work left. A unit
test shows the restarted route equal, segment for segment, to a fresh
router's on the board without the link. With `diff_pair_give_up` unset the
links go in the probe only (`Attachment::give_up_in_probe_only`); with it
the rule goes on in the route as before.

What a link put on the board goes with it (`GiveUp::dropped_obstacles`,
`Router::release`): its lead in front of the pads is copper of a net that
routes no more, its stubs and stubs' ends are copper nobody writes, and
left standing they walled the pair's own pads and their neighbours in.
The router takes them off every layer, builds its maps again
(`rebuild_on_board`, charged to the work clock) and the pair's nets route
as nets that never were a link (in the route itself: but for starting
later). Such a link is not
tried again in the hard repair (`retry_released`): its place is the
others' by then.

### The layout's own routes

A layout plans pairs in its own routes only with `diff_pairs` set: every
routing stage then lowers with the links, and the written board runs
`finish_pairs` and `finish_lengths`. On jetson the planned first route left
60 open where the unplanned one left 2, which is why the default couples
after the layout's routes instead ("The default: a pass after the route"). The verdict's
`diff_pairs` reports found, coupled and fallen-back pairs, links,
crossovers, skews and each pair's reason (`pairs` in `board-router.json`);
`PCB_ROUTER_PAIRS_WHY` and `PCB_ROUTER_LINK_TRACE` print more.

## Length and skew rules

`board_router/lengths.rs`, `meander.rs`. `project_rules::length_rules`
lowers per net and layer the custom rule KiCad would apply for `length` and
`skew`. `kicad_length` measures as KiCad does (fitted to KiCad's QA board).
With `length_matching` (on; `PCB_ROUTER_LENGTH_MATCHING`), `match_lengths`
meanders complete nets outside coupled pairs, lengths first and then skew,
each meander checked by `verify` and written as a tuning pattern; findings
fell from 31 to 19 with unconnected unchanged. A maximum is not a hard bound
in the search (the A* cost is per path, a bound needs the whole tree):
`Router::repair_lengths` reroutes a net over its maximum through others
(`length_repair_present` 2), kept if at least 0.5 mm shorter with nothing
more open. The verdict's `lengths` reports each net against its rule. The
placer's `length_maxima` keeps a bounded net's pins within 0.8 of its
maximum.

### Length minima: the placer's share and the reroute

A net short of its minimum after meandering lacks room for bumps.
`length_reroute` (off) reroutes such nets with
other tracks kept further off (`reroute_shorts`), kept if all connect and
the total miss falls; the placer's partner is `length_minima` (off).

### Skew on separately routed pair members

When a coupled link falls back to ordinary routing, the two nets can
still be length-tuned to a skew rule from the project. Use the exact
board net names and the limit from the electrical brief. The example
sets a 0.25 mm limit.

```scheme
(version 1)
(rule "TX pair skew"
  (condition "A.NetName == '/TX_P' || A.NetName == '/TX_N'")
  (constraint skew (max 0.25mm)))
```

For a native-checked board with zero opens and an unbranched straight-track
centreline chain between two pads on each member,
`verdict.diff_pairs.fallback_lengths` records both pad pairs and planar track
lengths. Layer transitions through vias can qualify. The measurement excludes
via length and propagation delay. The authored rule and its result appear
separately under `verdict.lengths`.

### Skew groups' layers

A rule limited to some layers (`length_rule_layers`: `designer` by default,
`rule`, `off`) gives its nets preferred layers (`admit_length_rule_layers`,
`board_router/layer_preference.rs`): the side the designer's tracks take,
or the rule's layers. A step off them costs `layer_preference_cost` (10)
times more, a soft disallow. Without designer tracks nothing is admitted.
Cost 10 took Sisu's skew findings from 7 to 3.

### Length matching by default

`board_router/length_pass.rs`, `pair_recognition::skew_tolerance`
(docs/experiments/length-match.md has the measurements and the judged list
of interfaces). Everything above needs a custom rule. Without one, after
the route and the pairs' pass (route mode: after the ladder; a layout:
before its fill is saved), on the board as written:

1. **Within a pair.** Each recognised pair gets the track skew its
   interface tolerates: USB 2.0 1.1 mm, HDMI 0.75 mm, Ethernet 0.25 mm,
   USB 3, PCI Express, SATA, MIPI, LVDS, DisplayPort and a lane or clock
   of unknown speed 0.15 mm (the Toradex Layout Design Guide's "max
   intra-pair skew", at 150 um/ps); CAN, RS-485 and DisplayPort's AUX
   channel none (a bit is 100 ns and more). A pair that runs side by side
   (`coupled` or `partly coupled` by the copper), whose two nets each join
   the same two parts by two pads, and whose track lengths are further
   apart than that, gets a meander on the shorter net (`meander_net`, as
   for a rule: bumps of at most 1 mm, their height bisected to the
   length, every clearance checked): on its lead outside the coupled run
   first, which is where the two lengths part, else on the run, to half
   the tolerance. The meanders are written as KiCad tuning patterns.
2. **KiCad judges.** The lengthened board is checked by KiCad (a route
   with every track kept), and replaces the routed one only where KiCad
   reports no more unconnected items and no more errors of any type
   (`pair_pass::no_worse`) and the pairs came out nearer. Refused with
   several pairs lengthened, they are tried one at a time (four checks at
   most). So a board never loses a connection or gains an error to a
   meander.
3. **Groups are reported, not lengthened.** `length_groups` recognises by
   name the groups whose interface needs its lines matched: the recognised
   MIPI, LVDS or HDMI pairs of one link (lanes and clock), an SD or eMMC
   bus (a word that says it, `CLK`, `CMD` and four data lines or more), an
   RGMII direction (the word, its clock and four data lines). The verdict's
   `length_groups` has per group the members' lengths, the longest
   (`target_mm`), the `spread_mm` and the interface's `tolerance_mm` with
   its source; a group over it gets a next action with the `skew` rule
   that makes `match_lengths` meander it. Names say the interface, not the
   speed it runs at (an SD bus at 25 MHz tolerates ten times what SDR104
   does), so matching by default would spend area on buses that do not
   need it.

A pair or net under a custom `length` or `skew` rule is the rule's
(`match_lengths` above; the pair's `skew_note` says so).
`"length_matching": false` leaves the report and adds no meander;
`"diff_pairs": false` and `diff_pair_exclusions` take a pair out. Not
lengthened, and said in the pair's `skew_note`: a pair routed
single-ended (its skew is the placement's and the route's), a pair with
a branch to a third part (track lengths are no path lengths there), a
board KiCad did not check or that reuses an earlier route. The verdict's
`diff_pairs.pairs[]` has `skew_tolerance_mm`, `skew_tolerance_source`,
`skew_within`, and where a meander was kept `track_skew_before_mm` and
`skew_meander_mm` (`track_skew_mm` is the board's). Lengths are track
lengths; vias are not counted (a pair's two nets mostly change layers
together). A board without a recognised pair or group is not touched.

## Prepared planar launches for a pad row

`prepared_row_escape_pads` asks for short planar launches on two to four
consecutive surface pads of the same row. The planner sizes the launches
together using the actual track-to-track and track-to-pad rules, the
width floor on the pad layer and space for neighboring exits. The router
uses the free tips as terminals. On a fresh layout it evaluates the
selected placement and preserves the copper-free placement artifact.
The saved-board copper totals include the emitted launch tracks.

On ClearBell with the schematic and its original 0.30 mm clearance
between audio tracks, the planner gave the two 0.50 mm-pitch audio pads
1.0 mm of 0.20 mm-wide launch on F.Cu. At the same 30-second route
budget the authored-pose board went from two opens to zero. The plain
route still had both at a 60-second budget. On a generated placement
the prepared launches closed both audio opens, leaving the separate
ground open. Both native check modes retained zero hard DRC errors and
zero schematic parity findings. The setting is opt-in.

## Prepared fan-outs for BGAs

`board_router/bga_fanout.rs` (`plan`, in the lowering; `bga_fanout`, unset
means on). A grid array is 16 or more squat SMD
pads in four or more rows and columns at a pitch up to 1.27 mm. A ball's
*ring* is its distance to the nearest empty place (`rings_of`); rings up to
the number of tracks that fit between two balls leave on the surface. A
deeper ball whose class via does not fit a diagonal gap gets a dog-bone: a
stub and a via in the gap toward the nearer way out, at the largest size
that keeps every clearance, fixed copper written only where the route uses
it (`fanout_used`). A board with no plan routes exactly as with the switch
off; an array whose class via fits is left to the search, with one
exception: where two class vias one pitch apart leave no track of the
class between them (copper or hole clearance; the via field would close
every layer under the array) and a smaller size of the project's keeps
that channel, the inner balls take the plan at the sizes that keep it
(`vias_leave_channel`; cynthion's caBGA-256 at 0.8 mm: the class's
0.457/0.203 mm via leaves 0.343 mm where a track asks 0.381 mm, the
project's 0.41/0.15 mm leaves 0.39 mm; [experiments/dense-route.md](experiments/dense-route.md)).
That plan stands only where the router's lattice has a line in those
channels (`lower::lattice_misses`, on the lowered board with the lattice
the router will take, `pin_lines::lattice`): within the channel's slack of
its centre, 0.0045 mm a side on cynthion. `Grid::choose` holds the array's
channels for the neck width only (0.018 mm a side), so an array may lie a
few micrometres off the lattice's phase; the prepared vias are then a
field no class track passes on any layer, and the board is lowered again
with that array's class vias left to the search, as an array whose class
via keeps the channel is (cynthion on the designer's placement: on the
lattice, the plan stands; on our own placement of it 0.005 and 0.01 mm
off, where the plan's regular rungs ended at 33 unconnected items against
2 with the search's vias). An array turned against the board's axes has
no lattice line along its channels and keeps the search's vias. Glasgow's inner
balls had taken 47 % of its search work; the fan-outs took it from 55 to 15
open on the designer placement, and no other tier board moved. The placer
keeps the far side free under the vias (the placer's `tuning.via_in_pad_far_side`).
`PCB_ROUTER_BGA_FANOUT_WHY` prints the plans; `PCB_ROUTER_NET_WORK=<file>`
writes search work per net.

On a grid array with one surface track channel between adjacent balls,
`"bga_fanout_second_ring": true` also prepares escapes for second-ring
balls whose external terminals are all off the ball's layer. It keeps the
ordinary inner launches first, uses the same project via and clearance
rules, and leaves differential pairs and length-constrained nets to the
ordinary plan. Compare the returned KiCad evidence on the same placement.
When an ordinary run reports a native open that matches the footprint and
layer conditions, its verdict lists the applicable `bga_second_ring_open_pads`.
At a matched 84-second routing budget on the generated Glasgow placement,
this setting planned seven extra launches and reduced native opens from
70 to 60 with the same four inherited errors and zero schematic parity
findings. The designer-pose control stayed byte-identical.

## Blind, buried and micro vias

`board_router/via_spans.rs` (`blind_vias`, off; `PCB_ROUTER_BLIND_VIAS`).
Spans come from `via_spans` (`F.Cu-In2.Cu`, `F.Cu-In1.Cu:micro`, `blind`,
`buried`, `micro`), else the designer's vias, else a KiCad 6 or 7 project's
switches. A via takes the shortest allowed span holding its two layers;
pour nets keep through vias; clearances are checked only against items on
the via's layers. With no span every map is as before. Off because no task
board allows a span and the search's CPU rises 6 to 31 %; where a board
allows spans the gain is real (fpga_large −85 KiCad items). No stacked or
staggered chains.

## The emitted copper

`router/output.rs` (`materialize_with_escapes`) turns each branch into runs
per layer, cut at bends, junctions and width changes, a layer change into a
via of the class size, and a pad end into its escape stub or a short stub
to the pad centre where that keeps clearance. `verify::copper_components`
rechecks each non-pour net, and `pcb_router::verify` measures true
distances between all emitted copper, obstacles and the outline,
independent of the lattice. `write_attempt` writes the copper with the vias
in pads, used fan-outs, pair copper and length patterns. KiCad's DRC is the
gate: its unconnected items count in every open figure.
`skip_native_verification` skips it (machines without kicad-cli).

A branch that reaches an offset padstack contact can end on that contact.
At a BGA dog-bone, the via supplies that copper on the layers away from
the ball.

When routing over kept copper, the writer emits only the uncovered length
of a new straight segment where an existing segment has the exact same
centreline, width, layer and native net. The kept segment stays intact,
including at a tee. Length-tuned and coupled nets keep their emitted
segments for KiCad's tuning groups.

### Supply widths

A supply net that no class of the project gives a width is widened on the
emitted copper (`board_router/supply_widen.rs`; `write_attempt` and a
layout's `write_kept_board` call it before the copper is written, on a
copy of the routes in a layout). The nets route at their class's width like every
other net, so the width costs no connection; routing them as a class of
twice the width did (the expansion tier 569 to 744 unconnected,
[experiments/supply-widths.md](experiments/supply-widths.md)).

- **Which nets** (`supply_widths.rs`, listed in `rules.supply_widths`): a
  ground, a rail by its name (`quality::rail_name`) or a net with a
  power-input pin (the pads' `pintype`), as the decoupling pull tells them;
  three pads at least; in no project class with a width of its own, under
  no custom width rule. A router file's `net_classes` entry with a width
  takes its net off the list, and a file with `connection_rules` or
  `default_rules` of its own has none.
- **Which width**: twice the class's (`SUPPLY_FACTOR`, the designers'
  median on the 109 boards), at most the narrower side of the net's median
  pad and a custom `track_width` rule's maximum for the net, on 0.05 mm
  steps down; no width where that is not a fifth and 0.05 mm over the
  class.
- **Power paths** (`supply_widths::power_path`,
  [experiments/power-copper.md](experiments/power-copper.md)): a net with a
  power-output pin (the pads' `pintype`) or with a pad of a two-pad part
  whose reference says inductor, ferrite or fuse (`L`, `FB`, `F`), never a
  ground, from two pads on and whatever its name: a converter's switch
  node, a driver's output behind its filter, the input before a fuse. The
  designers draw the nets an inductor or fuse marks at twice the signal
  width at the median (61 % at 1.5 times or more, against 5 % of the
  nets nothing marks). A supply's current is followed on through the parts
  in series with it (`NetFacts::carried`,
  [experiments/power-paths.md](experiments/power-paths.md)): a two-pad
  resistor of 1 Ω or less and more than none (a sense resistor; its value
  field) or such a resistor of four terminals between its two largest
  pads (a Kelvin shunt: the smaller pads are taps), a two-pad diode from
  its anode to its cathode (the pins' names, else pad 1 the cathode), a
  transistor's channel between the pins named `D` and `S`, a relay's
  contacts (`K`, `RL`, `RLY`: every pad but the coil's, which the pads
  `A1`, `A2`, a pin name with `COIL` or the flyback diode across two of
  its nets tell; a relay with none of them is not read), a two-pad cell
  of a battery (`BT`: the nets between cells in series), and the
  inductors, ferrites and fuses. A resistor of 0 Ω and a jumper of two
  pads (`JP`, `SJ`) are passed: they count as a second series part on a
  net, never as the first, and a net behind one from a net on a path is
  on it (where it has no signal pin, or a series part of its own). A net that is no
  supply itself is on a power path where such parts join it to a supply, a
  ground or a net on a power path upstream and the current goes on from
  it: to another such net or a net with a connector's, a battery's, a
  motor's (`J`, `P`, `CN`, `CON`, `TB`, `BT`, `M`) or a power pin, the
  net itself having such a pin and no signal pin of an IC (input, output,
  bidirectional), or two series parts. A net at a sense resistor needs the
  supply alone; a net at a relay's contact a connector's or power pin of
  its own and no signal pin (dry contacts), or the supply. The supply
  such a path starts from carries its current and is on a power path too
  (`NetFacts::feeds`, `feeds a power path`: xESC2's `+VM` at the drains
  of its bridge); a ground is not (the designers pour the grounds and
  draw their tracks at the signal width: six of eight on the nine power
  boards). So a FET's drain to a valve's connector, a half bridge's
  phase and its supply, a driver's sense net, a load switch's output, a
  relay's contacts at a terminal block and the nets between a pack's
  cells are power paths; a level-setting resistor, a link of no ohms to
  a strap, a clamp to a rail or from a ground, a lamp behind its
  resistor and a transistor's gate are not. Such a net's widths are steps
  (`KiCadSupplyWidth::steps`): the narrower side of its median pad, then
  half of the step before while that stays a fifth over the least, then
  the least, which is the supply width above. A piece takes the first step
  that the pads at its ends, the corridors and the spokes admit, and the
  next narrower one whenever the check names it.
- **Over another net's pour** that connects its pads (`pour_passage`), a
  step above the least is checked with the pour's room on each side: its
  clearance to the track and to the copper beyond plus its minimum
  width, less the track's own clearance. The pour model counted the
  pour's pieces with the track at its class's width; a passage open then
  stays open, so the wider track cuts no pad off its pour. The least
  width is tried without that room, as before.
- **Where**: each track at the class's width is cut into pieces of 1 mm
  and every piece set to the supply width plus a margin of 0.01 mm a side;
  the final model check (`check_copper`, true distances between all
  copper, obstacles and the outline, with the rules beyond the classes)
  runs, a piece of a finding goes back to the class's width, and the
  check runs again until nothing new is found. The pieces of one segment
  that end at one width are one segment again.
- **To one side** (`shifts`, nets on a power path only): the router lays
  a track at its clearance from what it passes, a pad row or another
  track, so a piece beside such copper fails every width although the
  other side is free. After its least width such a piece is tried at
  that width grown to one side alone, left, then right: moved sideways
  by half of what it is wider (and the margin), so that its edge on the
  other side stays the routed track's. It is tried only where the pads
  at its ends, the corridors and the spokes admit a centred track that
  reaches as far (twice the least width less the class's). Pieces that
  grew to the same side are one segment; at each end a link at the
  class's width, of the length it moved, joins it to the routed line.
  The link lies within the copper of the piece and of its neighbour, and
  the verdict does not count it as narrow track. Past both sides the
  piece keeps the class's width on the routed line. On the expansion
  tier the power paths' track under the least width went from 40 % to
  31 % with 483 and 482 unconnected items, 1034 open terminals and 30
  complete boards on both sides
  ([experiments/power-paths.md](experiments/power-paths.md), "Thin
  remainders"); a supply by its name or pins alone is widened as before,
  so a board without a net on a power path is written byte for byte as
  before.
- **Never tried**: a piece that
  ends in a pad of the net narrower than the supply width, one at a
  corridor out of a pad its footprint's own copper walls in
  (`own_copper.rs`: cut for the class's track), one within the thermal
  spokes' reach of a pad that joins another net's pour (the gap and the
  bridge width, the track's half width, its clearance and 0.1 mm: KiCad's
  fill keeps back from a wider track and starves the spoke), the necks
  that found no room for the class's width ("Necks at narrow pads")
  and escape stubs (narrower than the class already) and length-tuned
  nets. So a supply necks down at its narrow pads and wherever other
  copper, a rule area or the board's edge leaves the wider track no room.
- **Beside a poured pad, a net on a power path** is tried where it
  comes no closer to the pad (`nearer_pad`;
  [experiments/power-width.md](experiments/power-width.md)). A step of a
  piece, at its width and on the side it grows to, is dropped where its
  copper comes within the spokes' reach of a pad in another net's pour
  (as above) and closer to that pad than the net's routed track on the
  layer is anywhere. The router laid that track where its guard left the
  spokes their fill (`guards.rs`), most often straight past a pad at the
  guard's distance: a piece there grows away from the pad, its near edge
  where the track's was, and the fill between pad and track is what it
  was. Between two such pads it keeps the class's width. The all-round
  rule, which every other supply keeps, left 70 % of the thin track of
  the power paths on 17 layouts untried (the reach is 1.5 mm from the
  pad at KiCad's default gap and bridge, and every pad of a ground in
  its pour has it).
- **Pours**: a ground or rail that is poured has its stubs from pads to
  the plane's vias and its tracks between pieces widened by the same
  rule. Under another net's pour the wider track makes KiCad's fill keep
  back by as much more; the pour model does not see that. Beyond the
  spokes' guard nothing holds a narrow passage of the pour open (the
  tiers lost no connection and no pour mode to it).
- **What KiCad's check finds** (`necks/widened.rs`, the first step of
  `repair_necks`): the model has no fill, and a wider track united with
  its own net's pour can leave a joint under the minimum connection width
  (across a hatched pour's holes, along a lobe of the fill). Every error
  of the result's check that names a track at its supply width has those
  tracks set back to the class's width; the board is checked once more and
  kept when the errors went down and no type of error and no open
  connection was added, else it stays as it was. `supply-narrowing.json`
  beside the board says what was tried (WLED_Matrix: two GND tracks,
  1.6 mm, `connection_width` 1 to 0).
- Copper reuse takes a supply's track at its supply width as it takes
  one at the class's (`route_reuse.rs`).

The verdict's `supply_widths` has per net the widths, its class's, the
track length, how much of it stayed narrower than the least width
(`necked_mm`; a track within a wider one of the net, the links above, is
not counted), the longest run of connected track at the class's width or
narrower and where it is (`narrow_run_at`: the layer, the middle of its
longest track, the net's nearest pad); one `next:` line says how many
nets, at which width and what share of their track took it. The nets on
a power path with 1 mm or more under their least width are named in a
line of their own, ranked with the lines that decide the verdict
(`class_view/wide_tracks.rs`, `power_widths_action`): the four with the
most, each with that length of its track's, the narrowest width and the
place of its longest run, the others counted, and the `net_classes` entry
that routes them at a width. Until 2026-12-10 the line asked for a
connected run of 10 mm: xESC2's phases, 5 to 22 mm each at 0.127 mm in
runs of 2 to 6 mm, were released without a word. It is no gate: the
verdict stays `complete`. `fab-kicad-board` computes the same line from
the board it releases (the project's rules and the board's parts give
the nets, `board_power_widths_action`) and shows it as its first next
action (`fab-manifest.json`'s `thin_power_paths`).

## Necks at narrow pads

The search has two widths per net: its class's, and the neck width
(`neck_width_mm`, by default the project's minimum track width) within
`neck_reach` (1.5 mm) of the centre of every pad of the net that is
narrower than the class's track plus its clearance. The zone does not ask
whether the class's track would fit there; it keeps the search's maps to
two widths, and a net leaves a fine-pitch row where its class would not.

So every track under its class's width is widened again on the emitted
copper (`board_router/neck_widen.rs`, before the supplies; route mode's
`write_attempt`, a layout's `write_kept_board`), for every net and board:

- in pieces of 0.25 mm, each to the widest that keeps every clearance of
  the final model check (`check_copper`), at most the class's width. A
  finding says by how much the copper is too close; the piece gives that
  up, two pieces half each. A width under the class's is written down to
  0.01 mm, and neighbouring pieces within 0.05 mm of each other at one
  width.
- nothing is routed, so the width costs no connection.
- **What holds a neck narrow besides clearances**: the pour model counted
  the pours with the narrow track. A piece comes no closer to the thermal
  spokes of another net's pad than the net's copper (its tracks and its
  pads) already is, and leaves open a passage of another net's fill beside
  it (twice the pour's clearance and its minimum width) that was open.
  Copper the net joins within 3 mm bounds no passage: the fill between is
  a pocket.
- length-tuned nets and coupled pairs stay as routed.

**A minimum per net class** (`net_classes[].min_track_width_mm`) is a
rule: it is the class's nets' `NetRules::width_floor`, as a custom
`track_width` minimum of the project is
(`KiCadBoardRouterConfig::net_width_floor`). The neck class of such a net
has that width, and so has every other pass that draws or narrows a track:
the narrow-signal step, a ball grid's fan-out, a pair's coupled run, copper
reuse (a narrower track is not kept), the neck repair and its hatch and
round-contact variants, the terminal launches, pad bridges and plane
escapes of the open repairs. Clean-up, compaction, the length pass and the
supplies' widening take a routed track's width or a wider one. The result's
project gets a custom rule per class (`net_classes.rs`,
`write_width_floors`), so KiCad's DRC holds the minimum too. KiCad takes
the last rule that matches a track: ours stand behind the project's, but
ahead of them where one sets a track width of its own (an opt, a maximum, a
larger minimum), which then holds in the DRC as before. A minimum at or
below the board setup's gets no rule, which would lower it.

The log's `necks:` line counts the track under its class's width, what
took the class's width and what was widened in part
([experiments/neck-width.md](experiments/neck-width.md)).

## The router inside a layout

A router lives across placement changes (`router/update.rs`).
`Router::update(board)` takes a board with the same nets and classes, keeps
every net whose pads did not move and whose copper is still legal (with
occupancy and history), and `reroute(polish)` negotiates the rest. See
[placer.md](placer.md) for the moves.

## The topological engine (off)

`crates/pcb-topo` routes TopoR's way: wires as sequences of crossings of
one triangulation shared by all layers, pulled taut into arcs.
`{"tuning": {"engine": "topological"}}` in a route-mode config makes one attempt with it
(no ladder, pour nets as tracks, no pairs; knobs under `tuning.topological`, a
wall-clock budget). It matches the lattice router on small two-layer boards
but falls far behind on dense and four-layer ones (video 145 of 371 against
362), so it is not developed further. `{"tuning": {"tighten": true}}` pulls the lattice
router's copper taut where the verifier accepts it (`pcb_topo::tighten`):
2 to 4 % shorter, nothing else changed.

## What the routes look like

`crates/pcb-kicad-route/src/aesthetics.rs` (`score-kicad-board`'s `aesthetics`)
counts bends, stair-steps and pin-row crossings;
`experiments/aesthetics/census.py` adds bundling, jogs, detour and spacing.
On complete designer-tier boards the router has fewer vias (×0.58), less
detour and fewer bends than the designers, but bundles less (×0.38) and has
more jogs (×1.53), staircases (×2.32) and pin-row crossings (×3.13), by the
medians. The step cost has no attraction to neighbours, history pushes
tracks apart, and a 45° sidestep costs about 0.3 mm, so congestion makes
jogs; the bend round, straightening, compaction and the clean-up's pin-row
charge take part of it out.

## What limits the router

The matched designer tier routes the designers' own placements of 109
boards at a layout's routing budget; it passes 76 strict on the nightly of
2026-11-10 ([handover.md](handover.md) has current numbers). What the rest
fail on:

- **The input's (about 10 boards).** The designer's own board leaves the
  same item: duplicated references on tile panels, swapped nets, a class
  wider than its pads, pads a footprint walls itself. They set the ceiling
  at about 99 of 109. Not ours.
- **Congestion stalls (the largest class: 13 boards decided, about 200
  items on 20).** The kept attempt's negotiation stalls with one or two
  nets cycling at the price cap. The trouble repair's exchange closes as
  much as it opens. The designer joins almost all of these on the same placement,
  and on most open nets the router's supply tracks cross the designer's
  path. **No live design.**
- **Fine-pitch rows (second class on 11 boards).** Pin lines fixed the
  phase of exact-fit rows. Crossing pairs (a row neighbour's target on the
  other side) and ways closed by neighbours' vias need a layer change the
  negotiation does not find.
  The corridor search keeps a margin of at least 0.5 µm, so an exact fit on
  the 0.05 mm rung has no way out. Handover open problem 4. **No live
  design.**
- **The budget (about 5 boards).** At twice the work 17 of 27 failing
  boards end unchanged to the item; the leader first took the cheap gains.
- **Probe misjudgment.** A probe's count can rank a rung wrongly (bms's
  plane stubs ranked first by 85 to 86 and it ended 0 to 7 open). Boards
  without probes get pin lines only after the leader's run. Handover open
  problem 3.
- **Odd pads.** Pads under a second footprint of the same reference
  (WLED_Matrix's LDO1, on the designer tier of 2026-11-24 too: the second
  SOT-23 without nets covers LDO1.3's and LDO1.2's centres; `access`
  `start_blocked`, not an escape found and dropped: a plain pad's stubs
  start at its centre, and starting them from the pad's free part was
  measured on 2026-11-07, branch pad-access-starts, WLED 2 to 0 open with a
  pour neck, the designer tier 75 to 75 strict, and not taken); pads
  walled by a warning-rated clearance.
- **The neck reaches 2 mm and needs a full-width node.** A pad whose
  surroundings admit no node for the class's width within 2 mm is dead
  (`no_lattice_node`) even where the net's own copper lies beside it:
  SUMEC_MK_IV's IC2.11 and IC3.11 (+12V, a 2.0 mm class), where KiCad
  accepts a 0.4 mm track of 2 mm to the +12V pad C15.2 (the eval study of
  2026-11-24, docs/experiments/evaluation-representations.md on branch
  fund-eval-representations). A neck stub to another pad of the net,
  merged before routing as kept copper is, would take it; not built.
- **Two-layer pours** are cut up whatever the price: crossings need the
  back layer, and neither `plane_cut_cost` nor `pour_integrity` shortens
  what crosses it; `keep_whole` regions are the tool.
- **The spoke model's gaps:** spoke ends a few hundredths from a track,
  thermal vias on a layer with no pad of their number, `thru_hole_only`
  zones, per-zone fill settings, teardrops.
- **Differential pairs on dense boards:** links stay in conflict through
  the whole negotiation (jetson, left_io); open stubs at straight ends need
  a stub reserved in the negotiation; a link's route that changes layer
  and turns back under itself flips the pair's order and is refused (the
  search does not know a link's direction through a via; one to three
  links a layout of the hdmi-mipi-bridge,
  docs/experiments/pair-coupling.md); groups of several pairs, coupled
  branches and per-layer widths within a run are not done.
- **Lengths:** no room for bumps in a dense bus; a net over its maximum may
  stay over.
- **Parallelism:** batches need disjoint windows, so on large boards with
  long nets the negotiation is nearly single-threaded.
- **Geometry:** a 45° lattice, parallel diagonals quantised to pitch/√2, no
  arc output outside `tuning.tighten`.
- **Rules not modelled:** a clearance loosened only inside an area or
  courtyard (ChengminLi's YPS jumper pins stay unreachable), creepage,
  rules in time units, one edge and hole clearance per board, pair rules
  for pours, `.kicad_dru` via-type rules.

## Measuring a router change

The protocol is in [handover.md](handover.md) ("Working on it"),
[benchmarks.md](benchmarks.md) and the tasks
[README](../benchmarks/agent-tasks/README.md). In short:

- **Fingerprints** (Castor, k30-SBC, jetson, Sisu; route mode, a quarter
  budget): a change that should not move routes leaves them identical.
- **Expansion tier** (46 boards, route mode, 8 × 1): the router's
  regression tier.
- **Matched designer tier** (109 boards, the designers' placements at the
  layout's routing budget): what the router loses on placements known to
  be routable; judged by the strict rule.
- **Short tier** (12 layouts) when the change touches a layout's routing.
- Route mode on fixed placements (`--route-from`) for router questions,
  with the work rate pinned (`3.15e6,150e6`); CPU claims by pinned
  simultaneous pairs ([profiling.md](profiling.md)).
- A new default needs the tiers not worse and no strict pass lost.

## Tried and rejected

One line each, so they are not tried again without a new reason. Removed
code is in git history.

- Jacobi-style parallel routing of overlapping nets: converges far worse.
  Speculative routing of later batches: too few routes survive, since a
  congested area's nets reroute one after another.
- Capacitated corridors (a global route with hard capacities, learning from
  misses, guiding the search): tier 616 against 588 unconnected; misses are
  too rare to learn from. The tile-graph plan as the negotiation's guide
  (`global_routing`): no gain over the tile corridors; removed 2026-11-10.
- First-pass A* corridors from a prior board's trace centerlines (2026-11-19):
  the July C4 edit took 42,948,037 expansions cold and 42,967,064 guided.
  The `interf_u` net rename went from 103,032,899 to 145,194,570 expansions
  and added 12 vias and 292 mm of trace. Both pairs reached zero native opens
  and zero new strict errors. Verified copper retention checks and keeps
  eligible tracks and vias before routing the remaining opens.
- A price for a via among pins that does not depend on planes (2026-12-10;
  [supply-planes](experiments/supply-planes.md), "The fifth round"): the
  share of the nearby pads' directions a via's keep-out covers (expansion
  tier 506 to 753 unconnected), the same for pads in conflict only (open
  terminals 1056 to 1285), ten times the price on another net's short link
  (506 to 513 with one strict pass fewer, hdmi-mipi-bridge one link short,
  three of the night's six lost designer boards back). Each kept
  MokyaLora's vias out of U2's pin field.
- Fixed escape stubs for fine-pitch rows before the negotiation
  (`escape_stub_mm`): no gain; removed 2026-11-10.
- Bus bundles (`bus_bundles`: buses of four or more nets routed first,
  side by side, in one corridor): the bus boards 433 to 457 unconnected,
  the expansion tier 625 to 721; removed 2026-11-10.
- Island stubs (a track into an island so its spokes count): only silenced
  KiCad's island finding. Hard thermal guards and stitching vias during
  the negotiation: worse.
- Thermal guards in the pad's own frame: Hub −6 connections.
  `via_reduction_keeps_spokes`: k30-SBC lost its via round, +5 starved.
- `fixed_plane_stubs` or `plane_skeleton` as defaults: take room;
  conditional rungs only. `pour_integrity` on the fence: no whole pour.
- Renegotiating the residue in a window around the open nets: stalls at
  the price cap like the board; 20 to 20 strict on 54 boards.
- The last connections: a last pass with ejection chains three deep, pour
  nets and board-wide victims closed nothing on the 12 near misses. 24
  victims instead of 12: mixed. Victims on their corridors only: lost MegaDrive.
- Fan-out before negotiation (one way out per dense pad, reserved by a
  cost): moved which pad of a crossing pair stays open; −3 passes.
- Crossings decided in the repair (one net of a crossing pair dives beyond
  the neighbours' tips): on Quanta75 every via landed on another layer's
  routes.
- Prepared fan-outs for fine-pitch rows (fixed exits with dive vias):
  closed-row items 113 to 61, strict 10 to 5 on 16 boards.
- Pin lines in the channels too (RP2040_base 5 to 12), or only for parts
  with a missed exit (−3 passes).
- A lattice chooser counting pocket corridors: one axis cannot open a 2-D
  pocket. Contact starts for plain pads: 75 to 75 strict.
- Cutting every negotiation between batches (not only probes): ZSWatch 3
  to 9.
- A global `bend_cost` of 0.3: the round's gain at +18 to 25 % CPU, −3 passes.
  Three bend rounds: 2.6× the work for 3 % fewer jogs.
- A hug discount in the search: length +1.6 %, more staircases, +4
  unconnected. Compaction inside the straightening: the pour check undid
  whole nets. A stair-step search after straightening: no gain, +5 to 8 %
  CPU.
- Pairs: pre-routed coupled runs (took room); links first in the routing
  order (−19 coupled, −17 connections); crossovers where the router routes
  the stubs (walled pads); split ends between far P and N pads (never
  coupled, cost full links); launches turned for their stubs or preferring
  clear approaches (lost pairs and connections); a probe after the race
  switching the plan off (a probe does not predict the first route).
- A hard layer mask for skew groups (cost connections); `length_rule_layers:
  rule` (no gain); a congestion share for length-bounded nets (more open).
- The lattice A* on a GPU (wgpu prototype): projected gain under the 20 %
  bar.
- Freerouting as an in-tree backend: removed; `benchmarks/github/freerouting.py`
  runs the jar headless, and the head-to-heads stand.
- A learned congestion predictor (a CNN on rasterised placements, trained
  on 75 s probes) as the race's pre-ranker: no better than RUDY among seeds
  of one board, because the probe it learns from is itself noisy (two
  probes agree at about 0.44).
- The coarse global route's soft overflow as the race's pre-ranker (the
  congestion score `global`): the dense boards 1096 to 1140 KiCad
  unconnected against RUDY; removed 2026-11-11.
- Shorter pieces for the supply widening (0.25 mm for 1 mm, 2026-12-10):
  the power paths' track under the least width on the expansion tier 40 %
  to 36 % for twice the widening's time; with the one-sided step at
  0.5 mm 33 % to 31 % and one board with a connection more open (another
  attempt won). The one-sided step alone is kept
  ([experiments/power-paths.md](experiments/power-paths.md), "Thin
  remainders"). A local re-route of a thin section at the width was not
  built: 5 % of the paths' track is thin and farther than 3 mm from a
  pad of its net.
