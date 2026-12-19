# The placer

The placer puts a board's movable footprints where the router can connect
them. It has two layers:

- `crates/pcb-placer` is the core. It knows bodies, pins, nets, an outline
  and constraints, and nothing about KiCad. Its entry point is
  `pcb_placer::place` (`lib.rs`).
- `crates/pcb-kicad-place/src/board_placer/` lowers a KiCad board to the core's
  `Problem`, runs several seeds, picks one, writes the placed board and
  `board-placer.json`. Its entry point is `place_kicad_board` (`place/`).
  The layout (`board_layout.rs`) adds the race: it ranks the seeds'
  placements, probes the best ones with the router and routes on with one.

Two commands use it:

```sh
# Placement alone: the placed project, placement.html (an animated playback)
# and board-placer.json.
pcb-maker place-kicad-board <source-dir> <board-id> <out-dir> [layout.json|placer.json]

# Placement, the race and routing.
pcb-maker layout-kicad-board <source-dir> <board-id> <out-dir> <router.json> [layout.json]
```

Given a layout config, `place-kicad-board` places exactly as the layout
would (`placement_check_config`: the budget share, the seeds, the router's
rules), so its yes is the layout's. Every key of `placer.json` (the
`placer` object of `layout.json`) is in the
[configuration reference](config-reference.md); the constraint language
is in [constraints.md](constraints.md). After the first route the coupled
loop nudges congested parts within the placement's level
([router.md](router.md)), pin swaps run once if the layout names them
([pin-swap.md](pin-swap.md)), and the polish places the reference and
value fields (`labels.rs`, `silk_fields.rs`).

Terms used throughout:

- A **held** (fixed) part keeps its pose; a **movable** part may move and
  turn. A part's **body** is the box or disc it occupies (courtyard and
  pads); its **halo** is room kept around the body for its pins' escapes.
- A **level** is one step of the relaxation ladder: the halos, spacing,
  grid and body shapes the legaliser keeps. Level 0 is the most generous.
- **Work** is the placer's unit of effort; every budget is in work, not
  wall time ("Placement work against the CPU").
- The **passives** are two-pad resistors, capacitors, inductors, ferrites
  and fuses, and resistor or capacitor arrays (`skeleton_passive` in
  `board_placer/skeleton.rs`); the **active parts** are the others.

## The pipeline at a glance

In the order the code runs, for one board:

1. **Prepare and lower** (`prepare_board` in `board_placer/place/prepare.rs`,
   `lower_placement` in `board_placer/lower/`): read the board in
   canonical order, resolve constraints and the project's rules, build
   bodies, pins, held parts, halos, net weights, obstacles and relations.
2. **Panels and cost terms** (`place_kicad_board`): detect copies or
   sub-boards; attach escape demand and ratsnest crossings.
3. **Seeds** (`race_seeds`, `board_placer/seed_race.rs`): place
   `tuning.placement_seeds` seeds in a pool, each by `pcb_placer::place` (plain),
   `pcb_placer::skeleton::place_skeleton` (the race over skeletons) or the
   panel placers (`panel::place_copies`, `sub_boards::place_sub_boards`).
4. **Inside `place`** (`pcb-placer/src/lib.rs`; its stages in `place/`: `start.rs`, `levels.rs`, `finish.rs`; the global placement's in `global/`, the anneal's in `anneal/`): fit the halos, start from
   canonical angles, global placement (`global.rs`, from the netlist start
   in `initial.rs`), walk the relaxation levels (anneal in `anneal.rs`,
   legaliser in `legal.rs`), then refine, repair relations and align the
   best level's placement (`finish`).
5. **Pick**: sort the seeds by the placer's key; write the first, return
   the other legal ones as alternatives.
6. **Race** (`layout_kicad_board`, layout only): rank the placements by
   RUDY and crossings, probe the best three with the router
   (`tuning.congestion_probes`, `race_probes` in
   `board_layout/candidates.rs`; fewer where the final route would keep
   less than `RACE_MIN_FINAL_SHARE`, 45 %, of the budget:
   `race_probes_that_fit`), route on with one. The run's status line
   says so ("a probe route of each of the best-ranked placements"): not
   every seed of the pool is probed.

## Work, budgets and determinism

### Placement work against the CPU

Every legality test, anneal move and wirelength evaluation books work
(`pcb_placer::work`, `add_work`, thread-local). Budgets are work limits:
`Config::work_limit` stops new levels and anneal stages, and `out_of_work`
lets the legaliser, eviction, refinement and repair passes stop inside a
pass. Work turns into seconds at `work_per_second`: 150 M units a second
on one thread of the reference machine (`REFERENCE_WORK_PER_SECOND`),
on every machine unless `PCB_WORK_RATE` pins another rate (see
[router.md](router.md) for the machine's rates). Because budgets count
work, a busy or slower machine places the same way; the wall clock only
guards the layout (`wall_guard`).

The layout gives the placement 40 % of `total_seconds`
(`PLACEMENT_SHARE`): 600 s of work at the default 1500. Each seed gets that
budget (`KiCadBoardPlacerConfig::work_seconds`). `place-kicad-board` uses
the same unless `PCB_PLACER_WORK_SECONDS` sets another.

`PCB_PLACER_DEBUG` prints each phase's work against its thread's CPU
time (near 1 when calibrated). Check mode (`PCB_PLACER_CHECK_OVERLAP`, and
debug builds) checks every cache against its direct computation without
booking work or drawing random numbers, so it places the same way.

### Order independence

A placement must not depend on the file's order or on the angles the
parts held when read (two saves of one design once placed 103 of 130
parts elsewhere). So every command that places or routes reads the board
through `canonical_order::parse_board` (footprints by reference, their
items sorted); the orientation search starts every movable part at the
first of its sorted angle options (`tuning.orientation_search`, on;
`orient::canonical_start`), so an import at 0 degrees and the designer's
angles place alike; and which seeds run and are kept depends on their work
alone (`race_seeds`: seed k is kept while the seeds before it used less
than the budget, three at least), not on threads or finishing order. A
layout is deterministic in its input, binary, settings and work rates.

## Lowering a KiCad board

`prepare_board` resolves `constraints.json` and fills what the config
leaves unset from the project's rules: the clearances (copper, a custom
rule's pad-to-pad, copper-to-edge, hole, mask), and whether courtyards may
overlap (`tight_bodies`), holes in a courtyard are an error and silkscreen
over a part is an error. The layout passes the router's clearances
instead (`layout_placer_config`). Outline, keepout and side constraints
change the board before it is lowered.

`lower_placement` (`board_placer/lower/`) then builds the
`pcb_placer::Problem` (`problem.rs`):

- **Bodies.** A body is the courtyard and pad extent, a box or a disc
  (`local_body`, `footprint_bodies.rs`). A part whose courtyard covers little of
  that box is **hollow** and blocks with its pads and courtyard pieces
  only (others may sit inside a shield's outline). A through-hole part
  blocks the far side with its holes and pads, a part with a courtyard on
  both sides (a hot-swap socket) with that courtyard too. The **tight
  body** (fabrication outline and pads) is used only where the project
  lets courtyards overlap.
  A plated drill whose annulus is too small to cover the board's
  hole-to-copper clearance keeps the additional space clear on both
  sides. Slotted drills use their length, diameter and angle.
- **Angles.** A movable part may take any quarter turn (`tuning.keep_rotation`
  false) unless a `rotation` constraint restricts it.
- **Sides.** No stage of the placement changes a part's side. `front` and
  `back` constraints set it, and before the placement the tool chooses
  the side of the free surface-mount parts when the front is over the
  room's target ("Sides chosen by the tool").
- **Held parts.** A part is held when it is locked, has no net, or sits
  where the designer put it on purpose: its body leaves the outline, it
  reaches within `tuning.edge_keep_mm` (3 mm) of a rule area that forbids
  footprints (an antenna module at its keepout), or it is a through-hole
  part with at least four pins (a connector, a header) within
  `tuning.edge_keep_mm` of the outline. `fixed` and `fixed_patterns` add
  explicit holds that apply with `move_all`. `free` releases default
  holds. The placer, the keepout constraints and the free
  dimension share one decision (`placement_constraints::held_parts`).
- **Halos.** Each part keeps `ceil(pins / pins_per_halo_track)` tracks of
  `tuning.track_pitch_mm` free around its body (8 pins a track, 0.65 mm), at most
  `tuning.maximum_halo_mm` (4 mm), times `tuning.halo_scale` (1);
  `tuning.halo_overrides_mm` replaces the rule per reference. Halos count as body
  for spacing and density. A PCB routes in the plane it places in, so the
  room for a part's escapes has to be reserved at placement time.
- **Spacing and grid.** Bodies keep `tuning.spacing_mm` (0.5) apart, never less
  than the largest copper clearance, on a `tuning.grid_mm` (0.635) grid,
  `tuning.edge_margin_mm` (0.5) from the outline.
- **Obstacles.** Cutouts keep copper an edge margin away; bodies may reach
  over them (a connector's pegs). A footprint's own Edge.Cuts loops (a key
  switch's peg holes) move with it (`Component::slots`). Rule areas that
  forbid footprints are obstacles, those forbidding only pads keep copper
  out. A footprint's own rule area goes with it
  (`obstacles.rs::add_footprint_rule_areas`): of a held footprint it is
  an obstacle like the board's; of a movable one it blocks, on the
  footprint's side, as its body does (the part blocks with its body's
  box and the area's, `hollow`; one that forbids pads only keeps other
  parts' pads out, `hole_rings`) and on the other side as its far side
  (`far_side`, `far_copper`). RP2350 Duel's radio module has a body of
  15.5 x 11.8 mm in a rule area of 36 x 21 mm that forbids footprints,
  pads and tracks: with the body alone two capacitors lay in the area,
  unreachable. The area of a part that reaches over an edge with it
  (`overhang`) lies outside the board and is left out. Board copper
  graphics are obstacles; a footprint's own copper and
  mask graphics are part of its body (`tuning.mask_openings`, on: an RF module's
  mask opening once took parts whose pads KiCad flagged as mask bridges).
- **Mask openings of pads.** Two pads' openings must keep the mask's
  least web apart (KiCad's solder_mask_bridge), each opening its pad's
  expansion wide: the pad's `solder_mask_margin`, else its footprint's,
  else the board's `pad_to_mask_clearance`, each replacing the next
  (KiCad's order). The board's alone is `pad_mask_gap`, which pads keep
  at KiCad's legality. A pad whose own margin (or its footprint's)
  reaches past the copper clearance keeps other parts' pads its opening
  plus their expansion plus the web away at every level, on its side (a
  ring, `Component::hole_rings`) and on the far side where it opens the
  mask there (`far_copper`); `mask_reach` in `lower/footprint.rs`.
  vaio_re's J1 opens the mask 1.625 mm around its mounting holes: parts
  on both sides sat in the opening and bridged.
- **Footprints without a courtyard.** Such a part blocks other parts
  with its copper and holes only, unless its pads stand in rows of pins:
  then a body fills its pads' box, and it blocks with that box
  (`tuning.solid_pin_rows`, on; `pads_in_pin_rows`). A row is three or
  more pads at most 2.6 mm apart; the pads stand in rows where rows hold
  three quarters of them (a QFP, an SOIC, a header) or where one row has
  four pads or more and the footprint draws a part, any line on a
  fabrication, silkscreen or drawing layer (a card socket's or a
  shielded connector's contacts, with its shell's lugs and pegs around
  them; a castellated joint between boards is pads alone and has no
  part), unless a fabrication outline that goes around says the part
  covers less than half of the pads' box (a jog switch beside its
  header's row; `contact_row_body`). A footprint that draws nothing
  also has that body where pads of one number, the legs of one piece of
  metal, stand around all its other pads (`shell_around_pins`: a
  module in a shielding can with its tabs around its pins; a can's
  frame alone, with no pin inside, stays open for the circuit it
  shields). A key switch or a
  hot-swap socket has neither, and its key's diode may sit between its
  pads. Designers' boards say the same
  ([experiments/courtless-body.md](experiments/courtless-body.md)): of
  651 courtless footprints with a body by this rule, 16 hold another
  part inside their pads' box on their side; 348 key switches hold one, and
  none of those has such a row. A fabrication or silkscreen outline is not used
  as the body: few courtless footprints draw one that goes around, and
  a third of the key switches that do hold a part inside it. Rows of
  drilled pads whose box covers at least half of the outline's box and
  leaves less area beside it than the bodies of the other footprints on
  their side take are no body either (`perimeter.rs::frames_parts`;
  surface pads stay a body, a module soldered flat covers what lies
  between its castellations): they are the
  board's own rows or the carrier its parts stand in, and block with
  their pads and holes, parts with holes between them too (nrfmicro's
  `pro_micro`, two rows of twelve holes on a board of 18.1 x 33.3 mm
  with every other part between them). A body that is real leaves the
  other parts room, so a socket on a board that has it stays a body
  (the rule changes no footprint of the benchmark's 109 designer
  boards). On an outline the tool
  sizes the rows are a body still: the size comes from the bodies. A
  footprint of pads only that frames other parts on a board with room
  beside it (a carrier's outline) is declared with `hollow` in
  constraints.json.
  Two courtless parts keep the boxes of their pads and outlines apart
  (`Component::courtless`) unless one is at most a quarter of the other
  (a diode under its key switch). Without this, rows of courtless key
  switches interleaved, pads in each other's peg holes.

### Net weights

A net's weight in the wirelength is `min(1, 3 / (pins - 1))`
(`board_placer::net_weight`): 1 up to four pins, 0.16 for a 20-pin rail,
so that power nets do not collapse the layout. Nets designers keep short
count three times (`keep_short`: names with a token for a switch node,
feedback, bootstrap, RF or antenna feed, or a crystal pin). Nets named
`unconnected-(...)` pull nothing (`placer_net`). The same weights hold in
every stage.

### The board's own texts and silkscreen graphics

A text or silkscreen graphic the input placed is an intent (header pin
names, a logo): it stays, and parts keep off it (`keep_board_marks`, on;
`board_placer/marks.rs`). Each **mark** is an obstacle on its side: texts
on silkscreen and copper by their box, silkscreen graphics by their
strokes in clusters (one spanning most of the board is left out); parts
meet silkscreen marks without their halo. A mark on a movable part at its
input pose belongs to that part (`attached_marks`). A part that finds no
room off the marks may lie on them (`seat_on_marks`; `parts_on_marks`),
which ranks below a placement without. Where the project does not rate
silkscreen over a part an error, marks are no obstacle at the last level.
The polish later moves only the parts' own reference and value fields.

### The far side of a via in a BGA's pad

Where the router will put a via in an enclosed BGA pad (the designer's
vias in its pads, or the router's `via_in_pad`), the via goes through the
board, and parts on the other side keep off it as off a through-hole pin
(`tuning.via_in_pad_far_side`, on; `far_side_of_vias_in_pads` in `lower.rs`).
The same holds for the via sites of a prepared BGA fan-out
(`far_side_of_fanouts`). A board without such a footprint lowers as
without the setting.

### Room around grid arrays

Around a grid array whose inner balls the router's fan-out serves with
dog-bones (`bga_fanout`), other parts keep off a band on the array's side
for the surface escapes of its outer rings and off the far side under and
around it for the via ring, where only the array's own decoupling
capacitors may sit (`bga_room`, on; `room_around_arrays` in `lower.rs`;
`Problem` field docs in `problem.rs`). Held parts in the band stay and are
reported (`array_rooms`). On Glasgow's BGA-121 this took KiCad's
unconnected from 343 to 262 over three seeds; no other task board moved.

### Length maxima

For a net with a `length` rule maximum (the project's `.kicad_dru`),
every two of its pins on different parts are kept within 0.8 of it
octilinearly by a soft penalty, and within the maximum by one no
wirelength pays for (`length_maxima`, on; `length_windows`): the router
cannot make a net shorter than its pads lie apart. The rules come from the
router's configuration (`router_rules`: layout and place check only).

### Length minima

For a net with a minimum on two parts, their pins are kept at least half
the minimum apart (`length_minima`, off; `LENGTH_FLOOR_SHARE`): meanders
cannot make up a minimum when the pads are too close. Off: the lengths
improved on both measured boards, but one lost connections.
`board-placer.json` reports the held rules (`length_rules`).

## Constraints and automatic relations

Constraints come from `constraints.json` (see
[constraints.md](constraints.md)); `apply_constraints` in
`placement_constraints/` lowers them into `pcb_placer::constraints`:

- **Hard** constraints (edge, region, overhang, rotation, rows as
  followers of a leader) are part of legality: the global placement's
  clamp, the anneal, the legaliser and the refinement keep them.
- **Relations** (`near`, `relative`, `apart`, length windows) are soft: a
  penalty in millimetres of violation times `constraint_weight` (50 mm of
  wire per mm missed), and a force in the global placement. The report
  says per constraint whether it holds and by how much it is missed.

Before placing, `placement_room::outline_holds` refuses what cannot fit
at all as an input error (exit 2): a row longer than the outline in every
orientation it may take, parts held at one edge that need more length
than the edge has.

The lowering adds **automatic relations** (`auto_decoupling`, on;
`board_placer/decoupling.rs`) unless a user constraint names the part: a
capacitor between a rail and ground within 2.5 mm (`decoupling_mm`; bulk
capacitors of 4.7 uF and more 5 mm) of a supply pin of an IC on its rail;
a crystal within 3 mm of the IC pins it drives; a switcher's inductor
within 3 mm of a pin whose function says it switches; ESD protection
(told by its value in either spelling, a property or the `fp_text value`
of KiCad 6 and 7; `quality::esd_protector`) within 3 mm of a connector
pin on the lines it guards, on its supply only where it guards no line
([esd-recog.md](experiments/esd-recog.md)). A fitted capacitor's
candidates leave out the ICs the board marks as not fitted (`dnp` in the
footprint's `attr`) while a fitted IC has a supply pin on the rail; such
an IC is placed and routed like any other and is no row of the reports
below.

Which IC of its rail a capacitor goes to is the placer's choice: the
netlist does not say which IC a capacitor serves, and its relation names
the first supply pin of every IC of the rail. One small capacitor dealt
to every IC from the netlist (one relation to one pin, 2026-12-16) was
removed on 2026-12-19: it lost connections on eight boards of the
nightly sweep
([decap-place.md](experiments/decap-place.md)).

After the refinement a two-pin part with an automatic relation whose
other pad lies nearer to the pin it ended at makes a half turn about its
body's centre where that is legal (`facing::face_pins`): the capacitor's
pad on the rail faces the supply pin, its ground pad the open side. A
board on which no capacitor ends turned away is placed as before.
The turn is made for every such part, also one that ended millimetres
from the pin among the rail's other capacitors. Two narrower turns (only
a part whose turned pad has that pin as its nearest of the rail; only
where the two pads' distances to their nets' nearest pins do not grow in
sum) were run on 13 boards on 2026-12-19 and left more open (127 and 128
unconnected items against 90), so the rule stayed; where a board loses a
connection with the turn (WLED_Matrix) it is the placement race keeping
another of its three placements, not a capacitor in the way
([decap-place.md](experiments/decap-place.md)).

The relations are soft (they cost wirelength where missed), so a
capacitor can still end away from its pin, and the placer may gather a
rail's capacitors at a few of its ICs and leave others without. The placement reports it:
`board-placer.json`'s `decoupling` lists each capacitor with the pin of
its rail it ended nearest to (each IC's first), the pad-to-pad
distance and the closest the two footprints allow (`decoupling_seats`),
and the verdict's `decoupling_at_pins` gives the count and distances per
IC and names the ICs no capacitor ended nearest to
([decap-place.md](experiments/decap-place.md)).

### Decoupling at the pins

`decoupling_near` (off) anchors each capacitor at the nearest of every
supply pin of its rail, not each IC's first, at 1 mm, and legalises a near
part right after its anchor. An RP2350 board's capacitors within 3 mm of a
pin went from 14 % to 50 %, but the dense boards routed no better and the
OpenESC boards' capacitors moved away.

### Pair chains

A differential pair is two nets KiCad's name rule pairs, and the *chain*
they belong to (`pcb_kicad_route::pair_chains`; the verdict's long-chain
line uses it too, the router plans named pairs only): the pair continues through a series part on each line
(two two-pad parts of one kind by their references' letters, the same pad
on the pair, the nets behind them two more lines with at most six pads
each) to the nets behind them, whatever those are called (`/HDMI_D2_P` at
the socket, `/tmds_d2_p` at the FPGA), and on through further series
parts. A stage behind series parts counts only where a part carries both
of its lines or it leads on to such a stage: two lines that part ways
behind their resistors are no pair there. Where a line has two candidate
parts none is taken.

The placer places a chain's series parts as **pair rows**, from the
netlist alone. It does not weigh the chain's nets: three times the weight
(the class of the nets designers keep short) was measured and removed
(docs/experiments/pair-placement.md: it did not bring the tester's FPGA to
its socket and lengthened the chains at one seed of three).

### Pair rows

`pair_rows` (unset: on where the router's `diff_pairs` is on, `pair_rows_with`; `board_placer/pair_rows.rs`, `facing.rs`) places the two
series parts between two stages of a pair chain (AC-coupling capacitors,
series resistors, ferrites: two free parts of one footprint on one side)
as a `row` of two, as designers do (over the 109 sweep boards the two
parts are 1.1 mm apart in the median on the designers' boards and within
3 mm for 84 %; without rows ours were 5.1 mm apart and within 3 mm for
23 %: [pair-placement.md](experiments/pair-placement.md)), and so that
the router can couple the pair through them. The pitch is the pair's
track width plus gap, at least the courtyards' width; after the
refinement each row turns to face its pair's source and destination
(`facing::face`).

Pair rows use mobility after the brief takes effect, including
`move_all` for footprints parked outside the outline after import.
The parts may have an explicitly required common face. Locks, explicit
holds and other authored placement relations keep parts out of inferred
rows. The layout carries the placed row definitions
through routing. Each `pair_row` status checks the saved origins and
relative angle, and `distance_mm` gives their measured separation.

## Global placement

`global::global_place` follows ePlace/RePlAce. A body's area (halo
included) is charge; the potential solves Poisson's equation on the
board's box spectrally (`Field`, a cosine transform), so the spreading
force acts at a distance towards free space. The area outside the outline
and the held bodies is fixed charge; a two-sided board has a field per
side. Wirelength is the weighted-average model on true pin positions.
Nesterov's method with a Barzilai-Borwein step minimises `wirelength +
lambda * density` while `lambda` grows until the overflow is below
`stop_overflow`. Every `rotation_interval` iterations, once the overflow
is below 0.75, each part takes the angle that minimises its nets' half
perimeter (`choose_rotations`).

Every part on a PCB is large next to a density bin, so the density target
is 1 (a lower target is never met; the overflow plateaued at 0.24 to
0.40): bodies exclude each other, and the halos and filler charge decide
the whitespace between them.

`GlobalConfig` (`global.rs`) defaults:

| field | default | meaning |
| --- | --- | --- |
| `bins` | 64 | density grid per side |
| `tuning.whitespace_fill` | 0 (a placer.json key) | share of whitespace taken by fillers; 0 spreads the parts, so the spare room lies between them (a 0.6 fill left 20 open on a board where 0 left 11) |
| `stop_overflow` | 0.04 | stop once the overflow is below this (after 20 iterations) |
| `max_iterations` | 1500 | cap |
| `stall_iterations` | 0 (100 under the skeleton race) | stop when the overflow has not fallen below `stall_factor` (0.98) of its least for this many iterations |
| `fit_turns` | false (true under the skeleton race) | never turn a part to an angle at which it is longer than the board |
| `lambda_growth` | 1.03 | density weight growth per iteration |
| `rotation_interval` | 15 | iterations between rotation updates |
| `rotation_net_limit` | 24 | larger nets do not vote on rotations |
| `stacks` | `Stacks::BANKS` | which netlist stacks are glued (below) |

### The global placement's start

The descent starts where the netlist puts the parts
(`initial::quadratic_start`, RePlAce's initial placement): the centres
that minimise the nets' quadratic wirelength in the bound-to-bound model
with the held pins as anchors, by conjugate gradients, linearised again up
to 12 times. A part an edge or region holds is projected there and
anchored, so its neighbours follow. A tenth of the old start noise
(`NETLIST_NOISE`) breaks ties. A part with its own start (a panel copy's)
begins there. Started from one point with noise, the descent had spread
the parts in the noise's order and the wires never rearranged them (see
"Where the arrangement is lost"). The netlist start passed the full
protocol: KiCad unconnected -6.8 % (p 0.020), no strict pass lost.

### Banks on a wide bus glued through the descent

The quadratic solve puts parts on the same nets on one spot: it cannot
tell eight memory modules on one bus apart. `spread_stacks`
(`global.rs`, `stacks.rs`) finds such **stacks** at the solved centres
(parts on one side whose nets have enough in common and whose bodies
overlap) and spreads each into a **bank** of cells at its pitch, in the
shape that adds the least wire (`stacks::bank_columns`). A bank is
**glued**: it moves as one body through the descent (its members' forces
summed) and keeps its members' angles. The default rule
(`Stacks::BANKS`) glues banks of three or more parts with three or more
nets that share nine tenths of their nets and at least 24 of them: a
memory's address and data lines. On the video board this took KiCad's
unconnected from 92 to 0 by the median.

The rule is narrow on purpose: a bank spread only at the start is undone
by the descent where no wire holds it; the anneal takes glued banks of
capacitors on a rail and ground apart; glued pairs only redraw the board;
the broad multi-net rule lost on several boards. After the descent a
bank's parts are ordinary parts.

## Relaxation levels, anneal, legalisation and refinement

`pcb_placer::place` (`lib.rs`) first fits the halos (`fit_halos`): they
shrink in eighths, the small parts' first, then those of parts with at
least `MANY_PINS` (10) pins, until each side's movable bodies, halos and
spacing take at most `tuning.maximum_utilization` (0.6) of the area its held
parts leave free. A crowded board cannot afford full halos, and the
many-pin parts' escapes need the room most. After the canonical angles and
the global placement it walks the levels from `Config::first_level` until
one seats every part or the work runs out, finishes the best placement
and reports `unplaced`, `illegal`, the constraints and the level.

The relaxation levels, loosest comfort first (`relaxation_levels`):

| | halos (many-pin / other) | spacing | grid | other |
| --- | --- | --- | --- | --- |
| 0 | 1 / 1 | full | `tuning.grid_mm` | |
| 1 | 0.5 / 0.5 | full | `tuning.grid_mm` | |
| 2 | 0.5 / 0 | full | `tuning.grid_mm` | |
| 3 | 0 / 0 | full | `tuning.grid_mm` | |
| 4 | 0 / 0 | copper clearance | `tuning.grid_mm` | |
| 5 | 0 / 0 | copper clearance | 0.1 mm | |
| then | | | 0.1 mm | bodies closer to the edge, as far as their copper allows (if any part has an inset) |
| then | | | 0.1 mm | tight bodies (where the project lets courtyards overlap) |
| then | | | 0.1 mm | the edge margin down to the rules' copper-to-edge clearance |
| then | | | 0.1 mm | parts held at an edge need only their copper on the board (a card edge in its tab) |
| last | | | 0.1 mm | courtyards may touch where their copper keeps the clearance, judged by KiCad's legality |

The level a placement ends at is reported, and every later move (the
coupled loop's) keeps to its rules (`Relaxation::apply`).

A level is skipped where no placement can seat every part at it: the
bodies with its spacing need more area than a side has (`overfull`), or
one part fits the outline's box at no angle it may take with the margin
it keeps from the edge at that level (`misfit`: the edge margin, less
its copper's inset from the level on that lets bodies near the edge).
A header as long as the board (UPduino's two
rows of 24 pins, 62.0 mm on 62.0 mm, their copper 0.9 mm inside the
courtyard) fits from the inset level on; before, the levels ahead of it
annealed and legalised in vain, and the placement kept was the fifth
level's, two short of it. The test is of the outline's box, a necessary
condition. The
skeleton's first level is found the same way (`first_fitting_level`).

**Bodies over the edge.** From the inset level on, the body of a part
that no `edge` entry holds may pass the board edge as far as its copper
keeps the level's margin from it (the copper-to-edge clearance at
KiCad's legality), and by 0.5 mm at most (`COURTYARD_MARGIN`, the most
a courtyard keeps around a part in KiCad's libraries): what lies beyond
the edge is then room the courtyard keeps for a neighbour, not the
part. KiCad checks copper against the edge, not courtyards. A pin
header whose courtyard is as long as the board, on an outline with
rounded corners, is seated that way (UPduino's two headers,
[experiments/outline-fit.md](experiments/outline-fit.md)); a part whose
pads reach its courtyard's side keeps the margin as before. On a board
without any placement constraint the body may pass the edge by all of
its copper's inset, as it did (not at KiCad's legality). A part an
`edge` entry holds follows that entry (`flush`, `overhang`).

**At each level**, a fresh anneal runs from the global placement's poses
(`anneal::anneal`), pair rows turn to face their pairs
(`facing::turn_to_face`), and the legaliser seats every part
(`legal::legalize`). Parts that found no room go first in a second pass
(`legalize_first`); a few still without room (at most a fiftieth of the
parts, three at least) take a spot from movable parts, which find new ones
(`evict_for`); the rest may lie on the board's marks (`seat_on_marks`).

**A looser level keeps what the level before placed**: what was legal
stays legal, so only the parts without room look for a spot
(`legalize_keeping`), then eviction, then (at the edge and courtyard
levels, where nothing else is left to give) up to four passes with the
stuck parts first from the anneal that gave the kept placement
(`legalize_stuck_first`, `STUCK_FIRST_PASSES`). A level with a finer grid
or tighter bodies is a new problem and gets a fresh anneal too, which may
beat the kept placement.

**Packing along an edge.** If eviction leaves a part held at an edge
without room, the legaliser tries sliding the movable parts held along
that edge together. It keeps their order and seeks a legal slot for the
stuck part. The placement work budget and a per-attempt limit cap the
scan.

**Shortcuts**, each for a case that used to waste the budget: a level
whose bodies need more area than a side has is skipped (`overfull`); where
even the last level is overfull or the parts cannot lie side by side in
strips of the board (`strips_overfull`: 34 keys of 18 x 17 mm on 80 x
40 mm, 96 % by area), no packing exists, the parts are seated without an
anneal and the report says `overfull` with a suggested outline, in seconds
instead of ten minutes; with many parts without room and too little work
for every level before the tight bodies, the walk jumps to them
(`skip_to_tight`); with few parts without room and the same grid and
bodies, the next level does not anneal again.

### The anneal

`anneal::anneal` lets all parts negotiate the global placement's
overlaps: greedy largest-first legalisation exiled the small passives and
doubled the wirelength. Moves, quarter turns (15 %) and swaps (12 %) are
judged on weighted wirelength, relations, 1000 times the hard-constraint
violation, the ratsnest crossings and an overlap penalty growing from 0.5
to 400 mm of wire per mm². It starts cold (temperature 0.3, times 0.975 a
stage) so the global result is refined, not scrambled. Defaults
(`AnnealConfig`): 160 stages, 40 moves per part a stage, a move radius
from 6 % of the board down to 1.5 grid steps, seed 7. `anneal::objective`
gives the objective split by term.

### The legaliser

`legal::legalize` moves each movable part, largest first, to the nearest
legal grid position and angle (`is_legal`: in the outline, clear of every
body by the level's rules, hard constraints kept), looking up to 2 mm
farther for fewer crossings (`CROSSING_REACH`) and paying escape-demand
overflow. On a fine grid it searches only near the part's wanted spot.
`legal::conflict_kind` says why two parts may not touch.

The dense pass can spend nearly all its work checking points close to the
same crowded bank. A fresh level with a modeled work limit reserves the
last 1/32 of the seed's budget for the remaining parts to sample the
whole board. The step is a multiple of the existing grid, at least 2 mm.
The test uses the same board and placement legality and checks that
individual relation misses do not increase. Seated parts stay in place
during the search. The new poses are kept only when all remaining parts
fit. On success, `board-placer.json` records their count and modeled work
under `sparse_legalization` for the selected placement.

At the fine-grid stage, when one part remains unplaced after eviction,
the placer can try giving that part first choice on a subset of the
current grid and reseating the other movable parts. It keeps the trial
only when every part fits the original geometry and authored placement
constraints. The same budget bounds the trial. `moved_others` records the
number of other poses changed by a successful reseat.

### The legality model against KiCad

The levels before the last keep bodies a full spacing apart, which is
stricter than KiCad. At the last level the KiCad layer turns on KiCad's
own legality (`Config::kicad_last_level`, `Constraints::pad_clearance`):
courtyards may touch where the pads keep the copper clearance pad to pad,
an unheld part's pads keep the copper-to-edge clearance (its body may
pass the edge, "Bodies over the edge" above), marks the project does not
rate an error over a part are no obstacle, and a lead through the board
keeps the copper clearance from the far side's pads. This is how
designers pack a crowded side; the stricter model called most designers'
parts illegal where KiCad found nothing. A placement that needed this
level ranks below every one that did not, in the placer's key and in the
race. `legality-kicad-board` judges a designer's placement level by
level.

### Refinement and finishing

`finish` (`lib.rs`) runs on the best level's placement:

- `legal::refine_with`: `refine_passes` (8) passes of legal moves, turns
  and swaps that strictly lower weighted wirelength plus the crossings and
  escape-demand costs;
- `legal::center_edge_copper`: parts held at an edge by their copper with
  less than 2 mm of play move to the middle of their stretch;
- `legal::repair_relations`: parts that miss a near or relative relation
  search legal spots around what the relation wants, and the refinement
  runs again, up to five rounds;
- `legal::align_orientations`: parts of one kind take their kind's most
  common angle where that costs at most 0.5 mm of wire each;
- `facing::face`: pair rows turn to face their pairs' ends.

### Pads without a way out

`pad_exits` (off; `pcb-placer/src/exits.rs`, `board_placer/exits.rs`)
asks the router whether each pad has a way out on the static obstacles at
its class width (`ExitProbe` in pcb-router). A pad another part, a
keepout or the edge closes is a placement defect: that part or those that
close it are moved or turned (within `reach_mm`, the cheapest of
`candidates` poses that leave fewer pads closed), and pads left closed are
reported and rank right after illegal parts. Needs the router's config
(layout or place check). Stage 1 on its four boards: -3.0 % (p 0.228);
the full protocol is pending.

The probe also reports a surface pad with no legal grid node when a
rule area fully covers its copper and bars both tracks and vias. The
bounds check leaves pads that could still reach the area outside the
keepout to the router's escape search.

`pad-exits-kicad-board --repair-config <pad-exits.json>` can preview a
repair on a saved placement. With
`{"scope": "rule_areas", "reach_mm": 3, "candidates": 160}` it tests surface
pads fully covered by authored board areas that forbid tracks and vias.
It searches for a legal local pose with room to reach all of a trapped
footprint's pads. If up to two movable neighbors block that pose, the
legalizer tries to reseat those neighbors within the same reach. The
preview leaves the board file untouched. On a routed board,
`repair-kicad-opens --rule-area` can verify and publish a repair for a
specific open pad.

### Bus-group moves

`tuning.bus_groups` (off; `groups.rs`) moves the units a designer places as one:
**banks** (parts of one footprint sharing at least `min_shared` small bus
nets) and **clusters** (a part with its passives). After the global
placement each bank takes its best order and arrangement (`arrange`), and
the anneal and the refinement shift, turn, swap and reorder whole groups.
The placer's objective falls with it (8.5 % on the placed boards) but
routing does not improve, so it stays an option.

## Cost terms shared by the stages

Wirelength alone cannot see two things that decide routability on a
board of few layers: whether a part's pins can leave its body, and the
order of parts along a bus. Two terms add them, each in every stage that
moves parts, so that a later stage does not undo what an earlier one
built (a routing term in the anneal alone was undone by the legaliser and
refinement, which then optimised wirelength only).

### Escape demand

`tuning.escape_demand` (on; `pcb-placer/src/escape.rs`, `escape_fact` in
`board_placer/config.rs`). A pad's net leaves its body through the side
facing the net's nearest pad on another part; a part's demand on a side is
the nets leaving there. Two facing bodies form a channel holding the gap
over the track pitch times the routable layers; demand above that is
overflow. The global placement inflates a part's charge on its dense
sides (`inflate`, 1), the rotations prefer dense sides facing free space
within `turn_tolerance` (5 %) of the best wirelength, and the legaliser
and refinement pay `weight` (2 mm) per track of overflow. In a layout the
refinement corrects the estimate by the global route's overflow per part
(`measured`, every 20 kept moves; `board_placer/measured.rs`,
[global-route.md](global-route.md)).

A side facing a part without demand towards it costs nothing, with one
exception, **walled pads** (`escape::walled_pins`): a surface pad in a row
no track passes (a pad of its footprint beside it closer than a track and
two clearances) with no via site inward (less than a via and two
clearances to the footprint's next pad that way: a QFN's ring 0.2 mm off
its thermal pad, a resistor network). Such a pad has one way out on its
layer. It leaves through its own side wherever its net goes, and its
side's channel counts against any part with pads standing there, also one
without demand towards it or without a counted net at all (a capacitor
between two pours): the gap must hold the walled pads' tracks. The rules
are the default class's of the router's configuration (a layout and a
place check have one; a placement without has no walled pads). Without
the exception the demand cleared a dense side of the parts with demand and
left the place at a ring to the parts that close its exits. Measured
with the guard's count by footprints (2026-11-29, three placer seeds):
the 25 sweep boards 2172 to 2009 unconnected, better at each seed, strict
passes 33 to 33; the short tier 9 to 11 and 28 to 30 strict; SmartSpin2k's
panel 242 to 127 over five seeds (worse at one); work +3 to 5 %
([experiments/escape-room.md](experiments/escape-room.md)).

Guard: where at least `fixed_share` (0.6) of the board's footprints are
held, escape demand is not applied (the board's marks and rule areas,
which the placer also holds as fixed bodies, do not count). On such
boards the movable parts are mostly passives among held parts, and their
nets leave towards the parts they belong to whatever the estimate says.
Measured: the dense boards' KiCad unconnected fell 7 %; the guard
recovered the fixed-heavy boards it lost (katia 162 to 38).

### Ratsnest crossings

`tuning.ratsnest_crossings` (on; `pcb-placer/src/crossings.rs`, `crossing_nets`
in `board_placer/config.rs`). Per counted net (two pins or more, not
carried by a pour) the minimum spanning tree of its pins; the cost is the
number of pairs of tree lines of different nets that cross. On a board of
few layers each crossing is a via pair or a detour. `CrossingState` keeps
the count incrementally through a bucket grid: a move changes only the
trees of the moved part's nets.

| key | default | where |
| --- | --- | --- |
| `weight` | 3 mm of wire per crossing | calibrated on the placement ablation: 2 to 3 mm ordered the variants best |
| `legalise` | on | the legaliser's spot cost |
| `refine` | on | the refinement's move cost |
| `anneal` | on | nets of up to 16 pins (`ANNEAL_NET_PINS`), until the term's work reaches half the anneal's own (`TERM_SHARE`); half the swaps trade a part with a peer (same footprint, or both with many pins) |
| `rank_seeds` | on | the race ranks seeds by RUDY rank plus crossings rank |
| `per_layer` | off | scale the weight by two over the routing layers |

Bus orders are decided in the anneal: the term there took the dense
boards' KiCad unconnected down 10.8 % (p 0.002). Without the work share it
cost several times the anneal and left overlaps the legaliser undid.

## The seeds and the placer's pick

`place_kicad_board` runs `tuning.placement_seeds` seeds (3 by default; the layout
asks for `tuning.congestion_candidates`, 16, when it pre-ranks). Seed k uses
global seed `tuning.seed + k` and anneal seed `7 + k`. The seeds are sorted by the
placer's key, a tie to the earlier seed:

1. unplaced plus illegal parts;
2. pads other parts close (`pad_exits`, when on);
3. whether the placement needed the last (courtyard) level;
4. parts lying on marks;
5. summed constraint violation;
6. final wirelength.

The first is written, tracks and vias removed, and checked: every pad
must land exactly where the placer's model put it. The other legal
placements go to the race as `alternatives`. `board-placer.json` reports
the level, the constraints, unplaced and illegal parts with what holds
them, the room per side with hints, the seeds and the work
(`pool_work_seconds`, the kept seeds on eight reference threads, is what
the layout's clock charges).

## A race over skeletons

`skeleton_race` (on where a seed's work reaches `min_work_seconds`;
`pcb-placer/src/skeleton.rs`, the class rule in `board_placer/skeleton.rs`)
places each seed in two phases:

1. **The skeleton**: every part but the free passives (movable, named by
   no user constraint) is placed alone; the passives are absent. Each
   skeleton part's body grows by the area of the passives it owns (`room`
   1 times their tight bodies). A two-pin passive's two nets are one net
   where both have at most `join_pins` (8) pins and no pour carries either,
   so a series resistor keeps its ends' parts together. The skeleton
   starts at the first level where the whole board fits by area
   (`first_fitting_level`), takes at most `work_share` (0.5) of the work,
   and its global placement uses the stall stop and fitting turns.
2. **The passives** are placed around the held skeleton with the rest.

Where either phase leaves parts without a legal place, the seed is placed
plain with its full work, charged on top (with only the work left, video's
fallbacks left memory modules out). The layout's race ranks the results as
any. Not on panels of copies or held sub-boards; `plain_share` (0) mixes
plain seeds in.

Why: the designer's active parts pinned recover most of the designer's
advantage (see "Which placement decisions matter"), so placing them first,
undisturbed by the passives, attacks the coarse arrangement directly. The
full protocol: KiCad unconnected -12.1 % on the dense boards (p 0.002;
video -33 %, protoesp -40 %).

### The passives' first level

The passives start at the skeleton's level, but no looser than level 2
(`PASSIVES_FIRST_LEVEL`: many-pin halos halved, none on the others). At
full halos the passives found no room around a skeleton grown by their
tight bodies (26 to 109 parts without room on two boards), and
`skip_to_tight` sent them to the tight levels with the seed's whole work.
A skeleton that already skipped past level 2 keeps its level. A region the
lowering gives a part (an outline piece) does not keep it in the skeleton
(`Constraints::automatic_regions`). Choosing the level per board was
tried and found no rule (see "Tried and rejected").

### The skeleton's budget

Below `min_work_seconds` (500 s, `SKELETON_MIN_WORK_SECONDS`) every seed
places plain. At the short tier's 200 s the skeleton's half of the work
made a small board's skeleton skip to the tight levels on a quarter of its
seeds, the race kept those, and the board lost its strict pass; from about
475 s the skeleton walks its levels on every seed.
In a layout the seed's work is the placement's share (40 % of
`total_seconds`: 600 s at the default). An outline the tool sizes takes
none of it (below, "Outline sizing"); only an outline with `shrink` is
sized by trial placements, and their work comes out of the share
(`board_layout/placement.rs`): the report's
`skeleton_race.taken_seconds` and its summary say so.

## Panels

All on by default, and no change on a board without pieces or copies:
`keep_on_pieces` keeps the parts a net joins to held parts on one outline
piece on that piece; `tuning.keep_copies` gives each tabbed copy's parts a region
between the copies' held parts (`keep_copies_apart` in `lower.rs`);
`panel_copies` and `sub_boards` follow.

### Panel copies

Designers place one copy and replicate it; placing parts independently
interleaves the copies. `panel_copies` (`board_placer/panel.rs`) does as
the designer does. `panel::detect` finds groups of parts with the same
footprints whose nets map one to one, told apart by net islands (KiKit's
`Board_N-`), numbered references (U101, U201) or the nearest held part;
the copies' held parts give each copy's transform and region.
`panel::place_copies` places the first copy in its region, replicates it,
then places the copied parts that are not legal where they land and the
parts in no copy. A copy's constraints anchor in its own copy
(`anchor_in_copy`), and parts keep off the frames and tabs except
connectors and the designer's overhangs (`sub_boards::keep_off_frames`).

### Sub-boards in a panel

A panel of different boards shares net names (GND, the sheets' nets)
though no copper joins its boards; placed as one, its parts interleave and
the router joins same-named nets across the tabs. `outline_pieces.rs`
cuts the outline at necks narrower than 2 mm, mouse-bite rows and V-cuts
and splits same-named nets per piece for the router; `sub_boards.rs`
assigns each part a sub-board (from held parts, the `--reference` board,
and nets) and keeps parts off tabs and frames.
`sub_boards::place_sub_boards` places each sub-board alone in its region
with a budget share by its parts (its own fullness decides its levels),
then the unassigned parts. With every part stacked and no `--reference`,
the pieces are only reported.

On a single-board outline, the placer also keeps movable parts off
narrow exterior fabrication rails. A rail spans its side of the outline
and has a small eroded core beside mouse bites or a V-cut. Explicit
edge, overhang and region constraints, and fixed connected footprints
on the rail, take priority.

### Modules of one board

A board can be one circuit cut into breakaway modules. protoesp's outline
holds ten sections parted by slots and rows of 0.5 mm holes, and the
designer runs one to three tracks across each tab through wider gaps
between the holes (1.5 and 2.5 mm apart where a mouse bite's are at most
1.25 mm, so `outline_pieces` sees one board and splits no net). The
Modular Hub's three boards are separate outline loops. The placer's costs
are straight-line, so parts land in another module and the nets that
then cross the tabs overflow them: protoesp's layouts crossed modules 84,
46 and 50 times (per net not poured, the modules it spans less one) where
the designer's crosses 35.

`keep_in_modules` (on; `modules.rs`) places by module:

- **Detect** (`modules::detect`): where `outline_pieces` finds no pieces,
  the holes of footprints made only of small non-plated drills chained at
  3 mm (`Cuts::perforation`), each row's gaps drawn as cut lines and the
  outline's pieces taken again; or the outline's loops. Per pair of
  neighbouring modules, the tracks the gaps between them pass (one per
  0.9 mm of clear width).
- **Assign** (`modules::assign`): a k-way partition of the movable parts
  from the netlist, seeded by the parts that stay where they are, a
  region's module and the modules an edge constraint reaches; each
  module's parts take at most 0.7 of its area on a side, less the fixed
  parts' bodies; it minimises, over the nets not poured and not on every
  module already, the tabs a tree over each net's modules crosses plus
  twice the tracks over a tab's capacity: a greedy start (the part most
  attached to the assigned ones first), then Fiduccia-Mattheyses passes
  from it and from eight perturbations of the best. A part on poured nets
  alone gets no module and is placed freely.
- **Hold** (`modules::hold_in_modules`): each assigned part's module box,
  1 mm inside it towards tabs and slots, is a region the tool gives
  (`automatic_regions`, as `keep_on_pieces`'s: the race over skeletons
  still leaves the passives out), from the global placement to the
  refinement. A part an edge, overhang or region holds stays as it is; no
  part gets a start (a start names a passive, and the race then has no
  skeleton); the board's copper texts stop yielding (a connector held in
  protoesp's middle strip seated its pads on "I'm a bitmask!"). A module
  that is not a box (protoesp's protoboard wraps three small ones) holds
  its parts in its box. The layout's moves after the first route lower the
  placed board again without the regions, as with sub-boards.

When a part has no legal pose, its regional diagnosis records
`origin: breakaway_module` for an automatic module hold, `board_piece`
for an inferred board-piece hold, or `authored` for a brief region.
The placement guidance groups parts held by the same kind of
automatic assignment. An explicit region inside the intended module
can override that assignment. Use `placer.keep_in_modules: false`
for a separate comparison where parts may cross the breakaway sections.

`unplaced_parts[].local_diagnosis.region.fixed_region_cover` lists held
footprint identities and poses when their bodies together obstruct every
permitted centre and rotation in the part's region. The proof uses
same-face rectangular bodies and inscribed squares for circular fixed
bodies, and applies only to a rectangular moving body at quarter-turn
angles. This identifies cases where a retry with the same holds would
leave the part unplaced. Review the reported holds with the mechanical
owner before changing a pose, section, or mounting face.

`modules-kicad-board <project-dir> <board-id> [layout.json] --designer
<board>` prints the modules and the assignment without placing. The
partition finds an assignment as good as the designer's by its measure,
not the designer's own: on protoesp 44 of the 69 active movable parts
land in the designer's module (net ties and jumpers on a tab, connectors
between two modules are ambiguous by the netlist), but the assignment
crosses modules 54 times against the designer's 52 (36 against 35 in the
diagnosis's eight sections) and its tabs 58 times against 62. On the Hub
every part with a net not poured goes to the designer's module. Of the
109 sweep and 46 expansion boards it fires on protoesp, the Hub,
zpn_devboard and one expansion board, whose parts `keep_on_pieces` holds
already (nothing changes). Off against on at placer seeds 1 to 401,
KiCad's unconnected after full layouts went from 87, 15, 18, 16, 22 to 3,
4, 2, 4, 1 on protoesp (seeds 501 to 801: 82, 7, 29, 51 to 1, 1, 3, 2;
`placer_ab.py` BETTER at p 0.002 over the nine pairs) and from 18, 14, 15,
16, 15 to 2 at every seed on the Hub, no strict pass on either side; the
short tier and the other ten dense boards place and route byte for byte
as before (placement digests and rows).

## The race

The shortest placement is often not the one that routes (the most
compact placement of an early board had the best wirelength and did not
route). The layout (`layout_kicad_board`, `board_layout.rs`) races:

1. **Pool**: the kept placement and the other legal seeds that miss no
   more constraints, duplicates removed.
2. **Pre-ranking** (`tuning.congestion_score` `"rudy"`, with one router seed and
   no pin swaps; `pre_ranks`, `congestion_rank.rs`): RUDY, each net's
   spanning-tree length times its track pitch spread over its box, summed
   per 16 x 16-node router tile above a quarter of the tile's free
   capacity. With `rank_seeds` the order sums the RUDY and crossings ranks;
   placements at the courtyard level or on marks go last. `"none"` races
   plain seeds.
3. **Probes**: the best `tuning.congestion_probes` (3) are routed side by side
   for the router's `probe_seconds` (75 s of work), all charged to the
   clock; the kept placement's probe starts its first route. To leave the
   final route `RACE_MIN_FINAL_SHARE` (45 %) of the budget, every probe is
   shortened alike down to a third (`RACE_SHORTEST_PROBE`), then the
   lowest-ranked are dropped (`race_probes_that_fit`), decided before any
   probe runs.
4. **Pick** (`race_pick`): the probe with the fewest open terminals after
   the rip-up routes on where it beats the first-ranked placement by
   `RACE_RIPPED_MARGIN` (2 %); below that the probes do not separate
   placements reliably and the first-ranked routes on.

Pre-ranking 16 seeds instead of racing three took the quick tier's KiCad
unconnected from 98 to 64. Every probe counts: a former gate that dropped
probes past 40 % of the budget, uncharged, cost a board 43 connections.

### The race ranks its probes by the ripped count

`tuning.race_count` (`"ripped"`, the default; `"unfinished"`): after its
negotiation, each probe's router strips its nets in conflict of their
conflicted branches (the hard repair's rip-up without its searches,
`Router::rip_up_standing`) and counts the board's open terminals; the
router is then put back, and the kept one routes on unripped. A net in
conflict counts once in the unfinished nets but counts every terminal its
conflicted branches held once ripped, which ranks placements far better
(Spearman with the final KiCad count +0.42 to +0.49 against +0.11 to
+0.41). By the protocol at nine seed pairs: -5.6 % (p 0.014).

### The race's route probe

`tuning.race_probe` (layout option, off; `{}` for `seeds` 3, `share` 0.08) gives
each probe `share` of `total_seconds` instead of `probe_seconds`, never
drops one, and ranks by the probe's open terminals, then unfinished nets,
then nets in conflict. With `repair` each probe is a whole first route.
Off because the dense medians stayed flat.

## Sides chosen by the tool

`place/side_assign.rs::assign_sides`, in `prepare` after the first
lowering (`lower_with_sides`); the board is lowered again with the choice.

- **When:** the room says the front lacks area for its parts
  (`room.utilization` over `room.target_utilization`, 0.7: the level the
  room sizes outlines to and above which it reports `missing_mm2`) and no
  free surface-mount part is on the back (a schematic import's state; a
  free part on the back says the sides were chosen and they stand; a
  connector or a panel's repeated reference there says nothing). With
  `placer.allow_back` set the parts it names are the candidates and the
  second condition falls away. The choice has no level of its own. An
  outline the tool sizes for one side is under the target (1 / 1.5 of
  the board for the parts on more than two layers, a half on two, before
  the edge band), so such a board stays on one side. Measured with a
  level of 0.65 (`experiments/side-assign.md`): every board the choice
  helped had its front at 70 % and more; the three from-schematic
  projects at 68 % went to both sides and two of them lost (eis from
  complete at three seeds to 8, 10 and 3 open, cynthion from 4 open to
  67).
- **Candidates:** front-side parts with surface-mount pads on the front
  only, not fixed, with no constraint of the brief, no slot and no mark
  attached; connectors and switches stay (`reached_by_hand`), and parts
  of 32 pads and more (`LARGE_IC_PADS`): on the designers' boards that use
  both sides 46 of 54 such ICs are on the front.
- **How much:** the area that leaves both sides equally full,
  `(front * usable_back - back * usable_front) / (usable_front + usable_back)`.
  A side's share here includes the pin fields of the other side's
  movable through-hole parts (`pin_fields`: the box around a part's holes
  and plated pads, at most its body): `room.utilization` counts a
  through-hole part on its own side only, but its pins cross every layer
  and no part escapes among them. On a board of sockets (ecad-viewer
  video: 45 through-hole parts, the front at 70.3 %, the back at 0 by the
  room) the equal level by the room alone sent every surface-mount part
  to the back, five QFPs among them, and left 196 to 269 connections open
  against 0 to 75. Moving less was measured and not kept: with only the
  area that brings the front to the room's target, and beyond it only
  parts whose move costs no net, half as many nets have pads on both
  sides, but at placer seed 1 three of the four boards that balancing
  completes strictly kept open connections (OpenFC 3, eurorack-pmod 4,
  MIDAS-MK2.1 1), at three times the work; the two boards no choice
  completes had fewer open (glasgow 61 against 98, cynthion 85 against
  125). A front at the room's target can be placed; it is not yet easy
  to route.
- **Which:** a two-way partition by the netlist. The count is the nets of
  2 to 8 parts, not poured, with surface-mount parts on both sides
  (drilled pads are on both and count for neither). The first choice
  grows the back's set one part at a time, each time the part whose move
  leaves the fewest such nets (fewest pads first among equals), so a part
  whose neighbours have gone follows them; then up to four
  Fiduccia-Mattheyses passes move single parts either way within a
  twentieth of the wanted area and keep the best prefix. No seed: the
  choice is a function of the board and its constraints.
- **Reported:** `sides` in `board-placer.json` (utilization as given and
  after, pooled, parts moved, nets with pads on both sides, the `front`
  entries for one-sided assembly, or why no part moved) and one `next:` line whenever a side is over the target,
  also when every part found a place.

The placement's wirelength stays planar: a net with pads on both sides
costs what it costs on one. A term for the via was not added: no stage
moves a part between sides, so the term could not keep a cluster on one
side, and within a side the planar pull already holds a part at its
net's other pads (a capacitor on the back lies under its IC).

The choice by area that this replaced (`move_to_back`: the permitted
parts largest first until the front reached the target) read no net: on
cynthion it left 203 nets with pads on both sides against the designer's
127; this one leaves 100.

## Outline sizing and the free dimension

The placer places within a given outline. An outline the tool sizes
(`"outline": {}` without `area_factor` or `shrink`) is settled as the
board is prepared (`settle_outline`, `board_placer/place/prepare.rs`),
from the project alone: the parts' area with spacing times the factor
designers use (`default_area_factor`: 2 on two copper layers, 1.5 on
more) at the aspect, then each side raised to the room's
`smallest_outline_mm` at that size (`placement_room::room`: the held
parts' area beside the movable ones at 70 % utilization, large parts
side by side, the largest part, every row and every edge's parts). The
settled size is kept in the resolved constraints (`settled`, not an
input), so every later application of the outline gives it, and reported
as `sized_outline` (`KiCadSizedOutline`). It costs one lowering, and a
second where the size was raised: no placement and no route, so the place
check and the layout agree and the placement keeps its budget. The room
is asked after the sides are chosen at the area's size ("Sides chosen by
the tool"): a board whose parts would fill the front beyond the target
there is sized for two sides and stays at the designers' size instead of
being raised to the one-sided one. With the `front` entries the tool
prints (`sides.front_only`) it is one-sided and sized so.

**The compact size first** (2026-12-10, `place/compact_outline.rs`,
[experiments/compact-outline.md](experiments/compact-outline.md)). The
designers' factor is the median board; the trial boards' designers sit
at 0.7 to 0.85 of the parts' area with spacing, on both sides, and the
tool's own outline came out at 1.6 to 3.4 times their area. So the tool
tries a smaller size before that one: `COMPACT_AREA_FACTOR` (1.25) times
the parts' area with spacing, settled like the other (the same raise to
the room's `smallest_outline_mm`, with the sides chosen at that size: at
1.25 the front is over the room's 70 %). On that size the placement
keeps every part on the front first (`prepare.rs::lower_on_front`,
`side_assign::kept_on_front`, 2026-12-16,
[experiments/sides.md](experiments/sides.md)): the size is the one the
choice of sides settles, the parts stay where the input has them, and
`sides.kept_on_front` says how many the choice would move. The sides are
chosen at that size where the caller asks for it (`compact_both_sides`:
the attempt after the one-sided one) or the user names candidates
(`placer.allow_back`). It is tried
where it has at most 0.9 of the designers' size's area
(`compact_outline`: two lowerings, no placement; where the room's raise
sets both sizes there is nothing to try), and kept on evidence alone:

- the place check (`place_kicad_board_compact_first`) places on the
  compact size with every part on the front; where that leaves parts
  without a place, with the sides chosen (where the choice has parts for
  the back); where that does too, on the designers' size as before, with
  its search for a larger rectangle; no search runs at the compact size;
- the layout (`src/agent_cli/compact_outline.rs`) lays the board out on
  the compact size with every part on the front and a third of its
  budget. A complete verdict is the run's result. Anything else (parts
  without a place, an open connection, a new DRC error, a missed
  constraint, the wall guard) and the layout runs again as given: on the
  compact size with the sides chosen and another third, where the choice
  has parts for the back (the first attempt's files stay in
  `<out>/compact-attempt-one-side/`), and where that does not end
  complete either, or there was nothing to choose, on the designers'
  size with the budget that is left, at least two thirds after one
  attempt and a third after two; the last attempt's files stay in
  `<out>/compact-attempt/`.

`sized_outline` says which size the board is on (`compact`), and on the
designers' size after an attempt what the attempt left
(`compact_attempt`: its size, outcome, work and files; the summary line
says it too). The extra work is bounded by the attempts' shares: a board
that does not complete on the compact size has spent at most a third of
the budget per attempt there and has two thirds, or after both attempts
one third, for the layout it would have got before. The size is still a function of the project alone up to that
evidence: a place check and a layout try the same compact size at every
seed. A size, a factor or `shrink` of the user's is theirs: none of this
runs (`sized_by_tool`), nor for a layout continuing a board or a free
dimension.

Where a placement leaves parts without a place on an outline of one
size (the input's Edge.Cuts, a `width` and `height` of the constraints,
or the size settled here), the place check and the layout's placement
(`place_kicad_board_fitting`, `board_placer/place/fit_outline.rs`) go on
to find the rectangle that holds them, by placing: first on the room's
estimate (the outline raised to `smallest_outline_mm` per side, the size
the advice named before: it holds the parts on most boards), then on the
outline's area a quarter larger each time at its aspect, beyond the
estimate, up to the size `settle_outline` gives this project at that
aspect (the last size tried; three steps where the outline is that size
already), at most six placements. Each trial is the
placement the entry `"outline": {"width", "height", "x", "y"}` gives, with
the run's own settings and work, so the entry reported
(`room.fitted_outline.entry`, its size in `room.suggested_outline_mm`)
places every part when pasted. Where held parts lie at the two opposite
edges of one dimension and not of the other (one within 1 mm of the left
edge, another of the right one; a part that spans the board is at neither
alone), that dimension is pinned and the other one alone grows, to the
areas the aspect's sizes have (`grown_along`): at the outline's aspect one
of the two edges would move away from its parts. The aspect is kept where
nothing is held at opposite edges and where both dimensions are pinned
so. Parts under an `edge` entry pin nothing: they
are placed at the edge wherever it lies. The rectangle keeps, per axis, the edge
that has held parts at it where the opposite edge has none, else the left
and the top one; `x` and `y` are its corner, so held parts keep their
places in it, and held parts at an edge that moves away are named
(`held_off_edge`). A shaped outline becomes its bounding box grown
(`shape_lost`). The search ends early where the parts left without a
place are all held ones, or where a trial is under 35 % full and still
leaves parts (area is not what they lack: CM5_MINIMA_3's J101 in
docs/experiments/sized-outline.md); then, and where no size tried holds
the parts, `placed` is false and the summary says so. The board written
is the one on the outline given: the search changes the report alone. It
costs a placement per size tried, on top of the failed one (one size on
seven of the nine failing boards tried; kolibri three: 34 x 17 and 36 x
18 without a place for all, 40 x 20 with, 79 s for the check before and
188 s with two sizes, at 6 threads). Growing the free dimension alone
(2026-12-10): kolibri with its USB plug held at the left edge and its
PMOD at the right one, 32 x 16 mm, got 40 x 20 at the aspect after three
sizes, with the PMOD 8 mm inside the board; now 32 x 18.5 without a place
for all and 32 x 20.5 with, both connectors at their edges. OpenFC on
30.35 x 30.35 with a pad held at the left and one at the right edge:
37 x 37 before, 30.35 x 45.5 now; 0xCB-1337 on 49.6 x 49.6 with a
connector held at the top and one at the bottom edge: 56.5 x 56.5
before, 64.5 x 49.6 now (20 s of placement work each). With nothing held
at opposite edges the search is the one it was (OpenFC without the two
entries: 37 x 37; the trial's kolibri project, whose plug alone spans
the height: 43.5 x 22). The room's
estimate alone, which the advice gave before 2026-12-09, holds the parts
on most boards and is the first size tried; where it does not, following
it crept: kolibri's 32 x 16 mm got 34 x 17, 35 x 17.5, 35.5 x 18 and
then 40 x 20.5, five place checks; smartknob's default import (J2
without a place at any size) got a board an eighth larger every round
without end, where the search now stops at the second size, 32 % full,
and says that the size is not what the part lacks. Not run for an outline in pieces,
a panel, `shrink`, or a layout continuing a board.

Until 2026-12-03 the layout sized by trial: a full placement and a
60 s probe route per size, growing by a quarter while the probe left
connections open. The probe's open count was not monotonic in the size
and differed by seed (docs/experiments/sized-outline.md), the place check
never grew, and the trials took the placement's work.

Two layout features call the placer at several sizes. With `shrink`,
`size_outline` in `board_layout.rs` places and probes at the area's size
and shrinks by a fifth while the probe routes.
A free dimension (`free_dimension`,
`free_dimension.rs`) moves one edge of a rectangular outline, carrying the
held parts within its band, and lays the board out at each size as an
ordinary board to find the smallest clean one.

## Diagnostics

| switch | what it does |
| --- | --- |
| `PCB_PLACER_DEBUG` | per level and phase: wirelength, parts without room, work against CPU |
| `PCB_PLACER_TRACE=<file>` | per kept seed: poses after each stage (start, global, annealed, legal, refined, repaired, final; the skeleton's before them), each part's class (`passive`), the global descent's history, the level walk (`board_placer/trace.rs`) |
| `PCB_PLACER_DESIGNER=<board>` | the designer's placement judged by the placer's model, with `PCB_PLACER_DESIGNER_LEVEL` |
| `PCB_PLACER_START=<board>` | start the stages from the designer's poses: `PCB_PLACER_START_STAGE` `global` (default), `anneal` or `legalize`; `PCB_PLACER_START_PARTS` names the parts that start there (`Config::start`) |
| `PCB_PLACER_SKIP_ANNEAL` | no anneal at any level: each level's legaliser seats the global poses (`Config::skip_anneal`) |
| `PCB_PLACER_CHECK_OVERLAP` | check mode (above) |
| `PCB_PLACER_WORK_SECONDS` | `place-kicad-board`'s work budget |
| `PCB_PLACER_PAD_EXITS` | `pad_exits` on (`1`) or off (`0`) |

Scripts in `experiments/placement-gap/` use them: `stages.py` (each
stage against the designer's), `partialcopy.py`, `screen.py` (stage 1).

### Placement ablation

`pcb-maker ablate-kicad-placement <designer.kicad_pcb> <placed-dir>
<board-id> <out-dir>` (`lab/placement_ablation.rs`, see
[agents/other-commands.md](agents/other-commands.md)) writes hybrids of the designer's placement and
ours, one group of parts swapped at a time, and the signals of each
(crossings, objective, wirelength, blocked exits, overflows), so that the
cost of a group of placement decisions can be routed and measured. Its
crossing count is the placer's (`crossings::spanning_tree`,
`lines_cross`). The ratsnest crossings term came from it: on the boards it
studied, the costly decisions were part orders along buses.

## Where the gap to the designer comes from

About two thirds of what our layouts leave open is placement: the nightly
routes the designer's placement of each target board with our router and
compares (the gap line of the nightly report; see
[benchmarks.md](benchmarks.md)). What is known about that gap:

### Which placement decisions matter

Pinning some of the designer's parts and placing the rest
(`partialcopy.py`): with the designer's active parts pinned (a quarter of
the parts), our layouts recovered a median 0.92 of the designer's
first-route advantage on seven boards on 2026-11-04 (binary x1904) and
recover 0.49 on three today, because our own seeds route better now
(docs/experiments/objective-terms.md); the connectors alone -0.16, the
three largest ICs 0.15 (2026-11-04). Our wirelength there is lower or within 2 % of
our own on six of seven. So the gap is the active parts' arrangement as a
whole (banks of repeated parts its sharpest case), which our objective
accepts on Glasgow and the 4in1 (with our passives around it; not on the
4in1-mini) and our search does not reach; the passives around a good
skeleton are not where the advantage is.

### Where the arrangement is lost

Each stage started from the designer's poses (`PCB_PLACER_START`) and
compared with our own pipeline (`stages.py`, four boards, two seeds):

- **The global placement lost the coarse arrangement.** From the old
  one-point start the active parts ended a shuffle's distance from the
  designer's, the seeds as far from each other. Started from the
  designer's poses it kept most of the advantage (video: 69 first-route
  open terminals against our 304). The netlist start and the race over
  skeletons answer this in part.
- **The anneal loses fine arrangement on dense boards** while it lowers
  our objective, and our legality adds to it (the designer's poses seated
  at our levels cost 28 and 34 open terminals on the 4in1 and Glasgow).
  Yet without the anneal seven of eleven dense boards route worse; the
  loss holds only where small passives crowd many ICs (the 4in1,
  DSP-ADAU1452), packed by the decoupling relations (88 % of the 4in1's
  objective).
- **The legaliser and the refinement do not keep the arrangement they
  are given.** The designer's poses were a fixed point of the plain
  legaliser on 2026-11-04; through today's stages the designer's active
  parts move 1.1 mm in Glasgow's plain legaliser, 3.4 mm with its
  refinement and 5 mm in the skeleton's two
  (docs/experiments/objective-terms.md). On our own placements
  (docs/experiments/keep-arrangement.md) the legaliser moves the active
  parts 2.8 mm on the mean on plain seeds and 4.7 mm in the skeleton and
  raises the objective on nearly every seed (7 to 11 % at the median, two
  to five times on crowded boards: the anneal ends with overlaps it cannot
  leave); the refinement lowers it by about as much and moves them a
  further 2.7 and 8.0 mm, to where its own sum is lower, not back. The
  relation repair moves them 0.03 to 0.3 mm. Neither move is what costs
  our layouts their connections: holding the active parts through the
  refinement routes worse, and an anneal that leaves the legaliser little
  to move routes no better (below, "Tried and rejected").
- **The race** cannot pick an arrangement no seed holds.
- **The objective accepts the designer's active arrangement, not its
  passives.** With the designer's active parts pinned and our passives
  placed around them, the whole objective scores below every one of our
  seeds on Glasgow and the 4in1 (by crossings and relations), and those
  placements route better than ours; on the 4in1-mini it scores above
  them (docs/experiments/objective-terms.md). The designer's own
  placement scores worse than our seeds: longer two-pin wire, more
  crossings, missed decoupling relations. Our search does not reach the
  active arrangement, and our refinement walks away from it when given
  it: on Glasgow's plain pipeline the legaliser costs 34 open terminals
  (19 to 53) and the refinement 40 more (to 93), most of its objective
  gain being the decoupling relations; today's pipeline moves the
  active parts 5 mm in the skeleton's legaliser and refinement (114).
  (On 2026-11-04 the designer's legalised placement scored 0.59 to 1.02
  of one seed's whole objective; our plain placements have since
  improved, the designer's has not changed.)

What stays open: the OpenESC 4in1-mini loses under the netlist start
(its 22 bulk capacitors on one rail solve to one spot, and the anneal
takes a glued bank of them apart); SNSP-CPU-01 and DSP-ADAU1452 want
different passive levels and no rule tells them apart. Untested: a lower
`constraint_weight` on the dense boards, seeded orientation starts in the
race. More seeds do not close the gap.

## How a placement change is measured

A placer change is judged by routing: placement metrics agree with the
routed verdict only where the metric is the change's own objective. The
protocol and its statistics are in [benchmarks.md](benchmarks.md) (the
placer-default rule, the ladder of placer measurements). A change climbs
three stages and stops where it fails:

- **Stage 0**: placement alone (place checks, `stages.py`,
  `ablate-kicad-placement`): does the change move what it meant to move?
  A check, not a filter. A placement is about a quarter of a layout's
  wall time.
- **Stage 1**: the eleven dense boards, five seed pairs (placer seeds 1,
  101, 201, 301, 401: the race uses seeds N to N + 15, so seeds must lie at
  least 16 apart), layouts stopped after the first route
  (`stop_after_first_route`), judged by `placer_ab.py compare --metric
  first_open`. Passes at the noise file's p <= 0.25. About half the cost
  of stage 2.
- **Stage 2**: the same seeds in full layouts, judged by KiCad's
  unconnected (`placer_ab.py compare`): better at p <= 0.03, extended to
  nine pairs between 0.03 and 0.25; the short tier must lose no strict
  pass.

A default changes only by stage 2. Before measuring, place checks show
that the switch off places byte for byte as before.

## Tried and rejected

One line each: what it was and why it failed. Code for removed switches is
in git history. The switches still in the code that stay off (bus groups,
`decoupling_near`, length minima, pad exits, the race's route
probe) say why in their sections above; so do the density target, the
greedy legaliser and `tuning.whitespace_fill`.

Global placement and start:

- Starting the anneal from the schematic drawing (November 18, seed 1).
  Sheet instances supplied the groups, their cross-sheet nets and fixed
  parts located each group, and symbol positions located its members.
  The mini and 30x30 OpenESC boards improved from 117 to 110 and from
  99 to 92 KiCad opens after the first route. Shuffling the same starting
  points gave 145 and 132. OpenFC went from zero to four opens in a full
  layout despite a shorter placed wirelength. Copying the solver's own
  physical arrangement of a repeated channel gave 126 opens on the mini.
  Both experiments kept the mechanical constraints. The stock start
  remains the default.
- `routing_demand` (October): each net's wire area as charge over its box;
  no change within the seed noise.
- Crossings in the global placement (`tuning.ratsnest_crossings.global`,
  October): large parts traded places after the global placement; the
  placed board came out the same.
- Stacks spread into banks at the start only (November): the descent
  undoes them where no wire holds the parts.
- Glue for every multi-net stack (November): video won, three other boards
  lost beyond their seed spread and one lost its strict pass.
- The stall stop and fitting turns as defaults for plain seeds (November):
  +2.7 %, p 0.62 on the three boards they move.
- Turning off the stall stop for the passives' descent (November): -2.2 %
  at stage 1, too small to reach stage 2's bar; the stall costs nothing.

Halos, legality and levels:

- `routing_room` (October): halos rescaled by the RUDY demand around each
  part; within the seed noise.
- `shared_halos` (October): the larger halo between neighbours, not the
  sum; shorter wire, a strict pass lost and many more vias.
- Far-side gaps in the anneal (October): the anneal kept the legaliser's
  hole and far-copper gaps; worse on video and the 4in1.
- KiCad's legality at every level with the least spacing (`legality:
  "kicad"`, October): the dense sum fell but two of three seed pairs
  rose.
- A guard bounding the skeleton's level by a plain probe's (November):
  kept a small board's strict pass less often than off and gave back
  protoesp's gain.
- The passives' first level chosen per board (November): the objective
  is blind to it, area and seating rules see both contested boards alike,
  a twin probe changed nothing (+0.1 %).
- A rule keeping far-side via pads off fine-pitch fields (November): the
  failing pad failed as often away from the fine-pitch part.
- `join_pins` 0 in the skeleton (November): +3.0 % against the race.
- Skipping the anneal (`PCB_PLACER_SKIP_ANNEAL`, November): +1.4 % at
  stage 1, worse on seven of eleven boards.
- The active parts held through the refinement and the alignment where
  the legaliser seats them (2026-11-26, the skeleton's class rule; under
  the race the skeleton's own refinement gone): full layouts at three
  placer seeds, the short tier 9 to 21 unconnected items (worse at each
  seed) and 28 to 27 strict passes, 25 sweep boards 2173 to 2449 (worse at
  each seed) and 33 to 33. The
  refinement's moves of the active parts are worth connections
  (docs/experiments/keep-arrangement.md).
- A part in overlap reaching as far as the board in the anneal
  (2026-11-26; a shift's reach drawn between the stage's radius and the
  board's size): the overlap the anneal leaves fell on every board measured
  (23 to 99 %) and the legaliser moved the parts less, the final objective
  stayed (0.99), and full layouts were no better: the short tier 9 to 9
  unconnected and 28 to 27 strict, 25 sweep boards 2171 to 2281 and 33 to
  33 over three seeds, MegaDrive worse at each, protoesp without a legal
  place for one part at one seed. On branch `keep-arrangement-n2`.
- In the legaliser, a part legal where it stands keeping its spot from a
  larger part that must move, and a crowded group pushed apart by areas
  before the legaliser (2026-11-26, placement alone): the final objective
  did not move (1.00 and 1.01 of main's), and the skeleton's own objective
  rose with the first (the 4in1 1003 to 1107, MegaDrive 58 790 to 71 350).

Objective terms:

- Net weightings `rail`, `flat`, `sqrt` (November): `rail` +5.6 %, `flat`
  +4.0 % at stage 1; pulling rails together crowds the signal nets.
- Rows of repeated parts as an anneal cost (`align_rows`, November):
  +4.2 % at stage 1; rows bought with wire and crossings.
- The crossings weight scaled by layer count (`per_layer`, October): lost
  a strict pass, dense rows moved both ways.
- The global route inside the anneal and the coupled loop's moves
  (`global_guidance`, October): the dense boards 1179 to 1132 unconnected
  but within the seed noise, a short-tier strict pass lost; removed
  2026-11-11.
- The move descent after the first route (`move_descent`: single parts
  nudged, turned or swapped where the incremental global route and a
  local reroute said fewer terminals stay open): the dense boards 973 to
  988 KiCad unconnected; removed 2026-11-10.

- Room between dense parts as a term (2026-11-29, evidence only, nothing
  built): over the sweep our dense parts are not closer to each other
  than the designers' (138 of 325 pairs closer, 166 farther, gaps against
  an escape width from the rules), the pairs where they are do not carry
  the open pads, the free area around a dense part reads the board's
  crowding (the designer's ring predicts our open pads nearly as well as
  ours), and on pico-ice the escape demand already sets the two QFNs 9 mm
  apart without the gain
  ([dense-spacing.md](experiments/dense-spacing.md)).

Decoupling:

- A supply pin for every capacitor (2026-11-30, branch `decoupling`): the
  capacitors of a rail dealt over its ICs from the netlist, each pulled to
  its pin pad to pad. No IC was left bare and a trial board's capacitors
  within 3 mm rose from 35 to 43 % (to 55 % pulled as close as the
  packages allow), but the 25 sweep boards went from 2009 to 2343
  unconnected items over three seeds, worse at each, the added items on
  signal nets around the ICs; the short tier lost strict passes with every
  variant. Only the report and the template's feasible limits were kept
  ([decoupling.md](experiments/decoupling.md)).
- The pins of an IC dealt (2026-12-10): the small capacitors of a rail
  dealt over the supply pins of each IC, the ICs left free, so that those
  that gather at one IC end at different pins of it; and their limit
  measured pad to pad. The capacitors ended nearer to the pin each was
  pulled to, but the supply pins with a capacitor within 3 mm did not
  rise (112 to 105 of 216 over three seeds of kolibri, MIDAS and
  WLED_Matrix; main alone spans 12 to 25 of MIDAS's 46), and MIDAS lost a
  connection in its layout; pad to pad was lower on four boards of six.
  The trial's 27 % against the designer's 82 % on aioc was the score not
  reading values from a KiCad 6 board: both are 27 %
  ([decap-pins.md](experiments/decap-pins.md)).
- A capacitor at every further supply pin of an IC, on top of one at
  every IC (2026-12-16): the small capacitors of a rail dealt in rounds
  over the ICs and their groups of supply pins. DSP-ADAU1452 went from
  complete to 4 and 5 unconnected items at its DSP (with and without the
  half turn) and was complete with one capacitor per IC; the one per IC
  and the half turn were kept
  ([decap-place.md](experiments/decap-place.md)).
- One small capacitor dealt to every IC of its rail (2026-12-16 to
  2026-12-19): each IC's capacitor from the netlist, a capacitor of the
  IC's own schematic sheet first, one relation to one pin. ICs without a
  capacitor near went from 53 to 12 on 14 boards, but in the nightly
  sweep eight boards lost connections with it (video 0 to 135,
  SmartSpin2k_Panelized 3 to 40, RP2040_base 4 to 24) and none of the
  four boards the merge gained needed it: they gain by the half turn
  alone. A looser limit for the dealt capacitor (5 mm) did not help. The
  half turn was kept
  ([decap-place.md](experiments/decap-place.md)).

Race and measurement:

- A trouble-maker probe (October), routing only an earlier run's trouble
  nets: not representative without an earlier run, which a layout lacks.
- A coarse whole first route as the race's probe (October): ranks worse
  than the real first route and saves only a fifth of the probe's work;
  what it found was the ripped count.
- Router seeds in the race (November): one placement under several router
  seeds, two placements under two, today's pick routed on from its best
  probe of three seeds, a halving race. On a matrix of every candidate
  routed to the end under three router seeds (8 boards) none beats one
  probe per placement: a probe's count says a little about the placement
  and nothing about the router seed
  ([race-seeds.md](experiments/race-seeds.md)).
- Condensed boards as a fast benchmark (October): most dense boards'
  difficulty is not local to a window.
- A quarter budget as a cheap protocol stage (November): the placement
  itself changes and the rows do not rank the full ones.
- A second start for the side choice, the largest parts first, kept
  where it leaves fewer nets on both sides (December): on Bus Pirate 6
  from its schematic the display and 42 parts go to the back for 206
  (10 nets on both sides for 69), on laptop power the power stage goes
  (26 nets for 30) and the layout that was complete at the first route
  needs four ladder attempts
  ([designer-area.md](experiments/designer-area.md)).
- Another edge for a part on `"edge": "any"` that the placement leaves
  without a place, tried before any larger outline (December): neither
  nrfmicro nor UPduino found a place at any other edge, and the failing
  place checks took three placements longer
  ([designer-area.md](experiments/designer-area.md)).

## Known limits

- Bodies are rectangles or discs (a part standing at another angle keeps
  a turned rectangle); the search turns parts by quarter turns and never
  changes a part's side.
- The board's top-level items (graphics, zones, tracks) are taken in file
  order; only footprints and their own items are sorted.
- `row` (with `columns` for a grid) is the only alignment constraint.
- The coupled loop's congestion moves single parts; congestion does not
  feed the global placement's density.
- A board text labelling a part the placer moves stays where it is; the
  part keeps off it until the last level.
- The spectral solve is a direct O(n³) cosine transform on 64 bins; an FFT
  matters only for boards with thousands of parts.
