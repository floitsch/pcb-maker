# `via_in_pad: false` and the exposed pads (2026-12-22)

A user of the tool prepared five two-layer boards for cheap fabrication
and hand assembly with stencil and reflow, without filled and capped vias,
and wrote `"via_in_pad": false` into the router config. The router still
put 0.6/0.3 mm vias into the exposed ground pads of the modules. KiCad's
DRC has no such rule, and the review said nothing.

Binaries: main `145b062a` (`build/bin/pcb-maker-main-145b062a`) and this
branch. Runs, inputs and scripts are under
`build/scratch/via-in-pad/false/`; `vias.py` there is the check: it loads
the result with KiCad's own `pcbnew`, takes every SMD pad's copper as
KiCad draws it, and lists each via whose ring reaches more than 1 um into
one. It shares no code with the router.

## The cause

`footprint_no_via_pads` (`board_router/lower/footprint.rs`) lists the pads
no via may overlap. It left out the exposed pad whenever `via_in_pad` was
not `true`, so `false` and unset were the same there, while the setting's
own text said that `false` admits none. The report is right, and the check
finds its eight vias at the places it gives.

Setting the list alone was not enough:

- The local repairs and the passes over a routed board wrote `false` into
  their copy of the config to say "plan no via into a BGA's pad". That
  would have closed the exposed pads there on every board, and it hid the
  user's own setting. They now say it with `plan_no_pad_vias`, and the
  setting stays what the user wrote.
- A repair command (`repair-kicad-opens --local`) reads the project's
  rules, not the router config, so it did not know the setting. It reads
  it from the routed board's board-router.json now.
- The plane escape's search looked at the pad it leaves and at other nets,
  not at the other pads of its own net.

## The rule

Unset and `true` and the list are as they were. `false`: no via the tool
places overlaps any SMD pad's copper, by the rule the other SMD pads had:
another net's via keeps its clearance beyond the copper, the pad's own
net's may touch it from outside. A via between the pieces of a split
pad is allowed where it overlaps none. No key was added and no rule names
a part.

## Every place that creates or moves a via

| Place | Under `false` |
| --- | --- |
| Lowering, `footprint_no_via_pads` | **Changed**: lists every SMD pad, the exposed pad's pieces and a touch electrode too |
| Via-in-pad plan (`via_in_pad.rs` `plan`, `far_side_vias`), the designer's entries, `lower/pad.rs` `via_in_pad` | Already none: `admission` admits no footprint |
| Lattice search, negotiation, rip-up, hard repair, trouble repair, via reduction, clean-up, compaction (`pcb-router`) | Follow the list: a via's node must pass `via_allowed` or `span_allowed`, which read the map built from it |
| Pour stitching (`stitch.rs`) | Follows the list (`via_allowed`) |
| Thermal vias, zone connection of an exposed pad (`measured_thermals`, `solid_starved_thermals`, manual spokes) | Place no via: they model or set the connection of vias the footprint draws as pads |
| BGA fan-outs (`bga_fanout.rs`) | Follow the list, and an exposed pad is no ball |
| Pair links, crossovers (`diff_pairs/transition.rs`) | Follow the list for the pair's own nets; other nets' pads keep their clearance |
| Pairs' return vias | Already keep out of all the reference net's own copper |
| Pair fallback, pair pass | Route on the lattice with the same list |
| Length pass | Places no via; **changed** to `plan_no_pad_vias` |
| Topological engine (an experiment switch) | Already keeps every via its clearance from all copper, its own net's too |
| `open_repair/local.rs`, `paired.rs`, `propose_direct_pad_path`, generated branches | Follow the list; **changed**: the setting reaches them, in a layout from the config, in a command from the routed board's report |
| `open_repair/terminal_launch` | Seeds tracks only, then routes on the lattice; **changed** to `plan_no_pad_vias` |
| `open_repair/plane_escape` | **Changed**: its search asks the list |
| `open_repair/plane_landing` | Kept out of the net's terminals and merged pads; **changed**: asks the list too, which holds pads that kept copper merged away |
| `pad_path/feed.rs` | One layer, no via; **changed** to `plan_no_pad_vias` |
| Route reuse | Refuses kept vias where `via_in_pad` is set at all (as before) |
| Generated pad-via move | Moves filled and capped vias only; `false` writes none |
| `drc-kicad-board --stitch-zone-island` | Kept a circle around each pad; **changed**: a custom pad's own copper too |
| `repair-kicad-opens <candidate>`, `--relocate <candidate>` | Take the copper of a board the caller gives; not refused, the review reports it |

The board's own vias (route mode's kept copper) stay as they are and are
the review's to report.

## The review

`dfm.via-in-pad` keeps its id: it is the same defect, and an `off` or
`accept` a project already has keeps its meaning. With `false` it reports
each open via over any SMD pad as a **likely problem**, with the pad as
its object (`U1.39`), the via's place and its drill. The severity is the
top one because the usual reason for a note (whether the fab fills the
vias is not in the board file) is gone: the project has said it does not.
Checked on a board with such vias, main's result for esp32-s3 routed
again with its copper kept: two findings, U1.39 at (29.132, 45.068) and
U2.41 at (74.217, 42.147), 0.3 mm drill.

`power.exposed-pad-no-vias` stays a note and says that the config keeps
the vias out; its advice is about the choice, not about a missing grid.

The review learns the setting from `vias_in_pads.forbidden` in the
board-router.json beside the board. A repair command deletes that report
as stale and leaves `run-settings.json` with the setting in its place.

An exposed pad that stays open is named in the verdict's reason, with the
setting, and has an action of its own. None of the five boards needed it;
a unit test holds it.

## The five boards

Layouts from the user's inputs and configs, 2 threads, a cold cache each.
All ten runs: complete, 0 unconnected items, 0 DRC errors, 0 parity
issues. "Route" is the first route's work seconds, "all" the layout's.

| Board | | vias over an SMD pad | vias | copper mm | route s | all s |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| esp32-esp32 | before | U1.39 (29.132, 46.973) | 43 | 1367.9 | 6.42 | 22.1 |
| | after | none | 43 | 1368.1 | 6.42 | 22.1 |
| esp32-s2 | before | U1.39 (29.175, 41.980), U2.61 (77.050, 44.480) | 55 | 1411.7 | 6.97 | 25.3 |
| | after | none | 50 | 1398.2 | 6.94 | 25.0 |
| esp32-s3 | before | U1.39 (29.132, 45.068), U2.41 (74.217, 42.147) | 51 | 1422.9 | 6.01 | 22.9 |
| | after | none | 51 | 1423.9 | 6.01 | 22.9 |
| esp32-c3 | before | U1.39 (29.200, 44.500), U2.19 (76.600, 44.300) | 37 | 1326.7 | 6.25 | 24.5 |
| | after | none | 36 | 1328.8 | 6.16 | 25.7 |
| esp32-c6 | before | U1.39 (29.132, 43.798) | 37 | 1341.0 | 5.68 | 21.7 |
| | after | none | 37 | 1341.2 | 5.68 | 21.7 |

All eight drills were 0.3 mm in 0.6 mm vias.

How each exposed pad is connected after (`island.py`; every pad is nine
pieces, joined by tracks and lying in the F.Cu ground pour, which joins
them solid):

| Pad | tracks that leave it | its pour piece on F.Cu | ways to the back in that piece | nearest to the pad |
| --- | --- | ---: | --- | ---: |
| esp32-esp32 U1.39 | 1 of 0.5 mm | 187 mm2 | 2 vias | 0.31 mm |
| esp32-esp32 U2.39 | none | 579 mm2 | 3 plated holes | 24.2 mm |
| esp32-s2 U1.39 | 1 of 0.5 mm | 120 mm2 | 2 vias | 0.32 mm |
| esp32-s2 U2.61 | none | 386 mm2 | 2 plated holes | 25.4 mm |
| esp32-s3 U1.39 | 1 of 0.5 mm | 423 mm2 | 3 vias | 0.31 mm |
| esp32-s3 U2.41 | 1 of 0.5 mm | 148 mm2 | 1 via | 0.35 mm |
| esp32-c3 U1.39 | 1 of 0.5 mm | 90 mm2 | 1 via | 0.31 mm |
| esp32-c3 U2.19 | 2 of 0.127 mm | 119 mm2 | 1 via | 0.31 mm |
| esp32-c6 U1.39 | 1 of 0.5 mm | 175 mm2 | 2 vias | 0.31 mm |
| esp32-c6 U2.29 | none | 325 mm2 | 2 plated holes | 33.3 mm |

(The nearest via's centre is 0.31 mm from the copper: its ring touches the
pad's edge from outside. The two U2 pads without a track on esp32-esp32
and esp32-c6 are the same before the change.) On seven of the eight pads
the via moved to just beside the pad. On the eighth, esp32-s2's U2.61, the pad
is in a larger piece of the pour and has no via near it: connected, but
its way to the back is 25 mm of pour. The tool adds no thermal
mechanism: one via carried these pads before too, and with `false` the
heat's way is the pour on the pad's layer.

## Unset, the list and `true`: identity

`result/*.kicad_pcb`, main against this branch, compared byte for byte.
The first six are boards of the nightly sweep of 2026-12-22 with its
source and layout.json; "list" is that sweep's own router.json (the
designer's parts), `auto` leaves the setting unset. The last three are the
user's inputs with the `via_in_pad` line removed: they complete with vias
in their exposed pads, and main gives the same boards with the line and
without it, which is the reported fault itself.

| Board | setting | status (both) | result |
| --- | --- | --- | --- |
| 0xCB 1337 | unset | complete | identical |
| 0xCB 1337 | list | complete | identical |
| framework_mobo_lefthalf | unset | incomplete | identical |
| framework_mobo_lefthalf | list | incomplete | identical |
| framework_mobo_lefthalf | `true` | incomplete | identical |
| MIDAS-MK1.1 | unset | incomplete (5 opens) | identical |
| esp32-s2 | unset | complete | identical |
| esp32-s3 | unset | complete | identical |
| esp32-c3 | unset | complete | identical |

## What is left

- The heat of a pad under `false` has no measure. The review's note says
  that it stays on one layer; whether that is enough is the user's call.
- esp32-s2's U2.61 has its nearest way to the back 25 mm off (above).
- The two searches off the lattice (plane escape, plane landing) run on
  boards with planes; the escape has a unit test under `false`, the
  landing shares its search, and no whole board with `false` exercised
  them.
- The other finding of the same report, power tracks at 0.127 mm, is
  another package.
