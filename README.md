# pcb-maker

Places and routes KiCad boards from the command line. Its users are AI
agents: you give your agent the tool, the agent gives it a KiCad schematic
(or a board with footprints and nets) and a `constraints.json` that says
where things go, and gets back a KiCad 10 project that KiCad's own DRC has
checked, one `verdict:` line with an exit code, and fab files that are
released only when KiCad finds no copper error and nothing unconnected.

Written in Rust, MIT. It is a research project: [Results](#results) says
what works today and what does not.

<p align="center">
  <img src="docs/images/routing-interf-u.gif" alt="Negotiated-congestion routing of the KiCad Interf-U demo board" width="720">
  <br>
  <sub>Routing KiCad's Interf-U demo from a bare board: every net is routed at once, conflicts are priced up, and only the losers move. The last frame is what KiCad accepted. (Recorded 2026-09-22.)</sub>
</p>

## What it does

- **Schematic to board.** `import-kicad-netlist` makes the board KiCad's
  "Update PCB from Schematic" would, with starter `constraints.json` and
  `layout.json`. Where the libraries lack a part's footprint, or have one
  without a pad for a symbol pin, the project's own board beside the
  schematic supplies it; that board also gives the copper layer count
  (`--layers N` sets another). `--footprints-from <board>` takes every
  footprint from a board, `--outline-from <board>` its outline and
  mounting holes, `--mechanical-from <board>` also its connectors,
  switches and indicators at their poses. The import exits 1 where
  no layout of the board can be complete (footprints missing, symbol
  pins on named nets without a pad) and says what will block a later
  change request (schematic parity findings).
- **Constraints.** `constraints.json` holds the outline, fixed parts,
  edges, regions, sides, `near`, rows ([docs/constraints.md](docs/constraints.md)).
  Unknown keys and parts are errors. `place-kicad-board` checks them
  without routing.
- **Layout.** `layout-kicad-board` places and routes; `route-kicad-board`
  routes a placement and keeps the copper the board has. KiCad's DRC on
  the result decides pass or fail, not the router's own count.
- **A verdict an agent can act on.** Stdout ends with one `verdict:` line
  and ranked `next:` lines; the exit code says the same (0 complete,
  1 incomplete, 2 input error, 3 cut by the wall clock, 4 internal
  error); `verdict.json` has the details. `status.json` in the output
  directory shows phase and progress while a run lasts.
- **Budgets in work, not wall time.** A layout gets 1500 s of work by
  default (`total_seconds`): the work a reference machine (a Ryzen 5950X,
  idle) does in 1500 s, the same amount on every machine. A slower or
  loaded machine or fewer threads (`RAYON_NUM_THREADS`) change the wall
  clock, not the result (under load too since 2026-12-04; before, the
  load at a run's start decided how much work its budget bought); the
  run measures the machine at its start and says how long the budget
  will take there.
- **Defaults a designer would expect.** Ground and supply nets without a
  class width are widened to twice their class's width where the track
  has room, and nets on a power path (a regulator's output, a switch
  node, a motor phase, a FET's drain to its load, a sense resistor's net,
  the input before its fuse) as
  far as their pads allow; the verdict names a power net that stays at a
  signal's width over a long run. A two-layer board with no pours gets
  its ground poured on both layers, one with four or more copper layers
  a ground plane and a supply plane on inner layers. The verdict says per IC how far its
  decoupling capacitors ended from its supply pins, and which ICs got
  none.
- **On request.** Differential pairs (`"diff_pairs": true` in the router
  config), pours, net classes, vias in pads, blind vias, parts on the back
  ([docs/agents/routing.md](docs/agents/routing.md)).
- **Change requests.** `--reuse-routes <previous board>` continues a
  finished board after a change: the outline, the untouched parts and
  the copper of untouched nets stay, and every part that moved is named
  with the reason. It costs a fraction of a layout
  ([measured below](#example)).
- **Check, score, fab.** `drc-kicad-board` runs KiCad's DRC with zones
  refilled; `score-kicad-board` prints quality measures and an estimated
  price; `fab-kicad-board` writes Gerbers, drill files, placement, BOM,
  netlists, a STEP model and a manifest, and refuses while KiCad finds
  copper errors or unconnected items.

## Results

The first bullet, the table below it and the "Placement is the larger
gap" limit are written by the nightly run on main
([docs/benchmarks.md](docs/benchmarks.md)); the rest of this section
carries the date it was measured.

- **Boards harvested from GitHub** (109 finished open-source KiCad
  designs, 2 to 8 copper layers, 51 with four or more; [the
  harvest](benchmarks/github/README.md); the tool is developed against
  these boards, they are not held out). Each is reduced to what an agent
  starts from (parts stacked, the designer's placement and copper gone,
  a `constraints.json` of fixed connectors and edges), and pcb-maker
  places and routes **75 of 109** to a clean KiCad verdict under the
  strict rule (0 unconnected, no copper error beyond what the designer's
  board has at the same place; 74 under the per-type rule) within 1500 s
  of work each, every board placed from stacked parts (sweep v59, the
  nightly of 2026-12-10). Per board against the designer's own board
  (medians): 0.67 times the vias, 0.93 times the track length, 0.88
  times the bends per connection, nothing left open on more than half
  the boards (4 % of the connections open on average), no via in a small
  SMD pad. Of the 34 that fail, 18 are within five connections and five
  errors of clean, 10 leave more than 20 connections open, and 1 has no
  result (1 the panel's 2 boards' parts are mixed: 392 movable parts
  belong to no sub-board). Routed by the same binary on the designer's
  own placement at the layout's routing budget, on all 100 target boards
  our placement accounts for 48 % of the open connections and our router
  for 52 % (58 % and 42 % without MegaDrive, whose designer placement
  leaves as much open as ours or more)
  ([results](docs/benchmarks.md#layout-sweep-v59-2026-12-10)).

| Run | Boards | Result |
| --- | --- | --- |
| Layout from stacked parts and constraints, 1500 s of work (v59, nightly 2026-12-10, main 8ded3bf) | 109 | 75 clean (strict rule 5; 74 per type), 1088 connections open in all (1088 on the 108 boards with a result in v58 too, which left 1103 there), no row cut or killed |
| Routing the designer's placement at the layout's routing budget, 813 s of work (matched designer tier, nightly 2026-12-10) | 109 | 74 clean (strict rule 5; 73 per type), 242 open on the 100 target boards, against 463 of the v59 layout there |

Against other open-source autorouters (measured 2026-10-15 to 23, not
rerun since): on the same 109 placements pcb-maker passed 51 boards
against Freerouting's 3 and KiCadRoutingTools' 7, with Freerouting at a
median 1.31 times our CPU seconds per board
([details](docs/benchmarks.md#head-to-heads-against-freerouting-and-kicadroutingtools-2026-10-15-to-23)).

**Strict** means: KiCad reports no unconnected item, and no DRC error
that the designer's own board (its copper stripped) does not have at the
same place. "Open" counts KiCad's unconnected items.

### Three agent trials on outside boards

From 2026-11-28 to 2026-11-30 a fresh agent each day, with the binary of
that day and the docs, took one public board, none of them in the benchmark,
through the documented flow. In all three an independent `kicad-cli` run
agreed with every count the tool reported.

| Board | Trial | What the agent got |
| --- | --- | --- |
| [tinyvision-ai-inc/pico-ice](https://github.com/tinyvision-ai-inc/pico-ice) Rev3: 4 layers, 22.86 x 60.96 mm, a 0.4 mm QFN-56 and a 0.5 mm QFN-48 between two headers | 2026-11-28 | Not complete in any run: 29 to 44 unconnected items (the designer's board: 0). The fab gate refused it. |
| [antmicro/hdmi-mipi-bridge](https://github.com/antmicro/hdmi-mipi-bridge): 4 layers, two 0.65 mm BGA-64 | 2026-11-29 | From the schematic to a released board with 0 unconnected and 0 DRC errors in 13 minutes, on defaults, first try. 2460 mm of track against the designer's 1545 mm; 28 % of the capacitors within 3 mm of a supply pin against 72 %; differential pairs routed as single nets. |
| [machdyne/eis](https://github.com/machdyne/eis): 4 layers, BGA-121, RP2040, 12 differential pairs | 2026-11-30 | Defaults left 1 unconnected; the seed the verdict named completed it. 3570 mm of track against 2362 mm; capacitors a median 6.0 mm from their rail pin against 3.7 mm; with `diff_pairs` on, 40 % of the pair track runs beside its partner against the designer's 85 %. |

What the trial agents named as working: the constraints template and the
place check as a quick answer, the one-line verdict with its exit code,
the fab gate's refusals and releases, and the advice of the missing
footprint message and of the seed line.

### Known limits

- **Dense boards stay incomplete.** Boards with fine-pitch QFNs or BGAs
  and little room (pico-ice above; in the nightly the boards that leave
  more than 20 connections open, counted in the first bullet of this
  section) do not finish. An incomplete board comes back with its open
  connections named, and the fab gate refuses it.
- **Dense two-sided boards from a schematic are not yet laid out
  complete.** In the trial of 2026-12-03 (cynthion-hardware: 348 parts,
  253 of them on the back of the designer's 56 x 56 mm six-layer board)
  no run was complete and the fab gate released nothing: the best left 8
  unconnected with every part on the front of a 103.5 x 69 mm outline;
  on the designer's outline with the back allowed, 9 at best. Since
  2026-12-03 a change request (`--reuse-routes`) continues on such a
  board instead of falling back to a layout from nothing.
- **Placement is the larger gap.** On the designers' placements the same
  router passes 74 of 109 against 75, and of the connections our layouts
  leave open, 48 % go back to our placement and 52 % to our router
  (nightly 2026-12-10). The worst boards: Batch_1 136 open against 2 on
  the designer's placement, OpenESC-30x30 4in1 84 against 15, glasgow
  revC3 53 against 18.
- **Differential pairs** are off by default in a layout, and when asked
  for they couple only where the pads lie side by side: expect a part of
  the pairs coupled, and on a dense board fewer connections.
- **Decoupling** capacitors end farther from their supply pins than a
  designer puts them (the trials above; tens of millimetres on some
  boards of the nightly). The verdict reports the distances; a `near`
  entry holds one capacitor at one pin.
- **Track length** was 1.5 to 1.6 times the designer's on the two trial
  boards that completed (on the harvested boards a median 0.96 times).
- **What is not checked:** signal integrity, current capacity, thermal
  behaviour, and whether a mechanically legal board is a sensible one.
  ERC errors are counted but do not block a release. Review the board.
- Linux and macOS; KiCad 10. Windows builds and passes its tests, but no
  run with KiCad has been checked there ([Windows](#windows)).

## Install

KiCad 10 must be installed: `kicad-cli` on the `PATH`, or
`PCB_KICAD_CLI` naming it (macOS:
`/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli`). On Windows
KiCad's own install directory is found without either.

The [snapshot release](https://github.com/floitsch/pcb-maker/releases/tag/snapshot)
holds `pcb-maker-linux-x86_64.tar.gz`, `pcb-maker-macos-aarch64.tar.gz`,
`pcb-maker-windows-x86_64.zip`, `VERSION` and `SHA256SUMS`. Each archive has the binary, this README,
`LICENSE`, `VERSION`, `docs/agents.md` with `docs/agents/`,
`docs/constraints.md` and the agent skill. It is rebuilt on every push to
`main` that passes `scripts/check.sh --fast` and replaces the previous
one; to pin a version, keep the archive and the commit in its `VERSION`.

```sh
curl -LO https://github.com/floitsch/pcb-maker/releases/download/snapshot/pcb-maker-linux-x86_64.tar.gz
curl -LO https://github.com/floitsch/pcb-maker/releases/download/snapshot/SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS
tar xzf pcb-maker-linux-x86_64.tar.gz
pcb-maker-linux-x86_64/pcb-maker --version   # pcb-maker <commit> <build date>
```

Or from source, any commit:

```sh
cargo build --release          # target/release/pcb-maker
```

### Windows

```powershell
curl.exe -LO https://github.com/floitsch/pcb-maker/releases/download/snapshot/pcb-maker-windows-x86_64.zip
Expand-Archive pcb-maker-windows-x86_64.zip -DestinationPath .
pcb-maker-windows-x86_64\pcb-maker.exe --version
```

`kicad-cli.exe` is looked for on the `PATH`, then in KiCad's install
directories (`C:\Program Files\KiCad\<version>\bin`, then
`%LOCALAPPDATA%\Programs\KiCad\<version>\bin`; KiCad 10 before any
other version), unless `PCB_KICAD_CLI` names it. The checks written in
Python run with the `python.exe` beside it.

What is checked on Windows, and what is not:

- Checked on every push (GitHub's `windows-latest`, without KiCad): the
  build, the unit tests of every crate, and the binary's tests that need
  no KiCad, among them routes of the test boards with KiCad's check
  skipped (`PCB_SKIP_NATIVE`) and the router's fingerprints.
- Not checked: anything that runs `kicad-cli` or KiCad's Python. No
  route with KiCad's DRC, no layout, no import of a schematic, no fab
  release has been run on Windows, by a test or by hand; the lookup of
  `kicad-cli.exe` is tested with made-up directories only. The tests
  that stand a shell script in for `kicad-cli` run on Linux and macOS
  only.
- As on macOS, the machine's memory is not read: runs do not wait for
  each other in the memory ledger, and the limits that follow from the
  machine's memory do not apply
  ([docs/agents/machine.md](docs/agents/machine.md)).
- The commands in a verdict's `next_actions` are quoted for a POSIX
  shell (single quotes): they paste into PowerShell and Git Bash, not
  into `cmd.exe`.

## Example

A split keyboard from its schematic (urchin, a test fixture in this
repository: 80 parts, 68 connections, two layers), run from a checkout
with `pcb-maker` on the `PATH`:

```sh
pcb-maker import-kicad-netlist crates/pcb-kicad-import/tests/fixtures/urchin/main.kicad_sch work main
```

writes `work/main.kicad_pcb` with every footprint on its nets, a
`work/constraints.json` in which every part moves and the outline is
sized from the parts, and `work/layout.json`. For a key matrix it also
writes `work/constraints.starter.json` (rows of keys, each diode near its
key). Here the starter is taken with a 230 x 95 mm outline:

```sh
python3 -c "import json; c = json.load(open('work/constraints.starter.json')); c['outline'] = {'width': 230, 'height': 95}; json.dump(c, open('work/constraints.json', 'w'))"
pcb-maker place-kicad-board work main place work/layout.json      # the constraints, without routing
pcb-maker layout-kicad-board work main out auto work/layout.json  # place, route, check
```

The place check, then the layout (output of main 474b0f8, trimmed):

```
verdict: complete (exit 0): complete: every part placed, every constraint kept

final: routed 68/68 connections, 36 vias, 1853.9 mm of saved track, KiCad: 0 unconnected, 2 DRC findings of any severity (the verdict judges them)
constraints: 42 of 42 kept
verdict: complete (exit 0): complete: 68/68 connections, KiCad finds no unconnected item and no error beyond the reference's at the same place
next: schematic parity findings block --reuse-routes (net_conflict 6): a run that continues this board with --reuse-routes lays it out from ... (next_actions[0])
next: supply nets without a class width were widened where their track had room: 2 at 0.5 mm (class 0.25 mm), 100 % of their 75 mm ... (next_actions[2])
```

The finished project is `out/result/`; `out/verdict.json` has every
`next_actions` entry in full. Check it, score it, release it:

```sh
pcb-maker drc-kicad-board out/result main drc.json
pcb-maker score-kicad-board out/result main > score.json
pcb-maker fab-kicad-board out/result main release --profile jlcpcb --input work
```

```
drc: 0 errors, 0 unconnected items, 0 warnings, 82 cosmetic; ...
erc: 42 errors, 0 warnings (counted, not blocking)
verdict: complete (exit 0): released: 24 files, main-gerbers.zip; KiCad's DRC: 0 errors, 0 unconnected items, 0 warnings, 82 cosmetic
```

The same five commands for any schematic, with what each answers and what
to do on each exit code:
[docs/agents/schematic.md](docs/agents/schematic.md#first-board-from-a-schematic).

The other entry points, each one command:

```sh
# a board that already has footprints and nets: a constraints template, then the layout
pcb-maker describe-kicad-board <project-dir> <board-id> --constraints-template <project-dir>/constraints.json
# route only: keep the placement and the copper the board has (--strip: route from nothing)
pcb-maker route-kicad-board <project-dir> <board-id> <out-dir> auto
# import and layout in one, with a constraints file that is ready; <run-dir>/workflow.json names the result
pcb-maker layout-kicad-schematic <name>.kicad_sch <board-id> <run-dir> --constraints constraints.json
# a change request on a finished board
pcb-maker layout-kicad-board <changed-project-dir> <board-id> <out-dir> auto layout.json --reuse-routes <previous>/result/<board-id>.kicad_pcb
```

A change request measured on main 474b0f8 (2026-12-01), on the
machdyne/eis board of the trials: one connector placed 4 mm further in
`constraints.json`, the previous result given with `--reuse-routes`. The
continued board is complete, two parts moved (the connector, and a
mounting hole by 1.3 mm that was in its way), 132 of 138 nets kept their
copper, 96 % of the previous board's track segments are unchanged, and
the run took 61 s of work where the layout it continues took 722 s:

```
layout: reuse: the outline is the previous board's, 84.5 x 56.5 mm (the constraints give none)
layout: reuse: accepted: 132 net(s) keep their copper (2148 segments, 0 arcs, 260 vias), 0 unconnected item(s) by KiCad; 54 s of work in the trial
next: --reuse-routes moved 2 part(s), every other part is where the previous board has it: J2 4.0 mm (the request holds it there); H3 1.3 mm (J2 is now where it was)
```

A change request needs a project without schematic parity findings (the
keyboard above has six, as its `next:` line says) and falls back to a
layout from nothing where no continued board can be made
([docs/agents/reuse.md](docs/agents/reuse.md)).

## For agents

[docs/agents.md](docs/agents.md) is the agents' manual, short enough to
read whole: the commands in order, the verdict, a cookbook from an intent
to the exact command, and a map to the topic files under
[docs/agents/](docs/agents/). `pcb-maker --help` and
`pcb-maker <command> --help` give every argument.

Its short form is a skill file for agent CLIs that read `SKILL.md` files
(Claude Code and others):

```sh
mkdir -p ~/.claude/skills && cp -r skills/pcb-maker ~/.claude/skills/            # every project
mkdir -p .claude/skills && cp -r <pcb-maker>/skills/pcb-maker .claude/skills/    # one project
```

## How it works

**Placement** ([docs/placer.md](docs/placer.md)): up to sixteen seeds
are placed (an electrostatic global placement in the ePlace/RePlAce
family, an anneal, legalisation and refinement), the most promising are
probed with a short route, and the one that routes best is kept.

<p align="center">
  <img src="docs/images/placement-interf-u.gif" alt="Global placement of the Interf-U board" width="640">
  <br>
  <sub>Global placement of the same board: parts start on top of each other and spread out under net attraction and density repulsion. (Recorded 2026-09-22.)</sub>
</p>

**Routing** ([docs/router.md](docs/router.md)): a whole-board
negotiated-congestion router in the PathFinder family on a lattice whose
pitch comes from the board's pads. Every net is routed against the same
occupancy, overlaps are priced up from iteration to iteration until none
is left. Pours and their thermal spokes are part of the model. A layout
then tries footprint moves where nets fought for room, and retries on a
ladder of attempts while connections stay open.

**Verification**: every route and layout ends with KiCad's DRC through
`kicad-cli`. A run that skips it is never `complete`.

[docs/architecture.md](docs/architecture.md) maps the stages to the code;
[docs/handover.md](docs/handover.md) has the current state and the open
problems.

## Benchmarks

[docs/benchmarks.md](docs/benchmarks.md) has the tiers, the pass rules
and the nightly's results; [benchmarks/agent-tasks](benchmarks/agent-tasks/README.md)
the runner. The task lists are committed; the boards are fetched:

```sh
python3 benchmarks/github/harvest.py fetch                      # the harvested boards
benchmarks/agent-tasks/run.py build/short --tier short             # 12 boards at a third of the budget
benchmarks/agent-tasks/run.py build/layout \
  --tasks benchmarks/agent-tasks/tasks/v7/tasks.json --jobs 8 --threads 2   # the full sweep: hours
```

## Repository

| Path | What it is |
| --- | --- |
| `crates/pcb-router` | the format-independent routing core: geometry, lattice, negotiation, pours, verifier |
| `crates/pcb-placer` | the placer: global placement, annealer, legaliser, playback |
| `crates/pcb-global` | a coarse tile-graph global router; the placer measures escape demand with it |
| `crates/pcb-topo` | a topological router, an experiment the board router can call |
| `crates/pcb-kicad-*`, `crates/pcb-kicad` | KiCad boards: files (`-file`), KiCad's checks (`-check`), routing (`-route`), placement (`-place`), import (`-import`), measurement tools (`-lab`), and the layout flow with the verdict (`pcb-kicad`) |
| `src/` | the `pcb-maker` command line |
| `benchmarks/` | the corpora and their runners ([benchmarks/README.md](benchmarks/README.md)) |
| `docs/` | the agents' manual, design notes, results, the hand-over |
| `skills/pcb-maker` | the agent skill (`SKILL.md`) |
| `scripts/` | `check.sh` (the test set), `release.sh`, `nightly.sh`, `check_links.py` |
| `tools/config-reference` | generates [docs/config-reference.md](docs/config-reference.md): every setting with its default |

## License

MIT, see [LICENSE](LICENSE).
