# The contract: what 0.1.0 promises to keep

Answers: which commands, flags, environment variables and JSON fields you can build on, and which may change without notice. Written for the first release (0.1.0, 2026-12); the marks are the release's proposal and are reviewed with every release.

Entry point and cookbook: [../agents.md](../agents.md).

## The three marks

| Mark | What it means |
| --- | --- |
| **stable** | Kept through the 0.x releases: the name, the arguments' order and the meaning stay. A change is announced in the release notes one release ahead, and the old form keeps working for that release. |
| **experimental** | Documented and usable, but it may change or go in any release. The release notes say so when it does. |
| **internal** | For the tool's own development (benchmarks, diagnostics, tests). No promise at all; do not script against it. |

What "stable" does not cover, for any item: the board a run produces
(placement and routing change with every release, and a seed gives
another board with another binary), the text of messages (`reason`, the
`next:` lines and `next_actions` entries, stderr) and the time a run
takes. Read the fields, not the sentences. Unknown keys in a settings
or constraints file are an error (exit 2) in every release, so a key
that went is reported, never ignored.

## Exit codes: stable

| Code | Meaning |
| --- | --- |
| 0 | complete: KiCad checked the result and finds nothing that counts ([verdict.md](verdict.md)) |
| 1 | incomplete: the result is written, and the report says what is open or missed |
| 2 | usage or input error: nothing was routed |
| 3 | incomplete and cut short by the wall clock |
| 4 | internal error or panic |

The last line on stdout that starts with `verdict:` and the `next:`
lines after it are stable as a form (`verdict: <status> (exit <n>): ...`,
`next: ...`, a trailing `(next_actions[i])` naming the full entries);
their wording is not.

## Commands

`pcb-maker --help` lists them; `pcb-maker <command> --help` has every
argument. Positional arguments keep their order for a stable command.

| Command | Mark | Flags (stable unless marked) |
| --- | --- | --- |
| `--version`, `-V`, `version` | stable | prints `pcb-maker <version> (<commit> <build date>)` |
| `--help`, `-h`, `help [command]` | stable | |
| `import-kicad-netlist <schematic or netlist> <out-dir> <board-id>` | stable | `--layers N`, `--footprints-from <board>`, `--outline-from <board>`, `--mechanical-from <board>`; experimental: `--mechanical-footprint`, `--mechanical-hold`, `--stackup-from`, `--near-decoupling`, `--keep-footprint-clearances` |
| `describe-kicad-board <project-dir> <board-id>` | stable | `--constraints-template <file>` |
| `place-kicad-board <project-dir> <board-id> <out-dir> [config]` | stable | `--reference <project-dir>`, `--router <config or auto>` |
| `layout-kicad-board <project-dir> <board-id> <out-dir> [router config or auto] [layout config]` | stable | `--reference <project-dir or none>`, `--reuse-routes <previous board>`, `--placement-seed N`; experimental: `--check-sub-boards`, `--plane-escape-budget`, `--terminal-launch-budget` |
| `route-kicad-board <project-dir> <board-id> <out-dir> [router config or auto]` | stable | `--reference <project-dir or none>`, `--strip`, `--reuse-routes <previous board>`; experimental: `--compare-incumbent` |
| `layout-kicad-schematic <schematic> <board-id> <out-dir> --constraints <file>` | experimental | `--layers`, `--outline-from`, `--reference`, `--router-config`, `--layout-config`, `--keep-footprint-clearances`, `--plane-escape-budget` |
| `drc-kicad-board <project-dir> <board-id> <report.json>` | stable | `--no-refill`, `--input <project-dir>`; experimental: `--stitch-zone-island`, `--save-filled`, `--localize-zone-widths` |
| `fab-kicad-board <project-dir> <board-id> <out-dir>` | stable | `--profile kicad or jlcpcb`, `--input <project-dir>`, `--allow-findings`, `--layers`, `--no-step` |
| `score-kicad-board <project-dir> <board-id>` | stable as a command; its JSON is experimental | `--stored`, `--reference <dir>` |
| `review-kicad-board <project-dir> <board-id> [<findings.json>]` | experimental: the command, its JSON, the rule ids and the `review` lines a layout, a route and a release print ([review.md](review.md)) | `--product personal or commercial`, `--accepted <review.json>`, `--json` |
| `strip-kicad-tracks <source> <output>` | stable | `--keep-nets` |
| `strip-kicad-copper <source> <output> [report.json]` | stable | |
| `inspect-routing-run <run-dir>` | experimental | `--net`, `--terminal`, `--reference`, `--native-check`, `--near-paths`, `--summary`, `--output`, `--escape-placement`, `--near-constraints` |
| `export-kicad-fab` | experimental | the ungated export; `fab-kicad-board` is the one to use |
| `swap-kicad-pins`, `compare-kicad-pour-policies` | experimental | |
| `repair-kicad-silkscreen`, `repair-kicad-opens`, `repair-kicad-dangling`, `repair-kicad-via-short`, `repair-kicad-necks`, `shorten-kicad-pad-path`, `add-kicad-parallel-feed` | experimental | each makes one checked change to a routed board ([repairs.md](repairs.md)) |
| `ledger [--json]` | experimental | lists the memory ledger ([machine.md](machine.md)) |
| every command under "Research and benchmark commands" in `--help` but `ledger` | internal | |

## Files a run writes

| File | Mark |
| --- | --- |
| `<out-dir>/verdict.json` | the fields below |
| `<out-dir>/result/` (layout) or `<out-dir>/` (route): the KiCad project `<board-id>.kicad_pcb`, `.kicad_pro`, `.kicad_sch` where there is one, `drc.json` | stable as places |
| `<out-dir>/status.json` (a layout; `<out-dir>.status.json` beside a route's output while it runs) | stable: `schema_version`, `state` (`running`, `done`, `failed`), `phase`, `step`, `waiting`, `work_seconds`, `work_budget_seconds`, `started`, `updated`, `pid`; the rest experimental |
| `board-layout.json`, `board-router.json`, `placed/board-placer.json` | experimental: the run's full reports, for diagnosis ([troubleshooting.md](troubleshooting.md)) |
| `<run-dir>/workflow.json` (`layout-kicad-schematic`) | experimental |
| `<out-dir>/review-findings.json` (a layout, a route, a release), and `review.json` in a project (version 1: `product`, `off`, `accept`) | experimental ([review.md](review.md)) |
| `fab-manifest.json`, the release directory's layout (`gerbers/`, `assembly/`, `netlist/`, the zip, the STEP model) | experimental |
| the JSON `import-kicad-netlist`, `describe-kicad-board` and `score-kicad-board` print | experimental, but for the import's `missing` and `copper_layers` and, per entry of `describe`'s `footprints`, `reference`, `at`, `side` and `uuid`: stable |

## `verdict.json`

Every field is described in [verdict-fields.md](verdict-fields.md). The
stable ones are those an agent needs to decide what to do next:

| Field | Mark |
| --- | --- |
| `status`, `exit_code`, `reason` (as a field; its text is not stable), `command`, `error` | stable |
| `kicad_checked`, `kicad_unconnected_items`, `new_findings_strict` (a map from KiCad's finding type to a count) | stable |
| `open_connections`, `unconnected_terminals` | stable |
| `constraints_missed`, `unplaced` | stable |
| `advisory_missed` (the advisory `near` entries missed; no reason for `incomplete`) | stable (new on 2026-12-10) |
| `cut` | stable |
| `next_actions` (a list of texts, in the order of importance) | stable as a list; the texts are not |
| `outputs` (`board` and the other paths of the result) | stable |
| `work_seconds`, `wall_seconds`, `ledger_wait_seconds` | stable |
| `environment` (the result-changing variables that were set, and `pcb_maker_version`) | stable |
| `saved_copper` (`track_length_mm`, `segments`, `arcs`, `vias`) | stable |
| `room`: `outline_mm`, `usable_mm2`, `parts_mm2`, `utilization`, `suggested_outline_mm` | stable |
| `room.fitted_outline`: `placed`, `size_mm`, `corner_mm`, `entry` (the `outline` entry to paste into `constraints.json`), `summary` | stable (new on 2026-12-09) |
| `room`: `target_utilization`, `missing_mm2`, `smallest_outline_mm`, `limits`; `room.fitted_outline`: `kept_edges`, `held_off_edge`, `shape_lost`, `tried`, `work_seconds` | experimental |
| `sized_outline` (`size_mm`, `pin`, `summary`) | stable; its other fields experimental (among them `compact` and `compact_attempt`, new 2026-12-15) |
| `alternate_placement_seed` (the seed a `next:` line advises) | experimental |
| `diff_pairs.summary` and, per recognised pair in `diff_pairs.pairs[]`, `positive`, `negative`, `interface`, `recognised_by`, `outcome` (`coupled`, `partly coupled`, `single-ended`, by the copper), `coupled_share`, `track_skew_mm`, `why`; `diff_pairs.impedance` (what a default run says of the pairs it recognised: [routing.md](routing.md), `diff_pairs`) | experimental (new on 2026-12-15; meant to become stable once a release has carried them) |
| every other field (`new_findings`, `preexisting_*`, `footprint_findings`, `input_findings`, `walled_pads`, `repairs`, `route_reuse`, `diff_pairs`, `lengths`, `length_groups`, `pours`, `supply_widths`, `decoupling_at_pins`, `panel_copies`, `sub_boards`, `race`, the work rates, ...) | experimental |

A field that does not apply is absent or `null`; treat both alike.

## `constraints.json` (version 1)

[../constraints.md](../constraints.md) describes every key. `"version": 1`
is the format of this release; a later format gets another number, and
version 1 files keep being read through 0.x.

| Keys | Mark |
| --- | --- |
| `version`, `comment` | stable |
| `outline`: `width`, `height`, `x`, `y`, and the empty entry `{}` (sized from the parts) | stable |
| `outline`: `polygon`, `corner_radius`, `cutouts`, `pieces`, `area_factor`, `aspect`, `shrink` | experimental |
| `move_all`, `fixed`, `place`, `add`, `rotation`, `edge` (with `flush`, `max_mm`, `opening_outwards`, `overhang`), `region`, `keepout`, `back`, `front`, `near`, `relative`, `group`, `row`, `apart`, `device_front` | stable |
| `hollow`, `module_nonoverlap`, `sub_board`, `placement_courtyard` | experimental |

Whether a constraint is hard or soft ([../constraints.md](../constraints.md))
is part of its meaning and stable. How close a soft constraint comes is
not. `"advisory": true` on a `near` entry (new on 2026-12-10, stable) makes
its miss a report and no reason for `incomplete`; a version 1 file
without the key means what it meant, every `near` entry binding. The
starter template writes its decoupling entries with the key, so a
template of this release is refused by an older binary (an unknown key).

`review.json` ([review.md](review.md)) holds the accepted findings of
the design review, not constraints: `constraints.json` version 1 has no
key for them and is read as before.

## Settings files (`layout.json`, the router config, the placer config)

[../config-reference.md](../config-reference.md) (in the release archives
too) lists every key with its default. Three tiers:

| Keys | Mark |
| --- | --- |
| Layout: `total_seconds`, `placer` (the placer settings inside a layout's), `free_dimension` (`edge`, `min`, `max`, `step`). Placer: `constraints`, `allow_back`, `fixed`, `free`. Router: `diff_pairs`, `net_classes[]` (`name`, `nets`, `track_width_mm`, `clearance_mm`, `via_diameter_mm`, `via_drill_mm`), `add_pours[]` (`net`, `layers`, `region`, `keep_whole`), `via_in_pad`, `seeds`, `memory_mb`, `skip_native_verification` | stable |
| The default without `diff_pairs`: `route-kicad-board` plans the pairs the tool recognises with the board where it is routed from nothing (the board is routed without them where that route's first attempt leaves an unconnected item; on a large multilayer board an opening probe decides), and a route and a layout try them once more after the route and keep that board where it is no worse; `"diff_pairs": false` leaves them as routed | stable (new on 2026-12-15) |
| `"diff_pairs": true` (every pair by KiCad's name rule negotiated in the route itself, the board not compared with one without pairs) | experimental in what it does; the key stays |
| Every other key that [layout.md](layout.md), [routing.md](routing.md) or another file under `docs/agents/` names (for example `length_matching`, `blind_vias`, `bga_fanout`, `pin_lines`, `diff_pair_give_up`, `pad_exits`, `pin_swaps`, `swappable`, `moves`, `polish_seconds`, `wall_guard`) | experimental |
| `net_classes[].min_track_width_mm` (new on 2026-12-22) | experimental |
| Every key under `tuning`, and every key the files under `docs/agents/` do not name | internal |

Defaults are not part of the contract: a default changes when a
measurement says so, and the release notes name the ones that changed.

## Environment variables

None is needed for normal use. `pcb-maker --help` lists the first two
groups with their defaults.

| Variable | Mark |
| --- | --- |
| `RAYON_NUM_THREADS` (threads; results do not depend on it) | stable |
| `PCB_KICAD_CLI` (the `kicad-cli` to run), `KICAD10_FOOTPRINT_DIR` (KiCad's own variable) | stable |
| `PCB_SKIP_NATIVE` (no KiCad check: never `complete`) | stable |
| `PCB_KICAD_TIMEOUT` (seconds one KiCad report may take) | stable |
| `PCB_MAKER_CACHE_DIR`, `PCB_MAKER_NO_CACHE` (the DRC cache) | stable |
| `PCB_MAKER_KICAD_USER_LIBS` (KiCad's checks with the user's libraries) | stable |
| `PCB_MAKER_MEMORY_MB` (a memory limit), `PCB_MAKER_LEDGER` (the ledger's file, or `off`), `PCB_MAKER_LEDGER_MARGIN_MB` | stable |
| `PCB_ROUTER_SEEDS`, `PCB_ROUTER_SEED`, `PCB_ROUTER_NO_WALL_GUARD`, `PCB_PLACER_WORK_SECONDS`, `PCB_WORK_RATE`, `PCB_WALL_STRETCH_MAX` | experimental: each has or should get a setting or a flag, which is the form to keep |
| `PCB_MIN_CONNECTION_FLOOR`, `PCB_KICAD_NO_NECK_REPAIR`, `PCB_KICAD_NO_POST_ROUTE_REPAIRS` | experimental |
| `PCB_ROUTER_DIFF_PAIRS`, `PCB_ROUTER_DIFF_PAIRS_GIVE_UP`, `PCB_ROUTER_DIFF_PAIRS_RETURN_VIAS`, `PCB_ROUTER_LENGTH_MATCHING`, `PCB_ROUTER_BLIND_VIAS`, `PCB_ROUTER_CORRIDOR_ESCAPES`, `PCB_PLACER_PAD_EXITS` | experimental: each overrides the setting of the same name; set the setting instead |
| `PCB_MAKER_LEDGER_TOTAL_MB`, `PCB_MAKER_LEDGER_INSIDE`, `PCB_MAKER_LEDGER_SHORT`, `PCB_PROBES_SIDE_BY_SIDE` | internal (the benchmark harness and tests). `PCB_MAKER_LEDGER_SHORT` is not needed to start a run since 2026-12-10: a run starts when its memory is free, says at once when it waits, and its wait is bounded ([machine.md](machine.md)); to run without the ledger, `PCB_MAKER_LEDGER=off` |
| `PCB_PLACER_START`, `PCB_PLACER_START_STAGE`, `PCB_PLACER_START_PARTS`, `PCB_PLACER_SKIP_ANNEAL` | internal (diagnostic starts of the placer) |
| every `..._DEBUG`, `..._WHY`, `..._TRACE`, `..._DUMP`, `..._PROFILE`, `..._CENSUS`, `..._PROBE` variable, `PCB_ROUTER_FINGERPRINT`, `PCB_ROUTER_FINGERPRINT_ALL`, `PCB_ROUTER_NET_WORK`, `PCB_ROUTER_TIMING`, `PCB_ROUTER_SEARCH_RATE`, `PCB_ROUTER_CHECK_RIP_UP`, `PCB_PLACER_CHECK_OVERLAP`, `PCB_PLACER_DESIGNER`, `PCB_PLACER_DESIGNER_LEVEL`, `PCB_PAD_EXITS_COUNTS`, `PCB_LADDER_STATS`, `PCB_TOPO_*`, `PCB_MAKER_TEST_*`, `PCB_MAKER_KICAD_VERIFICATION_CACHE*` | internal: diagnostics on stderr and test hooks; they do not change a result |

The repository's `docs/handover.md` ("Switches") has one line for every
variable the binary reads, generated from the code.

Removed on 2026-12-10, before the release (each was an experiment's
override and read nowhere else; the behaviour is the one they had
unset): `PCB_ROUTER_TROUBLE_PRESENT`, `PCB_ROUTER_TROUBLE_SHARE`,
`PCB_ROUTER_TROUBLE_ROUNDS`, `PCB_ROUTER_TROUBLE_VICTIMS`,
`PCB_ROUTER_TROUBLE_PER_OPEN`, `PCB_ROUTER_DIFF_PAIRS_WORK`,
`PCB_ROUTER_GIVE_UP`, `PCB_ROUTER_DIFF_PAIRS_SKEW`,
`PCB_LADDER_LINES_PROBE`, `PCB_LAYOUT_LINES_PROBE`,
`PCB_ROUTER_PIN_LINES` (the setting `pin_lines` stays) and
`PCB_NARROW_RESERVE` (the setting `tuning.narrow_reserve_share` stays).

## Platforms

Linux x86_64 with KiCad 10 is the platform the contract is tested on.
The macOS and Windows binaries follow the same contract, but nothing
that runs KiCad is tested there ([the README's Limits](../../README.md#limits)).
