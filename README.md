# pcb-maker

**Automatic placement and routing for KiCad boards, judged by KiCad itself.**

`pcb-maker` takes a KiCad project, places the footprints that are free to
move, routes every net, and hands the board back to KiCad's own ERC and DRC
before it calls the job done. It is a research project, written in Rust, with
one goal: the best open-source PCB placer and router.

<p align="center">
  <img src="docs/images/routing-interf-u.gif" alt="Negotiated-congestion routing of the KiCad Interf-U demo board" width="720">
  <br>
  <sub>Routing the 110-net Interf-U demo from a bare board: every net is routed at once, conflicts are priced up, and only the losers move. The last frame is what KiCad accepted.</sub>
</p>

## Status

Not finished, but already useful.

- **Boards harvested from GitHub** (109 finished KiCad designs, 2 to 8
  layers, 44 with four or more; [the
  harvest](benchmarks/github/README.md)). Reduced to what an agent
  starts from - parts stacked, the designer's placement gone, a
  `constraints.json` of fixed connectors and edges - pcb-maker places
  and routes **71 of 109** to a clean KiCad verdict under the strict
  rule (0 unconnected, no copper error beyond what the designer's board
  has at the same place; 70 under the per-type rule) within 1500 s of
  work each, every board placed from stacked parts (sweep v51, the
  nightly of 2026-12-01). Per board against the designer's own board
  (medians): 0.64 times the vias, 0.96 times the track length, 0.90
  times the bends per connection, nothing left open on more than half
  the boards (4 % of the connections open on average), no via in a small
  SMD pad. Of the 38 that fail, 19 are within five connections and five
  errors of clean, 10 leave more than 20 connections open, and 1 have no
  result (1 the panel's 2 boards' parts are mixed: 392 movable parts
  belong to no sub-board). Routed by the same binary on the designer's
  own placement at the layout's routing budget, on all 100 target boards
  our placement accounts for 53 % of the open connections and our router
  for 47 % (63 % and 37 % without MegaDrive, whose designer placement
  leaves as much open as ours or more)
  ([results](docs/benchmarks.md#layout-sweep-v51-2026-12-01)).
- **What a layout handles** besides parts and nets: panels of copies
  (one copy placed and replicated) and panels of different boards, whose
  pieces are found by their necks, mouse-bite rows and V-cuts, each
  board placed in its own piece with no part on a tab or a frame (give
  `--reference` the designer's board when the nets cannot tell the
  boards apart); the project's custom rules (`.kicad_dru`), each reported
  as applied, approximated or beyond the router, `length` and `skew`
  rules kept by meanders on the layout's own routes too where the route
  has room beside it (a minimum inside a dense bus can stay short; the
  verdict says which nets and by how much); filled and capped vias in a
  BGA's enclosed pads where the designer's board has vias in that
  footprint's pads, or where you name the part (`via_in_pad`), and
  dog-bone fan-outs for a BGA's inner balls where the class's via does
  not fit between them. Without a reference, findings that are the
  input's own (a fixed connector over the edge, a fiducial's mask over the
  designer's zone) do not fail the run, and the verdict gives the custom
  rule or the exclusion that makes KiCad accept them.
- **At scale, on the designer's placement:** 5 834 boards harvested from
  1 146 public KiCad repositories, each routed from stripped copper with a
  30 s budget: 2 309 route clean under KiCad's own DRC within 30 s, 3 896
  pass the designer-relative rule, 4 528 are complete at 300 s; the clean
  boards take a median 3.4 s
  ([details and caveats](docs/benchmarks.md)).
- **From schematic to checked layout.** On GigaShield, pcb-maker placed
  64 components on two layers, held all 79 mechanical constraints and
  routed all 155 multi-pad nets from the schematic. KiCad reopened the
  filled board with zero errors, unconnected items or schematic parity
  findings. [Reproduce the schematic run](benchmarks/from-schematic/README.md#gigashield-archived-two-layer-comparison).
- **Placement and routing against published Quilter layouts.** On the
  two-layer GigaShield, pcb-maker held 15 connector and mounting-hole
  poses and routed all 161 nets. After refilling the zones, KiCad found
  zero opens on pcb-maker's layout and one on the archived candidate.
  Both had zero DRC errors. The archived board and its schematic disagree
  on pin assignments, including a connector pin tied to +5V only on the
  board. This comparison measures routing of the archived board netlist.
  On the four-layer powder-doser board, pcb-maker placed all 15 parts
  from the schematic and routed all 22 nets in 1,116.6 mm of track with
  zero vias. The designer's preferred candidate used 1,363.1 mm and 25
  vias, and placed the three capacitors 0.07–0.12 mm closer to their
  assigned supply pins. Adding a 71.43 mm back-layer feed to pcb-maker's
  layout reduced its worst simulated +12 V drop from 81.53 to 39.53 mV.
  The preferred candidate scored 71.19 mV under the same published load
  model. The revised layout kept all 15 poses and passed KiCad's saved
  and refilled checks. [Reproduce the electrical comparison](benchmarks/from-schematic/README.md#july-14-powder-doser-comparison).
  On the four-layer QPlayer audio shield, both boards had zero opens
  after refill. KiCad reported 68 raw DRC errors on pcb-maker's board
  and 109 on the published return. The archive supplies only board
  files and project settings. [QPlayer replay](benchmarks/from-schematic/README.md#qplayer-standalone-board-comparison).
  [GigaShield results](benchmarks/from-schematic/README.md#gigashield-archived-two-layer-comparison) ·
  [Four-layer placement measurements](benchmarks/from-schematic/README.md#july-14-powder-doser-comparison) ·
  [Two-layer powder-doser comparison](docs/benchmarks.md#published-quilter-placement-and-routing-comparison).
- **Against Freerouting and KiCadRoutingTools** (measured 2026-10-21 to
  23; our side is x1367, main has moved on since): the same 109
  placements, all results judged by KiCad's DRC with the same rules.
  Freerouting 2.2.4, given our wall per board: pcb-maker passes 51 boards
  (44 strict) against its 3, which ours passes too; fewer connections
  open on 101 boards against 4; on the 74 boards both finish Freerouting
  leaves 3.6 times the unconnected items and 21 times the DRC errors, at
  a median 1.31 times our CPU seconds per board
  ([table](docs/benchmarks.md)).
  KiCadRoutingTools (cddf4cd), capped at one to three times our wall: 51
  passes against 7, all seven passed by ours too; fewer open connections
  on 93 boards against 6; it wrote no board on 43, and on ten boards run
  to completion it took a median 4.6 times our single-thread CPU seconds
  on the seven it finished
  ([table](docs/benchmarks.md)).
  The last cold-route round (2026-10-15, x738, the designer's placement
  with all copper removed, 1500 s each): fewer open connections on 47
  boards against 6, 51 boards clean against 8, at 0.65 times
  Freerouting's CPU
  ([table](docs/benchmarks.md)).
- **Open-source boards, PCBench / PCBWorld D3** (617 boards, prepared the
  way PCBWorld prepares them; measured 2026-09-29): pcb-maker routes 601
  (97 %) clean, PCBench's Freerouting run 526 (85 %); vias about half and copper 93 % of
  the designers' boards. On the 114 D3 agent tasks 110 are laid out clean,
  median 9 s.
- **Not there yet.**
  - Pours: our fill model is more fragmented than KiCad's, which shows as
    starved thermal reliefs on dense boards and as pads routed by tracks
    that KiCad would have joined through the fill.
  - Placement: dense boards (ESC-class four-in-one controllers, Glasgow
    and others) stay 50-140 connections short of what our router leaves
    on the designer's own placement (Batch_1 142
    open against 2, protoesp 87 against 1, Glasgow 85 against 17, the
    OpenESC 4in1 79 against 12; nightly 2026-11-10). The gap is the
    arrangement of the active parts as a whole, not the number of seeds
    tried: our global placement does not find the designer's coarse
    arrangement, and on two of the densest boards measured (the 4in1,
    Glasgow) our anneal loses the fine one
    ([docs/placer.md](docs/placer.md)).
  - Features: differential pairs are routed coupled by default only in
    route mode, and only where the project's rules ask for them (a
    layout couples them with the router's `diff_pairs`, at a cost in
    connections on dense boards). The placer can move eligible surface-mount
    parts to the rear when the layout settings permit it. The mechanical
    brief can require a particular side for any footprint. Pin swapping is
    opt-in. [Rear-side placement settings](docs/constraints.md#allow-additional-parts-on-the-back)

Take a look at the [benchmarks](docs/benchmarks.md) before trusting any
number here; they are re-run and rewritten as the code changes.

## Try it

You need KiCad 10 on the `PATH` (`kicad-cli` runs the final
verification; pcb-maker writes KiCad 10 boards and is tested with 10.0.7,
and warns when `kicad-cli version` is older) and either a [snapshot build](https://github.com/floitsch/pcb-maker/releases/tag/snapshot)
or a Rust toolchain.

The snapshot release holds `pcb-maker-linux-x86_64.tar.gz` and
`pcb-maker-macos-aarch64.tar.gz` (the binary, this README, `LICENSE`,
[docs/agents.md](docs/agents.md) with its topic files `docs/agents/` and the
[agent skill](skills/pcb-maker/SKILL.md)), a `VERSION` file and
`SHA256SUMS`. It is rebuilt on every push to `main` that passes
`scripts/check.sh --fast` and replaces the previous one, so to pin a
version keep the archive you downloaded and record the commit in its
`VERSION` (`pcb-maker --version` prints the same commit and the build
date; a verdict's `environment` names it as `pcb_maker_version`):

```sh
curl -LO https://github.com/floitsch/pcb-maker/releases/download/snapshot/pcb-maker-linux-x86_64.tar.gz
curl -LO https://github.com/floitsch/pcb-maker/releases/download/snapshot/SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS
tar xzf pcb-maker-linux-x86_64.tar.gz
cat pcb-maker-linux-x86_64/VERSION          # commit <sha>, committed <date>, built <date>
pcb-maker-linux-x86_64/pcb-maker --version  # pcb-maker <sha> <build date>
```

or build any commit from source, which is how to reproduce a pinned one:

```sh
git checkout <commit>          # the commit from VERSION, or any other
cargo build --release          # target/release/pcb-maker
```

### From a schematic to fab files

With a mechanical brief already written, place and route the schematic in one command.
Pass a fresh output directory and, if available, the board that defines the enclosure.

```sh
pcb-maker layout-kicad-schematic myproject/myboard.kicad_sch myboard run \
  --constraints constraints.json --mechanical-from enclosure.kicad_pcb
```

`run/workflow.json` gives the stage, exit code, next actions and output paths.
Read `outputs.result` relative to `run` to find the selected PCB project.
A successful recovery can select a different directory from the first layout.
To generate a starter brief and edit it before placement, use the individual
commands below.

```sh
pcb-maker import-kicad-netlist myproject/myboard.kicad_sch board myboard
pcb-maker layout-kicad-board board myboard layout auto board/layout.json
pcb-maker fab-kicad-board layout/result myboard release
```

1. `import-kicad-netlist` makes the board KiCad's "Update PCB from
   Schematic" would: footprints from the libraries, on their nets, linked
   to their symbols. Next to it go a starter `constraints.json` (every part
   placed, the board sized from the parts, USB and other plug-in connectors
   on an edge) and the `layout.json` that uses it. Say where things go in
   `constraints.json` before the next step.
2. `layout-kicad-board` places and routes the board and has KiCad check
   it: `layout/result` is the finished project.
3. `fab-kicad-board` runs KiCad's DRC and ERC and, only when no copper
   error and no unconnected item remains, writes the Gerbers and drill
   files (zipped), the placement file, the BOM, netlists, the STEP model
   and `fab-manifest.json` with a sha256 per file (`--profile jlcpcb` for
   JLCPCB's BOM and placement columns). `export-kicad-fab` writes the fab
   files without the gate, with the estimated price at six fabs.

If a KiCad board already defines the enclosure, use it as the mechanical
input. The importer carries over its board outline and rule areas and holds
its mounting holes, the parts at the board edge, its connectors, switches
and indicators and its locked components at their original positions,
angles and sides (`--mechanical-hold U1,U4` names more).

```sh
pcb-maker import-kicad-netlist myproject/myboard.kicad_sch board myboard --mechanical-from enclosure.kicad_pcb
pcb-maker layout-kicad-board board myboard layout auto board/layout.json
```

Add `--footprints-from` when the source PCB supplies custom footprints
missing from the libraries, or `--stackup-from` to carry its fabrication
stack. The import report lists each held part with the reason
(`mechanical_from.brief`) and what it did not hold (`not_held`). [Schematic and mechanical brief examples](benchmarks/from-schematic/README.md#supplied-schematic-and-mechanical-constraints)

After importing a schematic edit, pass the previous routed board to the
next layout. The placer checks the old poses against the revised brief,
and the router checks which copper it can keep.

```sh
pcb-maker layout-kicad-board board myboard revised-layout auto board/layout.json \
  --reuse-routes layout/result/myboard.kicad_pcb
```

For measured examples of adding a capacitor and changing a pin, see the
[incremental schematic benchmarks](benchmarks/from-schematic/README.md#incremental-schematic-edits).

### Route a board

```sh
pcb-maker route-kicad-board <project-dir> <board-id> <out-dir> auto
```

`<board-id>` is the file stem (`myboard` for `myboard.kicad_pcb`), `auto`
takes track widths, clearances, via sizes and net classes from the project's
`.kicad_pro`. The board's own tracks and vias are kept (route the critical
nets by hand, the router routes what they leave open; `--strip` routes from
nothing); copper zones stay and are used: pads are connected to their pour, islands are stitched, and if
that leaves something open the pour nets are routed as tracks instead.
`<out-dir>` must not exist yet; it receives a copy of the project with the
routed board, KiCad's ERC and DRC reports, and `board-router.json` with
per-net results. The exit code says how it went: 0 complete (KiCad finds
nothing unconnected and no error beyond the input board's own), 1
incomplete, 2 a usage or input error, 3 incomplete because the wall clock
cut the run short, 4 an internal error; `verdict.json` says the same with
the details ([docs/agents/verdict.md](docs/agents/verdict.md)).

### Place and route

```sh
pcb-maker layout-kicad-board <project-dir> <board-id> <out-dir> auto [layout.json]
```

Everything that is not locked, has no nets, or sits on the board edge (a
connector) is placed anew, then routed. The result lands in `<out-dir>/result`
together with `placement.html`, an animated playback of the placement. A
small JSON keeps parts where the designer put them:

```json
{"placer": {"fixed_patterns": ["J*", "H*"], "fixed": ["U3"]}}
```

<p align="center">
  <img src="docs/images/placement-interf-u.gif" alt="Electrostatic global placement of the Interf-U board" width="640">
  <br>
  <sub>Placement of the same board: parts start on top of each other and spread out under net attraction and density repulsion, then are snapped to a legal, routable layout.</sub>
</p>

### Say where things go

For agents and people alike, `constraints.json` states placement intent:

- **Board shape.** The board size, or leave it out and it is estimated
  from the parts.
- **Edges.** Parts on an edge: flush, with a connector opening outwards, or
  an antenna reaching beyond it.
- **Placement.** Parts put in words ("front", "top-left", "center") or at
  an exact spot, regions, keepouts, rotations, fixed parts, and the side a
  part goes on.
- **Proximity.** Parts near other parts or near a given pad, groups kept
  together, and rows of parts at a pitch.
- **Shields and modules.** Parts inside a hollow part's outline, where
  only its pads block.

```json
{"version": 1,
 "outline": {"width": 60, "height": 40},
 "edge": [{"part": "J1", "edge": "left", "flush": true, "opening_outwards": true}],
 "near": [{"part": "C1", "pin_of": "U1:3", "max_mm": 2}]}
```

```sh
echo '{"placer": {"constraints": "constraints.json"}}' > layout.json
pcb-maker layout-kicad-board <project-dir> <board-id> <out-dir> auto layout.json
```

A ground plane is one line of router config, used in place of `auto`:
`{"add_pours": [{"net": "GND", "layers": ["B.Cu"]}]}`.

`fab-kicad-board` then checks the board with KiCad's DRC and writes the
Gerbers, drill files, BOM and placement file a fab takes.

The result reports every constraint as kept or missed, by how much. When
parts find no place, the error says why: how full each side is, or which
constraint holds the part. When connections stay open, `board-router.json` says which pads are unreachable
and where nets fought for room. See [docs/agents.md](docs/agents.md) and
[docs/constraints.md](docs/constraints.md).

### For agents

[docs/agents.md](docs/agents.md) is the entry point for coding agents, short enough to read whole: the
commands, the verdict every run writes, exit codes, a cookbook from an
intent to the exact command, and a map to the topic files under
[docs/agents/](docs/agents/) (constraints, layout, routing, change
requests, the verdict, fab output, troubleshooting). Its short form is a skill file for agent
CLIs that read them (Claude Code and others with the same `SKILL.md`
format): copy `skills/pcb-maker` into your skills directory,

```sh
mkdir -p ~/.claude/skills && cp -r skills/pcb-maker ~/.claude/skills/   # every project
mkdir -p .claude/skills && cp -r <pcb-maker>/skills/pcb-maker .claude/skills/   # one project
```

and the agent picks it up when a task is about a KiCad board.

### Placement only

```sh
pcb-maker place-kicad-board <project-dir> <board-id> <out-dir> [layout.json] [--router <router.json>] [--reference <project-dir>]
```

It places as the layout of that `layout.json` will (the same budget
share, seeds and router rules; at the same work rates the same placement
byte for byte), at the reference's pinned rates unless
`--measure-work-rate`, so the check repeats on a loaded machine.

## How it works

**The router** ([docs/router.md](docs/router.md)) is a whole-board
negotiated-congestion router in the PathFinder family. The board is lowered
to a lattice whose pitch is chosen from the pads on it; every net is routed
against the same occupancy maps, overlapping other nets' clearance at a
price that rises from iteration to iteration, until nothing overlaps. On top
of that: a coarse tile graph plans corridors before the fine search runs,
fine-pitch pads get pre-computed escapes, copper pours are first-class
(thermal guards, plane connections, island stitching), and an attempt
ladder retries with a plane skeleton, with pours as tracks, and with finer
lattices when something stays open. Finished boards go through a via
reduction pass and an exact geometric verifier before KiCad sees them.

**The placer** ([docs/placer.md](docs/placer.md)) is an electrostatic
global placer in the ePlace/RePlAce tradition: footprints are charges,
their density field is solved on a grid, nets pull with a smooth wirelength
model, and every part keeps a halo sized to the tracks that must escape it.
Global placement is followed by annealing on rotations and positions, a
legalisation step and a refinement; up to 16 seeds are placed, and a race
routes the most promising three briefly and keeps the one that routes
best. The **layout loop** ([docs/router.md](docs/router.md)) then
routes, and tries footprint moves where the router's congestion history
says nets fought for room, kept when open connections fall.

**Verification.** The placer checks footprint legality and the mechanical
brief. Route and layout runs use KiCad to check the resulting board. Read
`verdict.json` for the native check status, open connections and remaining
findings. A run that skips KiCad verification returns an incomplete verdict.

## Benchmarks

The harvested GitHub benchmark uses native KiCad DRC and connectivity and
compares findings with the designer's board. The standalone schematic
comparisons also publish raw errors and opens for the saved and refilled
boards. [Corpus protocol](docs/benchmarks.md) · [Schematic and mechanical comparisons](benchmarks/from-schematic/README.md)

| Sweep | Boards | pcb-maker | Freerouting |
| --- | --- | --- | --- |
| Layout from stacked parts and constraints, 1500 s of work (v51, nightly 2026-12-01, main 474b0f8) | 109 | 71 clean (strict rule 5; 70 per type), 1115 connections open in all (1115 on the 108 boards with a result in v50 too, which left 1116 there), no row cut or killed | - |
| Routing the designer's placement at the layout's routing budget, 817.5 s of work (matched designer tier, nightly 2026-12-01) | 109 | 78 clean (strict rule 5; 77 per type), 239 open on the 100 target boards, against 505 of the v51 layout there | - |
| Layout from stacked parts and constraints, 1500 s of work (v21, x1832, 2026-10-26) | 109 | 56 clean (strict rule 4; 56 per type), 2444 connections open in all (1672 on the 100 boards with a result in the nightly of 2026-10-25 too, which left 1788 there), no row cut or killed | - |
| Routing the designer's placement at the layout's routing budget, 1143 s of work (matched designer tier x1832, 2026-10-26) | 109 | 62 clean (strict rule 4; 66 per type), 742 open on the 100 target boards, against 1740 of the v21 layout there | - |
| Layout from stacked parts and constraints, 1500 s of work (v20, x1725, 2026-10-23) | 109 | 53 clean (strict rule 4; 53 per type), 1848 connections open in all (1568 on the 99 boards with a result in v19 too), no row cut or killed | - |
| Layout from stacked parts and constraints, 1500 s of work (v19, x1539, 2026-10-22) | 109 | 49 clean (strict rule; 52 per type), 1827 connections open in all, no row cut | - |
| Layout from stacked parts and constraints, 1500 s of work (v18, 2026-10-21) | 109 | 42 clean (strict rule; 46 per type), 2712 connections open in all | - |
| Routing the designer's placement at the layout's routing budget, 1081.5 s of work (matched designer tier x1725, 2026-10-23; the 25 failing target boards measured) | 27 | 564 open on the 25 target boards with a result, against 986 of the v20 layout there | - |
| Routing the designer's placement at the layout's routing budget, 1042.5 s of work (matched designer tier x1539, 2026-10-22) | 109 | 54 clean (strict rule; 61 per type), 747 open on the 97 target boards with a result | - |
| Routing the designer's placement, 1500 s of work (designer tier x1315, 2026-10-21) | 109 | 50 clean (strict rule; 58 per type), 430 open on the 97 target boards with a result | - |
| Routing the v17 layout's placements at the task budgets, Freerouting given our wall per board (x1367, 2026-10-21 to 23) | 109 | 44 clean (strict rule; 51 per type), 107 with a result; where both have one (74 boards) 2700 open, 141 errors | 75 with a result, 3 clean; where both have one 9619 open, 3016 errors |
| Routing the designer's placement cold, 1500 s (x738, 2026-10-15) | 109 | 62 clean (not comparable with the row above: every copper zone removed, judged per type against the stripped source's own DRC, a wall-clock budget, a binary 577 snapshots older); where both finish (67 boards) 51 clean, 184 open | 67 finished, 36 timed out, 6 failed; where both finish 8 clean, 873 open |

Smaller tiers of the same boards judge a change in minutes
([benchmarks/agent-tasks](benchmarks/agent-tasks/README.md)): the short
tier (12 boards that flip, a third of the budget) for iterating, the
quick tier (30 boards, full budget), and the schematic
tier (12 boards laid out from the designer's schematic, as an agent
would). In the latest November 20 cold run, 7 of 12 met the schematic acceptance
gate, which checks the saved board, schematic parity, and placement
constraints. All 12 passed the strict routing check with zero native opens.
SLAB left closed its last connection and a second cold run reproduced its
PCB byte for byte. Its six schematic parity findings remain. The other
eleven PCBs matched the preceding run byte for byte. See the
[per-board failure analysis](docs/benchmarks.md#the-tiers).
The tiers run 2 search threads a board and physical cores / 2
boards at once (8 x 2 on a 16-core machine); several run side by side,
each board admitted by a memory ledger the binaries reserve in too
(`--lock` runs one tier at a time). The nightly runs the sweep, the
designer tier, the short and expansion tiers and four fingerprint
boards on main and publishes them here. A placer default is decided on
eleven dense boards at five seed pairs (nine when that leaves it
open), after a cheaper stage that stops each layout at its first route
([the protocol and its ladder](docs/benchmarks.md)).
The task lists are committed (benchmarks/agent-tasks/tasks/v7, made by
from_pcbench.py from benchmarks/github/boards.json):

```sh
python3 benchmarks/github/harvest.py fetch                      # the harvested boards
benchmarks/agent-tasks/run.py build/layout \
  --tasks benchmarks/agent-tasks/tasks/v7/tasks.json --jobs 8 --threads 2  # the full sweep, a night
benchmarks/agent-tasks/run.py build/short --tier short             # beside other runs, through the memory ledger
benchmarks/github/freerouting.py build/freerouting --ours      # both routers, headless
```

## Repository

| Crate | What it is |
| --- | --- |
| `crates/pcb-router` | the format-independent routing core: geometry, lattice, negotiation, pours, verifier |
| `crates/pcb-placer` | the electrostatic placer, annealer, legaliser and playback |
| `crates/pcb-kicad-file` | KiCad's files as data: the S-expression tree, nets, pad and outline geometry, copper written back |
| `crates/pcb-kicad-check` | KiCad's own checks through kicad-cli, their cache and reports; the memory ledger and the work rate |
| `crates/pcb-kicad-route` | a KiCad board routed: project rules, the lowering to the router, the route flow and its features, the quality report |
| `crates/pcb-kicad-place` | a KiCad board placed: the lowering to the placer, the place flow, constraints, panels, labels |
| `crates/pcb-kicad` | the layout flow (`layout-kicad-board`), the verdict and the other commands' reports; the API the binary uses |
| `crates/pcb-kicad-import` | `import-kicad-netlist` and its starter files |
| `crates/pcb-kicad-lab` | the measurement tools the research commands run |
| `src/` | the `pcb-maker` command line: `main.rs` (dispatch, the inspection and benchmark commands), `agent_cli.rs` (the agent commands) |
| `benchmarks/corpus` | the KiCad-demo corpus runner (route and layout) |
| `benchmarks/github` | the harvested open-source boards: harvest, manifest, Freerouting comparison |
| `benchmarks/pcbench` | 617 open-source boards (PCBench through PCBWorld's D3 preparation): fetch, manifest, runner, triage |
| `benchmarks/agent-tasks` | layout tasks as an agent poses them: stacked parts, constraints, a finished board |
| `crates/pcb-global` | a coarse tile-graph global router; the placer measures escape demand with it |
| `docs/` | design notes and results; [the hand-over](docs/handover.md) (current state, open problems, how to work on it) and [the architecture](docs/architecture.md) (where each stage lives in the code) |
| `skills/pcb-maker` | the agent skill (`SKILL.md`): the short form of docs/agents.md for agent CLIs; tests/cli_exit_codes.rs checks it against the command table and the exit codes |
| `scripts/` | `worktree.sh`, `check.sh` (the test set), `snapshot.sh`, `release.sh` (the `snapshot` release by hand), `check_links.py` |
| `tools/config-reference` | generates [the configuration reference](docs/config-reference.md) (every settings key with its type, default and doc comment) and the hand-over's environment index from the code |

`crates/pcb-topo` is a TopoR-style topological router, an experiment the
board router can call. The `pcb-kicad*` crates were one crate,
`pcb-kicad`, until 2026-11-11; each crate's `lib.rs` says what it holds
and [the architecture](docs/architecture.md) maps them. The research stack of August
and September 2026 is in git history: the crates `layout-trace-routing`,
`pcb-routing`, `pcb-coordinator`, `pcb-placement`, `pcb-validate`,
`pcb-viewer`, `pcb-benchmark`, `pcb-pipeline` and their commands up to
commit be4b012 (removed 2026-10-20); `pcb-kicad`'s research modules (the
semantic ladder, the sequential and adaptive routers, the grid router's
inspections, via actions and route relaxation) with the crates
`pcb-engine`, `pcb-grid-router`, `layout-trace-model` and `pcb-core` up to
b306347 (removed 2026-10-21).

## License

MIT, see [LICENSE](LICENSE).
