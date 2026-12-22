# pcb-maker for agents

You have a KiCad schematic, or a board with footprints and nets from
"Update PCB from Schematic", SKiDL or a generator. pcb-maker places the
parts, routes the board, tells you precisely what it achieved, and writes
what a fab needs to make and assemble it.

This file is the entry: read it whole. The detail is in the topic files
under [agents/](agents/) (the [map](#the-topic-files) is at the end); open
the one the cookbook row or the verdict points to. An agent CLI that reads
skill files can load the short form,
[skills/pcb-maker/SKILL.md](../skills/pcb-maker/SKILL.md) (install:
README.md, "For agents"); a test keeps it in step with the command table
and the exit codes.

**It needs KiCad 10.** pcb-maker writes KiCad 10 boards and judges them
by KiCad's own DRC, so `kicad-cli` of KiCad 10 must be on the `PATH`, or
`PCB_KICAD_CLI` must name it (on macOS
`/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli`; on Windows
`kicad-cli.exe` is also found in KiCad's install directory,
`C:\Program Files\KiCad\<version>\bin`, without either). On Windows no
run with KiCad has been checked (README.md, "Windows").
`route-kicad-board`, `layout-kicad-board`, `drc-kicad-board`,
`fab-kicad-board` and the import of a schematic ask `kicad-cli version`
before any work: a missing or failing kicad-cli, or one older than
KiCad 10, is an input error (exit 2) whose `next_actions` says this.

## The commands, in the order you use them

`<project-dir>` is a KiCad project directory holding `<board-id>.kicad_pcb`
(and its `.kicad_pro`, where the design rules come from); `<out-dir>` must
not exist yet. `pcb-maker <command> --help` gives every argument and
default.

| Step | Command | What you get |
| --- | --- | --- |
| 1. A board from a schematic | `pcb-maker import-kicad-netlist <name>.kicad_sch <project-dir> <board-id>` | A board with every footprint on its nets, stacked at one point, plus starter `constraints.json` and `layout.json`. Not needed when you already have such a board. [schematic.md](agents/schematic.md) |
| 2. Look | `pcb-maker describe-kicad-board <project-dir> <board-id> > board.json` | Outline, layers, every footprint (`reference`, `at`, `side`, `uuid`, pads with nets), nets, classes. With `--constraints-template <new-file>` also a starter `constraints.json` inferred from the board. [board.md](agents/board.md) |
| 3. Say what you want | edit `constraints.json` | Outline, fixed parts, edges, `near`, regions, sides. Unknown keys, parts or pads are errors. [board.md](agents/board.md), [../constraints.md](constraints.md) |
| 4. Check the constraints | `pcb-maker place-kicad-board <project-dir> <board-id> <out-dir> <project-dir>/layout.json` | A placement without routing, and the verdict on it: parts without a place, constraints missed, `room`. [layout.md](agents/layout.md) |
| 5. Lay out | `pcb-maker layout-kicad-board <project-dir> <board-id> <out-dir> auto <project-dir>/layout.json` | Placement and routing, checked by KiCad; the finished project in `<out-dir>/result/`. [layout.md](agents/layout.md) |
| 5'. Or route only | `pcb-maker route-kicad-board <project-dir> <board-id> <out-dir> auto` | The placement as it is, routed and checked by KiCad; the project in `<out-dir>/`. [routing.md](agents/routing.md) |
| 6. Read the verdict | exit code, the `verdict:` and `next:` lines, `<out-dir>/verdict.json` | Below. [verdict.md](agents/verdict.md) |
| 7. Order it | `pcb-maker fab-kicad-board <out-dir>/result <board-id> <release-dir> [--profile jlcpcb]` | Gerbers, drill, placement, BOM, netlists, STEP, a manifest and a zip, or a refusal. [check-and-fab.md](agents/check-and-fab.md) |

Steps 1 and 5 in one command, when the mechanical brief is ready:
`pcb-maker layout-kicad-schematic <name>.kicad_sch <board-id> <run-dir> --constraints constraints.json`
([schematic.md](agents/schematic.md)).

`auto` in the router config position takes the design rules (net classes,
clearances, widths, vias) from the project's `.kicad_pro`; a JSON file
there sets router options on top of them ([routing.md](agents/routing.md)).
`layout.json` is the layout config; the smallest one is
`{"placer": {"constraints": "constraints.json"}}` (the path is relative to
the project directory).

Four things that surprise:

- **`layout-kicad-board` always removes the board's tracks and vias** (it
  moves the parts); copper zones stay, but for a zone the moves left
  without a pad of its net (the designer's pour of a motor phase under
  its MOSFETs once they are elsewhere): it would fill as copper on no
  pad, so it is left out of the result and named (`dropped_pours` in
  `placed/board-placer.json`, a `next:` line; `add_pours` in the router
  config draws a pour where the parts are now, `fixed` keeps the parts
  and with them the designer's). Only `route-kicad-board` keeps existing
  copper, and only without `--strip`.
- **Say which parts stay.** Without `move_all` the placer keeps by default
  the parts that look deliberately placed (locked parts, parts without a
  net, parts at the edge) and moves the rest. With `"move_all": true`
  every part moves but the locked ones and those named in `fixed`: write
  both, so that what stays is what you named.
- **Budgets count work, not wall time.** `total_seconds` in `layout.json`
  (default 1500) is seconds of work at the reference machine's fixed
  rates, on every machine and under any load. The binary measures its own
  machine at the start only to predict the wall clock and to stretch the
  wall-clock guards. `RAYON_NUM_THREADS=<n>` caps the threads (default: every core);
  it changes the wall clock, not the result.
- **Leave the router's `seeds` unset in a layout.** A value above 1 turns
  the layout's placement race off (the log says `layout: router seeds N:
  no placement race`).

## The verdict

Every run of `route-kicad-board`, `layout-kicad-board`,
`place-kicad-board` and `fab-kicad-board` ends with an exit code and a
verdict that say the same. Stdout ends with one `verdict:` line and ranked
`next:` lines; `<out-dir>/verdict.json` has everything in full.

| Exit | `verdict.status` | Meaning | What to do |
| --- | --- | --- | --- |
| 0 | `complete` | The run finished and the result passes. | Use it. |
| 1 | `incomplete` | The run finished and wrote its result, but connections are open, there are new DRC errors, constraints are missed or parts found no place. | Read `next_actions`. |
| 1 | `router_complete_unverified` | KiCad's check was skipped (`PCB_SKIP_NATIVE`, `skip_native_verification`) and the router's own count finds nothing open. Not a pass. | Check the board (`drc-kicad-board`) before using it. |
| 2 | `usage_error` | Bad arguments or input: a missing file, invalid JSON, an unknown key or part, an output directory that exists, a constraint no placement can keep. Nothing was routed. | Fix the input the message names. |
| 3 | `cut` | Incomplete, and the wall clock (not the work) cut the run short: the result depends on the machine's load. | Rerun on a less loaded machine or with a larger budget. |
| 4 | `internal_error` | An internal error or a panic; also a KiCad check that ran but left no readable report. | Report it with the input. |

A process killed by a signal has no verdict and no report. The other
commands exit 0 when done, 1 when their result is incomplete, 2 on usage
or input errors and 4 on internal errors.

**The pass rule.** KiCad's own DRC on the result decides, not the router's
count: `complete` means KiCad reports no unconnected item and no error
that the reference board does not have at the same place. A layout or
placement must also place every part and keep every constraint (a limit
missed by at most 0.05 mm is kept). What counts and what does not (the
reference board, a footprint's own findings, the input's own findings):
[verdict.md](agents/verdict.md).

**Start here in `verdict.json`:** `status`, `exit_code`, `reason`; then
`kicad_unconnected_items` (KiCad's count, the one that decides;
`unconnected_terminals` and `open_connections` are the router's own
counts, in other units), `new_findings_strict` (KiCad's errors that are
the run's own), `constraints_missed`, `unplaced`, `cut`; then
`next_actions` (every action in full; the printed `next:` lines are their
ranked short form, and a cut line ends with the index of its full entry,
`(next_actions[3])`). The other keys are the evidence the actions name:
[verdict-fields.md](agents/verdict-fields.md).

## Cookbook

Each row is checked against the binary: the command line and the keys are
accepted as written. `P` is the project directory, `B` the board id, `OUT`
a new output directory.

| You want | Command and settings | Read afterwards |
| --- | --- | --- |
| **Lay out a board from a schematic** | `pcb-maker import-kicad-netlist P/B.kicad_sch work B` (as many copper layers as the project's own board `P/B.kicad_pcb` has, else two; `--layers 4` sets four), read the report's `missing` (footprints neither a library nor the project's own board beside the schematic has: the import exits 1 and leaves those parts out until they are found, for example with `--footprints-from <board.kicad_pcb>`) and `blocking` (symbol pins on named nets that their footprint has no pad for: the import exits 1 too, because no layout of that board can be complete; fix the schematic or the footprint as `blocking.fix` says), then edit `work/constraints.json`: the starter has `"move_all": true` and `"outline": {}` (`--outline-from <board.kicad_pcb>` takes a board's outline and mounting holes in its place) (sized from the parts, the same in the place check and the layout: the verdict's `sized_outline` says the size, why, and the entry that pins it; give the real size as `{"width": 60, "height": 40}`); then `pcb-maker layout-kicad-board work B OUT auto work/layout.json` | The import's report on stdout; `OUT/verdict.json`. [schematic.md](agents/schematic.md) |
| **Lay out a board that already has its footprints and nets** (from "Update PCB from Schematic" or a generator) | `pcb-maker describe-kicad-board P B --constraints-template P/constraints.json`, edit it (it has `"move_all": true`), `echo '{"placer": {"constraints": "constraints.json"}}' > P/layout.json`, then `pcb-maker layout-kicad-board P B OUT auto P/layout.json` | The template's `comment` (what was inferred, what to decide). [board.md](agents/board.md) |
| **Keep the designer's connectors and mechanical parts, redo the rest** | In `constraints.json`: `{"version": 1, "move_all": true, "fixed": ["J1", "J2", "SW1", "H*", "FID*"]}`. `fixed` takes references and globs (`*`, `?`); those parts keep the pose they have in the board file, parts locked in KiCad stay too, every other part is placed anew, and all tracks and vias are removed. Check first with `pcb-maker place-kicad-board P B OUT P/layout.json` | The place check's `next:` lines: fixed parts that overlap or lie on each other's pads are reported there, not refused. [board.md](agents/board.md), [../constraints.md](constraints.md) |
| **Route only: keep a placement** | `pcb-maker route-kicad-board P B OUT auto`. Tracks and vias already on the board are kept as they are and count as connections; `--strip` removes them first. No constraints file is read | `board-router.json`'s `kept_copper`. [routing.md](agents/routing.md#pre-routed-nets-keep-what-is-routed) |
| **A change request on a finished board** (a part moved, a rule added, a part added in the schematic) | Give the changed project and constraints, and the previous result's board: `pcb-maker layout-kicad-board P-changed B OUT auto layout.json --reuse-routes PREVIOUS/result/B.kicad_pcb`. `P-changed` is the project the previous layout was made from (the import's output) with the change in it, or a copy of `PREVIOUS/result/` with the change in it: both continue the same board. The previous board's outline is kept where the constraints give none (`"outline": {}` or no entry), parts keep their previous poses and their edge, and untouched nets their copper, where the request still allows it; a part that lost its place moves the least that resolves it, the rest is placed and routed anew, and the continued board is returned with what it leaves open named. The `next:` line `--reuse-routes moved N part(s) ...` names every part that is not where it was, with why. Where no continued board can be made the board is laid out from nothing, and where the continued board has new KiCad errors it is laid out both ways and the better one returned; the verdict says which and why (`route_reuse.incremental.decision`). Schematic parity findings about footprints or nets block the continuation: the log says so before the run and every verdict that has them says so first. The project needs its schematic beside the board: without KiCad's schematic parity check the attempt falls back (`schematic parity is unavailable for the current board`) | `verdict.json`'s `route_reuse` (`status`: `accepted`, `fallback` with `reason`, `skipped`) and `route_reuse.incremental`; the log's `layout: reuse:` lines; the other board's files in `OUT/reuse-attempt/` or `OUT/from-nothing/` (whole projects that can be routed on). [reuse.md](agents/reuse.md) |
| **Check a board** (yours, the designer's, a result) | `pcb-maker drc-kicad-board P B report.json`: KiCad's DRC with zones refilled (`--no-refill`: the copper as stored). Exit 0 when no error counts and nothing is unconnected, 1 otherwise | The count line and the `next:` lines on stdout; `report.json` is KiCad's report. [check-and-fab.md](agents/check-and-fab.md) |
| **Review a board's design choices** (yours, the designer's, a result) | `pcb-maker review-kicad-board P B [findings.json] [--product commercial]`: questionable choices KiCad's DRC does not report (a capacitor far from its IC, a fast signal over a gap in its plane, USB-C CC pins on one resistor, a debug port that reaches nothing), each with why, what to do and the entry that accepts it in `P/review.json`. Findings inform: exit 0, never a reason for `incomplete`. A layout, a route and a release print the same review's counts before their verdict. [agents/review.md](agents/review.md) |
| **Fab outputs** | `pcb-maker fab-kicad-board OUT/result B RELEASE --profile jlcpcb` (for a routed board from `route-kicad-board`: `OUT` in place of `OUT/result`). The gate **refuses** (exit 1, nothing exported) while KiCad finds copper errors or unconnected items; warnings, excluded and cosmetic findings do not block. Add `--input P` so that findings between parts the layout kept where the input has them are named as the input's. `--allow-findings` writes the files anyway, as `incomplete` (exit 1) with a verdict line that names what was let through | `RELEASE/fab-manifest.json`; on a refusal `RELEASE/verdict.json` (`reason`, `next_actions` with the first findings). [check-and-fab.md](agents/check-and-fab.md#order-it) |
| **Follow a long run** | `cat OUT/status.json` while a layout runs (a route: `OUT.status.json` beside the output until it is done): `state` (`running`, `done`, `failed`), `phase`, `step`, `waiting`, `work_seconds` of `work_budget_seconds`, `best_attempt`. It is rewritten at least every 30 s: a file whose `updated` stopped moving is a run that stopped. `grep '^layout:' <log>` gives the phases | [layout.md](agents/layout.md) ("Progress") |
| **Parts on the back** when one side is over-full | Nothing to set on a board whose free parts are all on the front (a schematic import): the tool moves surface-mount parts to the back and prints how many. the `front` entries it prints (`sides.front_only` in `board-placer.json`), added to `constraints.json`, keep the board one-sided; `"back": ["BT1"]` or `"front": [...]` force a part to a side; in `layout.json`, `{"placer": {"constraints": "constraints.json", "allow_back": ["C*", "R*"]}}` restricts the parts that may move (and lets them move on a board that already has parts on the back) | `verdict.json`'s `room` (`utilization` per side against `target_utilization`) and, where the verdict has it, `rear_placement_recovery.allow_back_additions`. [../constraints.md](constraints.md) |
| **A ground plane, wider power tracks** | By default a two-layer board without pours gets its ground poured on both layers (four layers or more: a ground and a supply plane on inner layers), and supply and power nets are widened where their track has room. To choose the pours or to route a net at a width from the start, a router config in place of `auto`: `{"add_pours": [{"net": "GND", "layers": ["B.Cu"]}], "net_classes": [{"name": "Power", "nets": ["VBUS", "+5V"], "track_width_mm": 0.5}]}`, as `pcb-maker layout-kicad-board P B OUT router.json P/layout.json` (`add_pours` replaces the automatic pours; `"automatic_planes": false` leaves the board without any) | `verdict.json`'s `pours` and `supply_widths`; the line `... on a power path have track thinner than their least supply width` names the nets that need a class (`fab-kicad-board` repeats it before a release). [routing.md](agents/routing.md) |
| **The designer's board as the yardstick** | `--reference <designer's project-dir>` on a layout: its own DRC errors count as pre-existing. Route mode uses the input itself as the reference by default | [verdict.md](agents/verdict.md#the-reference-board) |
| **From what people say to a constraint** ("USB-C on the bottom edge", "decoupling next to the pin", "nothing under the display") | The table in [board.md](agents/board.md#cookbook-from-what-people-say-to-constraints) | |

### When the result is incomplete

Work down this list; each step names a lever that exists, the cheap ones
first. None is a promise: a board can stay incomplete, and then the
honest result is the verdict with its open connections.

1. **Read the `next:` lines** (or `next_actions` in `verdict.json`). They
   are ranked, and they name the setting or the edit for this board. Act
   on the first that applies before anything else.
2. **Exit 2**: nothing ran. The message names the input to fix (an
   unknown key or part, a constraint that cannot be kept, a region
   smaller than its part).
3. **Parts found no place** (`unplaced`, or `"overfull": true` in the
   place check). Use `place-kicad-board` to iterate: it answers without
   routing. Levers: a larger `outline` (`room.fitted_outline.entry`: the
   size and corner a placement gave every part a place on),
   parts on the other side (`back`, or `placer.allow_back`), a wider
   `region`, a looser `edge` or `near` limit, fewer `fixed` parts.
4. **Constraints missed** (`constraints_missed`, with the miss in mm).
   Relax the limit, or place the part yourself with `place` (`x`, `y`,
   `angle`). The starter template's decoupling entries are not among
   them: they are `"advisory": true`, a miss is listed in
   `advisory_missed` and does not make the result incomplete
   ([constraints.md](constraints.md#advisory-entries)).
5. **Connections stay open** (`kicad_unconnected_items` above 0). First
   see which: `pcb-maker inspect-routing-run OUT --summary` prints the
   counts, the open nets, the parts with the most pads cut off and, per
   unconnected item KiCad lists, its two ends and how far apart they are
   (`open_links`: 1.7 mm at a pad is a missing end, 40 mm a stretch
   without a way through). Then,
   in this order:
   - what the verdict's actions name for this board: a larger
     `total_seconds`, `--placement-seed N` in a sibling output directory,
     a router key such as `pin_lines` or `via_in_pad`, a `near` entry for
     an open link;
   - for a few open connections on a board that is otherwise routed, the
     verified repairs a layout leaves a command for (`retry_argv` in the
     verdict), or `pcb-maker repair-kicad-opens OUT/result B --local REPAIRED`
     ([repairs.md](agents/repairs.md));
   - more room: a larger outline, parts on the back, more copper layers
     (`import-kicad-netlist --layers 4` for a board from a schematic).
   Density is a hypothesis, not a finding: with a designer's board, pass
   it as `--reference` to `inspect-routing-run` and see whether it routes
   the open nets under the same rules.
6. **New DRC errors** (`new_findings_strict`). The action for each type
   names KiCad's rule and the items. Errors within one footprint, or
   between parts the run kept where the input has them, are reported as
   the input's and do not count ([verdict.md](agents/verdict.md)).
7. **Exit 3 (`cut`)**: the machine was too loaded for the wall-clock
   guard. Rerun when it is less loaded.

Detail for every step: [troubleshooting.md](agents/troubleshooting.md).

## The topic files

| File | Read it for |
| --- | --- |
| [agents/schematic.md](agents/schematic.md) | From a schematic or netlist to a board project: `import-kicad-netlist`, `layout-kicad-schematic`, the import report, footprints, stackup and mechanical parts from an existing board. |
| [agents/board.md](agents/board.md) | `describe-kicad-board`, the constraints template, the keys of `constraints.json` in short, and the table from what people say to constraints. |
| [../constraints.md](constraints.md) | The full reference of `constraints.json`. |
| [agents/layout.md](agents/layout.md) | `layout-kicad-board` and `place-kicad-board`: the layout config, budget, work rates, threads, pin swapping, a free dimension, `status.json`, outputs, saved zone fills. |
| [agents/routing.md](agents/routing.md) | The router config (pours and planes, vias in pads, pin lines, blind vias, net classes, differential pairs, length matching), route mode and pre-routed nets, `compare-kicad-pour-policies`. |
| [agents/reuse.md](agents/reuse.md) | Change requests: `--reuse-routes`, what is kept, which board is returned, what blocks it, `reuse-attempt/`, `route_reuse`. |
| [agents/panels.md](agents/panels.md) | Panels of copies, several boards in one file, `--check-sub-boards`, the verdict's panel fields. |
| [agents/verdict.md](agents/verdict.md) | Exit codes, the printed list, refused inputs, the pass rule, the reference board, the footprints' and the input's own findings, the order of `next_actions`. |
| [agents/verdict-fields.md](agents/verdict-fields.md) | Every field of `verdict.json`, and `room`. |
| [agents/troubleshooting.md](agents/troubleshooting.md) | Parts without a place, missed constraints, open connections; `inspect-routing-run`; the layout's report `board-layout.json`. |
| [agents/repairs.md](agents/repairs.md) | Verified repairs on a routed board: `repair-kicad-opens`, `repair-kicad-necks`, `repair-kicad-via-short`, `repair-kicad-dangling`, `shorten-kicad-pad-path`, `add-kicad-parallel-feed`. |
| [agents/check-and-fab.md](agents/check-and-fab.md) | `drc-kicad-board`, `fab-kicad-board` and its gate, `export-kicad-fab`, `score-kicad-board`. |
| [agents/review.md](agents/review.md) | `review-kicad-board`: the design review's findings, `review.json` (accepting a finding, switching a rule off), personal and commercial boards, every rule. |
| [agents/machine.md](agents/machine.md) | The memory ledger (why a run waits), KiCad's DRC cache. |
| [agents/contract.md](agents/contract.md) | Which commands, flags, environment variables and JSON fields are stable, experimental or internal in this release. |
| [agents/other-commands.md](agents/other-commands.md) | `swap-kicad-pins`, `strip-kicad-tracks`, `strip-kicad-copper`, the placement diagnostics. `repair-kicad-silkscreen` is in [troubleshooting.md](agents/troubleshooting.md). |

Measured results: [benchmarks.md](benchmarks.md) and
[../benchmarks/pcbench/README.md](../benchmarks/pcbench/README.md).
Settings by key: [config-reference.md](config-reference.md).
