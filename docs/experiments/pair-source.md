# The source side of a pair through series parts (2026-12-08)

The tester's FPGA board (HDMI at 250 MHz, four TMDS pairs, each line
FPGA pin -> series resistor -> socket; [pair-placement.md](pair-placement.md))
still has no pair coupled from the FPGA to its resistors. This package
measured why, on main `aa16a857`, and what it changed is small: a verdict
line for the cause the netlist holds. A second branch, the router's
links behind series parts where they need no crossing, lost its judge
(below) and is not merged. The placement causes are measured and not fixed.

Tools: `experiments/pair-source/` (`links.py` per link, `order.py` the
pads' order and the rows' places, `lane.py` what stands in front of the
pair's pads, `queue_judge.sh` and `collect.py` the judge). Outputs:
`build/scratch/pair-source/`.

## Measured

Layouts with `build/bin/pcb-maker-main-aa16a857`, the import of
`build/scratch/pair-placement/fructus2`, pairs requested
(`router.json`: the two pours, `diff_pairs`, `diff_pair_give_up`), the
default 1500 s of work, `--placement-seed` 1, 101, 201. Per link: the
track of its two nets a line, the share of it within 1.5 x (width + gap)
of the other net on the same layer ("parallel"; a coupled run is above
0.9, two tracks that happen to run together count too), and the router's
word.

| seed | pair | FPGA -> resistors | resistors -> socket |
| --- | --- | --- | --- |
| 1 | d0 | 42.3 mm, 0.09, not planned | 14.7 mm, 0.00, no path |
| 1 | d1 | 16.3 mm, 0.43, not planned | 19.4 mm, 0.25, no room |
| 1 | d2 | 41.0 mm, 0.01, not planned | 21.7 mm, 0.96, **coupled 19.8 mm** |
| 1 | clk | 8.1 mm, 0.00, not planned (open) | 13.7 mm, 0.95, **coupled 13.5 mm** |
| 101 | d0 | 16.7 mm, 0.11, not planned | 10.9 mm, 0.00, no path |
| 101 | d1 | 13.2 mm, 0.37, not planned | 13.9 mm, 0.00, no path |
| 101 | d2 | 9.9 mm, 0.00, not planned | 16.6 mm, 0.00, its copper 0.000 mm from its partner (open) |
| 101 | clk | 16.1 mm, 0.82, not planned | 23.2 mm, 0.00, no launch clear of the pads |
| 201 | d0 | 29.5 mm, 0.00, not planned (open) | 28.9 mm, 0.08, no path |
| 201 | d1 | 60.0 mm, 0.24, not planned | 52.5 mm, 0.96, **coupled 49.3 mm** |
| 201 | d2 | 5.9 mm, 0.13, not planned | 42.9 mm, 0.80, its copper 0.057 mm from a via of its partner |
| 201 | clk | 15.6 mm, 0.28, not planned | 12.8 mm, 0.95, **coupled 11.9 mm** |

| | seed 1 | seed 101 | seed 201 |
| --- | ---: | ---: | ---: |
| KiCad unconnected | 3 | 2 | 6 |
| new findings, strict | 0 | 0 | 0 |
| pairs found / links / links coupled | 7 / 6 / 3 | 7 / 6 / 1 | 7 / 6 / 3 |
| TMDS links coupled, socket side, of 4 | 2 | 0 | 2 |
| TMDS links coupled, FPGA side, of 4 | 0 | 0 | 0 |

The FPGA side is "not planned" at every seed because the router plans
named pairs only since `06a69ec1`: `/tmds_d2_p` and `/tmds_d2_n` are no
pair by KiCad's name rule, and planned as pairs they cost connections
(pair-placement.md, "Third package"). So the recorded "no room" there is
that package's, from before; today nothing is tried. The socket side
couples 4 of 12 links.

## Why

Four candidates were tested against these placements.

**1. The pads' order (the netlist's).** The FPGA holds each pair's pads
in the opposite order to the socket's. Two lines side by side on one
layer keep their order: the positive pad on the left of the way out of
one part must be on the right of the way out of the other. That is a
fact of the netlist and the two footprints; no placement and no turn of
either part changes it, and a row of two series parts passes the order
on. All four chains have it (U1 pins 31/32, 34/35, 36/37, 42/43 against
J6 pins 7/9, 4/6, 1/3, 10/12): at each of the three placements the rows
match the socket's order and are mirrored against the FPGA's, 12 of 12.
A complete route of such a chain needs a crossing: two vias on one line,
or one line under the other's series resistor between its pads. In the
24 routed boards of the earlier packages
(`build/scratch/pair-split/route/*-r1`, `pair-links/fructus3`) every one
of the chains that is complete has at least two vias on its nets; the
only chains without a via are open ones. The router's own plan says the
same: with the nets behind the resistors planned again (an experimental
binary, seed 101's placement) the three socket links it plans are not
crossed and two of the four FPGA links are; the other two launch
sideways out of the row, where one pad lies behind the other and either
order can be had.

This is what an agent can change, and nobody told it: exchange the two
pins of each pair at the FPGA (TMDS polarity is the serializer's to
invert).

**2. Where the rows are.** The rows are side by side at every seed and
not near either end: the FPGA's pads to the row are 12 to 31 mm at seed
1, 7 to 11 mm at seed 101 and 5 to 46 mm at seed 201, the row 4 to 162
degrees off the pads' way out. "The resistors are close" does not hold.
Nothing in the placement pulls a row to an end of its chain; the census
says designers do (60 of 80 within 3 mm of the nearer side), the first
package left the relation out and the direction since is against new
placement levers. Not built here either.

**3. Parts in front of the pads.** `lane.py` takes the lane in front of
a pair's two pads (from the pads' tips out to 3 mm, the pads' span plus
0.5 mm either side) and lists other parts' pads in it. At the FPGA 9 of
12 lanes hold one, 5 of them within 1.2 mm: decoupling capacitors that
`near` sends to the supply pins between the pairs (C9 at 0.5 to 0.7 mm,
C31 at 0.7 mm) and R3. At the socket 12 of 12 hold one, at 0.9 to
2.2 mm. What it explains is less than it looks: at the socket a pad
1.7 to 2.2 mm out did not keep a link from coupling (d2 and clk at seed
1, d1 and clk at seed 201), the one case within 1 mm (R40 in front of
pins 10 and 12 at seed 101) is the one "no launch clear of the pads".
For the FPGA side there is no router's word to hold against it, since
nothing is planned. The judge's `keep` variant (a keepout box in front of
the socket's pins, which an agent can write for a fixed part) measures
what a clear lane buys.

**4. The escape at the pads' pitch.** Not the cause. The class's pair is
0.2 mm wide at 0.25 mm (centres 0.45 mm) with 0.15 mm clearance; the
pads are 0.25 mm wide at 0.5 mm. A 0.2 mm stub straight out of a pad
keeps 0.275 mm from the next pad, and two of them 0.3 mm from each
other: no neck-down is needed and the stubs converge from 0.5 to
0.45 mm. With the nets behind the resistors planned, the launch search
found a launch at every one of the four pad pairs, the corner pair
(pins 36 and 37, on two sides of the package, 0.97 mm apart) included.

**What is not explained.** d0's socket link has "no path" at all three
seeds. At seed 101 its row stands 5 mm beside the socket, in front of
the pins of d2 and d1, whose launches' copper is between it and its own
pins; whether that is the cause at the other seeds was not looked at.

## What the nets behind the resistors do when planned

The experimental binary (main with `06a69ec1`'s router change taken
back), route mode on seed 101's placement, 120 s of work:

| pair behind the resistors | crossed | result |
| --- | --- | --- |
| tmds_d0 | no | no room (given up) |
| tmds_d1 | no | coupled 16.5 mm, 3.6 mm uncoupled, skew 0.5 mm |
| tmds_d2 | yes | "coupled" 5.8 mm, 25.8 mm uncoupled, skew 24.1 mm |
| tmds_clk | yes | a pad's stub does not reach the run |

The FPGA side can couple where its link needs no crossing; where it
needs one it is the detour the third package described.

## What changed

**Branch `pair-source`: the verdict says the order.** With the pairs on,
`verdict/pair_order.rs` takes each pair chain between exactly two parts
(`pair_chains`), finds each part's two pads of the pair and the way out
of them (the nearest edge of the part's pads' box, diagonal for a pair
round a corner), and where both parts have the first line on the same
side of their way out it names the pair, the pins at both parts and the
series parts between, with what to do: exchange the two pins at one part
where the part allows it. It says nothing where the pads tell no order:
plated holes, a part of the two pads alone, pads away from the part's
edges, one pad behind the other. On the tester's board it names all four
pairs at every placement; on eis, hdmi-mipi-bridge and Sisu_SSE-9 none.
No placement and no route changes.

**Branch `pair-source-links` (on top; lost its judge, not merged): the links
behind series parts where they need no crossing.** The router pairs the
nets behind a named pair's series parts again, with the named pair's
width, gap and layers (`find_pairs`, as before `06a69ec1`). Two rules
keep what that cost then:

- a link there that would have to cross is not planned
  (`choose_launches`: "behind the pair's series parts, and the pads'
  order at its two ends is opposite"), its nets are ordinary nets;
- a link there is only tried (`GiveUp::tentative`, the third package's
  branch a): unsettled in the link probe's first counted round it goes,
  and the route starts again without it.

On the board as the tester has it this plans the FPGA links that launch
sideways out of their row and no other. With the pins exchanged every
FPGA link is one without a crossing.

## Not built

- **A lane in front of a pair's pads kept clear by the placer.** A part
  that moves has no blocked area on its own side beyond its body (a
  footprint's own rule areas block only the far side, `hollow` changes
  how the part is treated in the skeleton, the density and against parts
  with holes), and decoupling capacitors are sent to exactly these pads'
  neighbours. It is a placement bet of its own, and the evidence above
  for it is thin at the socket.
- **Rows at an end of their chain.** See 2.
- **A row turned over so that its order matches both ends.** On this
  board no order matches both; whether rows on other boards stand
  mirrored against both ends was not counted.

## Judge (2026-12-09): the links branch lost and is not merged

`experiments/pair-source/queue_judge.sh`; main is `aa16a857`, "links" the
branch `pair-source-links` (unmerged, kept for the record).

Route mode on nine fixed placements of the tester's board (the import as
it is, `swap`: the FPGA's pair pins exchanged, `keepswap`: also a keepout
in front of the socket's pair pins; placer seeds 1, 101, 201):

| placement | unconnected main | unconnected links | TMDS coupled at the FPGA, links | TMDS coupled at the socket, main / links |
| --- | ---: | ---: | --- | --- |
| as imported, 1 | 4 | 4 | 0 of 4 | 2 / 2 |
| as imported, 101 | 2 | 1 | 2 of 4 | 0 / 1 |
| as imported, 201 | 4 | 9 | 0 of 4 | 3 / 1 |
| swap, 1 | 8 | 12 | 0 of 4 | 2 / 2 |
| swap, 101 | 8 | 14 | 1 of 4 | 3 / 1 |
| swap, 201 | 4 | 8 | 0 of 4 | 1 / 1 |
| keepswap, 1 | 1 | 1 | 1 of 4 | 4 / 2 |
| keepswap, 101 | 5 | 10 | 0 of 4 | 3 / 4 |
| keepswap, 201 | 5 | 6 | 2 of 4 | 1 / 1 |
| sum | 41 | 65 | 6 of 36 | 19 / 15 |

The links behind series parts couple 6 of 36 times, cost 24 connections
over the nine placements (five placements worse by four or more) and take
socket-side couplings with them. Sisu_SSE-9 keeps 2 unconnected and
couples 3 links for 4; eis and hdmi-mipi-bridge are unchanged; the short
tier's twelve boards are identical on both sides.

Layouts with main on the variants (one layout per seed; this board's
layouts vary by several connections): exchanging the FPGA's pins gives
unconnected 6 / 8 / 5 against 3 / 2 / 6 as imported and socket-side
couplings 3 / 3 / 2 against 2 / 0 / 2; the keepout alone 8 / 6 / 9 with
4 / 1 / 0 coupled; both 2 / 9 / 7 with 2 / 2 / 2. Neither change of the
agent's buys a coupled chain today: the FPGA side is not planned on main,
and planning it loses as above.

## Not verified

- The links branch has its unit tests (a chained pair is
  found, a crossed link behind series parts is not planned, a link only
  tried goes with the first counted round that leaves it unsettled) and
  the experimental run above, which had neither of the two rules.
- The verdict's line was checked by its unit tests and by calling the
  function on the boards named above, not in a full run's verdict.
- The way out of a part's pads is a rule of thumb (the nearest edge of
  the pads' box). It was looked at on a QFN, an HDMI socket, a BGA and
  the trial boards' parts, not on a census of the sweep.
