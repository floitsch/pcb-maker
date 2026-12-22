# Routing: the router config and route mode

Answers: what the router config (the file passed in place of `auto`) can set: seeds, pours and planes, vias in pads, pin lines, blind vias, net classes, differential pairs, length matching; how `route-kicad-board` keeps the copper a board already has; and how to compare pour policies.

Entry point and cookbook: [../agents.md](../agents.md).

## The router config

- **Router options.** Pass a JSON file instead of `auto`, for example
  `{"seeds": 4}`. The rules still come from the project: they are the
  base, and a key the file sets replaces the project's value of that key
  only (`edge_clearance_mm`, `hole_clearance_mm`,
  `solder_mask_to_copper_mm`, ...). `connection_rules` and
  `default_rules` together are the classes: a file setting either routes
  by its own classes, still with the project's other rules.
  - `seeds`: route that many ways in parallel and keep the best: fewest
    opens, then vias, then copper. Worth it on idle cores in route mode; In `layout-kicad-board` a value
    above 1 turns the placement race off: the placer makes 3 placements
    instead of 16, its own pick is kept without ranking or probing the
    others, and that one placement is routed `seeds` ways (the log says
    `layout: router seeds N: no placement race`, and the `layout: placed`
    line then counts 3 seeds). The race decides more than the router's
    order does ([race-seeds.md](../experiments/race-seeds.md)), so leave
    `seeds` unset for a layout.
  - `pours`: `auto`, `connect` or `tracks`.
  - `add_pours`: planes to add before routing, such as
    `[{"net": "GND", "layers": ["B.Cu"]}]`. Each covers the board outline;
    pads connect to it, and islands are stitched with vias. A layer where
    that net already has a zone is skipped, also when the zone covers a
    layer set (`F&B.Cu`, `*.Cu`). With `"plane": true` no track
    of any net goes on those layers, only vias through them: a rule area
    keeping tracks off each layer is written beside the zone (also where
    the zone exists), so every rung of the ladder and KiCad's DRC keep
    the plane whole. This replaces drawing the rule area by hand (a
    per-layer net restriction in KiCad's sense does not exist; the rule
    area is how KiCad says it).
  - `keep_whole` in an `add_pours` entry: regions where that pour stays
    whole on its layers, for a two-layer board's ground that `plane`
    would make unroutable. Each entry is `{"parts": ["U1", "U4"]}` (each
    part's courtyard, else its pads, grown by `margin_mm`, default 0.5)
    or a box `{"x": [0, 76.2], "y": [30, 33]}` (from the outline's
    top-left corner unless `"origin": "absolute"`; `margin_mm` default
    0). Other nets' tracks stay off the layer there and their vias out;
    the pour's own net may pass, so its fill there is one piece. Each
    region is written as a rule area `keep whole <net> <layer>` with
    everything allowed (KiCad has no rule by net; it only marks the
    region), which the router lowers by its name. The parts are taken
    where they are when the pours are added (in a layout, after
    placement). Another net's pad on that layer inside a region can
    only be left on the other side: keep regions off them. The input
    check warns of it before the run, naming the pads (in the log and
    first in the verdict's next_actions: `keep_whole of the GND pour on
    F.Cu covers 22 pads of other nets on that layer (U2:1, U2:2, ...)`):
    in route mode every pad inside a region, in a layout (which places
    first) a named part's own pads, which move with it. A region under a
    signal IC on its own layer is the case; under the IC on the other layer
    of a two-layer board it is what the cookbook's "keep the bottom
    ground solid under the MCU" means.
  - `via_in_pad` (**vias in BGA pads**): by default no
    via goes inside an SMD pad but an exposed (thermal) pad; a pad's own
    net's vias sit beside it. A via in a reflowed pad takes its solder
    unless the fab fills and caps it (via-in-pad, IPC-4761 type VII), at
    extra cost. A fine-pitch BGA's inner balls have no other way out,
    though: at 0.5 mm pitch no track passes between two balls. Where the
    designer's board holds vias in a footprint's small pads (the input
    board's own vias, or the `--reference` board's), the designer has
    told the router the fab does it: each pad of that footprint (same
    reference, or same footprint name) that no track at the neck width
    can leave between its neighbours gets a filled and capped via of its
    net at its centre, of the designer's size where it fits, else of the
    largest of the project's via sizes that keeps every clearance (the
    other side's parts too: the via goes through; a pad 2 mm across or
    more gets it off its centre where the centre does not fit, and no via
    goes into a rule area without vias). A pad inside another net's pad
    of a small footprint (a dome switch's centre in its ring) counts as
    enclosed too, and a via in a large pad on the designer's board is
    evidence as well. Other pads and
    other footprints stay closed. For a board without such a reference (from a
    netlist), name the parts or footprints: `"via_in_pad": ["U106"]`
    (a reference or a footprint name, with or without its library), or
    `[{"part": "U106", "via_mm": [0.35, 0.25]}]` for a via size of your
    fab's. `true` lets vias into every SMD pad (all vias filled and
    capped) and puts one in every such enclosed pad. `false` keeps every
    via the router places out of every SMD pad, an exposed (thermal) pad
    and the pieces of a split one included: set it for a board you
    reflow with a stencil and open vias. The exposed pad is then
    connected by tracks and the pour on its own layer, so pour its net
    there; its heat stays on that layer. The design review names each
    open via that still overlaps a pad (copper the board came with), and
    an exposed pad the router could not connect stands in the verdict's
    reason. board-router.json's `vias_in_pads` says what was
    done: `placed`, per footprint the `rule` that admitted it (`the board
    has 10 vias in U106's pads B2, ...` or `via_in_pad: ["U106"]`), the
    `via_mm` and the `pads`, and under `closed` the footprints whose
    enclosed pads no rule admits, each with `why` (route.log's `pads no
    track leaves, no via allowed`); the verdict repeats them as
    `closed_pads`, with the nets among them that are open, and the open
    connections' action points there. The verdict groups equivalent land
    patterns under `via_in_pad_retries` when KiCad names those exact pads
    as open endpoints. The report lists the pad UUIDs, nets and references.
    `router_config_patch` gives explicit part entries to merge into the
    existing `via_in_pad` list when the fabrication process permits it.
    The through vias need clearance on the opposite side.
    `describe-kicad-board` lists enclosed pads before routing
    (`vias_in_pads`). The vias are written
    `(capping yes) (filling yes)`, so KiCad's fab outputs carry the
    process, and score-kicad-board's "vias in pads" does not count them
    (`filled_vias_in_pads` does; `vias_in_pads_at` lists every via in a
    small pad, filled or not, `vias_in_large_pads_at` those in large
    pads, which no count includes).
  - Open connections at a fine-pitch row: run with
    `PCB_ROUTER_TROUBLE_WHY=1` in the environment to see which open pads
    are boxed in by a neighbour whose route must cross theirs (the log's
    `crossing census` lines; docs/router.md "The crossing census").
  - `bga_fanout` (default true; docs/router.md "Prepared fan-outs for
    BGAs"): a ball grid array's inner balls, which no track between the
    outer balls serves and whose net's via is too large for the diagonal
    gap between four balls, each get a short track and a via in that gap
    before routing (the largest of the project's via sizes that keeps its
    clearances, the canonical dog-bone); the route ends on the via on any
    layer, and a dog-bone the route does not use is not written. The
    placer keeps the board's other side free under those vias. Set it to
    false to route without; run with `PCB_ROUTER_BGA_FANOUT_WHY=1` to see
    each array's plan (the balls planned, kept, and refused where a part
    on the other side or a neighbour's copper takes the gap). The
    placer's `bga_room` (default true; layout.json
    `{"placer": {"bga_room": false}}` turns it off; docs/placer.md "Room
    around grid arrays") keeps room around an array whose inner balls
    take those dog-bones: no part within a band on its side (the outer
    rings' tracks and a row of the class's vias: 1.5 mm beyond the balls
    at a 0.8 mm pitch), and on the other side only the array's
    own decoupling capacitors under it, off the fan-out's vias;
    board-placer.json's `array_rooms` says each band and which parts it
    let in. Arrays
    whose inner balls leave by vias in their pads or on the surface keep
    no room.
  - `pin_lines` (default unset: the router decides; docs/router.md
    "The rows decided at the probes" and "Lattice lines at pin rows"): the router's lattice gets lines
    through the pads of fine-pitch rows it misses. Unset, route mode
    decides twice: at the probes, where the leader's probe leaves pads
    unfinished at such rows, its rung is probed once more with the lines
    and they stay on when that probe leaves a tenth fewer nets unfinished
    (the run log: `probe pours=... with lines at the pin rows: 18 nets
    unfinished ...: it leads`); else after the ladder's leader's run when
    KiCad's open pads are in such parts (`open pads at pin rows the
    regular lattice misses (U19, U15)`). A board that completes without
    them never pays for them. Set it true in route mode when the open
    connections are pads of a 0.4 to 0.5 mm row with nothing else in the
    way and neither log line shows (a board without probes: fewer than
    four layers or 120 connections, on a short budget; the census line
    `no straight way out` under `PCB_ROUTER_TROUBLE_WHY`, or `dead_pads`
    on the row with no wall named); on every attempt it moves other
    boards' routes. False
    keeps the regular lattice. Whether the lines were on and why is in the
    report:
    `verdict.pin_lines` and board-router.json's `pin_lines` (`decided at
    the probes: the probe pours=tracks left 74 nets unfinished with pads at
    pin rows the regular lattice misses, 59 with lines at those rows, so
    the lines stayed on ...`, `decided after the leader's run: open pads at
    pin rows ... (U19, U15) ...`, or `on: pin_lines true in the router
    config`), stdout's `pin lines: ...` line and each attempt's
    `attempts[].pin_lines`; absent where the run had none. A layout
    decides them itself too (docs/router.md "A layout's
    rows decided by its probe's open pads"): where the race's probe of the
    placement it keeps leaves pads unfinished at rows the regular lattice
    misses, the first route starts over with the lines and every route
    after it (the moves, the final ladder) has them (`decided at the kept
    placement's probe: ...` in `verdict.pin_lines` and board-layout.json's
    `pin_lines`); otherwise the final ladder decides at its probes as
    route mode does. Set it true in a layout only where the verdict's
    action names it (a hot spot at a 0.5 mm row or finer that the layout
    routed without lines: its probes left no pad open at a missed row).
    The action is printed only where the setting changes the lattice of
    the layout's own router at those rows (board-layout.json's
    `routed.pin_rows_missed` names the parts; empty: at the layout's
    pitch the lattice with the lines is the regular one, so its own
    routes are the same with the setting, and only a finer rung of the
    final ladder can differ);
    false keeps every route of the layout on the regular lattice.
  - `blind_vias` (default false; docs/router.md "Blind, buried and
    micro vias"): on a board of three or more layers that allows them,
    a via that joins two layers pierces only the shortest allowed span
    holding both, so the layers it skips stay free for other nets, and
    is written as KiCad's blind, buried or micro via (KiCad's DRC
    accepts them: copper and a hole on their span only). What allows a
    span: `via_spans` in the router file (`["F.Cu-In1.Cu:micro",
    "In1.Cu-In4.Cu"]`, or the keywords `"blind"`, `"buried"`,
    `"micro"`), else the designer's own vias of those spans on the board
    or the `--reference` board (board-router.json's
    `rules.via_spans_designer` lists them), else a KiCad 6 or 7
    project's "allow blind/buried vias" and "allow micro vias". KiCad 8
    and later have no such switch: on a fresh board say `via_spans`
    yourself, and only when the fab builds them (they cost extra
    laminations). A route of a designer's board built with such vias
    (the input before `--strip`, or `--reference`) with the setting off
    gets a next action naming the board's spans and `"blind_vias": true`. Pour nets keep through vias; a BGA's dog-bone takes
    the shortest span to a layer it can route on (a micro via at the
    project's micro via size). `PCB_ROUTER_BLIND_VIAS=1` forces it on.
  - `automatic_planes` (default true): a two-layer board with no pour of
    its own (no zone of a tenth of the board) gets the ground net with
    the most pads (a name with `GND`, `VSS...` or `0V`; at least three
    pads) poured on both layers, as nine in ten designers' two-layer
    boards have it. Its pads join the pour by thermal reliefs where the
    fill reaches them and by tracks and stitching vias where it does
    not; the ladder keeps the attempt with the fewest open connections,
    with the pours connecting the pads or only filling around the
    ground's tracks (`pours`), and KiCad's check of the filled board is
    the judge either way. The signals cut the pours into pieces (the
    verdict's `pours` and its `pours are in many pieces` line say how
    many; `keep_whole` is the lever). A board with at least two inner
    copper layers and no pour gets that ground as a plane on the first
    inner layer instead, and the supply net with the
    most pads on the last inner layer. A supply net has at least three
    pads and is known by its name or by its pins: its own name, without
    the sheet path, starts with `+`, with a voltage (`3V3`, `5V`, `3.3V`,
    `12V_IN`) or with `VCC`, `VDD`, `VBUS`, `VIN`, `VBAT`, `VSYS`, `VIO`,
    `VREF`, `AVCC`, `AVDD`, `DVDD` or `V+`, or one of its pads is a
    power input in the schematic (so `/PWR3V3` on a regulator's and an
    IC's supply pins is one). A further supply of eight pads or more
    gets a region of the same layer around its pads, or around its
    largest cluster of pads, where no pad of the plane's supply or of
    an earlier region lies inside and the region is at most a third of
    the board; the other supplies route as tracks. The log says what
    was planned: `automatic planes: GND on F.Cu, B.Cu` on two layers,
    `automatic planes: GND on In1.Cu; +3V3 on In2.Cu; +1V2 on In2.Cu (a
    region around 12 pads)` on four (no pour on the outer layers there:
    name one with `add_pours` beside the planes if you want it). A rail the
    board's pins do not mark and whose name is none of these gets no
    plane: name it with `add_pours`, which replaces the whole plan;
    `"automatic_planes": false` leaves the board without pours.
  - `exclusive_planes`: an inner-layer pour over the whole board is a
    plane. Left unset, the router first keeps other nets' tracks out of it
    (it stays whole) and, if connections stay open, then lets them cut it
    as designers do (`plane_cut_cost`, default 3, prices that). `true` or
    `false` picks one.
  - `net_classes`: track widths and clearances for named nets, such as
    `[{"name": "Power", "nets": ["VBUS", "+5V", "GND"], "track_width_mm": 0.6,
    "clearance_mm": 0.3}]`. The fields are `min_track_width_mm`,
    `via_diameter_mm` and `via_drill_mm` besides those two. Nets take KiCad wildcards (`*`, `?`)
    and may leave out the sheet path's leading `/`. The first class naming
    a net wins. The classes go into the result's `.kicad_pro` ahead of the
    project's own, so KiCad and its DRC use the same rules. Without them,
    net classes come from the project.
  - **Necks**: at a pad narrower than the class's track and clearance
    together a track may be narrower than its class: as wide as the
    clearances to the neighbours leave it there, and the class's width
    again as soon as there is room. `min_track_width_mm` of a class
    (experimental) sets the narrowest its nets may have anywhere, necks
    included: `{"name": "Power", "nets": ["GND"], "track_width_mm": 0.5,
    "min_track_width_mm": 0.25}`. It is a rule: a pad that no track of
    that width reaches stays open, and the verdict's reason names the net,
    the minimum and the pad (`GND is held to
    net_classes[Power].min_track_width_mm 0.4: open at U2.30`); lower the
    minimum or give the pad room. Above the class's `track_width_mm` it is
    a config error (exit 2). The result's `.kicad_dru` gets a custom rule
    for it (`pcb-maker min_track_width Power`), so KiCad's DRC checks it
    too. Left out, the project's minimum track width holds.
  - **Supply widths**: a ground or supply net (a rail's name such as
    `+3V3` or `VBUS`, or a net on a power-input pin; three pads or more)
    that no class of the project gives a width is widened to twice its
    class's width, at most its median pad, wherever its routed track has
    the room; it keeps the class's width at its narrow pads and beside
    other copper. A net on a power path, whatever its name, is widened
    further: a net with a power-output pin, or with an inductor, a
    ferrite or a fuse of two pads on it (references `L`, `FB`, `F`: a
    converter's switch node, a motor driver's filtered output, the input
    before its fuse), from two pads on; or a net that a sense resistor
    (1 Ω or less by its value; of four terminals, between its two
    largest pads), a diode, a transistor's drain and source, a relay's
    contacts or a battery's cell join to a supply, where the current
    goes on to a connector, a power pin or the next such part (a FET's
    drain to a load's connector, a half bridge's phase, a driver's sense
    net, a load switch's output, a relay's contacts at a terminal block,
    the nets between a pack's cells; a resistor of 0 Ω and a jumper in
    such a path are passed); or the supply such a path starts from (a
    motor bridge's supply at its FETs' drains). Grounds stay at twice
    the class's width (they are poured), and a transistor's gate drive
    is not marked. It takes the narrower side of
    its median pad where it has the room, else half of that, and so on
    down to twice the class's width; over another net's pour that
    connects pads only where the pour can still pass beside the wider
    track. Where other copper leaves no room on one side of a stretch,
    it takes twice the class's width on the other side alone (the track
    there lies beside the routed line, joined to it at both ends).
    Beside a pad that another net's pour connects by thermal spokes it
    grows away from the pad, no closer to it than the routed track, and
    stays at the class's width between two such pads (any other supply
    stays at the class's width within 1.5 mm of such a pad). It
    costs no connection: the nets route at the class's
    width and the copper is widened afterwards. `verdict.json`'s
    `supply_widths` has per net the widths, how much of its track took
    them (`necked_mm`: what stayed under twice the class's width) and
    its longest run at the class's width or narrower (`narrow_run_mm`,
    with `narrow_run_at`: the layer, the place and the net's nearest
    pad), and one `next:` line sums it up. The nets on a power path
    with 1 mm or more of track under twice their class's width are
    named in a line of their own, the four with the most and a count of
    the rest (`8 nets on a power path have track thinner than their
    least supply width: +VM 27.8 of 165.1 mm under 0.25 mm (narrowest
    0.127 mm, the longest run 7.4 mm on B.Cu at (138.7, 89.4) near
    C16:1); ...`), with the `net_classes` entry that routes them at a
    width: the widening only uses room that is left, a class makes the
    room, and the tool does not know the current. The line does not
    change the verdict (a thin power track is no open connection), and
    `fab-kicad-board` shows it again before it releases
    ([check-and-fab.md](check-and-fab.md)): read it before a board that
    switches a motor, a heater or a relay's load is made. To give a rail a width of your
    own (for its current), name it in `net_classes` with a
    `track_width_mm`: the router then routes it at that width, which can
    cost connections on a dense board.
  - **Below the project's minimum**: a class's,
    `default_rules`' or a net's (`connection_rules`) track width below the
    board's `min_track_width`, a clearance below its `min_clearance` (and
    `default_rules`' or `connection_rules`' below the project's class
    clearance), `neck_width_mm` or `narrow_signal_mm` below
    `min_track_width`, `relaxed_clearance_mm` below `min_clearance`: the
    run is refused before any work (exit 2), one line naming each value,
    the project's minimum and where it comes from (`net_classes[Narrow]
    asks for track width 0.15 mm below the project's 0.2 mm
    (board.design_settings.rules.min_track_width in the .kicad_pro) on
    QSPI_SCLK`). KiCad's DRC holds the board to the project's rules, so
    narrower classes give width findings. To route with them anyway (a
    diagnostic control), add `"allow_below_project_minimum": true`: the
    run goes on, board-router.json's `rules.overrides` lists them and the
    verdict's first next actions warn. The verdict's `rule_overrides` says per value what became of it:
    `requested_mm`, `project_minimum_mm` with `project_source`,
    `routed_with_mm`, `emitted_track_widths_mm` (the widths written on its
    nets) and `emitted_below_minimum` (how many tracks are narrower than
    the minimum; both `null` for a clearance), `native_required_mm` (what
    KiCad's DRC holds the board to: the project's minimum, unchanged) and
    `native_findings` (KiCad's `track_width` or `clearance` findings on
    its nets; `null` when KiCad did not check). `describe-kicad-board` on the
    result shows both: `track_width_mm` (the project's, raised to the
    minimum) and `class_track_width_mm` (the class's own, which that run
    routed with); it does not report a changed minimum, since the
    project's is unchanged.
  - `existing_tracks` (default `keep`): route mode's handling of the
    board's own tracks and vias; `strip` is `--strip`.
  - `retained_pad_tips`: exact pad names for the detailed Keep router,
    for example `["U1:42", "U1:43"]`. See the retained-tip procedure below.
  - `prepared_row_escape_pads`: two to four exact consecutive pad names
    of one dense surface row on a fixed placement. Use on copper-free
    input or with `--strip`. See the prepared row escape procedure below.
  - `diff_pairs` (unset by default; `PCB_ROUTER_DIFF_PAIRS=1` or `0`
    where the settings name none). **Unset, the tool couples the pairs it
    recognises, in a route and in a layout, and you set nothing.** A pair
    is recognised by its nets' names (`USB_D+`/`USB_D-`, `USB_DP`/`USB_DM`,
    `ETH_TX_P`/`ETH_TX_N`, `TMDS_CLK_P`/`_N`, `CAN_P`/`CAN_N`, numbered
    lanes: complementary names with a word that says a differential
    interface, or `D`/`DATA` alone) or by a part's pins (a USB receptacle's
    `D+` and `D-`, a controller's `USB_DP` and `USB_DM`), whatever the nets
    are called; `describe-kicad-board` lists them (`diff_pairs`, with
    `interface` and `recognised_by`). Two nets whose names merely end like
    a pair's (a display's `C1P`/`C1N`, a crystal's, a battery's `PACK+`/`PACK-`)
    are not coupled. `route-kicad-board` routes the pairs' coupled runs
    with the board from the start where the board is routed from nothing
    (`--strip`, or a board without tracks): a run that finds no room
    there is given up and its pair routed single-ended in the same
    route, and where that route's first attempt leaves any unconnected
    item the board is routed as it is without pairs with the work that
    is left, and that board is kept unless it leaves more (the run says
    so: `differential pairs: the route with the recognised pairs' coupled
    runs left 4 unconnected items: the board is routed without them`).
    On a large multilayer board (four copper layers and 120 connections,
    whose route takes the whole budget in one attempt) the tool decides
    at its opening probes instead: the leading probe is run once more
    with the pairs' coupled runs, and the route goes on with them only
    where that probe leaves fewer nets unfinished, or none (`probe ... with the
    recognised pairs' coupled runs: 0 nets unfinished ...: it leads (0
    without)`; else `the probe without them leads`). You set nothing.
    After the route, on every board, the tool
    tries the pairs coupled once more (with work left in the budget and no
    connection open, the whole board again with the pairs as coupled
    runs; else, and always, also on a board that used its whole budget or
    has connections open, the pairs alone between the tracks that are
    there: a few seconds of work the tool keeps for it, up to 5 % of the
    budget and 40 s past it) and keeps the coupled board only where
    KiCad finds it no worse (no more unconnected items, no more errors)
    and the pairs run clearly more side by side than before without
    their lengths drifting apart. A pair that does not couple
    stays as it was routed: you never switch pairs off to get a complete
    board. The run prints one line (`differential pairs: 2 recognised
    (USB: /USB_D+ and /USB_D-, ...): 1 coupled, 0 partly, 1 routed
    single-ended; first reason: ...; largest skew 0.40 mm; impedance not
    controlled`) and the verdict's `diff_pairs` has, per pair, `outcome`
    (by the copper: `coupled` where at least half of each net's track
    runs beside the other, `partly coupled` from a fifth, else
    `single-ended`), `coupled_share`, `track_skew_mm`
    (the two track lengths apart; the review's `emc.pair-skew` judges the
    same number), `width_mm`, `gap_mm` with their `source`, and `why`
    where the coupled route was not taken (`default` is `recognised`
    then; a reason that begins `in the route:` is the first route's, one
    that begins `after the route:` the later try's). The commonest reason is the placement: a pair couples between
    two parts whose pads of the pair lie side by side, so keep a pair's
    series resistors or capacitors side by side (a row of the two in
    constraints.json) and near one end. The board is routed a second
    time with the pairs only where that can gain (no unconnected item on
    it, and a pair whose coupled run does not fail at its own pads); else
    the line says why not. On a large multilayer board that second route
    races the pairs too and ends at its probes where they lose (`was not
    kept (the leading rung's probe with the pairs left 9 nets unfinished,
    without them 2)`). Its lengths are compared from part to part, so a
    USB-C receptacle's second row does not count as skew there, while
    `track_skew_mm` is of the whole tracks and counts it.
    **Width and gap** are the project's: a custom rule's, else the net
    class's differential pair width and gap, else the net's track width
    and clearance. The impedance is not controlled (`diff_pairs.impedance`
    says so): the tool has no stackup solver, so set the class's pair
    width and gap from your fab's calculator where it matters. To leave
    the pairs as routed, set `"diff_pairs": false`; to name a pair the
    tool does not recognise, give it a name that says what it is (or a
    custom rule, below); to keep two nets with a pair's name apart, list
    them in `diff_pair_exclusions`.
    **Set to `true`** (experimental), every pair KiCad's name rule finds
    (`D+`/`D-`, `USB_DP`/`USB_DN`, also `C1P`/`C1N`) is routed in the route
    itself as coupled runs at the
    project's pair width and gap, negotiated with the other nets, their
    nets kept to the layers the rules allow, and the board is not compared
    with one without pairs: it can cost connections on dense boards
    (docs/router.md, "Differential pairs"). Route mode does this by itself
    where the project's custom rules ask for pairs (a `diff_pair_gap` or
    `diff_pair_uncoupled` constraint holding for a paired net; a net
    class's diff pair width and gap do not). The verdict's `diff_pairs`
    says which it was (`default`: `recognised`, `rules`, `off` or
    `explicit`) and what became of the pairs.
    **In a layout** the routes themselves plan pairs only with
    `"diff_pairs": true` in the router config
    (`layout-kicad-board <dir> <id> <out> router.json layout.json`), whatever
    the rules ask. What follows describes how a pair couples, in the default's pass and with
    the setting alike. A pair couples between two parts whose
    pads of the pair lie side by side (at most 3 mm apart, no other net
    between them). On a ball grid the pair's two balls may lie one behind
    the other from the grid's edge: the one behind leaves through the gap
    beside the front one. At a part the pair passes through on one pad
    row (an ESD array between a connector and an IC) only the link on the
    row's open side couples; the other's `why` says "a launch leads away
    from the link's other end" and its nets route as ordinary tracks, so
    the pair counts as partly coupled. A pair with no such link also takes
    a part's two pads with a ground pin between them as such a part (an
    HDMI receptacle's or an HDMI ESD part's shielded pairs), except where
    the pin would be walled in by the stubs (a 0.4 mm pitch USB mux: the
    pair's `why` says "the pin between its pads (U17.4) would be walled in
    by its stubs"). A pair's AC-coupling or series capacitor the placer
    put apart from its partner leaves the pair uncoupled ("fewer than two
    parts ... side by side"): a `row`
    of the two (`{"parts": ["C150", "C151"], "pitch_mm":
    1.0, "axis": "y"}`, a pitch no shorter than the parts along the axis)
    keeps them side by side. The placer makes those rows itself
    (`pair_rows`: on with `diff_pairs`, off without; layout.json
    `{"placer": {"pair_rows": true}}` or `false` sets it): two free parts of one footprint with two pads
    each on the two lines of a pair (the pair's AC-coupling capacitors or
    series resistors; the nets behind them are named by the chain
    whatever they are called, and the router routes them as ordinary
    nets) become a row of two
    when they share a face and have no authored position or rotation
    constraints. The row runs across their pads at the
    pair's track width plus gap where the footprint allows it (else the
    courtyards' width), turned so that each side faces its own nets' far
    pins (the pair's source and destination; any quarter turn where they
    lie to one side); `constraints[]` lists each as `pair_row` with a
    `detail` (the pitch and why, and whether it faces the pair's ends)
    and stderr says `placer: pair rows: ...`. Where the pairs route coupled it couples more, but `diff_pair_gap_out_of_range` rises
    (docs/placer.md, "Pair rows"). **Every route of a layout
    plans the pairs** (the first route, the placement
    race's probes, the moves, the final ladder), so the board kept is
    coupled where coupling is possible whichever stage made it, and
    `verdict.diff_pairs` is always filled when `diff_pairs` is on: no
    need to route the layout's `placed` board in route mode for the
    pairs. A
    run where only the first route ran and left pairs uncoupled says so
    in one next action (`diff_pairs: only the first route ran ...`) with
    the lever. The price: the links are nets of every route, and on a
    dense board with many pairs they cost connections
    (docs/experiments/pair-coupling.md):
    compare with a layout without it, and with `diff_pair_give_up` below.
    A `diff_pair_*` finding's next action says which of these happened:
    the setting where the pairs were off, else the counts and, per pair,
    why the links fell back (board-router.json `diff_pairs.pairs[].why`).
    For a native-checked board with zero opens,
    `verdict.diff_pairs.fallback_lengths` gives the exact net names, pads and
    planar track lengths of simple pairs routed separately. Use those net
    names to scope a KiCad `skew` rule if the electrical brief specifies a
    timing limit. [Skew on separately routed pair members](../router.md#skew-on-separately-routed-pair-members)
  - A link that cannot be coupled is dropped before the route: the
    router's first rounds with the pairs are a probe, and where it finds a
    link no path or no room the route starts again without it, its pair's
    two nets ordinary nets from the first round (`diff_pairs.given_up`
    counts them, `diff_pairs.link_probe_seconds` is what the probe cost).
    Nothing to set.
  - A pair whose pads lie in opposite orders at its two parts cannot run
    side by side from one to the other: it has to cross (two vias on one
    line), and around fine-pitch pads there is rarely room. The order is
    the netlist's and the footprints', not the placement's, so with the
    pairs on the verdict says it whatever the layout did: a next action
    `differential pairs reach their two parts in opposite orders: ...`
    names each pair with its pins at both parts (through its series
    parts where it has them). Exchange the pair's two pins at one part in
    the schematic where the part allows it (an FPGA's assignable pins, a
    link whose receiver may invert the polarity) and import again.
  - `diff_pair_give_up` (default off; `PCB_ROUTER_DIFF_PAIRS_GIVE_UP=1`
    where the settings name none) goes on with it in the route: a link the
    negotiation finds no path
    for, or whose conflicts stop falling once the price of sharing is high,
    is given up there; its pair's two nets route uncoupled from then on,
    in the same attempt, and the hard repair tries the link once more
    (docs/router.md, "Giving up on a link"). The verdict's
    `diff_pairs.given_up` counts the links given up, `not_routed` names
    them "given up in the negotiation: no room" (or "no path"). Where a
    dense board with many pairs loses connections to the pairs, try it and compare the two verdicts: it can cost coupled pairs and connections too, so it is
    not the default.
  - `diff_pair_return_vias` (default on with the pairs;
    `PCB_ROUTER_DIFF_PAIRS_RETURN_VIAS=0` where the settings name none)
    and `diff_pair_return_net` (default `GND`): a via of the reference
    net beside each via of a coupled run where one fits (docs/router.md, "Differential pairs"); the verdict's `diff_pairs.return_vias` counts them.
  - `length_matching` (default on; `PCB_ROUTER_LENGTH_MATCHING=0` or `1`
    where the settings name none): the project's custom `length` and
    `skew` rules over single nets and groups of nets. After the route a
    net shorter than a `length` minimum, or further than a `skew` maximum
    below the longest net of its rule, gets a meander on a straight track
    of its route (a KiCad tuning pattern), in route mode and on a
    layout's own routes alike. A net over a `length` maximum after the
    route is routed again the short way, pushing the nets in its way
    aside, where that opens nothing (no hard bound: a placement that puts
    the net's pads further apart than the maximum leaves it over). The
    verdict's `lengths` says per net what came of it. This runs only where the
    project has such a rule (without one: the next entry). With
    `length_reroute` (off by default) a net still below its minimum after the meanders is routed
    again with room beside it for the bumps and meandered again, kept
    where it ends nearer the rule (docs/router.md, "Length minima: the placer's share and the reroute").
    In a layout the placer keeps every two pins of such a net within 0.8
    of the maximum (`length_maxima`, on); with `length_minima` (off by default: it can meet more lengths and lose connections) it also keeps a two-part net's pins at least half the
    minimum apart: closer, no route with meanders makes up the minimum.
    board-placer.json's `length_rules` says per net what the placer held
    and where the pins ended (with either switch), and the constraints
    template names the rule with its nets and parts. A minimum the layout
    leaves short: lay out again with `{"placer": {"length_minima": true}}`
    and compare, or hold the parts apart with an `apart` entry
    (docs/constraints.md). What still needs `strip-kicad-tracks
    --keep-nets` ([other-commands.md](other-commands.md)) or tracks routed by hand: a dense bus on
    a fixed placement whose inner nets have a neighbour at the clearance
    on either side (the reroute finds them no room), and a minimum
    that needs a layer the route keeps for a plane. The
    `length_out_of_range` action says what the meanders added, what is
    missing and which lever is left.
  - **Length matching without a rule (nothing to set).** After the route
    the tool compares each recognised differential pair's two track
    lengths with what its interface tolerates (USB 2.0 1.1 mm, HDMI
    0.75 mm, Ethernet 0.25 mm, USB 3 / SGMII / PCI Express / SATA / MIPI /
    LVDS / DisplayPort / a lane of unknown speed 0.15 mm; CAN and RS-485 have
    none). Where a pair that runs side by side is over it, the shorter net
    gets a small meander (a KiCad tuning pattern) and KiCad checks the
    board; the meander is kept only where KiCad finds the board no worse
    (no more unconnected items, no more errors). `verdict.diff_pairs.pairs[]`
    says per pair `track_skew_mm`, `skew_tolerance_mm` with
    `skew_tolerance_source`, `skew_within`, and where a meander was kept
    `track_skew_before_mm` and `skew_meander_mm`; `skew_note` says why a
    pair over its tolerance was not lengthened (routed single-ended, a
    branch to a third part, no room). Groups of lines that an
    interface wants matched (a MIPI or LVDS link's lanes against its
    clock, HDMI lanes, an SD or eMMC bus, an RGMII direction) are
    recognised by name and **reported, not lengthened**:
    `verdict.length_groups` has the members' lengths, the `spread_mm` and
    the interface's `tolerance_mm`. A group over it gets a next action
    that spells out the `.kicad_dru` skew rule to add if your link runs
    fast enough to need it; with the rule the tool meanders the group
    (the entry above). I2C, SPI, UART, keyboard matrices and parallel
    buses at MCU speeds are never matched: they do not need it. A custom
    rule on a net decides for that net; `"length_matching": false` keeps
    the report and adds no meander.

## Pre-routed nets: keep what is routed

Route the traces that matter by hand (a differential pair, a crystal, a
switching loop; in KiCad or through its API), save the board, and route
the rest:

```sh
pcb-maker route-kicad-board <project-dir> <board-id> <out-dir> auto
```

- The board's own track segments, arcs and vias are **kept as they are**:
  the same items at the same coordinates, widths, layers and nets in the
  result. The router never owns them, so it never rips one up or reroutes
  it; other nets keep their clearance from them.
- **Their connectivity counts.** Pads a piece of kept copper joins (copper
  of the net overlapping on a layer both have, as KiCad's connectivity
  joins it) are one terminal of the net: that connection is made. A net
  they join whole has nothing left to route; a net they join in part is
  routed from the joined group to the rest. A piece on no pad of its net
  is a terminal of its own (KiCad wants it joined), unless the net has a
  pour, whose fill joins it (a stitching via). On a net whose pour
  connects its pads, a pad with a kept stub and via to the plane is
  connected: it gets no second via.
- `board-router.json` reports `kept_copper`: `segments`, `arcs`, `vias`,
  `nets`, `connections_made`, `nets_complete` and `floating` (pieces on no
  pad); stdout has a line `kept: ...`. `routable_connections` and the
  nets' `terminals` count what was left to route.
- The router joins a kept group at one pad, so a route can be longer
  than a connection to the nearest point on the existing track. KiCad
  checks the entire result, including any copper that was already there.
  By default `--reference` uses the input to identify pre-existing findings.
- When an authored short trace already escapes a crowded surface pad,
  select its exact `REF:PAD` in `retained_pad_tips` in the router JSON.
  The trace must be a single retained straight segment, at most 2.5 mm,
  with a stable UUID, one endpoint at the pad centre and a free tip
  outside the pad on the same layer. The source pad must have its own
  copper component. The router uses that tip as its terminal so it can
  extend the existing trace. Keep the original project and named areas
  with the board so KiCad checks the actual clearances. Use
  `kept_copper.retained_pad_tips` in `board-router.json` for selected
  tips and ignored pads. Check the returned native findings and opens
  to see whether each extension worked.
- If KiCad reports several open pads on one dense row, look for
  `prepared_row_escape_advice` in `inspect-routing-run`. Merge its
  `router_config_patch` into an ordinary route config and rerun on the
  same copper-free placement. To reroute the routed board itself, pass
  `--strip`. The planner sizes all of the short planar launches together
  using the project's item-specific clearance and minimum track widths.
  It leaves spacing for neighboring pad exits. Use the same router
  configuration with `layout-kicad-schematic --router-config` to plan
  launches on a new placement. The imported and placed boards remain
  copper-free, and the selected launches are part of the routed result.
  The project rules stay in place. Review `kept_copper.retained_pad_tips`,
  native opens and DRC before adopting the returned project.
- With an authored copper zone and existing tracks, `route-kicad-board`
  can use a fresh KiCad check to recognize connections through plane fill.
  It returns the original PCB byte for byte when all these connections
  already pass. On an eligible partial board, it can route the open nets
  while protecting the plane nets KiCad already verified. A protected trial
  must reduce native opens and preserve existing copper and native DRC.
  `input_connectivity` in `verdict.json` reports the decision, native open
  counts as stored and after refill, and any rejected trial. For a trial
  that introduced a reported error, `trial_rejection` includes KiCad's
  description and up to two affected items. Use `rejected_drc` for the
  complete trial report, including item UUIDs and positions. When KiCad
  caps a footprint-library warning category, `source_library_sample`
  points to a second check of the original project with its footprints
  listed in reverse order. Each additional trial warning must match an
  original warning, including its item UUIDs and multiplicity. If only the
  refilled result is closed, use the supplied `retry_argv` to save and verify
  the fills in a separate output directory.
- `--strip` (router config `"existing_tracks": "strip"`) removes the
  board's tracks, arcs and vias first: the board is routed from nothing.
  Copper zones stay either way. `layout-kicad-board` always strips (it
  moves the parts), and leaves out a zone its moves left without a pad
  of the zone's net ([agents.md](../agents.md)).

## Compare explicit copper pour policies

Run `compare-kicad-pour-policies` to compare several requested pours on
one layout brief. The policy file is a JSON array. Omit `add_pours` from
an entry to keep the shared router settings. An entry with `add_pours`
replaces that list and uses the ordinary layout's format for the requests.

```sh
cat > policies.json <<'EOF'
[
  {"name":"as supplied"},
  {"name":"ground on both sides","add_pours":[{"net":"GND","layers":["F.Cu","B.Cu"]}]}
]
EOF
pcb-maker compare-kicad-pour-policies project board comparison policies.json auto project/layout.json
```

Every policy gets the layout file's full `total_seconds` budget, so two
policies request twice that work. The comparison holds the work rates,
project, design rules, placement constraints and starting seed fixed.
The ordinary layout can choose different movable placements as it routes
each policy. The report includes initial and final placement digests.

`comparison/pour-policies.json` gives per-policy and total planned work,
the work reported by each run, raw and counted opens, raw errors, counted
new errors and inherited findings. On a panel, the raw open count includes
links between separate sub-boards that the layout verdict sets aside. The
comparison includes incomplete runs and their logs.

For a pad-relative zone, `bounded_regions` reports the requested rectangles
and the other nets' track length through them. A `keep_whole` suggestion for
that zone requires a part's proposed region to fit inside one rectangle and
to leave other nets' pads clear on the named layer. Apply the suggestion to
the existing bounded request on that layer.

A policy qualifies when the ordinary native layout verdict passes, all
placement constraints hold, and a schematic, where supplied, was checked
for parity. If a policy keeps the shared router settings, its parity
findings are the baseline and a candidate adding any of them is ineligible.
The comparison prefers fewer parity findings, then shorter physical track
length, then fewer vias. Inherited DRC findings can remain. The chosen
project, board and verdict are in `selected`. Exit 1 means `selected` is
`null` because no policy qualified.
