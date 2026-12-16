# Pair rows by default (not kept), and when the board is routed again (2026-12-16)

[pairs-default.md](pairs-default.md) made coupling the recognised pairs a
default and found two things: few pairs couple because a pair's series
parts stand apart on the tool's placements, and a board with a linkable
pair pays about one more whole route whether or not anything couples.
This package tried the placer's pair rows as a default for the recognised
pairs, and made the pass route the board again only where that can gain.

**Outcome.** The second-route criterion is in. The rows as a default are
not: they coupled more pairs (3 coupled and 8 partly of 34 before, 6 and
9 with rows), but over seven boards and two further seeds on the two
that got worse they lost one completion and left more connections open
in two more comparisons, with no completion won. `pair_rows` is as on
main: on where the router's `diff_pairs` is on, or set by hand.

Branch `pair-rows` from main `b2144eea`. Tools and outputs:
`build/scratch/pair-rows/` (`scripts/layout1.sh`, `seed1.sh`,
`collect.py` the layouts; `night.py`, `again.py` the pair pass over a
night's sweep logs; `place1.sh` the placement identity; `ends.py` a
pair's pads). Binaries: `build/bin/pcb-maker-main-526be5ee` (before; its
code is the base's), `pcb-maker-x1951` (the trial: rows for the
recognised pairs by default and the second-route criterion, commit
`d14b38bb`). The branch's tip has x1951's pass and main's placer.

## What changed

- **The board again.** The pass routes the whole board again with the
  pairs only where (`open_to_another_route`, `pair_pass.rs`)
  1. KiCad reports no unconnected item on the routed board, and
  2. a pair has a link that coupled in the probe or failed between the
     other tracks. A link the planner refuses at the pair's own pads ("no
     launch clear of the pads", "the launches are too close for a coupled
     run", "a launch leads away from the link's other end", "the pin
     between its pads would be walled in by its stubs"; not at an existing
     track) is refused in any route of the same placement.

  The summary line and `diff_pairs.summary` say why the board was not
  routed again. The probe and the commit of the pairs the probe coupled
  are unchanged.
- **Rows, tried and taken out.** In x1951 a layout (and
  `place-kicad-board`), with the placer's `pair_rows` unset and the
  router's pairs left to its default, gave the chains (`pair_chains`)
  with a recognised pair (`pair_recognition`) as one of their stages
  their series parts as rows of two; an explicit `pair_rows`, the
  router's `diff_pairs` and constraints naming the parts decided as
  before. The code is in commits `16566950` to `674db6ed` of the branch
  and removed at its tip.

## The criterion: the night's 41 boards routed again

The sweep of the night of 2026-12-16 (main `526be5ee`, the pass as merged)
recognised pairs on 59 of its boards and routed 41 of them again
(`again.py` over `build/nightly/2026-12-16/sweep/*/layout.log`): 10412 s
of work, 14 kept.

| board | unconnected before | probe: links coupled | the board again: work, s | its links coupled | kept | with this branch |
|---|---:|---|---:|---|---|---|
| 0xCB-1337__1337-v4.0 | 0 | 0 of 1 | 284 | 1 of 1 | yes | routed again |
| 0xCB-1337__pcb | 0 | 0 of 1 | 191 | 1 of 1 | yes | routed again |
| Qfwfq__qfwfq | 0 | 1 of 1 | 267 | 1 of 1 | no: no pair came out running more side by side than it did | routed again |
| Business-Cards__USB_Cable_Tester__PCB | 0 | 0 of 4 | 288 | 3 of 4 | no: it left 1 unconnected items where the board had 0 | routed again |
| Business-Cards__USB_Keypad | 0 | 0 of 1 | 399 | 1 of 1 | no: KiCad found more errors on it (connection_width 1 -> 3 | routed again |
| Business-Cards__WLED_Matrix | 0 | 0 of 1 | 332 | 0 of 1 | no: it left 1 unconnected items where the board had 0 | not routed again: fails at its pads |
| MyKiCad__protoesp | 1 | 0 of 1 | 51 | 1 of 1 | no: it left 5 unconnected items where the board had 1 | not routed again: unconnected items |
| glasgow__glasgow__revC3 | 53 | 0 of 2 | 123 | 0 of 2 | no: it left 112 unconnected items where the board had 53 | not routed again: unconnected items |
| ISS-PCB__MIDAS-MK1.1__MIDAS-MK1.1-revA | 1 | 2 of 2 | 50 | 2 of 2 | no: it left 4 unconnected items where the board had 1 | not routed again: unconnected items |
| ISS-PCB__MIDAS-MK2.1__MIDAS-MK2.1-revA | 0 | 1 of 2 | 250 | 2 of 2 | yes | routed again |
| ISS-PCB__MIDAS-MK2 | 0 | 2 of 2 | 273 | 2 of 2 | yes | routed again |
| jiran-ble-lite__jiran-ble-lite | 0 | 2 of 2 | 204 | 2 of 2 | no: it left 2 unconnected items where the board had 0 | routed again |
| OpenFC-Lite__OpenFC | 0 | 0 of 2 | 239 | 1 of 2 | yes | routed again |
| Telemetry__TelemetryOnboard | 0 | 0 of 4 | 292 | 1 of 4 | yes | routed again |
| rp2040-motor-controller__RP2040_base | 4 | 2 of 8 | 228 | 3 of 10 | no: it left 20 unconnected items where the board had 4 | not routed again: unconnected items |
| jetson-nano-baseboard__jetson-nano-baseboard | 0 | 4 of 50 | 373 | 14 of 53 | no: it left 6 unconnected items where the board had 0 | routed again |
| laptop__keyboard | 2 | 0 of 3 | 225 | 1 of 3 | no: it left 3 unconnected items where the board had 2 | not routed again: unconnected items |
| laptop__power | 0 | 1 of 2 | 310 | 2 of 2 | yes | routed again |
| SmartSpin2k__SmartSpin2k_Panelized | 3 | 0 of 9 | 211 | 0 of 9 | no: it left 38 unconnected items where the board had 3 | not routed again: unconnected items |
| atat-1800__ATAT1800 | 0 | 0 of 2 | 370 | 1 of 2 | yes | routed again |
| hackrf__hackrf-one | 0 | 0 of 1 | 422 | 0 of 1 | no: no pair came out running more side by side than it did | not routed again: fails at its pads |
| OnBoard__MotionCubeViewAllForces | 0 | 0 of 1 | 339 | 0 of 1 | no: no pair came out running more side by side than it did | not routed again: fails at its pads |
| OnBoard__PixelWave | 0 | 1 of 1 | 218 | 1 of 1 | yes | routed again |
| OnBoard__koeg-board-pcb | 0 | 1 of 3 | 261 | 2 of 4 | no: it left 2 unconnected items where the board had 0 | routed again |
| OnBoard__krishveercard | 0 | 1 of 2 | 340 | 1 of 2 | yes | routed again |
| OnBoard__woagboard | 0 | 0 of 4 | 139 | 2 of 4 | no: it left 1 unconnected items where the board had 0 | routed again |
| silkscreen-pcb__silkscreen_pcb | 0 | 0 of 2 | 229 | 0 of 2 | no: no pair came out running more side by side than it did | routed again |
| little-red-rover__little_red_rover | 0 | 0 of 1 | 367 | 0 of 1 | no: it left 1 unconnected items where the board had 0 | routed again |
| Quanta75__Quanta75_BareRP2040_JLCPCBAoptimized | 3 | 3 of 8 | 96 | 4 of 8 | no: it left 37 unconnected items where the board had 3 | not routed again: unconnected items |
| Quanta75__Quanta75_RP2040Stamp_JLCPCBAoptimized | 0 | 1 of 9 | 266 + 97 | 4 of 9, then 1 of 6 | yes | routed again |
| rosco_m68k__rosco_m68k__kicad | 0 | 0 of 1 | 376 | 0 of 1 | no: it left 1 unconnected items where the board had 0 | routed again |
| capybully_keyboard__capybully | 0 | 1 of 1 | 380 | 0 of 1 | no: no pair came out running more side by side than it did | routed again |
| le_chiffre_keyboard_stm32__stm32_chiffre_36keys | 0 | 1 of 2 | 206 | 2 of 2 | no: no pair came out running more side by side than it did | routed again |
| le_chiffre_keyboard_stm32__stm32_hotswap_chiffre | 0 | 1 of 2 | 194 | 2 of 2 | yes | routed again |
| PolyKybd__poly_corne_split42_left | 1 | 1 of 3 | 43 | 0 of 3 | no: it left 286 unconnected items where the board had 1 | not routed again: unconnected items |
| PolyKybd__poly_corne_split42_right | 0 | 0 of 3 | 181 | 1 of 3 | no: it left 50 unconnected items where the board had 0 | routed again |
| PolyKybd__poly_kybd_split72_left | 1 | 0 of 3 | 186 | 0 of 3 | no: it left 30 unconnected items where the board had 1 | not routed again: unconnected items |
| PolyKybd__poly_kybd_split72_right | 0 | 0 of 3 | 333 | 1 of 3 | no: it left 8 unconnected items where the board had 0 | routed again |
| bumwings-kbd__bumwings_v001_core | 0 | 1 of 1 | 144 | 1 of 1 | yes | routed again |
| keyboards__ghoul | 0 | 0 of 2 | 358 | 1 of 2 | no: it left 2 unconnected items where the board had 0 | routed again |
| Castor_and_Pollux__mainboard | 0 | 1 of 2 | 261 | 1 of 2 | yes | routed again |

What it says:

- **With unconnected items on the routed board the second route was kept
  on none of nine** (it left 3 to 286 items open where the board had 1 to
  53). Rule 1 leaves those out.
- **A second route whose first route had none of the links coupled used
  its whole budget and was never kept** (WLED_Matrix, hackrf-one,
  MotionCubeViewAllForces, silkscreen_pcb, little_red_rover, rosco_m68k,
  capybully: 230 to 422 s each). On three of them the probe had already
  said that the only link fails at the pair's own pads (a pin walled in
  on two, no launch clear of the pads on one): rule 2 leaves those out.
  On the other four the probe's run failed between the tracks, or coupled
  with its lengths apart, and the second route is still run.
- **"The probe coupled a link" does not separate.** It was the first
  criterion tried here. Of the boards without unconnected items, the
  second route was kept on 9 of 15 where the probe coupled a link and on
  5 of 17 where it coupled none (0xCB-1337 pcb and 1337-v4.0, OpenFC,
  TelemetryOnboard, ATAT1800): dropping the latter would save twelve
  wasted routes and lose five of the fourteen boards the second route
  couples. Not taken.
- Together the two rules leave out 12 of the 41 second routes (about
  2300 of the 10412 s) and none of the 14 that were kept. The probe's
  reasons on the 14 kept boards are not in their reports (a kept second
  route replaces them), so "none of the kept" rests on the second route
  having coupled a link on each of them, which a pad-refused link cannot.

## The rows trial: layouts before and after

Layouts of the night's sweep projects as the night ran them (its
`layout.json`, `router.json` and budget; 2 threads, a cold cache, three
side by side), main's binary against x1951 (rows and the criterion). Seven boards whose
recognised pairs have series parts and three with pairs and none. `work`
is the log's `in all`; the pairs are counted by the copper (coupled from
half of each net's track beside the other, partly from a fifth).

| board | rows | before: status, unconnected, work; coupled / partly / apart; the pass | after | placement |
|---|---|---|---|---|
| pcb | R8 and R9 at 0.71 mm | complete, 0 open, 483 s; 0 / 2 / 1; routed again, kept | complete, 0 open, 462 s; 2 / 0 / 1; routed again, kept | differs |
| 1337-v4.0 | R3 and R4 at 1.47 mm | complete, 0 open, 504 s; 1 / 0 / 1; routed again, kept | complete, 0 open, 479 s; 0 / 2 / 0; routed again, kept | differs |
| qfwfq | R4 and R3 at 1.47 mm | complete, 0 open, 701 s; 0 / 0 / 2; routed again, not kept | complete, 0 open, 816 s; 1 / 1 / 0; routed again, kept | differs |
| WLED_Matrix | R3 and R2 at 0.95 mm | complete, 0 open, 1460 s; 0 / 0 / 6; routed again, not kept | incomplete, 1 open, 1037 s; 0 / 0 / 6; not routed again | differs |
| zpn_devboard | R10 and R11 at 0.95 mm | complete, 0 open, 878 s; 1 / 3 / 8; as routed | complete, 0 open, 1406 s; 2 / 4 / 6; as routed | differs |
| MokyaLora | R4 and R5 at 0.81 mm | complete, 0 open, 1012 s; 1 / 1 / 2; as routed | complete, 0 open, 1406 s; 1 / 2 / 1; as routed | differs |
| Sisu_SSE-9 | R23 and R24 at 0.95 mm | incomplete, 1 open, 1462 s; 0 / 2 / 3; as routed | incomplete, 4 open, 1294 s; 0 / 0 / 5; not routed again | differs |
| capybully | none | complete, 0 open, 1110 s; 0 / 0 / 1; routed again, not kept | complete, 0 open, 1110 s; 0 / 0 / 1; routed again, not kept | identical |
| MIDAS-MK2.1-revA | none | complete, 0 open, 689 s; 2 / 0 / 0; routed again, kept | complete, 0 open, 689 s; 2 / 0 / 0; routed again, kept | identical |
| keyboar_ | none | complete, 0 open, 507 s; 1 / 0 / 0; as routed | complete, 0 open, 507 s; 1 / 0 / 0; as routed | identical |

- **The three boards without rows are byte-identical** in the placed and
  in the routed board (capybully `52522950f24cff81`, MIDAS-MK2.1
  `b9255b9fc75153b5`, keyboar `1779b1ca1d77f759` both times). capybully
  still pays its second route (1110 s in all): its probe couples the link
  with the lengths 18.9 mm apart, which is not a failure at the pads.
- **The seven boards with a row: 34 recognised pairs, 3 coupled and 8
  partly before, 6 and 9 after.** 0xCB-1337 pcb goes from none of its
  three pairs coupled to two (`/D+` 0.26 to 0.82 of its track beside its
  partner, `/USB+` 0.00 to 0.81), Qfwfq from none of two to one and one
  partly, zpn from 1 and 3 to 2 and 4, MokyaLora from 1 and 1 to 1 and 2.
  1337-v4.0 trades one coupled pair (0.58) for two partly coupled (0.44,
  0.35).
- **One completion is lost: WLED_Matrix**, complete before after 22
  attempts and 1460 of its 1500 s, ends with one unconnected item after.
  The item is a supply pad (`Net-(LDO1-Vin)` at LDO1, 40 mm from the
  row); the placement with the row routed better at first (6 open after
  the first route against 9, 4 unconnected items at the ladder's first
  attempt against 7) and the ladder then stopped at one open with 460 s
  unused. Sisu_SSE-9, incomplete both times, goes from 1 unconnected item
  to 4 (all on `+3.3V` at U7 and U4).
- **Work.** Where the second route is left out the pass costs its probe
  (WLED_Matrix, Sisu_SSE-9: a few seconds); where it runs, as before.
  zpn and MokyaLora use more work with the row (878 to 1406 s, 1012 to
  1406 s): the placement differs and the route takes longer, not the pass.

### Two further seeds on the two boards that got worse

The same layouts with the placer's `tuning.seed` 101 and 201 (default 1),
four side by side:

| board | seed | main: status, unconnected, work; coupled / partly / apart | rows (x1951) | the row |
|---|---:|---|---|---|
| WLED_Matrix | 1 | complete, 0, 1460 s; 0 / 0 / 6 | incomplete, 1, 1037 s; 0 / 0 / 6 | to one side of the pair's ends |
| WLED_Matrix | 101 | incomplete, 1, 1446 s; 0 / 1 / 5 | incomplete, 1, 1212 s; 0 / 0 / 6 | to one side of the pair's ends |
| WLED_Matrix | 201 | incomplete, 1, 1413 s; 0 / 0 / 6 | incomplete, 2, 1042 s; 0 / 0 / 6 | to one side of the pair's ends |
| Sisu_SSE-9 | 1 | incomplete, 1, 1462 s; 0 / 2 / 3 | incomplete, 4, 1294 s; 0 / 0 / 5 | to one side of the pair's ends |
| Sisu_SSE-9 | 101 | incomplete, 2, 1410 s; 1 / 1 / 3 | incomplete, 2, 1419 s; 1 / 0 / 4 | faces the pair's ends |
| Sisu_SSE-9 | 201 | incomplete, 1, 1419 s; 0 / 0 / 5 | incomplete, 1, 1458 s; 1 / 0 / 4 | faces the pair's ends |

Every unconnected item is on a supply net (`+3.3V`, `Net-(LDO1-Vin)`,
`+1V1`, `Net-(U7-VREG_LX)`), none on a pair. The lower work on
WLED_Matrix with rows is the second route left out (its board has an
unconnected item), not the rows.

**The decision.** The rule set beforehand: rows are not a safe default if
any of the four further comparisons is worse again and rows win no
completion in them. WLED_Matrix at seed 201 has two unconnected items
with rows and one without; the other three are equal; no completion is
won. With the first runs that is three comparisons of six worse (one of
them a completion), three equal, none better, and on these two boards no
pair coupled more for it (WLED_Matrix none either way; Sisu 0, 1, 0
coupled without and 0, 1, 1 with, and fewer partly). The default is off
again and its plumbing removed.

**What would make rows safe to try again.** The row is a rigid body of
two parts that the placement must put somewhere; where it cannot stand
between the pair's two ends it costs room and gives the router nothing.

- *A row only where it faces both ends.* On all three WLED_Matrix
  placements and on Sisu's first the row "lies to one side of the pair's
  two ends" and nothing coupled through it; on the four boards that
  gained, and on Sisu's two further seeds (equal in connections, one more
  pair coupled at seed 201), it faces them. Facing is known after the
  placement only: the row would have to be released (the two parts placed
  freely again, or the placement without rows kept) where it does not
  face its ends, which makes the row a candidate the placement race
  judges and not a constraint.
- *Row mirroring.* A row's first part is the positive net's; it turns but
  cannot swap its two parts, so where a part at one end has the pair's
  pins in the other order the pair crosses behind the row ("a launch
  leads away from the link's other end").
- *The pair's order as a term of the placement* (which side of a part a
  pair leaves, and in which order: capybully below), so that the ends
  agree before a row is put between them.
- And a judge over more than seven boards: the eight complete boards of
  the sweep that get a row, on pooled seeds.

## Identity

With the rows out the placer is main's: every placement is main's, and a
board without a recognised pair is not touched by the pass (it returns
before it reads anything, as before). What the tip changes is the pass on
boards with recognised pairs: where the second route is left out, the
board stays as routed.

- Layouts, main against x1951, the three boards without series parts on
  their pairs (so without rows; x1951's pass is the tip's): the placed
  and the routed boards are byte-identical (table above).
- For the trial: `place-kicad-board` on the short tier's twelve boards
  (the night's `short/*/source`, `layout.json`, `router.json`; 1 thread,
  cold caches), sha256 of the placed board, main against x1951: the nine
  boards without a row identical (the four without a recognised pair:
  spell_tome_bottom `0ccd779e3cbf4b7b`, eternal-keypad
  `181c5e5a6f564d94`, urchin `0adff202ac80c2ff`, CharlieBoard Blue_Line
  `974acb4192f02704`; and USB_Cable_Tester, USB_Keypad, MIDAS-MK1.1,
  OpenFC, reCamera, with pairs and no series parts to row); 1337-v4.0,
  WLED_Matrix and framework_mobo_lefthalf got rows and differed.

Over the night's 58 boards with up to 20 recognised pairs, 17 would get
rows (1 to 6 each).

## The pairs' ends

Seen in these runs, not built:

- **Crossed order at the two ends.** capybully's pair runs between a
  header (pin 2 `D_N`, pin 3 `D_P`, 1 mm apart along x) and the
  controller 9 mm to its right (`D_P` above `D_N`, 0.5 mm apart along
  y). Leaving the header upwards and turning right puts `D_N` on top,
  where the controller has `D_P`: the coupled route has to leave the
  header downwards and go round, and comes out 18.9 mm apart in length.
  A half turn of the header, or the controller on the other side, would
  remove it; the header is at the board's edge here. The verdict's
  `emc.pair-crossed-ends` and [pair-source.md](pair-source.md) describe
  the same thing. A general lever would be the pairs' order as a term of
  the placement (which side of a part its pair leaves and in which
  order), not a turn of one row.
- **A row has one order.** The row's first part is the positive net's
  and its turn is chosen to face the two ends (`facing`); it cannot swap
  its two parts. Where the part at one end has the pair's pins in the
  other order the pair crosses between the row and that part ("a launch
  leads away from the link's other end" on a link of Qfwfq's and of
  zpn's pairs behind their rows). Letting the facing step also try the row mirrored (negative
  first) is small and was not tried.
- **Two pins too close or walled in** ("the launches are too close for a
  coupled run", "the pin between its pads would be walled in": zpn,
  MokyaLora, Sisu, WLED_Matrix, before or after) are the footprint's pitch against the
  pair's width and gap, not the placement.

## Not verified, and what is left

- No tier was run. The tip's binary (x1951's pass with main's placer) was
  gated and not run on boards again: its pass was measured in x1951, its
  placer is main's.
- The yield problem of pairs-default.md stands: without rows a pair's
  series parts stand apart and the pair has no link. `"pair_rows": true`
  remains the lever for an agent, at the risk measured here.
- The second route is a whole ladder (four or more attempts, 200 to 400 s
  where the layout's first route took 20 to 250 s). It goes on after its
  first attempt has coupled none of the links, when it can no longer be
  kept: stopping it there would have saved the seven boards above their
  whole budget. That is a change inside the ladder and was not made.
- Rows are made for chains KiCad's name rule starts (`pair_chains`); a
  pair recognised only by a part's pins, whose nets the name rule does
  not pair, gets no row.
- The pad-refusal texts are matched as text (`AT_THE_PADS` in
  `pair_pass.rs` against `plan_link.rs`); a reworded message there would
  make the pass route again as before, not skip wrongly.
