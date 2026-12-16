# pcb-maker

Places and routes KiCad boards from the command line. Its users are AI
agents: you give your agent the tool, the agent gives it a KiCad schematic
(or a board with footprints and nets) and a `constraints.json` that says
where things go, and gets back a KiCad 10 project that KiCad's own DRC has
checked, one `verdict:` line with an exit code, and fab files that are
released only when KiCad finds nothing unconnected and no error of the
run's own (errors that lie within one footprint of the input are named
and do not block: [docs/agents/check-and-fab.md](docs/agents/check-and-fab.md)).

Written in Rust, MIT. It is a research project at its first release
(0.1.0): [Limits](#limits) says which boards work today and which do not,
[Results](#results) has the measurements behind it.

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
  a relay's contacts, the supply that feeds such a path, the input before
  its fuse) as far as their pads allow; the verdict and the release name
  every power net that keeps a stretch at a signal's width, with the
  length and the place. A two-layer board with no pours gets
  its ground poured on both layers, one with four or more copper layers
  a ground plane and a supply plane on inner layers. The verdict says per IC how far its
  decoupling capacitors ended from its supply pins, and which ICs got
  none.
- **Differential pairs.** USB, Ethernet, HDMI, LVDS, CAN and other pairs
  are recognised by their nets' names or by a part's pins (a receptacle's
  `D+` and `D-`) and coupled without a setting: the board is routed as
  always, then the tool tries the pairs coupled and keeps that board only
  where KiCad finds it no worse, so a pair that does not fit stays
  single-ended and the board stays complete. The verdict says per pair
  what happened (the coupled share, the skew, or why it stayed as it
  was). Width and gap are the project's; the impedance is not controlled
  ([docs/agents/routing.md](docs/agents/routing.md), `diff_pairs`).
- **On request.** Pours, net classes, vias in pads, blind vias
  ([docs/agents/routing.md](docs/agents/routing.md)). Parts go on the
  back where `constraints.json` puts them, and by themselves where the
  front is over-full (`front` entries keep them there:
  [docs/constraints.md](docs/constraints.md#allow-additional-parts-on-the-back)).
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
- **Design review.** `review-kicad-board` lists the questionable design
  choices it can tell from a board, a designer's or its own: a
  decoupling capacitor far from its IC, a fast signal over a gap in its
  reference plane, USB-C CC pins on one resistor, a debug port that
  reaches nothing. Each finding says why and what to do, and can be
  accepted with a reason so that it is not reported again; a board is
  `personal` or `commercial`, and only a product is asked for fiducials
  and test access
  ([docs/agents/review.md](docs/agents/review.md); which advice is
  checked and which is left out as cargo cult:
  [docs/design-review.md](docs/design-review.md)).

## Results

The first bullet, the table below it and the "Placement is the larger
gap" bullet of [Limits](#limits) are written by the nightly run on main
([docs/benchmarks.md](docs/benchmarks.md)); everything else here and in
Limits carries the date it was measured.

- **Boards harvested from GitHub** (109 finished open-source KiCad
  designs, 2 to 8 copper layers, 51 with four or more; [the
  harvest](benchmarks/github/README.md); the tool is developed against
  these boards, they are not held out). Each is reduced to what an agent
  starts from (parts stacked, the designer's placement and copper gone,
  a `constraints.json` of fixed connectors and edges), and pcb-maker
  places and routes **75 of 109** to a clean KiCad verdict under the
  strict rule (0 unconnected, no copper error beyond what the designer's
  board has at the same place; 74 under the per-type rule) within 1500 s
  of work each, every board placed from stacked parts (sweep v63, the
  nightly of 2026-12-16). Per board against the designer's own board
  (medians): 0.63 times the vias, 0.95 times the track length, 1.00
  times the bends per connection, nothing left open on more than half
  the boards (4 % of the connections open on average), no via in a small
  SMD pad. Of the 34 that fail, 18 are within five connections and five
  errors of clean, 10 leave more than 20 connections open, and 1 has no
  result (1 the panel's 2 boards' parts are mixed: 392 movable parts
  belong to no sub-board). Routed by the same binary on the designer's
  own placement at the layout's routing budget, on all 100 target boards
  our placement accounts for 52 % of the open connections and our router
  for 48 % (61 % and 39 % without MegaDrive, whose designer placement
  leaves as much open as ours or more)
  ([results](docs/benchmarks.md#layout-sweep-v63-2026-12-16)).

| Run | Boards | Result |
| --- | --- | --- |
| Layout from stacked parts and constraints, 1500 s of work (v63, nightly 2026-12-16, main 526be5e) | 109 | 75 clean (strict rule 5; 74 per type), 1087 connections open in all (1087 on the 108 boards with a result in v62 too, which left 1088 there), no row cut or killed |
| Routing the designer's placement at the layout's routing budget, 904.5 s of work (matched designer tier, nightly 2026-12-16) | 109 | 75 clean (strict rule 5; 74 per type), 222 open on the 100 target boards, against 462 of the v63 layout there |

Against other open-source autorouters (measured 2026-10-15 to 23 with
the binary of that time, not rerun since; routing only, on the designers'
placements of the same 109 boards, both sides judged by KiCad's DRC under
the same rules): pcb-maker passed 51 boards against 3 for Freerouting
2.2.4 and 7 for KiCadRoutingTools. Speed, from the same runs: Freerouting
was given our wall-clock time per board, and on the 74 boards both
finished it used a median 1.31 times our CPU seconds; in the cold routes
of 2026-10-15 (1500 s each, 67 boards both finished) pcb-maker used 0.65
times Freerouting's CPU seconds
([details](docs/benchmarks.md#head-to-heads-against-freerouting-and-kicadroutingtools-2026-10-15-to-23)).
No other speed comparison has been measured.

**Strict** means: KiCad reports no unconnected item, and no DRC error
that the designer's own board (its copper stripped) does not have at the
same place. "Open" counts KiCad's unconnected items.

### Agent trials on outside boards

Fresh agents, with the binary of the day and the docs, took public boards
that are not in the benchmark through the documented flow, from the
schematic. In every trial an independent `kicad-cli` run agreed with the
counts the tool reported, and the fab gate released no board with an open
connection or a copper error.

| Board | Trial | What the agent got |
| --- | --- | --- |
| [tinyvision-ai-inc/pico-ice](https://github.com/tinyvision-ai-inc/pico-ice) Rev3: 4 layers, 22.86 x 60.96 mm, a 0.4 mm QFN-56 and a 0.5 mm QFN-48 between two headers | 2026-11-28 | Not complete in any run: 29 to 44 unconnected items (the designer's board: 0). The fab gate refused it. |
| [antmicro/hdmi-mipi-bridge](https://github.com/antmicro/hdmi-mipi-bridge): 4 layers, two 0.65 mm BGA-64 | 2026-11-29 | From the schematic to a released board with 0 unconnected and 0 DRC errors in 13 minutes, on defaults, first try. 2460 mm of track against the designer's 1545 mm; 28 % of the capacitors within 3 mm of a supply pin against 72 %; differential pairs routed as single nets. |
| [machdyne/eis](https://github.com/machdyne/eis): 4 layers, BGA-121, RP2040, 12 differential pairs | 2026-11-30 | Defaults left 1 unconnected; the seed the verdict named completed it. 3570 mm of track against 2362 mm; capacitors a median 6.0 mm from their rail pin against 3.7 mm; with `diff_pairs` on, 40 % of the pair track runs beside its partner against the designer's 85 %. |


The trial of 2026-12-09 (binary df859d9, seven boards of 49 to 359 parts
on 2 to 6 layers, defaults throughout): **2 of 7 complete on the first
run, 5 of 7 after following the tool's own advice** (three imports needed
`--footprints-from` the designer's board because KiCad 10's libraries
renamed pads; two layouts needed the placement seed the verdict named),
one of the five only on an outline 1.87 times the designer's area. The
two that stayed incomplete: tracks through custom-shaped pads (the pad
shape is read since f466cb3; the board was not laid out again) and a
board whose outline is drawn by a module footprint (since 98fc57f3 it
imports and passes the place check on the designer's outline, rerun
2026-12-10; its layout was not rerun). No crash, no hang. On the boards
that completed the track length was 0.98 to 1.23 times the designer's
and the vias 0.36 to 1.09 times.

What the trial agents named as working: the import (seconds, a clear
list of what is missing), the place check as a quick answer, the one-line
verdict with its exit code, KiCad as the judge, the fab gate's refusals
and releases, and the ready-to-run seed command.

## Limits

Read this before you rely on a board. The counts are of the nightly of
2026-12-10 (109 harvested boards, each placed from stacked parts and
routed on defaults within 1500 s of work, judged by KiCad's DRC) unless
another date is given. The tool is developed against these 109 boards:
they are not held out, and outside boards do worse (the trials above).

**What works.** Boards of up to about 200 parts on two or four layers
with little fine pitch: 56 of the 62 boards of up to 200 footprints come
out complete and clean. By layers: 45 of 58 two-layer boards, 26 of 39
four-layer boards. Above that the rate falls: 13 of 33 boards of 201 to
400 footprints, 6 of 14 above 400, 4 of 12 boards with six or eight
layers, 3 of the 10 boards with more than 300 fine pads (pads 0.3 mm
wide or narrower). A complete board is one KiCad finds nothing wrong
with; it is not a board a designer would sign off without review (see
"Quality" below).

**What does not work, or is not there.**

- **Dense boards stay incomplete.** Boards with fine-pitch QFNs or BGAs
  and little room (pico-ice above; in the nightly the boards that leave
  more than 20 connections open, counted in the first bullet of
  [Results](#results)) do not finish. An incomplete board comes back
  with its open connections named, and the fab gate refuses it.
- **BGAs beyond the ones shown.** The outside boards with a BGA that
  completed have two BGA-64 at 0.65 mm and one BGA-121, on four layers
  (the trials above). BGA escape has not been measured apart from the
  rest of a board, and nothing here shows a larger or finer array
  escaping: expect open connections there.
- **Dense two-sided boards from a schematic are not yet laid out
  complete.** In the trial of 2026-12-03 (cynthion-hardware: 348 parts,
  253 of them on the back of the designer's 56 x 56 mm six-layer board)
  no run was complete and the fab gate released nothing: the best left 8
  unconnected with every part on the front of a 103.5 x 69 mm outline;
  on the designer's outline with the back allowed, 9 at best. Since
  2026-12-03 a change request (`--reuse-routes`) continues on such a
  board instead of falling back to a layout from nothing.
- **Placement is the larger gap.** On the designers' placements the same
  router passes 75 of 109 against 75, and of the connections our layouts
  leave open, 52 % go back to our placement and 48 % to our router
  (nightly 2026-12-16). The worst boards: Batch_1 136 open against 2 on
  the designer's placement, OpenESC-30x30 4in1 84 against 15, glasgow
  revC3 53 against 17.
- **The designer's board size is often not reached.** The outline the
  tool sizes from the parts is tried compact first and grows when the
  compact layout does not complete: on 22 boards laid out from their
  schematics the median is 0.96 times the designer's area, with single
  boards at 1.8 to 3 times (measured 2026-12-15,
  [docs/experiments/compact-outline.md](docs/experiments/compact-outline.md));
  the compact board is tried with every part on the front first, and
  with both sides only where that does not complete (19 of the 22 end
  on one side, [docs/experiments/sides.md](docs/experiments/sides.md)). On the designer's own
  outline parts may find no place (the trial of 2026-12-09: one board
  completed only on 1.87 times the designer's area; of 22 boards
  imported on their designers' outlines 4 have parts without a place,
  measured 2026-12-16,
  [docs/experiments/outline-fit.md](docs/experiments/outline-fit.md)). The place check says so in seconds and names an outline on
  which every part found a place.
- **Panels and repeated circuits.** A panel of copies of one circuit is
  placed copy by copy, and a file with several different boards needs to
  be told which part belongs to which board where the parts do not say
  ([docs/agents/panels.md](docs/agents/panels.md)). On the 18 boards of
  the nightly where the tool finds copies of a circuit or an outline in
  several pieces, 7 come out complete (1 of the 9 with copies), and one
  has no result at all (its two boards' parts cannot be told apart). The
  tool makes no panel: no tabs, no mouse bites, no V-cuts.
- **High-speed and RF.** No impedance control, no return-path or
  crosstalk check, no RF structures (antenna feeds, coplanar lines,
  via fences). Length and skew constraints of the project's custom rules
  get meanders and are reported per net (`lengths` in the verdict), but
  no completed length-matched bus has been measured against a designer's
  board. Treat such a board as unsupported.
- **Differential pairs** couple only where the placement lets them:
  between two parts whose pads of the pair lie side by side. On the
  tool's own placements a pair's series resistors often stand apart and
  the pair then stays single-ended (the verdict says so per pair);
  `"pair_rows": true` in the layout's placer config places them side by
  side, which took one keyboard from 0 to 2 of its 3 USB pairs coupled
  ([docs/experiments/pairs-default.md](docs/experiments/pairs-default.md)).
  The impedance is not controlled: width and gap are the project's, and
  no stackup is read. Pairs whose names do not say the interface (an
  FPGA bank's `Z0_P`/`Z0_N`) are not recognised.
- **Rules the router does not keep.** Custom rules it does not model
  (creepage, rules on areas, conditions it cannot parse) are listed in
  the verdict and in `board-router.json`; KiCad's DRC still checks the
  result against them, so a violation shows as an incomplete verdict,
  not as a silent pass.

**Quality of a complete board** (it passes KiCad; a reviewer would still
object):

- **Decoupling** capacitors end farther from their supply pins than a
  designer puts them (27 % of the supply pins with a capacitor within
  3 mm against the designer's 82 % on one board of the trial of
  2026-12-09; tens of millimetres on some boards of the nightly). The
  verdict reports the distances; a `near` entry holds one capacitor at
  one pin.
- **Power copper.** Since 2026-12-09 supply nets and nets on a power
  path are widened and a two-layer board gets ground pours; before, the
  trial of that day found a 24 V supply on 0.127 to 0.25 mm tracks where
  the designer has 2.75 to 4 mm. A designer's wide pours for a switch
  node or a motor phase are not reproduced, and the widening has not
  been judged on outside boards yet. Give power nets a net class with
  the width they need.
- **Parts on the back.** Where the front is over-full, surface-mount
  parts go to the back by themselves (29 of 49 parts on one trial board
  whose designer has 3 there). The verdict says so and prints the
  `front` entries that undo it.
- **Track length and vias** are near the designers' on the harvested
  boards (medians in the first bullet of [Results](#results)) and were
  up to 1.6 times the designer's length on the outside boards of the
  trials.

**What is not checked:** signal integrity, current capacity, thermal
behaviour, manufacturability beyond KiCad's DRC, and whether a
mechanically legal board is a sensible one. ERC errors are counted but
do not block a release. Review the board before you order it.

**Platforms.** Developed and measured on Linux x86_64 with KiCad 10.0.8;
KiCad 10 is required (older `kicad-cli` is refused). The macOS (Apple
silicon) binary is built by CI on every push, and no test runs on macOS
in CI. The Windows binary is built and its tests that need no KiCad run
in CI on every push; nothing that launches `kicad-cli` or KiCad's Python
has been run on Windows, by a test or by hand: no DRC, no import of a
schematic, no layout, no fab release ([Windows](#windows)). Without
KiCad's check no run is ever `complete`, so on Windows the tool is
unverified end to end.

**Speed.** A layout takes up to its work budget (1500 s of work by
default: about 25 minutes of one core of the reference machine, less
wall clock with more threads); small boards finish in a minute or two.
The only comparisons with other tools are the dated ones in
[Results](#results).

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
pcb-maker-linux-x86_64/pcb-maker --version   # pcb-maker 0.1.0 (<commit> <build date>)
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
