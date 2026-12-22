---
name: pcb-maker
description: Place, route, check and release KiCad boards with the pcb-maker CLI. Use when asked to lay out or route a KiCad PCB from a schematic or netlist, to route around hand-routed (pre-routed) traces, to check a board with KiCad's DRC, or to produce fab files (Gerbers, drill, BOM, placement) gated by DRC.
---

# pcb-maker

pcb-maker places and routes KiCad boards and lets KiCad's own DRC judge
the result. It needs `kicad-cli` (KiCad 10) on the PATH, or
`PCB_KICAD_CLI` naming it (on Windows KiCad's install directory is found
without either): route, layout, DRC, release and a schematic's
import check it first and exit 2 without it. Every command
prints its usage with `pcb-maker <command> --help`; the full guide is
docs/agents.md in the pcb-maker repository (an entry with a cookbook, and
topic files under docs/agents/).

## Workflow

If the mechanical brief is ready, use
`pcb-maker layout-kicad-schematic <schematic.kicad_sch> <id> <out> --constraints <constraints.json>`.
It runs ordinary import and layout. Read `<out>/workflow.json` for the
stage, exit code and next actions. Resolve its `outputs.result` and
`outputs.layout_verdict` relative to `<out>` to use the project and
verdict selected after any retry. Use `--mechanical-from` or `--layout-config` when you
have a donor or layout settings. For an exploratory import, use the
separate steps below.

1. From a schematic: `pcb-maker import-kicad-netlist <dir>/<name>.kicad_sch <project-dir> <id>`
   writes the board, `constraints.json` and `layout.json`.
2. Look at the board: `pcb-maker describe-kicad-board <project-dir> <id>`
   (parts, pads, nets with their class, `REF:PAD` names for constraints; `classes` as a table
   with the custom rules' widths per layer, `custom_rules` with what the router keeps of each);
   `--constraints-template <file>`
   writes a starter (the plug-in connectors' `edge`, the decoupling capacitors' `near`
   as `"advisory": true`: a miss is listed in the verdict's `advisory_missed` and does not make
   the result incomplete; remove `"advisory"` from one that must hold,
   an RF module's antenna at an edge where its footprint draws the keepout, and for a bank of parts
   on two nets (bulk capacitors) the `row` to paste in a comment; read its comments).
3. Say what the user wants in `<project-dir>/constraints.json` (below).
4. Check the constraints with a placement of its own, without routing, so far cheaper than a
   layout (a no where parts cannot fit in seconds). It places with the layout config's placement
   budget, seeds and router rules; the layout places again and can end on another placement:
   `pcb-maker place-kicad-board <project-dir> <id> <out> <project-dir>/layout.json`.
   A panel of different boards (pieces joined by tabs, mouse bites or V-cuts) whose
   nets do not tell the boards apart needs `--reference <designer's project>` here and
   in the layout (`verdict.sub_boards`).
5. Lay out: `pcb-maker layout-kicad-board <project-dir> <id> <out> auto <project-dir>/layout.json`;
   the finished project is `<out>/result`.
   A board already placed: `pcb-maker route-kicad-board <project-dir> <id> <out> auto`.
6. Release: `pcb-maker fab-kicad-board <out>/result <id> <release-dir> [--profile jlcpcb]`.

Nets left open: `pcb-maker inspect-routing-run <out> --reference <project-dir>` names each
open net's groups of pads (ref, number, uuid, position, layers), KiCad's pairs, the rules and
their sources, the designer's route, the hot spots' pads and nets and the ladder's attempts;
`access` and `cause` stay `unknown`. Read it before any design change: where the designer's
board routes the open nets (`reference.connected: true`), density is not the reason.

When checking a delivered board directly, run `kicad-cli pcb drc` on
the saved file and repeat with `--refill-zones`. A difference in open
connections means the saved and regenerated copper need separate review.

Other commands: `drc-kicad-board` (KiCad's DRC, cached), `score-kicad-board`
(quality measures and price), `review-kicad-board` (questionable design
choices as findings to fix or to accept in `review.json`; a layout, a route
and a release print its counts in `review` lines, which never change the
verdict), `repair-kicad-silkscreen`, `swap-kicad-pins`,
`export-kicad-fab` (fab files without the DRC gate), `strip-kicad-tracks`,
`strip-kicad-copper`. Output directories must not exist yet.

`repair-kicad-opens <routed-dir> <id> --local <out>` searches available
copper near native opens on a two-layer board. Pass a path to an alternate
board in place of `--local` to try copper from another route of the same
placement. Exit 0 means KiCad found
fewer open connections with no new findings. Check `open-repair.json` for
the remaining opens and the original findings.

`compare-kicad-pour-policies <project-dir> <id> <out> <policies.json> auto <project-dir>/layout.json`
runs each explicit `add_pours` policy with the full layout budget. Use the
selected project in `pour-policies.json`. Exit 1 means no policy qualified
under native checks. See `docs/agents/routing.md` for the policy file and ranking.

`repair-kicad-dangling <routed-dir> <id> <out>` checks whether one short
router-generated pad stub can be removed with no new KiCad finding. The
source is kept and `dangling-repair.json` records the check in the copy.

`repair-kicad-via-short <routed-dir> <id> <placed-dir> <out>` tries a
local detour around a shorted via. Supply the original placement so the
command can identify generated tracks. Inspect `via-detour.json` for the
native checks and repair outcome.

`shorten-kicad-pad-path <routed-dir> <id> <out> --pads <REF:PAD> <REF:PAD>`
tries a shorter connection between two pads on the same net and preserves
shared branches. Use the output copy when `pad-path.json` records a
shorter route that passed KiCad with both saved and refilled copper.
If the result is `unchanged`, read its reason and the named native report.
For capped library findings, restore the project's footprint libraries.
If the matching libraries are already configured in KiCad, retry with
`PCB_MAKER_KICAD_USER_LIBS=1` in a fresh output directory.

To inspect a `near` constraint on a completed board, run
`pcb-maker inspect-routing-run <run-dir> --near-paths`. Read the measured
planar trace span, intervening pads and layer changes. A small placement
distance can still leave the connection running through a distant header.
For a capacitor supply pad and an IC power input, append
`--decoupling-shortcut` to `shorten-kicad-pad-path` to try a direct
connection while keeping existing copper. Use the report's pad names
and check the delivered span in `pad-path.json`. The span excludes pad
copper, via copper and vertical barrel length.

`add-kicad-parallel-feed <routed-dir> <id> <out> --pads <REF:PAD> <REF:PAD> --layer <layer> --width-mm <width>`
tries a second via-free path between two connected pads on the same net.
Use it when a power analysis identifies a rail and load that need lower
drop. Check `parallel-feed.json` for the accepted length and native
verification, then rerun the electrical analysis on the returned PCB.

`repair-kicad-necks <routed-dir> <id>` tries adding copper at narrow
connections. For an approved hatch-hole area change, use
`repair-kicad-necks <routed-dir> <id> --retain-clipped-hatch <fraction> <out>`.
It publishes a separately checked copy with `hatched-neck-repair.json`.

## Read the verdict

Route, layout and placement write `<out>/verdict.json`, and their exit
codes agree with the verdict. A pour comparison points to each layout's
verdict from `pour-policies.json`.

| Exit | `status` | Do |
| --- | --- | --- |
| 0 | `complete` | Use the result. |
| 1 | `incomplete` (or `router_complete_unverified`) | Read `next_actions` and act on them; for a release, fix the findings. |
| 2 | `usage_error` | Fix the argument or input file the message names; nothing ran. |
| 3 | `cut` | The wall clock cut the run: rerun with a larger budget or on an idle machine. |
| 4 | `internal_error` | Report the error with the input. |

The printed `next:` lines are the short form of `next_actions`: ranked, cut near 160
characters, those of one kind merged, the input's own in one last line; `(next_actions[3])` at a
line's end names the entries with the full text.
Fields to read: `reason` (one line), `next_actions` (what to do, in
order: this run's actions first; the input's own observations last, each
starting with `nothing to do (the input's): `, those of one kind folded
into one line, each in full in `input_observations`; fab-kicad-board's and
drc-kicad-board's `next:` lines in the same order), `kicad_unconnected_items` and `new_findings_strict` (they decide),
`constraints_missed`, `unplaced`, `room` (`fitted_outline`: the larger
outline a placement gave every part a place on, with its `entry`; parts
held at two opposite edges stay at them, the board grows the other way), `outputs` (absolute paths), `cut`, `free_dimension`,
`fab_release`; `custom_rules` (each `.kicad_dru` constraint: `applied`,
`approximated`, `no_effect`, `unmodelled`, ...), `lengths` (the `length`
and `skew` rules per net), `narrowed_classes` (classes the narrow-signal step routed below
their width, which KiCad's DRC does not check; since 2026-11-06 only `Default`: every class the
designer named, an impedance or a power class, keeps its width), `class_layers` (per class the
layers its tracks went on, with a `warning` where an impedance class went on a layer its width is
not for: a `disallow track` rule per layer keeps it off), `sub_boards`, `ledger_wait_seconds` (the part of
`wall_seconds` spent waiting in the machine's memory ledger, not working); `designer_widths` (nets routed at under half the width the designer's board
gives them, a supply drawn wide by hand: the action has the `net_classes` entry), `pin_lines`
(route mode: whether the lattice had lines at fine-pitch pin rows, and why). Without a reference (a layout's
default) a footprint's own findings (`footprint_findings`) and the
input's own edge clearances, mask bridges and courtyards of parts kept
where the input has them (`input_findings`) do not count; `next_actions`
gives the custom rule or the exclusion that makes KiCad accept them.
Clearances and shorts between fixed parts always count.

On exit 1: where the first next action says the run searched at under half
the reference's rate and the first route took the whole budget, rerun as it
says (idle machine or the pinned rates) before anything else (SmartSpin2k: 475
unconnected so, 51 pinned). The hot spot's action names its tile's pads on the open nets
(`REF:NUMBER (x, y)`), the other nets in conflict there and its open link's far
end with a `near` entry to paste. For open connections run `inspect-routing-run` first (above;
with `--reference` its `reference.placement` says whether the designer's
route is on this placement or, for a layout, on the designer's own, with
the layout's own routes as `evidence_for_this_placement`);
too little room is a hypothesis, not a finding (`routed.diagnostics.hot_spots`
in `board-layout.json` says where nets fought, not why), so enlarge the
outline, move parts apart or add layers only where the reference does not
route the same nets. For an unplaced part, read `board-placer.json`'s
`unplaced_parts[].local_diagnosis`. A region's `fixed_region_cover` names
the held footprints that block every allowed pose on that face. Review
those holds and the assembly face before retrying. Check
`room.fitted_outline` when the outline can change (paste its `entry`). Missed constraints
report their measured `violation_mm`.

## constraints.json

`{"version": 1, "move_all": true, "outline": {"width": 60, "height": 40}, ...}`.
Keys: `place` (`"at": "top-left"`, or `x`, `y`, `angle`), `edge` (a part
flush on an edge, `opening_outwards`), `near` (`pin_of: "U1:3"`,
`max_mm`), `group`, `relative`, `apart`, `row` (parts at a pitch),
`region`, `keepout` (`copper: true` for no copper), `back`/`front`,
`fixed`, `rotation`, `hollow`, `overhang`, `add` (parts the schematic
lacks), `outline` (`width`/`height`, `corner_radius`, `polygon`,
`cutouts`, `pieces`, `shrink`). Unknown keys and parts are errors (exit 2).
A `row` keeps its parts' angle and runs from its first part along `axis` in that part's
frame: parts turned a quarter from the row's line are the other axis with the first part's
`rotation` a quarter turned (docs/constraints.md).
On a panel of copies (`verdict.panel_copies`) a `near`, `relative` or `apart` between two
parts of one copy holds in every copy (write it once); an `edge`, `region`, `place` or
`rotation` entry holds in the copy whose footprint it names (docs/agents/panels.md).

## layout.json

`{"placer": {"constraints": "constraints.json"}, "total_seconds": 1500}`.
`total_seconds` is the budget in seconds of work (30 lays out a small
keyboard); `moves: 0` makes a quick draft; `swappable` lets interchangeable
pins be reassigned; `free_dimension` (`{"edge": "bottom", "min": 34,
"max": 60, "step": 2}`) lays the board out at several sizes of one edge
and keeps the smallest clean one (give `total_seconds` several layouts'
worth).

Router options go in a JSON file in place of `auto`: `add_pours`
(`[{"net": "GND", "layers": ["B.Cu"], "plane": true}]`), `net_classes`
(`track_width_mm`, `clearance_mm` per net), `seeds`, `via_in_pad` (by default a
filled and capped via goes only into a BGA's enclosed pads where the designer's board,
the input or `--reference`, has vias in that footprint's pads; `["U106"]` names more
parts; the verdict names the part when such pads stay open), `diff_pairs` (route mode couples
the pairs where the project's `.kicad_dru` asks for them; a layout only with `"diff_pairs": true`;
a pair couples between two parts whose pads of the pair lie side by side, so keep a pair's
AC-coupling or series parts in a `row` of two (or the placer's `"pair_rows": true`, off by
default, which rows them itself at the pair's pitch, facing the pair's ends; a part's two pads with a
ground pin between them count for a pair with no other link, as on an HDMI receptacle or ESD part);
`verdict.diff_pairs`
says which coupled and why the others fell back (`skews[].uncoupled_mm`: each coupled pair's length
off its coupled run); every route of a layout plans them, so the
board kept is coupled whichever stage made it: no route-mode pass on the `placed` board is needed;
on a dense board with many pairs the links cost connections, so compare with a layout without them,
and with `"diff_pair_give_up": true`, which gives a link with no room up in the negotiation and routes
its pair uncoupled: jetson-nano-baseboard 23 and 44 unconnected down to 10 and 16 with as many pairs
coupled, but ducktop2's left_io lost 3 of 6 coupled pairs on one seed, so it is off by default). Blind,
buried and micro vias (`"blind_vias": true`, off by default): a via then pierces only the shortest span the
board allows, written as KiCad's blind/buried/micro via; the spans come from `via_spans`
(`["F.Cu-In1.Cu:micro", "In1.Cu-In2.Cu"]`, or `"blind"`, `"buried"`, `"micro"`), else the designer's own
such vias (board or `--reference`), else a KiCad 6/7 project's switches; KiCad 8+ has no switch, so on a
fresh board name `via_spans` only when the fab builds them. A route of a designer's board built with
such vias says so in a next action while the setting is off. `RAYON_NUM_THREADS=<n>` caps the threads
on a shared machine (results do not change).

## Pre-routed nets

Route critical traces by hand (or through KiCad's API), then
`route-kicad-board`: the board's own tracks and vias are kept unchanged
(never ripped up), pads they join count as connected, and only what is open is routed
(`kept_copper` in `board-router.json`). `--strip` routes from nothing.
`strip-kicad-tracks <board> <out> --keep-nets 'DVP_*'` keeps only those nets' tracks
(a designer's length-matched bus, which route mode then keeps and routes around).
A `length` rule's minimum in a layout: the router meanders; `{"placer":
{"length_minima": true}}` also holds the net's two parts at least half the minimum
apart (off by default: more lengths met, connections lost on the one board measured;
board-placer.json's `length_rules` says where the pins ended), and the router's
`length_reroute` (off) routes a net still short again with room for its meanders. Keep a designer's bus (`--keep-nets`) for
a dense bus on a fixed placement whose inner nets have no room beside them (route
mode; the `length_out_of_range` action says when).
A layout always strips (it moves parts).

## Fab release

`fab-kicad-board <project-dir> <id> <release-dir>` runs KiCad's DRC (and
ERC with a schematic) and refuses (exit 1, the findings in `next_actions`)
while copper errors or unconnected items remain; cosmetic findings do not
block, nor errors within one footprint each (a library footprint's pads at
its own holes: `footprint_note` gives the custom rule for the board's
`.kicad_dru` that makes KiCad accept them), `--allow-findings` overrides. Released (exit 0): `gerbers/` and
`<id>-gerbers.zip` (upload this), `assembly/` (position file, BOM),
`netlist/`, `<id>.step`, and `fab-manifest.json` (every file's sha256, the
DRC and ERC counts, KiCad's version, the board's `stackup`, `controlled_impedance`
where classes or rules set impedance widths (order impedance control on that stackup:
a next action says so), `polarised_parts`, the parts whose rotation to check in the
fab's placement preview, which the next action names). `--profile jlcpcb` adds JLCPCB's BOM
and placement columns (parts without an LCSC number: a footprint property `LCSC` when no schematic
is beside the board, the release's next action says which BOM lines); `--layers` picks the Gerber layers. The board is judged on its
own (every part and zone the board's); `--input <project-dir>` (the project it was laid
out from) judges it as the layout's verdict did, and names the findings between parts
kept where the input has them. `drc-kicad-board` takes `--input` too.
