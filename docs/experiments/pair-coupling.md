# Coupled pairs at a ball grid (2026-11-30)

A trial agent (2026-11-29) laid out antmicro's hdmi-mipi-bridge (4 layers,
two TC358743 in BGA-64 at 0.65 mm, two HDMI-A receptacles behind
TPD8S009 ESD arrays, one 50-pin FFC; 0.1 mm tracks and clearance, 0.4 mm
vias; 20 pairs by name) and asked for coupled pairs once: 3 of 20 coupled
and 12 connections open, where the defaults complete the board. The
designer routes every pair coupled.

Binaries: main `2647b74a` and this branch (`pc-4`). Layouts are
`layout-kicad-board` at the default 1500 s of work with
`--placement-seed` 1, 101, 201; "route" is `route-kicad-board --strip` on
the placement of the trial's complete run 1. `diff_pairs` alone means the
router config `{"diff_pairs": true}` and nothing else changed.

## What `diff_pairs` alone cost on main

| | seed 1 | seed 101 | seed 201 | route |
| --- | ---: | ---: | ---: | ---: |
| unconnected, defaults | 0 | 2 | 3 | 0 |
| unconnected, `diff_pairs` | 9 | 9 | 12 | 7 |
| pairs coupled / partly, of 20 | 2 / 2 | 4 / 2 | 1 / 3 | 4 / 2 |
| links coupled, of 26 | 4 | 7 | 4 | 7 |
| share of the pair nets' track that is coupled | 0.12 | 0.24 | 0.11 | 0.21 |

The other settings of the trial's second run (power class, ground plane,
decoupling) were not the cause: the pairs alone take the board from
complete to 7 to 12 open.

## Why the pairs fell back

The reasons were already recorded per pair (`diff_pairs.pairs[].why` in
`board-router.json` and the verdict). On main's route of the run-1
placement, per link (26 links: 8 HDMI pairs with 2 each, 10 CSI pairs
with 1; 2 names on the FFC have one pad each and no link):

| reason | links |
| --- | ---: |
| a pad's stub does not reach the run | 7 to 10 |
| the coupled run was not routed (no path, no room, no legal node) | 3 to 10 |
| its copper is too close to its own partner or another net | 3 to 6 |

Three causes, two of them fixed here.

1. **A ball behind another had no stub the link could carry.** Every pair
   at the BGA sits on two balls of one row, one on the outer column and
   one behind it. The launch search started on the line through the pads'
   middle and only accepted straight stubs: straight out, that line runs
   over the front ball; turned, the straight stub from the ball behind
   passes the front balls at 0.29 mm, 0.01 mm short of what a 0.1 mm
   track needs beside 0.3 mm balls. So no launch was "fixed", the router
   had to route the stub to an off-lattice end 1 mm away between the
   balls, usually joined the ball to the link's *other* end instead (a
   whole uncoupled route beside the coupled one), and the link was
   dropped after the route with everything else in place.
2. **Both links of a pair left the ESD array on the same side.** The HDMI
   pairs pass through one pad row of the array (pins 1 and 3 with ground
   between). The launch leaves a part away from its other pads, so the
   link to the connector behind the array launched on the BGA side too,
   2.4 mm further out on the first link's line, crossed, and blocked the
   first link's run.
3. **A route that turns back through a via** (open). Where a link's route
   changes layer and returns under itself, the pair's order relative to
   its direction flips; the copper cannot follow without crossing, and
   the link is refused ("its copper is 0.000 mm from" its partner). One
   to three links a run after the fixes. The router's search does not
   know a link's direction through a via; a launch chosen without regard
   to where the link goes makes such routes more likely.

## What changed

- `diff_pairs/launch.rs`: where no launch from between the pads has
  straight stubs the link can carry, a second search admits stubs with
  one bend (`bent_stubs`: pad, knee, then along the run), moves the run's
  line sideways in the directions along which one pad lies behind the
  other, and lets either net take either side there (`beside`, `sides`,
  `launch_on`).
- `diff_pairs/plan_link.rs`: a crossed link first asks an end for the
  other order (possible where the pads lie one behind the other); at a
  pair point with two links, a link whose launch leads away from its
  other end makes no run ("a launch leads away from the link's other
  end") and its nets route as ordinary nets.
- The bend travels with the plan (`Launch::knees`, `LinkPlan::knees`) into
  the board's fixed copper and the written tracks (`candidates.rs`).

No setting was added.

## The trial board with `diff_pairs`

| | seed 1 | seed 101 | seed 201 | pooled | route |
| --- | ---: | ---: | ---: | ---: | ---: |
| unconnected, main, defaults | 0 | 2 | 3 | 5 | 0 |
| unconnected, main, `diff_pairs` | 9 | 9 | 12 | 30 | 7 |
| unconnected, branch, `diff_pairs` | 0 | 2 | 0 | 2 | 0 |
| pairs coupled / partly, main | 2 / 2 | 4 / 2 | 1 / 3 | 7 / 7 | 4 / 2 |
| pairs coupled / partly, branch | 9 / 7 | 10 / 5 | 11 / 7 | 30 / 19 | 10 / 7 |
| links coupled of 26, main | 4 | 7 | 4 | 15 | 7 |
| links coupled of 26, branch | 17 | 15 | 19 | 51 | 18 |
| coupled share of the pair nets' track, main | 0.12 | 0.24 | 0.11 | | 0.21 |
| coupled share of the pair nets' track, branch | 0.63 | 0.47 | 0.68 | | 0.69 |
| new DRC errors, main | 0 | 1 | 0 | 1 | 0 |
| new DRC errors, branch | 0 | 0 | 0 | 0 | 0 |
| work, route mode (s) | | | | | 868 -> 322 |

"Partly" is by construction for the HDMI pairs: the link between the
connector and the ESD array is 4 mm of two straight tracks 1 mm apart
(the pins' pitch across the ground pin) and makes no run; the link from
the array to the BGA couples. The two pair names with one pad each count
among the fallen back.

What still falls back on the branch, per link over the three layouts:
a launch leads away from the link's other end 16 (the connector-side
links above), its copper too close 6 (cause 3), a pad's stub does not
reach the run 4, the coupled run not routed 1.

## The tiers

`diff_pairs` unset (the defaults), main against the branch, same machine,
one after the other:

| tier | unconnected | new errors | vias | length (mm) | work (s) |
| --- | --- | --- | --- | --- | --- |
| fingerprints (Castor, k30-SBC, jetson, Sisu; route mode, scale 0.25) | 20 -> 20 | 20 -> 20 | 1590 -> 1590 | 36571 -> 36571 | 1125 -> 1125 |
| expansion (46 boards, route mode, 6 x 1) | 569 -> 569 | 4 -> 4 | 4241 -> 4241 | 111997 -> 111997 | 1115 -> 1115 |
| short (12 boards, layouts, 3 x 2) | 3 -> 3 | 8 -> 8 | 1132 -> 1132 | 21988 -> 21988 | 2209 -> 2209 |

Every phase fingerprint of the four fingerprint boards is identical. No
board of these tiers has the pairs on by default (each log says
`diff pairs: off (off: no custom diff_pair_gap or diff_pair_uncoupled
rule holds for a net KiCad pairs)`), so the tiers see the change only
with the pairs forced on, below.
