# Hand-over (state as of 2027-01-01; measured by layout sweep v78, the nightly of 2027-01-01 on main efb0ffc)

Read this first. It says what the tool does today, which benchmarks
count, what is known to be wrong, how to work on the code and what still
bites. [architecture.md](architecture.md) maps the code: the crates, the
stages of a layout and a route, and the file that owns each.
[config-reference.md](config-reference.md) lists every setting with its
default (generated from the code). The history of each change is in git
(`git log`, `git log -S <name>`); this file keeps only the current state.

## What the tool does today

pcb-maker places and routes KiCad 10 boards for agents. The agent
commands (`pcb-maker --help`; the contract in [agents.md](agents.md)) are
`import-kicad-netlist` (a board from a schematic, with starter
constraints), `describe-kicad-board`, `layout-kicad-board` (place and
route), `place-kicad-board` (the layout's placement alone),
`route-kicad-board` (route a placed board), `inspect-routing-run`,
`drc-kicad-board`, `fab-kicad-board` (a release gated by KiCad's checks)
and a few tools around them. Every run ends with KiCad's own ERC, DRC
and connectivity, a `verdict.json` and an exit code (0 complete, 1
incomplete, 2 input error, 3 cut by the wall clock, 4 internal error,
the memory ledger's abort included). KiCad decides pass or fail, not the router's own count.

Budgets are counted in work (search expansions and placement units at
the reference machine's rates, whatever this machine measures at the
start; `PCB_WORK_RATE` pins other rates for an experiment), not in
wall time, so a run is deterministic for its input, binary and rates
whatever the thread count and the load, unless the wall-clock guard
(`wall_guard`, 8 times the budget, stretched on a slower machine) cuts
it, and but for one input that is not the tool's: KiCad's DRC names a
missing connection by other items from run to run on the same board
bytes, and the repairs after the route read the names. The names of
pads, vias and tracks are made the same before anything reads them
(`open_witness.rs`, 2026-12-10), and a repair's copper is accepted by
what the missing connections mean, not by their names; a missing
connection with a zone on a side is still named by the zone in one
check and by a via or track of its island in the next, and where a
repair searches still follows the names, so a board whose repairs work
on such an open can still come out two ways (see "Gotchas"). A mask
aperture over copper of several nets, which KiCad reports by other
copper and in other numbers from check to check, is one finding per
aperture before anything reads it (`mask_aperture.rs`, 2026-12-15). A layout's default budget is 1500 s of work:
the placement race gets up to 40 %, the moves up to 65 % of the total,
the final ladder what is left.

What a layout does by default ([architecture.md](architecture.md) has
each stage with its file): it places up to sixteen seeds (a quadratic
start from the netlist, an electrostatic global placement in which banks
on a wide bus move as one body, an anneal with the ratsnest crossings in
its cost, legalisation and refinement; with 500 s of placement work or
more, the race over skeletons seats the active parts before the
passives), ranks them by RUDY congestion, probes the best three
(`tuning.congestion_probes`; fewer where the final route would keep
less than 45 % of the budget) with a short route and keeps the one with the fewest open terminals after the
rip-up. It then routes with the lattice router (PathFinder negotiation,
pours as KiCad 10 fills them with thermal spokes, dog-bones for grid
arrays, corridor stubs for pocketed pads, lattice lines at fine-pitch
rows where a probe leaves them open), tries footprint moves where nets
fought, and runs route mode's attempt ladder while connections stay
open. KiCad's connection-width findings are then repaired with KiCad's
own fill, starved thermals get a solid connection where KiCad finds the
board better, and `length` and `skew` rules are kept by meanders. Ground
and supply nets that no class of the project gives a width have their
routed track widened to twice their class's width wherever it has the
room ([router.md](router.md), "Supply widths").

Off by default, each a setting: blind, buried and micro vias
(`blind_vias`), differential pairs in a layout (`diff_pairs`; route mode
turns them on where the project's rules ask for pairs), `pad_exits`,
`length_minima`, `length_reroute`, the topological engine
(`tuning.engine: "topological"`). [config-reference.md](config-reference.md)
has each setting with its doc comment.

## Benchmarks that count

The nightly (`scripts/nightly.sh`, a systemd user timer at 02:00) runs
every stage on main's head and writes `build/nightly/<date>/summary.md`.
The line below and the next paragraph are rewritten by the nightly;
[benchmarks.md](benchmarks.md) has the table of the last 14 nights.

<!-- nightly-state:begin -->
**Nightly** 2027-01-01 (main efb0ffc9c9b1, `build/nightly/2027-01-01/summary.md`): fingerprints changed: jetson-nano-baseboard, Sisu_SSE-9, computie__k30-SBC, Castor_and_Pollux__mainboard; expansion 28/46 (strict 29), 506 open; short 9/12 (strict 9), 4 open; sweep 72/109 (strict 74), 1123 open; designer 72/109 (strict 73), 2672 open at 0.528; gap placement 52%, routing 48%.
<!-- nightly-state:end -->

**Layout sweep v78** (the nightly of 2027-01-01, main efb0ffc, written
by the nightly): **74 of 109 pass the strict rule** (72 the per-type
rule), 1123 unconnected in all, strict errors 21, no row cut or killed,
1 without a result; medians against the designer's board: vias x0.67,
length x0.94, open 0.000 (mean 0.042), bends x1.10, stair-steps +50,
crossings +1. Against the nightly of 2026-12-30: better 0, same 106,
worse 2, strict passes 75 -> 74 (lost homebrew_486). The matched
designer tier on the same binary (budget scale 0.528): 73 strict passes
(72 per type); over the 100 target boards placement 52 %, routing 48 %
of the open connections (placement 63 %, routing 37 % without
MegaDrive). `build/nightly/2027-01-01/`; table, gap split, the costliest
placements and the losers in
[benchmarks.md](benchmarks.md#layout-sweep-v78-2027-01-01).

The strict rule became rule 5 on 2026-11-11: a track or via against a
footprint's own copper graphic that walls in a pad of its net counts as
the designer's (run.py's `forced_by_footprint`).

The stages, all on the committed task list `benchmarks/agent-tasks/tasks/v7`:

| Stage | Boards | What it measures |
| --- | ---: | --- |
| Layout sweep | 109 | Full layouts from stacked parts and constraints, 1500 s of work each, 10 jobs x 2 threads. The headline: strict passes (0 unconnected, no copper error beyond the designer's own at the same place). |
| Matched designer tier | 109 | The same binary routing the designer's placement at the layout's routing budget (the previous sweep's median final-ladder share). |
| The gap split | 100 | `compare.py --gap --targets` over the sweep and the designer tier: how much of what stays open is placement and how much routing. |
| Expansion tier | 46 | Route mode on the designer's placement, 8 x 1. |
| Short tier | 12 | Boards that flip, a third of the budget, 3 x 2. A package's iteration tier. |
| Fingerprints | 4 | Castor, k30-SBC, jetson, Sisu in route mode at a quarter budget with `PCB_ROUTER_FINGERPRINT=1`: identical night to night unless the routing changed. |

Not run by the nightly: the quick tier (30 boards at the full budget)
and the schematic tier (12 boards from the designer's schematic). Run
them when a change touches their path. The head-to-heads against
Freerouting and KiCadRoutingTools are complete and are not rerun
([benchmarks.md](benchmarks.md#head-to-heads-against-freerouting-and-kicadroutingtools-2026-10-15-to-23)).

How to run a tier (each board is admitted against the machine's memory
ledger; keep the load under 40; the nightly's own arguments are in
`scripts/nightly.sh`):

```sh
B=build/bin/pcb-maker-x<n>
benchmarks/agent-tasks/run.py build/short-x<n> --tier short --jobs 3 --threads 2 --binary $B > build/short-x<n>.log
benchmarks/agent-tasks/run.py build/exp-x<n> --tier expansion --jobs 8 --threads 1 --binary $B > build/exp-x<n>.log
benchmarks/agent-tasks/compare.py build/nightly/<date>/short.log build/short-x<n>.log
```

Router questions are measured in route mode on fixed placements
(`--route-from <earlier output dir>`), CPU claims in pinned simultaneous
pairs. The discipline is in benchmarks/agent-tasks/README.md, "How to
measure".

## Not targets

compare.py's `NOT_TARGETS` leaves nine boards out of the gap split: the
five PolyKybd molecule panels (tile panels with duplicated references:
SW1 sixteen times), the OpenESC 4in1 panel and the OpenRX panel, and
krishveercard and SUMEC, whose own rules leave pads no track of their
class can enter. They stay in the sweep and are not worked on.

## Open problems, ranked

The first commercial comparison replayed a published two-layer starter
project against all six Quilter layouts. Both tools closed every connection.
KiCad found zero new layout errors on pcb-maker's board, and all seven
layouts retained the starter's 21 parity warnings. The archived project
settings changed the design-rule outcome, so the
[comparison](benchmarks.md#published-quilter-placement-and-routing-comparison)
includes both sets of rules. The [schematic benchmark](../benchmarks/from-schematic/README.md)
accepts those inputs directly and checks connectivity, DRC, schematic
parity and the requested placement constraints. For a board returned by
another tool, pass `--candidate-board` with the same brief to verify the
PCB without changing its placement or routing. The 109-board sweep
remains the broader regression test. The 12-board schematic tier uses
the designer's board for footprints and side assignments. Its
`pass_schematic` gate requires zero schematic parity findings. The
November 20 cold run accepted six boards, and ten passed the historical
strict routing check. [Per-board results](benchmarks.md#the-tiers)

The direction (Florian, 2026-11-04): placement is most of what stays
open, so one placement bet at a time, each judged by the placer-default
protocol (below); a lever that loses or is null is removed, not kept as
an off switch; a fresh-agent trial every few days.

1. **Placement accounts for 61% of open connections.** On the 100
   target boards the November 18 layouts leave 605 connections open.
   The same router leaves 238 on the designer's placements. Batch_1
   accounts for 140 of that difference. Its input leaves 387 movable
   parts without a sub-board assignment. Add `--check-sub-boards` to
   the layout command to verify a reference
   or an explicit region brief before running it. Other large gaps are
   Glasgow (85 open against 17), the two OpenESC boards (79 / 12 and
   88 / 37), and SmartSpin2k (51 / 0). Placing protoesp's parts in
   their breakaway modules brought its November 18 layout to three open.
   Pinning the designer's non-passive parts (about a quarter of the movable parts) recovers most
   of the designer's first-route advantage, and our objective accepts that
   arrangement: the search does not reach it. Two losses:
   - *The coarse arrangement* is decided by the global placement. Its
     quadratic start from the netlist, the race over skeletons and the
     glued bus banks each moved it nearer the designer's. Open: the
     4in1-mini's skeletons, which only seat at the courtyard level (its
     22 bulk capacitors); the anneal taking a glued capacitor bank apart;
     a judge that tells boards whose passives route better at the full
     halos (DSP-ADAU1452) from those that route worse (SNSP-CPU-01): the
     passives start at level 2 (`PASSIVES_FIRST_LEVEL`) for all.
   - *The fine arrangement* is lost by the anneal's objective on the
     densest boards: on the 4in1 and Glasgow the anneal lowers our
     objective while the routes get worse, and the decoupling relations
     are most of that objective. Skipping the anneal is worse on most
     boards. The lever left is the relations' weight
     (`constraint_weight`).
   - `pad_exits` (off) passed the first-route screen on its four boards
     (-3.0 %, p 0.228) but the routes do not connect most pads it opens.
     It waits for the full protocol.
2. **Deciding a placer default costs a day.** The full protocol is about
   110 layouts per lever (88 CPU hours, 18 hours of wall beside the
   nightly); the first-route screen costs about half of it. Open: a
   stage that keeps the placement's budget and cuts only the routing.
3. **The router's ceiling.** The matched designer tier fails 33 boards
   under the strict rule. The last census of its failures
   ([router.md](router.md)) found about a third the
   input's or the budget's, and of ours congestion first (a residue that
   single-net exchanges only trade), then pad access and fine-pitch rows,
   plus a few plain bugs: the solid-thermal step runs once (k30-SBC,
   ghoul), copper texts lowered from their render cache (Quanta75), large
   enclosed SMD pads without a via (Sisu), a custom pad's anchor inside
   a neighbour's clearance (Hub).
4. **Crossings at fine-pitch rows.** Lattice lines at pin rows close the
   pads the regular lattice's phase held; route mode and a layout turn
   them on by themselves where probes leave pads open at missed rows.
   Left: crossing pairs on a row (a pad closed by a neighbour's via just
   beyond its tip; Quanta75's RP2040), pads with no straight way out at
   all (OpenAirScope's UDFN, OpenRX's U201/U301, DSP-ADAU1452), and a
   tight two-track channel (the keyboard's F23). Fixed copper before the
   negotiation costs more room than it gives (see "Tried and not taken");
   the crossing has to be decided inside the negotiation, for example by
   pricing a via's landing by what it displaces on the other layer.
5. **The ladder's judge.** The judge (unfinished nets after a 75 s probe)
   picks the best rung about three times in four; on some boards (Hub,
   DSP-ADAU1452, koeg-board, zpn_devboard) the probe is too short to
   tell. Since the leader runs first, a misjudged probe also decides
   which rungs run at all. The ladder stops at the first complete rung
   whatever its starved thermals: rank by (open, starved) before vias.
   A 30 s continuation per probed rung is the judge to try.
6. **Differential pairs cost connections in a layout.** With
   `diff_pairs` on, every routed stage of a layout plans the pairs, and
   on dense boards that costs connections (jetson 23 and 44 unconnected
   at two seeds where it had 0 and 9). Giving up a link that keeps
   conflicting (`PCB_ROUTER_DIFF_PAIRS_GIVE_UP`, off) halves that on
   jetson but loses coupled pairs on ducktop2. Until this is solved,
   `diff_pairs` stays off in a layout.
7. **Length minima without room.** Meanders meet a `length` minimum
   where the route has room beside it, not inside a dense bus (the
   firestarter's DVP bus: about half its nets within the rule). Open: a
   placer floor that keeps the connections, and room for meanders inside
   a bus on a fixed placement. An agent keeps a designer's bus with
   `strip-kicad-tracks --keep-nets`.
8. **Blind, buried and micro vias** (`blind_vias`, off). No task board
   allows a via span, so it is measured on the expansion intake's HDI
   boards, where route mode gains. Open: stacked and staggered chains at
   one cell, spans for pour nets, the micro via's own size in the maps,
   the `.kicad_dru`'s via-type rules.
9. **Fill fidelity.** Our pour map is in far more pieces than KiCad's
   fill (lattice sampling of necks). Not modelled: KiCad's teardrops,
   hatched iterative refill, custom spoke templates, per-zone fill
   settings. Necks and gaps are repaired after the route with KiCad's
   own fill. Starved thermals are the only failure on a few complete
   boards; `solid_starved_thermals` (on) connects such a pad solid where
   KiCad finds the board better for it, in one round only. Pads the model
   calls connected and KiCad does not (`experiments/pour-fidelity/agreement.py`,
   router.md "Thermal spokes as KiCad counts them"): 4 on the night of
   2026-11-18's 215 sweep and designer results, 0 since the per-pad zone
   connection and the via spoke rules; the reverse 393 to 391, most of them
   on the four slab-pcb results (a shredded F.Cu pour joined by tracks, which
   the dump chains only roughly).
10. **The near misses.** Of the 38 boards the November 18 sweep fails, 19 are within
    five connections and five errors of clean. The list changes nightly;
    a diagnosis takes the night's list (`summary.md`, `diff-sweep.txt`).
    Pads walled by their own footprint's copper (antennas, a microphone's
    ring: osprey, WLED_Matrix, Batch_1, reCamera, nrf24_remote) are wired
    through fenced corridors since 2026-11-11 (router.md, "A pad walled by
    its own footprint's copper"); KiCad reports each crossing, as on the
    designers' boards, and the verdict (`walled_pads`) and the strict rule
    (rule 5) set it apart as the footprint's.
11. **The agent flow's gaps.** A crowded side (90 to 99 %) that no exact
    test calls hopeless still runs the placer's levels to the budget; the
    placer does not choose sides by itself. On the 164-part OpenFC
    [mechanical brief](../benchmarks/from-schematic/openfc-mechanical.json),
    a matched 180 s experiment moved 93 unconstrained internal SMT parts
    to the back. Parts without a legal pose fell from 54 to two, and
    parts with no pose at all fell from 30 to one. Assigning six more
    connectors to the back instead, in a separately specified brief,
    gave a legal placement and routed 80 of 82 connections. A side
    choice for an external connector needs an explicit mechanical
    allowance. The remaining pair in the 93-part experiment was U2 and
    Card1. The failed-placement report now shows that Card1 needs at least
    15.79 mm and the widest strip beside U2's region is 15.21 mm under
    the body model. Assigning Card1 alone to the back of that layout
    cleared the placement failure. With the current import and hole
    clearance checks, the fresh schematic run kept all 97 constraints,
    routed 80 of 82, and had no cross-footprint DRC errors.
    Starters are missing for LED
    bars and other arrays, thumb clusters and column stagger. No tabs or
    mouse bites between outline pieces, and no automatic size for a
    polygon outline. A netlist board gets no router starter config (a
    GND pour on two layers; its supplies are widened by default, sized
    for their current by nobody). Rows cannot turn
    every other line by half a turn (a bank whose facing pads share a
    net). A template's row without a `place` leaves parts without a
    place.
12. **The schematic import's friction.** Libraries outside the project
    found nowhere get a `missing` line without candidates further up;
    legacy `.mod` libraries are not read (convert them with `kicad-cli fp
    upgrade`); a board KiCad cannot load gives no message of its own.
13. **Wall-clock slack under load.** A work second is a wall second on
    an idle core, so the guard's margin is thin on a busy machine; KiCad
    checks are charged by a model (3.6 s plus 1.7 s per thousand hatch
    holes) that misses complex outlines (18 to 33 s a check on ULK,
    koeg, ghoul).
14. **Smaller threads.** The search is 70 to 80 % of route mode (the
    negotiation's stamp counts are the next speed target); the narrow
    step stalls at the price cap on DSP-ADAU1452; OpenESC gets hundreds
    of connection-width warnings from our own 0.09 mm tracks; the
    router's own open count differs from KiCad's (per net against per
    missing pair), which is why only KiCad's counts for passing.
15. **Stretch goal: Allegro-class constraints** (Florian, 2026-10-09).
    Differential pairs, length and skew rules, per-class widths and layer
    preferences exist; return-path awareness over plane splits does not.

## Tried and not taken

One line each, so that nobody builds them again without a new reason.
The code and the measurements are in git history (`git log -S <name>`).

- Net weightings (`rail`, `flat`): the first-route screen +5.6 % and
  +4.0 % (worse).
- Rows of repeated parts in the anneal (`align_rows`): +4.2 %.
- KiCad's legality at every placer level (`legality: "kicad"`): two of
  three seed pairs worse.
- Halos rescaled by RUDY, wire area as charge, shared halos, the
  legality gaps in the anneal: within the seed noise or worse.
- Reordering large parts after the global placement by crossings: the
  placed board came out the same.
- Skipping the anneal: +1.4 %, seven of eleven dense boards worse.
- A level guard on the race over skeletons: gave back the race's gains.
- Gluing every netlist stack (pairs, parts with three nets or more):
  SNSP-CPU-01, katia and RP2040_base worse; only banks on a wide bus
  are glued.
- Without the passives' stall stop: -2.2 %, p 0.17 (null).
- A per-board first level for the passives: no rule found.
- The placer's floor for length minima: lengths gained, connections
  lost; the length reroute: no length finding went.
- More placer seeds: no seed holds the designer's arrangement.
- The neural congestion predictor: ranks placements no better than RUDY.
- An exact pairwise overlap force, or a minimum-displacement relaxation
  in place of the anneal: not better than the seed spread.
- Fixed copper before the negotiation: the fan-out step, prepared
  fan-outs for fine-pitch rows, reserved corridors. Each traded which
  pad stays open or lost strict passes.
- The crossing dive in the trouble repair: closed the crossing and
  opened a third net.
- Ejection chains for the last connections (`last_connections`): closed
  none.
- Capacitated corridors from the global route: worse on every tier.
- Island stubs: changed no connection, only silenced KiCad's
  isolated-island finding.
- The final route started from the router's state: worse on the dense
  boards.
- The residue renegotiated in a window: stalls at the price cap where
  the board-wide negotiation does.
- Necking a blocked net down everywhere: replaced by the ladder's
  narrow-signal step.
- Supplies routed as a class of twice the width: the expansion tier 569
  to 744 unconnected, 28 to 24 strict (experiments/supply-widths.md); the
  routed copper is widened instead.
- A plain pad leaving from the free part of its copper: no tier changed.
- A pad's own via keeping the clearance from the pad (a stub in place of
  a via touching its pad): the expansion tier 569 to 754 unconnected, 28
  to 20 strict (experiments/via-in-pad.md).
- As cheaper placer screens: a quarter budget (boards find no legal
  placement), condensed boards, coarse whole first routes.

## Working on it

Work is done in packages: one agent, one branch, one worktree, one
question. A coordinator merges the branches into main through a gate.

### A worktree per package

`bash scripts/worktree.sh <name> <branch>` creates `../pcb-maker-<name>`
on a new branch from main and links the main checkout's
`benchmarks/real/external`, `build` and `artifacts` into it, so run.py,
the tiers and `build/bin` work there as in the main checkout. Snapshot
binaries are `build/bin/pcb-maker-x<n>` and numbers are never reused:
the four-digit ones are main's, made by the gate; a package takes a free
range of ten five-digit numbers above the highest in use (or names its
builds by the package, `build/bin/pcb-maker-<name>-a`) and names its
range in its hand-off. `bash scripts/snapshot.sh <n>` builds and copies
one and refuses a number that is taken.

### The gate's rules

A package works in its worktree only. It never checks out, commits to,
merges, rebases onto or pushes main; the coordinator says when main
moved (rebase then). Stage paths by name (`git add docs/handover.md`),
never `git add -A` or `git commit -a`, and never commit anything under
`artifacts/`, `build/` or `benchmarks/real/external`: they are links into
the main checkout, and a committed link once wiped the harvested boards
on a merge (`tests/tracked_paths.rs` guards it). The gate runs `cargo
fmt --check` (the repository is rustfmt-clean), workspace clippy and
`bash scripts/check.sh`. A docs change must add no broken link among the
repository's own files (`python3 -I scripts/check_links.py`).

### Before a commit

`bash scripts/check.sh` runs the test set and builds the release binary
last (a cargo test of the library crates alone leaves
`target/release/pcb-maker` stale): every crate's tests, the root
binary's unit tests, the CLI tests, the fixture tests, the Python tests,
workspace clippy (`--all-targets`, warnings as errors) and the slow
tests that depend on the load (the agent walkthrough, the placer's
placement tests). `bash scripts/check.sh --fast` is the gate CI runs on
every push: the same without the slow tests, about 30 s once built. CI
runs the full set every night with KiCad 10 installed. Without kicad-cli
the KiCad tests skip and the script says so first; with it, run the
script under the machine's KiCad lock. Expect about five minutes in a
fresh worktree, half of it compiling.

### The fixture boards

`tests/fixtures/f1` is a small two-layer board in KiCad 10's format,
written by hand to hold what the tiers found the router and the lowering
getting wrong (a QFN with thermal vias, a net tie, stacked pads of one
number, an unplated slot, a padstack, a net named "14", a hatched zone,
net classes by regular expression, a `.kicad_dru` with a pair rule, and
more); `tests/fixtures/f2/layout.json` lays it out with a free edge.
`tests/fixtures.rs` routes and lays them out through the binary against
golden files in `tests/fixtures/golden` (fingerprints at 1 and 4
threads, the rules end to end, KiCad's connectivity);
`crates/pcb-kicad-route/src/tests/fixtures.rs` checks the lowering against a
golden table. A behaviour change shows as a golden diff:
`PCB_UPDATE_GOLDEN=1 cargo test --release -p pcb-maker --test fixtures`
(and `-p pcb-kicad-route fixture_tests`) rewrites them, to commit with the
change; the KiCad goldens need kicad-cli (KiCad 10).

### What a package measures

A router package runs the fingerprints (route mode from
`build/github-layout-v16`, 1 x 4, budget scale 0.25,
`PCB_ROUTER_FINGERPRINT=1 PCB_ROUTER_NO_WALL_GUARD=1`; the exact command
is the `stage fingerprints` line of `scripts/nightly.sh`) and the
expansion tier, each against the newest nightly's log. A placer or
layout package adds the short tier and, for identity, the eleven dense
boards at seed 1. No package runs the full sweep or the designer tier:
the nightly does, and the first nightly after a merge checks a
package's claim about the sweep.

### Deciding a placer default

The protocol (benchmarks.md, "Measurement discipline: placer defaults"):
the eleven dense boards in layout mode at the task budgets (tasks v7,
pinned rates, 3 x 2, through the ledger), five seed pairs at placer seeds
1, 101, 201, 301, 401 (the race places seeds N to N + 15), judged by
`benchmarks/agent-tasks/placer_ab.py compare --off ... --on ...`: the
weighted relative change against the noise file
`benchmarks/agent-tasks/dense-noise.json`. BETTER at p <= 0.03; at 0.03 <
p <= 0.25 run seeds 501 to 801 and judge the nine pairs at p <= 0.03;
otherwise not better. The short tier must lose no strict pass and gain
no DRC error; a strict pass the short tier loses at its seed is checked
on that board alone at the five seed pairs, and holds when the on side
passes as often as the off side.

Screen first: the same five pairs with `--layout
'{"stop_after_first_route": true}'`, judged by `--metric first_open`
(`experiments/placement-gap/screen.py`); a lever that fails the screen
costs about half the full protocol. With the lever as an option on one
binary, run.py `--reuse <dir>` takes every row whose placement digest a
stored row has (benchmarks/agent-tasks/README.md, "Reused layouts"). When
main changes a dense board's layouts, its off rows and its noise-file
rows need running again.

### The memory ledger's rules

Routes, layouts and KiCad's checks reserve their memory in the machine's
ledger (`$XDG_RUNTIME_DIR/pcb-maker-ledger.json`; `pcb-maker ledger`
lists it) before they allocate, and wait for room. Since 2026-12-10 a
run starts when its expected peak and 2 GB are free (the memory available
less what the admitted runs have reserved and not yet used; the capacity
is MemTotal less 6 GB), not by the headroom samples' medians, which had
boards of 1.2 GB wait an hour with 26 GB available; a binary's wait at
its start is said at once and bounded, so `PCB_MAKER_LEDGER_SHORT=1` is
no longer the way to get a direct run started
([benchmarks.md](benchmarks.md#memory-ledger)). run.py declares each
board's expected peak from `benchmarks/agent-tasks/estimates.json`
(`--dry-run` prints each declaration and its source). An `--expected-gb`
given by hand overrides every board's: give it only from a measured peak,
never a round placeholder, and a harness of your own reserves what it
measured too. A reservation is held whether used or not, so a
placeholder far above use makes every other run and the nightly wait.
CPU pairs reserve for both sides at once and start both inside it
(`PCB_MAKER_LEDGER_INSIDE`); a pair whose one side waited is void.

## Where things are

| What | Where |
| --- | --- |
| Current state, open problems, how to work | this file |
| The code's map: crates, stages, files | [architecture.md](architecture.md) |
| The KiCad side's crates, bottom up | `crates/pcb-kicad-file` (KiCad's files as data), `pcb-kicad-check` (kicad-cli, the DRC cache, the ledger, the work rate), `pcb-kicad-route` (rules, the router side, quality), `pcb-kicad-place` (the placer side), `pcb-kicad` (the layout, the verdict, the reports), beside it `pcb-kicad-import`, on top `pcb-kicad-lab`; each `lib.rs` says what it holds |
| Every setting with its default | [config-reference.md](config-reference.md) (generated: `cargo run -p config-reference`) |
| The agent contract | [agents.md](agents.md) (the entry) and its topic files [agents/](agents/), [constraints.md](constraints.md), [skills/pcb-maker/SKILL.md](../skills/pcb-maker/SKILL.md) |
| Design notes | [router.md](router.md), [placer.md](placer.md), [global-route.md](global-route.md), [pin-swap.md](pin-swap.md), [profiling.md](profiling.md) |
| Results | [benchmarks.md](benchmarks.md); the tiers and the measurement discipline in [benchmarks/agent-tasks/README.md](../benchmarks/agent-tasks/README.md); the harvest in [benchmarks/github/README.md](../benchmarks/github/README.md) |
| Nightly logs | `build/nightly/<date>/` (`summary.md`, `gap.txt`, `diff-*.txt`, one directory and log per stage); the newest 14 nights keep their board directories |
| Tasks | `benchmarks/agent-tasks/tasks/v7/` (every tier); tier lists in `benchmarks/agent-tasks/{quick,short,schematic}.json` |
| Harvested boards | `benchmarks/real/external/github/` (not in git; `benchmarks/github/manifest.json` has origin and licence), their schematics in `benchmarks/real/external/github-sch/` |
| Release | the rolling `snapshot` pre-release on GitHub, remade by `.github/workflows/release.yml` on every push to main that passes `scripts/check.sh --fast`; `scripts/release.sh` does it by hand |
| Agent memory | `~/.claude/projects/-home-flo-programming-pcb-maker/memory/` |

## Gotchas

- The repository is rustfmt-clean and clippy-clean: format Rust changes
  before committing.
- A cargo test of the library crates leaves `target/release/pcb-maker`
  stale: build before copying a snapshot (`scripts/snapshot.sh` does).
- `pgrep -f` and `pkill -f` match their own shell: a waiter on `pgrep`
  never ends, `pkill` kills the session. Wait on a PID (`tail
  --pid=<pid> -f /dev/null`) or a done-file; kill by PID, children by
  `pgrep -P <parent>`.
- Never edit a bash script while an instance of it runs: bash reads the
  file as it executes, and the edit lands in the middle of the run
  (`nightly.sh` included). Copy it to a new name, or wait.
- No backticks in `git commit -m`.
- A layout's verdict has no reference by default: every KiCad finding
  counts except a footprint's own (`footprint_findings`) and the input's
  own edge clearances, mask bridges and courtyards of kept parts
  (`input_findings`). run.py's strict rule subtracts the designer's
  findings at the same place, so a verdict's exit 1 and a strict pass can
  both be right. `drc-kicad-board --input <project-dir>` judges as the
  layout did.
- The nightly rewrites parts of README.md, this file and
  docs/benchmarks.md and commits them on main
  (`scripts/nightly-report.py --docs`): README's "Boards harvested from
  GitHub" bullet from "pcb-maker places and routes" on and the table's
  rows that name a nightly; this file's title line, the `nightly-state`
  block and the paragraph that begins `**Layout sweep v` and says
  "written by the nightly". Edit around them.
- The environment index at the end of this file is generated
  (`cargo run -p config-reference`); `cargo test --test
  config_reference` fails while it is stale or a `PCB_*` name in the
  code lacks its line.
- skills/pcb-maker/SKILL.md is tested (tests/cli_exit_codes.rs): every
  `<verb>-kicad-<noun>` or `inspect-...` word in it must be an agent
  command named in docs/agents.md, and every agent command must be in
  it. docs/agents.md is the entry an agent reads whole (keep it under
  about 25 KB); the detail lives in the topic files under docs/agents/
  (each under about 40 KB). Help texts, one next action and code comments
  cite the topic files by path (`git grep docs/agents/`): do not rename
  them without the citations.
- One task list per comparison: every tier defaults to
  `benchmarks/agent-tasks/tasks/v7`. compare.py's first line says TASK
  LISTS DIFFER when two logs ran on different lists; rows on other
  inputs are marked INPUT.
- Benchmarks use a copied binary from `build/bin`. Above a load of about
  45 the wall guard cuts rows (CUT is no evidence). Pin CPU experiments
  with `taskset` on symmetric halves (logical CPUs n and n+16 share a
  core).
- The machine (Ryzen 9 5950X, 16 cores, 32 threads, 62 GB) is shared
  with Florian and the nightly (20 CPUs from 02:00 to about 07:00):
  leave him 4 cores and 4 GB. A run that grows past its reservation with
  no room left ends with exit 4 (not the OOM killer); run.py retries such
  a row once.
- KiCad 10: pinfunction is `NAME_NUMBER`; pad and text angles are
  absolute; copper items reference nets by name, and an unknown name
  becomes a new net unless a touching pad supplies one; DRC caps a
  violation type at 499 (199 for some); its DRC is not byte-deterministic
  (finding order, which pair names a missing connection). The pair: per
  anchor point of the ratsnest edge KiCad names any one of the items
  that end there (the pad, or a track that ends in its centre; a via, or
  a track that ends in it), another on the next run of the same file
  (10.0.8: seven sets of names in eight checks of Miniboard's five
  opens; one thread and no address randomisation change nothing). Until
  2026-12-10 the open repair accepted or refused the same copper by the
  names (`preserved_findings` compares the items), and one binary wrote
  two Miniboards (4 or 5 unconnected items) from one input, 2 times in
  6 with an empty DRC cache; a shared DRC cache hides it, since the
  second run reads the first's report. `open_witness.rs` now rewrites
  every fresh and cached report to one name per point (pad, then via,
  then the track of the smallest UUID, written as KiCad writes it), the
  points being the closest pair between the two pieces of copper: where
  two pairs are equally far (two parallel stubs) KiCad takes either
  (Wonkle, one of its 364 opens).
  Not renamed: a zone on a side (KiCad moves the edge's end onto the
  zone when the item it picked touches the fill, so the same open reads
  `Zone` or `Via`/`Track`; MSign's routed board, 7 of 14 checks each
  way), arcs, blind vias and items without a unique UUID. Since
  2026-12-10 two reports' missing connections are compared by what they
  mean, not by the names (`open_witness::open_meanings`, behind
  `finding_counts`, `preserved` and the repairs' "same opens" tests): a
  net in n pieces has n - 1 missing connections whatever items stand
  for them, so a finding counts as itself without its items, with its
  net (read from the two items' texts; where that fails, the whole
  finding as before). Violations are compared whole as before: their
  items and the items' order were equal in 8 cold checks each of three
  routed boards (MegaDrive, osprey, link; only the list's order moved).
  The wall clock was the second input (Wonkle, 2026-12-10: 358, 359 or
  363 unconnected items from one input): the repairs read the run's
  deadline and fixed wall caps of their own and tried or accepted less
  in silence. Every such read in the repairs, the kept-input checks,
  the reuse trial, the via detour, the round contact, the parallel feed
  and the router's restart and via-reduction allowance is now a noted
  cut (`repair`, `kicad`, `deadline`; exit 3), and
  `PCB_ROUTER_NO_WALL_GUARD` also drops `deadline_seconds` and the
  steps' safety stops, so a determinism check has no wall clock in it.
  The third input was KiCad's `solder_mask_bridge` under a mask
  aperture (an item on a mask layer and no copper layer: a text, a
  line, a mask-only pad) over copper of several nets: KiCad's test
  remembers the first copper item it meets under the aperture and
  reports the later ones of other nets, on several threads, so the
  number of findings and the copper named change from check to check
  (OpenESC-20x20 4in1-mini, the text `ESC` on B.Mask over four nets:
  33, 35 or 36 findings in eight checks of one file, five different
  multisets). The open repair compares violations whole and by count,
  so it refused a net's copper in one run and accepted it in the next
  (36, 37, 38 or 39 unconnected items from one input and binary; the
  routes and every trial's search were equal). `mask_aperture.rs`
  (2026-12-15) rewrites every fresh and cached report to one finding
  per aperture, side and severity, with the aperture as its only item;
  what is lost is that copper of one more net under an aperture that
  already bridges is no new finding. Bridges between items with copper
  are tested pair by pair and stay as KiCad wrote them.
  Route mode's rung probes were the fourth: a wave of probes side by
  side charged all of its probes, a probe alone ended the probing when
  it completed and re-asked the shares before the next, so the work
  left for the ladder followed the wave's size (the threads and the
  memory ledger's room). Since 2026-12-15 the probes count as run one
  after the other whatever ran side by side (a probe beside a complete
  rung, or one the shares no longer admit, is dropped uncharged;
  `route_mode_a_complete_probe_ends_the_probing_whatever_ran_beside_it`).
  The memory free still decides how many probes, rungs, seeds and race
  placements run side by side (`routers_side_by_side`), which changes
  the wall clock and the peak, not what is charged or kept.
  No wall clock is booked as work any more (`plan_row_escapes` books a
  millisecond a pad), and in the layout crate every limit that skips or
  drops a step is a noted cut (2026-12-15: the layout's deadline after
  the routes, `LayoutContext::wall_passed`, about 25 callers: the
  repairs, the fills' publication, the reuse trials; the routed
  board's fill publication; the relocation's search and verification;
  the terminal launch's stored-board check; the hatch, rule-area,
  local-pour and dangling repairs; the retry comparison; the candidate
  ranking's reference check; a feed's fill publication). Not off under
  `PCB_ROUTER_NO_WALL_GUARD`, though noted when they fire: the
  relocation's `safety_cap` limits (150 s and 24 s, stretched), the
  fixed limits of the standalone repairs (rule area 20 s, local pour
  60 s, dangling 150 s, the diagnosis' 15 s, a feed's 60 s) and route
  mode's `deadline_seconds` as the fill publication and the retry
  comparison read it (`agent_cli.rs`). A wait in the memory ledger
  before a KiCad check counts against a limit computed before it: a
  noted cut under memory pressure, not a silent change.
  `experiments/determinism/stress.sh` runs a board list cold N times,
  half beside busy loops and held memory, and compares the hashes. The expansion tier's `deadline_seconds` of
  three times the budget passes inside the repairs of boards with slow
  checks (Wonkle: 7 checks of 9 to 13 s): such a row is now CUT.
  What still reads the names, and can decide otherwise when a side
  reads `Zone`: where the local open repair searches (`local.rs`: an
  open with a zone on a side has no endpoint there,
  `native_endpoints_unavailable`, and the window follows the named
  positions), `terminal_launch/detour.rs` (wants two pads named),
  `zone_island.rs` (wants a zone named on both sides), the relocation's
  witness (`relocated_open_repair/generated.rs`: pads and route items
  only), the fill hand-off's witness proof
  (`fill_handoff/connectivity.rs`: two more KiCad probes, or a refusal
  on an ordered board), `open_repair/connectivity.rs` `open_pairs`,
  `panel_witness.rs`, `zone_open.rs` and `rule_area_open_repair.rs`
  `opened`.
- KiCad check cost: a DRC with the user's global library tables costs
  seconds and gigabytes per call on any board, so the checks run with a
  library-free configuration (`kicad_config.rs`;
  `PCB_MAKER_KICAD_USER_LIBS` turns that off).
- Freerouting's jar opens its GUI without `-de`/`-do` (`--help` too):
  always `-Djava.awt.headless=true -de ... -do ...`, or use
  `benchmarks/github/freerouting.py`.

## Switches

Environment variables the binary reads, one line each. Defaults are what
an agent gets; none is needed for normal use. The settings files' keys
are in [config-reference.md](config-reference.md).

<!-- The environment index is generated: cargo run -p config-reference. -->

User-facing (`pcb-maker --help` lists them):

- `RAYON_NUM_THREADS`: threads of the router's searches and of the placer's seed pool (default: every core); results do not depend on it.
- `PCB_WORK_RATE`: `<expansions/s>[,<placer units/s>]`: other work rates than the reference's (`3.15e6,150e6`, the default of every run: a budget is the same work on any machine and under any load), for an experiment; wins over the router settings `work_rate` and `placer_work_rate`. `pcb-maker calibrate-work-rate [rounds]` prints this machine's measurement alone.
- `PCB_ROUTER_SEEDS`: `N`: with the `auto` router config, N seeds routed side by side and the best kept (the router setting `seeds`).
- `PCB_SKIP_NATIVE`: with any router config (a file too, since 2026-10-21), no KiCad checks (`skip_native_verification`; machines without kicad-cli): the verdict is `router_complete_unverified` at best, exit 1.
- `PCB_KICAD_CLI`: the kicad-cli program to run (default `kicad-cli` on the PATH; on macOS `/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli`; on Windows the default is `kicad-cli.exe` on the PATH, else the newest KiCad 10 under `C:\Program Files\KiCad\<version>\bin` or `%LOCALAPPDATA%\Programs\KiCad\<version>\bin`). The agent commands ask its version before any work: missing, failing or older than KiCad 10 is an input error, exit 2 (a warning where the run needs no KiCad).
- `KICAD10_FOOTPRINT_DIR`: KiCad's own variable (`KICAD9_FOOTPRINT_DIR`, `KICAD8_FOOTPRINT_DIR` after it): import-kicad-netlist's folder of KiCad's footprint libraries, before the standard install folders (Linux, macOS, Windows).
- `PCB_ROUTER_NO_WALL_GUARD`: no wall-clock guard in the router, and the layout sets no wall-clock deadline: work alone ends runs (determinism checks, the walkthrough test).
- `PCB_PLACER_WORK_SECONDS`: place-kicad-board's placement work budget in seconds of work (default the layout's share: 40 % of the layout config's total_seconds, 600 by default).
- `PCB_KICAD_TIMEOUT`: seconds one kicad-cli report may take before it is killed (default 900).
- `PCB_MIN_CONNECTION_FLOOR`: `errors`: floor the router's track widths at the board's minimum connection width (and a custom `connection_width` rule's) only when KiCad rates connection_width an error; `off`: never (default since 2026-10-24: at error and warning severity).
- `PCB_KICAD_NO_NECK_REPAIR`: no connection-width neck repair after the final DRC.
- `PCB_MAKER_CACHE_DIR`: root of the DRC cache and of the library-free kicad-cli configuration (default `$XDG_CACHE_HOME/pcb-maker`, else `~/.cache/pcb-maker`; on Windows without `HOME`, `%LOCALAPPDATA%\pcb-maker\cache`).
- `PCB_MAKER_NO_CACHE`: anything but `0`: no DRC cache (both sides of a CPU pair).
- `PCB_MAKER_KICAD_USER_LIBS`: anything but `0`: kicad-cli's DRC and ERC run with the user's KiCad configuration (global libraries) instead of empty library tables.
- `PCB_MAKER_MEMORY_MB`: a resident memory limit in megabytes beside the router setting `memory_mb` and the limits the process reads itself (RLIMIT_AS, the cgroup's): the ladder runs as many routers side by side as fit the tightest.
- `PCB_MAKER_LEDGER`: the machine's memory ledger, where routes, layouts and KiCad's checks reserve their memory before they allocate and wait for room (default `$XDG_RUNTIME_DIR/pcb-maker-ledger.json`, else `/tmp/pcb-maker-ledger.json`, on Windows in the user's temporary directory; `off`: none; `pcb-maker ledger` lists it). Reservations do not change results.
- `PCB_MAKER_LEDGER_MARGIN_MB`: the least memory the ledger keeps free of reservations (default 6144): all reservations together take at most MemTotal less this margin; a run starts when it fits that and the memory available, less what the admitted runs have reserved and not yet used, covers it and 2 GB (since 2026-12-10; docs/agents/machine.md).
- `PCB_MAKER_LEDGER_TOTAL_MB`: what the ledger's reservations may take together, in place of the capacity from the machine's memory (tests).
- `PCB_MAKER_LEDGER_INSIDE`: `<pid> <started>`: the reservation in the memory ledger this process runs inside (run.py sets it for the binaries of a board whose memory it holds; since 2026-10-27): the process reserves only what it needs beyond it.
- `PCB_MAKER_LEDGER_SHORT`: `1`: the command's requests of at most 2 GB of its own beside one KiCad check are short: they go once the capacity has their room and the memory available less the reservations' growth covers them, never behind the ledger's order or a drain; `0`: none are (default: every command that reserves but a route and a layout; docs/benchmarks.md, "Memory ledger"). Not needed to start a run since 2026-12-10: a route or a layout waits behind the order for 60 s at most.

Switches and experiment hooks (change the result):

- `PCB_MAKER_COMPACT_ATTEMPT`: set by `layout-kicad-board` itself, not a setting: the record (JSON) of the attempt on the compact size of an outline the tool sizes, for the layout it starts after it (src/agent_cli/compact_outline.rs): on the compact size again with the sides chosen after the attempt with every part on the front (`one_sided`), else on the designers' size; that layout takes the budget the attempts left and reports the attempt as `sized_outline.compact_attempt`.
- `PCB_KICAD_NO_POST_ROUTE_REPAIRS`: set (any value): the router settings' `tuning.post_route_repairs` is false where they do not give it (docs/router.md, "Repairs from KiCad's report"): the repairs after routing that start from KiCad's report, and their KiCad checks, are skipped. For the benchmark harness, which passes no router settings of its own.
- `PCB_ROUTER_CORRIDOR_ESCAPES`: overrides the router's `corridor_escapes` (`0` off, anything else on; on by default since 2026-11-05): a pad without a legal node of its own whose escape nodes lie in a pocket the lattice closes leaves by a corridor stub off the lattice, a path through the region its track keeps its clearances in to a legal node beyond the pocket (OpenFC's U10.5; docs/router.md, "Corridors of pocketed pads").
- `PCB_ROUTER_BLIND_VIAS`: overrides the router's `blind_vias` (`0` off, anything else on; off by default): where the board allows via spans short of the stack (`via_spans`, the designer's blind, buried and micro vias, a KiCad 6 or 7 project's switches), a via takes the shortest allowed span holding the two layers it joins, copper and a hole only there, written as KiCad's blind, buried or micro via; a BGA's dog-bone takes the shortest span to a routable layer (docs/router.md, "Blind, buried and micro vias").
- `PCB_PLACER_PAD_EXITS`: overrides the placer's `pad_exits` (`1` on with the defaults where the config has none, `0` off; off by default): after each seed's placement the router's test of every pad's way out on the statics, the parts whose pads another part or the edge closes moved or turned, the pads left closed in board-placer.json's `pad_exits` and the verdict (docs/placer.md, "Pads without a way out").
- `PCB_ROUTER_DIFF_PAIRS`: turns differential pairs on (1) or off (0) where the settings name none (`diff_pairs`; unset, route mode turns them on where the project's custom rules ask for pairs, else off): route mode routes the pairs KiCad names (`_P`/`_N`, `+`/`-`, `P`/`N`) as coupled runs at the rules' width and gap, each link a net of the route negotiated with the others (docs/router.md, "Differential pairs").
- `PCB_ROUTER_DIFF_PAIRS_GIVE_UP`: differential pairs: `1` gives a link without a path, or whose conflicts stop falling, up in the negotiation: its pair's nets route uncoupled from then on, in the same attempt, and the hard repair tries it once more; where the settings name no `diff_pair_give_up` (default off: jetson-nano-baseboard's unconnected 23 and 44 down to 10 and 16, but ducktop2's left_io lost 3 of 6 coupled pairs on one seed; docs/router.md, "Giving up on a link").
- `PCB_ROUTER_DIFF_PAIRS_RETURN_VIAS`: differential pairs: `0` turns off the return vias of the reference net (GND) beside a coupled run's vias, `1` turns them on (default on; the settings' `diff_pair_return_vias` wins; docs/router.md, "Return vias").
- `PCB_ROUTER_LENGTH_MATCHING`: turns the length and skew rules' meanders off (0) or on (1) where the settings name none (`length_matching`; unset, on): a net shorter than a custom rule's `length` minimum, or further than a `skew` maximum below the longest net of its rule, gets a meander on a straight track of its route, written as a KiCad tuning pattern (in route mode and on a layout's own routes), and the verdict's `lengths` reports each such net; a net over a `length` maximum is routed again the short way where the nets in its way can go round (off: none of it; docs/router.md, "Length and skew rules").
- `PCB_ROUTER_SEED`: `N`: perturbs the net order and seeds the history with noise, so that one board routes many ways.
- `PCB_WALL_STRETCH_MAX`: `cap`: the most the wall-clock guards stretch for pinned rates faster than the machine measured (the pinned rate over the measured; default 4, 1: no stretch, the guards before 2026-10-21).
- `PCB_PROBES_SIDE_BY_SIDE`: `N`: at most N probes of the probe ladder at once (1: one after the other).
- `PCB_LADDER_PAIR_RACE`: `take`: a probed ladder continues its probe with the recognised pairs' coupled runs whatever it left (docs/experiments/pairs-race.md: what the race gives up).
- `PCB_PLACER_START`: `<board>`: a diagnostic start: the placer's stages from `PCB_PLACER_START_STAGE` on start from this board's poses, by reference (docs/placer.md, "Where the arrangement is lost").
- `PCB_PLACER_START_STAGE`: with `PCB_PLACER_START`: `global` (default: the global placement starts from the poses), `anneal` (no global placement), `legalize` (no global placement and no anneal: the legaliser seats the poses, the refinement follows).
- `PCB_PLACER_SKIP_ANNEAL`: a diagnostic: no anneal at any level; each level's legaliser seats the global placement's poses (or `PCB_PLACER_START`'s), the refinement follows (docs/placer.md, "Where the arrangement is lost").
- `PCB_PLACER_START_PARTS`: `<file>`: with `PCB_PLACER_START_STAGE=global`, a JSON list of `REF#n` (the n-th footprint of that reference): only these start from the board's poses, the others from the placer's own start.

Diagnostics (stderr unless said; the result does not change):

- `PCB_ROUTER_CORRIDOR_CENSUS`: set: the router prints one `corridor census:` line per escape pad and lattice on stderr (its escape nodes' pocket open or closed on the lattice, and whether a corridor stub leaves it); `experiments/corridors/census.py` reads them (docs/router.md, "Corridors of pocketed pads").
- `PCB_ROUTER_PIN_LINES_PROBE`: set: the router prints `pin lines:` lines on stderr for each lattice it builds and the finer pitches 0.075 and 0.05 mm: the lines the pin rows and pad gaps ask for, which the regular lattice misses, and what the bands and single lines would place for the exits (`2`: every missed line too) (docs/router.md, "Lattice lines at pin rows").
- `PCB_ROUTER_TROUBLE_WHY`: the trouble-makers' repair prints every exchange's outcome (kept, or why refused; a refusal names the nets left in conflict and what their conflicts name), and after the repair the crossing census: every open pad of a fine-pitch row, what closes its straight ways out, and whether a row neighbour's target crosses its own (docs/router.md, "The crossing census").
- `PCB_ROUTER_BGA_FANOUT_WHY`: the prepared fan-outs (`bga_fanout`) print each grid array's plan once a process: pitch, rows and columns, the rings that leave on the surface, the inner balls, the dog-bones planned by via size, the balls kept (a via in the pad) and those no gap fits.
- `PCB_ROUTER_NET_WORK`: `<file>`: the search expansions per net over the process (every router, every phase), written to the file as JSON at each router's finish; the last write holds the whole run (docs/router.md, "Prepared fan-outs for BGAs").
- `PCB_PAD_EXITS_WHY`: the pad-exits test prints, per closed pad, every rim node of its pocket and the item that closes it, and per open pad where its pocket opened.
- `PCB_PAD_EXITS_COUNTS`: pad-exits-kicad-board prints the probe's counts beside the CPU time of the lowering and the probe (for calibrating the test's work).
- `PCB_ROUTER_LENGTH_DEBUG`: the length repair: prints per net over its maximum what the priced search found, the victims and why the exchange was kept or undone; the length reroute: its router's log and per net the route's status.
- `PCB_ROUTER_DIFF_PAIRS_DEBUG`: differential pairs: prints each launch, each link's path, the copper refused with the reason, each stub straightened or not, and the fallback's work.
- `PCB_ROUTER_LINK_TRACE`: differential pairs: per negotiation iteration and after the hard repair, each link's state, conflicts and search work, and the links given up or standing again (docs/router.md, "Giving up on a link").
- `PCB_ROUTER_PAIRS_WHY`: differential pairs: per link that falls back for its stubs the geometry (`pairs why: stub ...`: the pad, the stub's end, the run's start and direction, what the pad's copper reaches: its end, other pads, the link's other end, or nothing), per finding that refuses a link's copper what of it is hit (the run, an end's jog, a via) and by what (`[partner]`: the pair's other net), per link whose stubs were routed after the attempt the outcome, per write a summary (docs/router.md, "Stubs and copper"), and per stub of an open net what keeps its pad from its stub's end (`pairs why: open ...`: the end crossed or straight, the hard repair's record of the net, the first of the other nets' routes, the link's route, the partner's routes and the plan's copper whose removal lets the pad reach the end; "A pair's stubs in the plan").
- `PCB_ROUTER_PAIRS_REACH`: differential pairs: per pairs' plan, per stub the router is to route, whether its pad reaches its stub's end on the planned board alone (no route yet), and where not what frees it: the link's lead, the partner's plan copper, the other links' plan copper, or the board's other pads (`pairs reach: ...`, with the pads and ends along and across the run and what lies near the straight stub; docs/router.md, "A pair's stubs in the plan"). Slow: a route per stub per plan.
- `PCB_ROUTER_DEBUG`: the router's verbose lines (failed searches, the resolution, what blocks a stub, lattice details).
- `PCB_ROUTER_DUMP`: `x0,y0,x1,y1`: prints that region of the lattice per layer (static blocks, own pads, occupancy, where vias may not go).
- `PCB_ROUTER_FINGERPRINT`: a hash of the routing state at each phase (determinism and byte-identity checks; compare as a multiset when attempts run side by side).
- `PCB_ROUTER_FINGERPRINT_ALL`: with `PCB_ROUTER_FINGERPRINT`, also hashes every occupancy map and pour mask into each fingerprint.
- `PCB_ROUTER_MEM_PROFILE`: the memory profile: the resident size's highs every 10 ms, the live heap, the phases and every live router's parts, the peak at the end (`mem-profile:` lines; docs/profiling.md, "Memory").
- `PCB_ROUTER_POUR_TRACE`: per pour analysis its counts, modelled work and wall time (calibrating the pour work constants).
- `PCB_ROUTER_SEVER_TRACE`: per refresh of what a cut severs of the pours (`tuning.pour_integrity`) its nodes, wall time and marked nodes per layer (calibrating `SEVER_NODE_NANOS`).
- `PCB_ROUTER_BUILD_TRACE`: per router build and per lowering their counts, modelled work and wall time (calibrating the build and lowering work constants).
- `PCB_ROUTER_POUR_DUMP`: `<dir>`: writes the pour maps at each finish.
- `PCB_ROUTER_SEARCH_RATE`: the search times itself for the `profile rate:` line (calibrating `REFERENCE_EXPANSIONS_PER_SECOND`).
- `PCB_ROUTER_TIMING`: where a reroute's time goes (layout moves).
- `PCB_ROUTER_SUB_BOARD_DEBUG`: each lowering prints the nets split by sub-board and those kept whole.
- `PCB_ROUTER_SPOKE_DEBUG`: the spoke model's decisions per pad.
- `PCB_ROUTER_DUMP_MANUAL_SPOKES`: dump-pour-map also adds the manual spokes and says how many.
- `PCB_PLACER_DEBUG`: the placer's progress lines.
- `PCB_GLOBAL_DEBUG`: the global route's negotiation, a line per iteration (nets to reroute, overflow, search work; docs/global-route.md).
- `PCB_PLACER_TRACE`: `<file>`: per seed (its number, whether it was kept) the weighted wirelength after each stage, the placer's objective at each stage split by term (at the placement's level and without halos; at the designer's poses too with `PCB_PLACER_DESIGNER`), and per part each stage's pose and how far each stage moved it.
- `PCB_PLACER_DESIGNER`: `<board>`: the designer's poses judged by the placer's model (their wirelength, what each illegal movable part meets), and with `PCB_PLACER_TRACE` in the trace beside ours.
- `PCB_PLACER_DESIGNER_LEVEL`: `full`: judge the designer's poses at the full spacing; `tight`, `touch`: with tight bodies, and courtyards touching (default: the smallest spacing, no halos).
- `PCB_PLACER_CROSSINGS_PROFILE`: with `PCB_PLACER_DEBUG`: per placer phase a `placer crossings` line, the wall time inside the ratsnest-crossings count against the work it booked and the rest of the phase's (the booking's calibration); `ops` times each of its operations too (docs/placer.md, "Work, budgets and determinism").
- `PCB_PLACER_CHECK_OVERLAP`: the annealer checks its incremental overlap against a full recount, and the placer its caches against the direct computation at every use (the anneal's wirelength terms, the escape term's prepared pads, the relation repair's sweep, the bucket grids' kept answers, the legality tests' parts apart by their boxes and their kept facts, the outlines by bands, the crossings of fresh trees beside the grid, the anneal's far pairs by their boxes, the kept lines' crossing counts and the new lines that are a kept one again; docs/profiling.md, "The second placer round", "The third placer round", "The fourth placer round"). The checks book no work, draw no random number and leave the caches as the unchecked path does: the placement is the one without them (docs/profiling.md, "How to profile").
- `PCB_ROUTER_CHECK_RIP_UP`: the race's ripped count checks the most conflicted net its heap finds against the scan of every net at every rip-up (docs/profiling.md, "The fourth placer round"; debug builds always do); the routes are the ones without it.
- `PCB_LADDER_STATS`: the probe ladder prints each probe's other statistics (the ladder's judge).
- `PCB_KICAD_NECKS_DEBUG`: the neck finder per net and layer.
- `PCB_LABELS_DEBUG`: copper texts the label mover could not place.
- `PCB_OUTLINE_DEBUG`: the outline's area, vertices and cutouts.
- `PCB_TOPO_DEBUG`: the topological engine's failures in short (overflowing edges by kind, failed and unrouted wires).
- `PCB_TOPO_SVG`: `<dir>`: the topological engine writes an SVG picture of every stage there.
- `PCB_TOPO_TAUT`: the topological engine reports taut wires that do not settle.
- `PCB_TOPO_TRACE`: `N`: the topological engine traces the radii of wire N.

Tests and research commands:

- `PCB_MAKER_KICAD_VERIFICATION_CACHE`: `<dir>`: verify-kicad-rung caches its KiCad checks there.
- `PCB_MAKER_KICAD_VERIFICATION_CACHE_EVENTS`: `<file>`: verify-kicad-rung's cache appends its hits and misses there (tests/native_verification.rs).
- `PCB_MAKER_TEST_PANIC`: panic once a run has started (tests/cli_exit_codes.rs).
- `PCB_MAKER_TEST_PANIC_ATTEMPT`: `<kind>[:<n>|:all]`: the n-th (default the first) attempt of the router's ladder of a kind (probe, continuation, rung, seeds, step), or every one, panics; the ladder records it in `attempts_failed` and goes on (docs/router.md, "The ladder in code, and its faults"; tests/cli_exit_codes.rs).
- `PCB_MAKER_TEST_DROP_DRC`: the route's drc.json removed before the verdict reads it (tests/cli_exit_codes.rs).

<!-- End of the generated environment index. -->
