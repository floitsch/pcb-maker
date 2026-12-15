# Power paths the tool did not recognise (2026-12-10)

Branch `power-paths`. [power-copper](power-copper.md) told a net on a
power path by a power-output pin or by an inductor, ferrite or fuse on
it, and left open: nets that carry a load's current without such a part
(a FET's drain to a connector, a half bridge's phase, a sense resistor's
net) route and stay at the signal width; and the widening only uses the
room the route left.

Scripts and outputs: `build/scratch/power-paths/` (`scripts/table.py`
over the census lines of the ignored test `supply_widths::tests::census`,
`scripts/exp_diff.py`, `scripts/widths.py`; `census-power.jsonl`,
`census-v7.jsonl`, the runs in `exp-*` and `des-*`).

## What the designers draw wide, and what the tool recognised

Seven designers' boards with power electronics: bitaxe and lumenpnp (the
trial's upstream boards), OpenESC 30x30 and 20x20, rp2040-motor-controller,
Sisu_SSE-9 and the laptop's power board (`tasks/v7`). A designer's power
net here is a net, no ground, with 3 mm of track or more whose width at
half its track length is twice the board's signal width or more (the
signal width is the same over all of the board's track), or that has a
zone ("poured only": the OpenESC boards' motor phases are 0.2 mm stubs
into pours). Recognised means `supply_widths::power_path` says so,
whatever class the project gives the net.

| board | signal mm | designer power nets (wide, poured only) | recognised before | after | a supply by name or pin only | nets marked, with track, before (of them designer power) | after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| bitaxe | 0.254 | 7 (4, 3) | 2 | 2 | 4 | 2 (2) | 2 (2) |
| lumenpnp | 0.25 | 55 (53, 2) | 30 | 48 | 0 | 30 (30) | 49 (48) |
| OpenESC-30x30 | 0.3 | 21 (7, 14) | 1 | 13 | 3 | 1 (1) | 13 (13) |
| OpenESC-20x20 | 0.2 | 21 (9, 12) | 1 | 13 | 2 | 1 (1) | 13 (13) |
| rp2040-motor-controller | 0.2 | 21 (19, 2) | 9 | 10 | 1 | 10 (9) | 11 (10) |
| Sisu_SSE-9 | 0.142 | 15 (13, 2) | 9 | 11 | 1 | 15 (9) | 17 (11) |
| laptop-power | 0.11 | 37 (35, 2) | 4 | 5 | 4 | 4 (4) | 5 (5) |
| all | | 177 (140, 37) | 56 | 102 | 15 | 63 (56) | 110 (102) |

Recall 56 of 177 before, 102 after (32 % to 58 %); 15 more are supplies
by their name or a power-input pin and get the supply width. Precision 56
of 63 before, 102 of 110 after; of the 47 nets the new rule adds, 46 are
designer power nets (the one that is not: lumenpnp's buzzer behind its
FET, 0.25 mm).

What the rule adds: lumenpnp's twelve sense nets of the stepper drivers
(`Net-(U*-BRA)`, 120 mΩ to ground, 1.5 mm and poured by the designer),
its four valve outputs and the pump's (`Net-(D10-A)`, a FET's drain to a
connector), the source node of its input's back-to-back FETs; the twelve
motor phases of each OpenESC board (two FETs between the supply and the
ground); the USB input in front of its FET on the laptop's power board;
two FET drains on Sisu_SSE-9; a net at a resistor under 1 Ω on the motor
controller.

The 60 designer power nets that are still nothing (no supply either):

| class | nets | examples |
| --- | ---: | --- |
| gate drives | 20 | `Net-(Q17-G)` on the OpenESC boards (0.5 to 0.7 mm), the laptop's `HIDRV`, `CHG`, `DSG`: wide for the edge, not for a load's current |
| a battery's cell taps | 9 | the laptop's `VC0` to `VC4`, `C1` to `C4` |
| behind a four-pad (Kelvin) shunt, or between two FETs with no end the rule knows | 7 | the laptop's `Net-(Q4-D)` (2.5 mm), `Net-(Q2-D)` (3 mm), `Net-(Q8-D)`: a shunt of four pads on four nets is not read as a series part |
| an input in front of a series diode | 1 | bitaxe's `Net-(D1-Pad2)`: the anode at the connector, the cathode at the supply, which is a clamp's shape as much (below) |
| a load that is no connector by its reference | 1 | Sisu's backlight FET to ten LED resistors |
| shields | 2 | |
| signals drawn somewhat wider | 20 | feedback nets, LED and jumper nets, audio outputs, two-pad connector links on the motor controller |

On all 109 designers' boards (`census-v7.jsonl`), nets that are no supply
by name or pin, with 3 mm of track or more; wide here is 1.5 times the
signal width, as in power-copper's census:

| | nets | wide | poured, not wide | either |
| --- | ---: | ---: | ---: | ---: |
| marked before (power output, inductor, ferrite, fuse) | 308 | 175 | 32 | 67 % |
| marked by the new rule alone | 72 | 21 | 35 | 78 % |
| not marked | 12425 | 724 | 1454 | 18 % |

The 16 new marks that are neither: a FET at the ground switching a
signal to a connector (jetson-nano-baseboard's `TMDS_HPD`, Neotron's
`Net-(J1004-Pin_2)`: the shape of a low-side load switch), and six
analogue inputs clamped by a diode from a negative rail and one into a
positive rail (DSP-ADAU1452's `AUXADCIN_*`).

## The rule

`supply_widths.rs`, `SeriesParts`. Parts that pass a supply's current from
one net to another: a two-pad inductor, ferrite or fuse (as before); a
two-pad resistor whose value reads as 1 Ω or less and more than none; a
two-pad diode, from its anode to its cathode (the pins' names `A` and
`K`, else KiCad's numbering with the cathode pad 1); a transistor's
channel between its pins named `D` and `S` (`D1` and `S1` of a double
one), each on one net. Sources are the grounds, the supplies by name or
power-input pin, and the nets the earlier marks give. A net that is no
source is on a power path where

- upstream of it, through such parts and nets that are no sources, is a
  source (a diode is passed towards its anode), and
- downstream the current goes on (a diode is passed towards its
  cathode): to a source other than the one it came from, or to a net with
  a pad of a connector, a battery or a motor (`J`, `P`, `CN`, `CON`,
  `TB`, `BT`, `M`) or a power pin, and
- the net itself has such a pad and no signal pin of a part that is no
  discrete (pin types input, output, bidirectional, tri-state, open
  collector or emitter), or two series parts;

or where it is at a sense resistor and a source is upstream.

What each stop is for, with what it removed in the census of the 109
boards while the rule was written (a prototype of the rule in Python,
`scripts/measure.py`, then the census):

- **No ohms is a link, not a sense resistor.** 0 Ω resistors join straps
  and configuration pins to rails and connectors (`Net-(J3-IM2)`), and
  series terminations join signals.
- **A diode is passed from anode to cathode only**, and never from a
  ground. Passed both ways, every input with a clamp to a rail and a
  connector was a power path (eurorack-pmod's `CAP_SENSE_*`, Castor's
  `CV A IN`): 22 nets not drawn wide. The cost is the input in front of
  a series diode (bitaxe).
- **A signal pin stops a net** that has a connector but only one series
  part: a FET that pulls a connector's signal down beside an IC's input.
- **A lamp behind its resistor** has no end downstream: the resistor is
  none.

The width is the one power-copper gave such nets: the narrower side of
the net's median pad, in steps down to twice the class's width
(`power_width`, `KiCadSupplyWidth::steps`). The supply's own class width
is not carried along the path (a net behind a FET in a project whose
`+24V` has a 1 mm class still takes its own pads' width).

**A fine pin on a wide net.** The widening cuts the track into pieces of
1 mm; a piece that ends in a pad of the net narrower than a step skips
that step and takes the first one the pad admits, or stays at the
class's width (`supply_widen.rs`, `pads`). So a path through a FET in a
SOT-23 is as wide as its other pads allow up to 1 mm before the
transistor's pad and 0.6 mm or narrower into it. Where a net routes at a
width (a net class, or the routing at the least width below), the router
routes within 1.5 mm of a narrower pad at the neck width
(`neck_reach`, docs/router.md "KiCad's connection width (necks)").

## Routing the paths at a width: tried and removed

power-copper widens what the route left room for. On the expansion tier
(46 boards on the designers' placements, route mode) that leaves 40 % of
the power paths' track under the least supply width (twice the class's,
at most the median pad), and 41 of 124 nets with more than half of their
track under it (`scripts/widths.py` over the verdicts' `supply_widths`).

Tried: every net on a power path routes at its least supply width (its
`connection_rules` entry; the router necks within 1.5 mm of a narrower
pad), and the widening takes the steps above it
(`build/scratch/power-paths/route-at-least-width.patch`, nine lines in
`project_rules.rs` and `supply_widen.rs`). The expansion tier, the
recognition above on both sides:

| | KiCad's unconnected items | router's open terminals | complete | vias | length mm | path track under the least width | nets more than half under it |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| widened after the route | 489 | 1049 | 30 | 4586 | 110171 | 2647 of 6578 mm (40 %) | 41 of 124 |
| routed at the least width | 555 | 1204 | 27 | 4379 | 109134 | 985 of 6595 mm (15 %) | 19 of 124 |

Nine boards have more unconnected items (MSign's mainboard 13 to 54,
OpenRX-Mono 11 to 18, node_v6_0_0 11 to 18, Wonkle 363 to 395,
facade60's daughterboard 0 to 6, snaphat, ICE40HX1K, ZSWatch and RS485M
one each), three fewer (driver_cplex_rp2040 35 to 13, the drone carrier
14 to 7, OpenDeck 12 to 10); three boards that completed no longer do
and none is gained. The width is bought with connections, as when all
supplies routed as a class of twice the width
([supply-widths](supply-widths.md)): removed. A net that needs its width
gets it from a `net_classes` entry, which the verdict's line names.

## The expansion tier and the power boards with the rule

Route mode, one thread, main `5fdd6bfe` against the branch
(`dx-main`, `dx-a`; `scripts/rows_diff.py`). run.py's memory ledger was
full of other packages' runs on the day, so the boards were routed by
`scripts/direct.py`: the inputs and router files run.py had prepared
(`build/scratch/power-copper/exp-mine/<board>/source` and `router.json`,
without `skip_native_verification`, so that the route's own verdict has
KiCad's check), `route-kicad-board ... --reference none`,
`PCB_MAKER_LEDGER_SHORT=1`.

| | boards | KiCad's unconnected items | router's open terminals | complete | new strict findings | vias | length mm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| main | 46 | 488 | 1048 | 30 | 0 | 4589 | 110192 |
| branch | 46 | 489 | 1049 | 30 | 0 | 4586 | 110171 |

- 41 boards are byte-identical (the routed `.kicad_pcb`'s SHA-256, in
  `rows.jsonl`). 36 boards have no net the new rule marks with a width;
  35 of them are identical.
- The one that is not, Miniboard (no net on a power path at all, 4
  unconnected items on main and 5 on the branch), is main's own: a
  second run of main gave the branch's board (`dx-main2`, `dx-a2`: both
  `0750f829551f`, the first main run `6c5ae149a24b`).
- Four boards have nets by the new rule that get a width: brickpico
  (its eight `LED Connectors/Output */OUT_N`), the FUEL4EP sensor
  (`minusBAT`, `Net-(Q4-S)`), power-manifold (`Net-(D3-A)`) and snaphat
  (`Net-(U1-VIN+)`). Each keeps its route (vias and
  length the same), completes as before and has no new finding; the
  copper is wider. TokayEdge's `Net-(Q3-S)` is in a class with a width
  and stays the project's.

The power boards in route mode (`pw-main`, `pw-a`; 240 s of work, one
thread): the five of `tasks/v7` on the designers' placements (the
nightly's prepared boards and router files), bitaxe and lumenpnp on the
trial's placements.

| board | nets on a power path listed, main | branch (by the new rule) | KiCad's unconnected items, main | branch | vias and length | board |
| --- | ---: | ---: | ---: | ---: | --- | --- |
| lumenpnp (trial) | 62 | 81 (19) | 0 | 0 | the same (530, 7830 mm) | wider copper |
| bitaxe (trial) | 2 | 2 (0) | 1 | 1 | the same | identical |
| OpenESC-30x30 | 1 | 13 (12) | 18 | 18 | the same (165, 2198 mm) | wider copper |
| OpenESC-20x20 | 1 | 13 (12) | 39 | 36 | 115 to 116 vias, 1508 to 1515 mm | another route |
| rp2040-motor-controller | 13 | 14 (1) | 39 | 39 | the same | wider copper |
| Sisu_SSE-9 | 16 | 18 (2) | 2 | 2 | the same | wider copper |
| laptop-power | 4 | 5 (1) | 2 | 2 | the same | identical |

No board has a new strict finding on either side. OpenESC-20x20's route
differs (three unconnected items fewer); why was not looked into: the
attempts are written and judged with their widened copper, which may
have chosen another one. lumenpnp's new nets: the valve outputs 109 mm of track
with 23 mm under the least width (`Net-(D10-A)`, at 1 mm at most), the
drivers' sense nets (`Net-(U10-BRA)`: 40 mm, 21 mm under it), the pump's
output and the input FETs' source node. OpenESC-30x30's twelve motor
phases: 633 mm of track more on power paths, 151 mm of it under the
least width. Over the seven boards 31 % of the paths' track stays under
the least width (1915 of 6158 mm), as before the rule (30 %): what the
rule adds is widened as far as the earlier paths are, and the share that
stays narrow is the widening's (above).

## Not verified, not done

- The tiers through run.py and their strict pass rule (the designer's
  findings subtracted), the short tier, layouts from schematics: the
  nightly's. The rows here are the route's own verdict with every error
  counted.
- The power boards ran at 240 s of work, under the designer tier's 813 s:
  five of the seven are incomplete on both sides at that budget.
- The supply's class width is not carried along a path, and a path does
  not continue through a four-pad shunt, a relay's contact, a jumper, a
  0 Ω link or a bipolar transistor.
- A connector, battery or motor is told by its reference's letters, as
  the inductor, ferrite and fuse were.
- Miniboard routes two ways on main under load (above); not looked into.
- Windows: nothing here was run there.

# The second round: what feeds a path, thin remainders, the line (2026-12-10)

Branch `power-feed`. The trial of 2026-12-10
(`build/scratch/trial-1210/findings.md`, 5.1) released xESC2, a motor
driver, with its phases at 0.127 mm, and diyBMS's controller with its
relay contacts at 0.25 mm where the designer has 2.5 mm. With the rule
above the phases are power paths, but 5 to 22 mm of each stays at
0.127 mm in pieces of a few millimetres, the line that names a thin
power path asked for 10 mm of connected track and said nothing, and
`+VM`, the supply at the drains of the bridge, was a supply by its name
only.

Scripts and outputs: `build/scratch/power-feed/` (`scripts/table2.py`
over two census files, `scripts/direct.py`, `scripts/cmp.py`,
`scripts/widths.py`, `scripts/thin_where.py`, `scripts/links.py`;
`census9-before.jsonl`, `census9-after.jsonl`, `census-v7-after.jsonl`;
the runs `exp-*` and `p9-*`). The boards: the seven above, xESC2
(`trial-1210/upstream/ClemensElflein_xESC`) and diyBMS's controller
(`stuartpittaway_diyBMSv4/repo/ControllerCircuit`); the definitions are
the table's above.

## Recognition

| board | signal mm | designer power nets (wide, poured only) | recognised, main | branch | a supply by name or pin only, main | branch | nets marked, with track, main (of them designer power) | branch |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| bitaxe | 0.254 | 7 (4, 3) | 2 | 2 | 4 | 4 | 2 (2) | 2 (2) |
| lumenpnp | 0.25 | 55 (53, 2) | 48 | 48 | 0 | 0 | 49 (48) | 49 (48) |
| OpenESC-30x30 | 0.3 | 21 (7, 14) | 13 | 13 | 3 | 3 | 13 (13) | 13 (13) |
| OpenESC-20x20 | 0.2 | 21 (9, 12) | 13 | 13 | 2 | 2 | 13 (13) | 13 (13) |
| rp2040-motor-controller | 0.2 | 21 (19, 2) | 10 | 10 | 1 | 1 | 11 (10) | 11 (10) |
| Sisu_SSE-9 | 0.142 | 15 (13, 2) | 11 | 11 | 1 | 1 | 17 (11) | 17 (11) |
| laptop-power | 0.11 | 37 (35, 2) | 5 | 16 | 4 | 1 | 5 (5) | 16 (16) |
| xESC2 | 0.127 | 11 (4, 7) | 8 | 9 | 2 | 1 | 9 (8) | 10 (9) |
| diyBMS-controller | 0.25 | 19 (19, 0) | 4 | 10 | 1 | 1 | 5 (4) | 11 (10) |
| all nine | | 207 (163, 44) | 114 | 132 | 18 | 14 | 124 (114) | 142 (132) |
| the seven of the first round | | 177 (140, 37) | 102 | 113 | 15 | 12 | 110 (102) | 121 (113) |

Recall 114 of 207 on main, 132 on the branch (55 % to 64 %); precision
114 of 124 and 132 of 142. All 18 nets the round adds are designer power
nets. On the 109 designers' boards (`census-v7-after.jsonl` against the
first round's `census-v7.jsonl`; nets, no ground, with 3 mm of track or
more; wide is 1.5 times the signal width) the round marks 22 nets more:
13 by the series parts below (11 wide, 2 neither: a FET's drain on
silkscreen-pcb, a coin cell's plus on MotionCube) and 9 supplies that
feed a path (7 wide, 1 poured only, 1 neither: E-Fidget-Lite's `-BATT`).

What was added (`supply_widths.rs`, `SeriesParts`):

- **The supply a path starts from** (`feeds`, `feeds a power path`). A
  net is on a path where a source is upstream of it and the current goes
  on; every source upstream of such a net (not of a net that only sits at
  a sense resistor) carries that current. A supply by its name or pins
  becomes a net on a power path, with its pads' width as the others. A
  ground does not: of the eight grounds that feed a path on the nine
  boards the designers draw six at the signal width (and pour all
  eight); a ground stays a supply at twice the class's width. xESC2's
  `+VM`, the laptop board's `VBUS`, `VDD` and `VSYS`.
- **A sense resistor of four terminals** (a Kelvin shunt): a resistor of
  1 Ω or less with more than two pads on more than two nets passes the
  current between its largest pads when those are on two nets and the
  others are smaller. The laptop board's `Net-(Q4-D)` (2.5 mm),
  `Net-(Q2-D)` (3 mm), `Net-(Q8-D)`, `Net-(C21-Pad1)`.
- **A relay's contacts** (`K`, `RL`, `RLY`): the coil by the pads `A1`
  and `A2`, a pin name with `COIL`, or else the two nets of the relay
  that one diode joins; every other pad is a contact, the contacts pass
  current to each other, and a net at one is on a path with a
  connector's or power pin of its own and no signal pin (contacts with
  no supply on the board), or with a source upstream. A relay whose coil
  nothing tells is not read. diyBMS's six `Net-(J2-Pin_*)`,
  `Net-(J3-Pin_*)`, now up to 1.9 mm wide.
- **A cell of a battery** (`BT`, two pads on two nets) passes the pack's
  current: the laptop board's `C1` to `C4` between its four cells.
- **A resistor of 0 Ω and a two-pad jumper** (`JP`, `SJ`) are passed
  when a path is followed, count as a second series part on a net and
  never as the first, and a net behind one from a net on a path is on it
  where it has no signal pin or a series part of its own. A link from a
  supply to a strap alone stays nothing, as the first round found it
  must. None of the 18 nets the nine boards gain needs it (four cells,
  four at the shunts, four supplies, six contacts); the motor
  controller's `Net-(JP12-A)` and `Net-(JP7-B)` stay unmarked.

**Gate drives are not marked.** On the 109 boards 125 nets at a
transistor's gate have 3 mm of track or more and no other mark: the
designers draw 33 of them (26 %) at twice the signal width or more and
64 (51 %) at 1.5 times. That is under the 78 % of the first round's rule
and the 86 % of this one's, and a gate carries no load's current.

The 75 designer power nets of the nine boards that are still nothing:

| class | nets | examples |
| --- | ---: | --- |
| gate drives | 19 | as above |
| a supply by name or pin that feeds no path the rule follows | 14 | bitaxe's `5V` and `3V3`, the motor controller's `12V_switched`, diyBMS's `FUSED5V` |
| a pack's cell taps behind their resistors | 5 | the laptop board's `VC0` to `VC4`: a balancing current, drawn at 0.5 mm |
| shields | 2 | |
| an input in front of a series diode, a load that is no connector | 2 | as in the first round |
| connectors' links, LED and jumper nets, feedback and audio nets, the taps of a shunt | 33 | diyBMS's `Net-(J12-Pin_*)` (0.8 mm), the motor controller's `Net-(J10-Pin_*)` |

## Thin remainders

Where the thin track lies, main's expansion tier (`exp-main`, 46 boards
in route mode; `scripts/thin_where.py`): of 2647 mm of the power paths'
track under the least width, 1582 mm is within 1.5 mm of a pad of its
own net, 473 mm within 3 mm, and 592 mm (9 % of the paths' 6578 mm)
farther. On xESC2 and diyBMS a debug line per piece of a supply that
stayed thin named what the check found: other parts' pads (a connector's,
resistors', the FETs' own neighbours), other nets' tracks, another
widened piece; on xESC2 no piece was left untried, on diyBMS 113 of
352 mm were (narrow pads, corridors, spokes). Most of it is the first
millimetres out of a pin field, where the router lays the track at its
clearance from the next pad, not a long run through a channel.

Three things tried, the recognition above on every side
(`exp-r1`: 483 unconnected, 1034 open, 30 complete, 2691 of 6747 mm thin,
40 %):

| | KiCad's unconnected items | router's open terminals | complete | new strict findings | path track under the least width |
| --- | ---: | ---: | ---: | ---: | ---: |
| pieces of 1 mm (main's widening) | 483 | 1034 | 30 | 0 | 2691 of 6747 mm (40 %) |
| pieces of 0.25 mm (`exp-p025`) | 482 | 1034 | 30 | 0 | 2396 of 6748 mm (36 %) |
| to one side, every supply, pieces of 0.5 mm (`exp-x6-p05`) | 483 | 1035 | 30 | 0 | 31 %, the links counted |
| to one side, every supply, pieces of 1 mm (`exp-f1`) | 482 | 1034 | 30 | 0 | 2140 of 6849 mm (31 %) |
| **to one side, nets on a power path, pieces of 1 mm (`exp-f2`, kept)** | 482 | 1034 | 30 | 0 | 2137 of 6846 mm (31 %) |

- **Shorter pieces** find the room between two blockers that a piece of
  1 mm spans: 4 points for twice the widening's time (1.6 to 3.0 s over
  the tier), and with the step below at 0.5 mm one board had a
  connection more open (RS485M 1 to 2: another attempt won). Not kept.
- **To one side** (kept, `supply_widen.rs`, `shifts`): a piece that fails
  its least width is tried at that width moved sideways, so that it
  grows on one side only; docs/router.md, "Supply widths", has the
  geometry. For every supply it left 8 of 46 boards byte-identical, so
  it is for the nets on a power path: the boards without one are written
  as before.
- **A local re-route at the width** (rip the thin section and what blocks
  it, route again within the repair's budget) was not built. What it
  could reach is the track far from the net's own pads: after the step
  above 354 of 6846 mm (5 %) of the paths' track is thin and farther
  than 3 mm from a pad of its net (`exp-f2`); the rest of the thin track
  is in the pin fields, where a re-route at the width has the same pads
  beside it.

The nine power boards (`p9-main`, `p9-r1`, `p9-f2`; route mode, 240 s of
work, one thread; the trial's placements for bitaxe, lumenpnp, xESC2
(`xesc/c`) and diyBMS (`diybms/a`)):

| | nets on a power path with track | their track mm | under the least width | nets more than half under it | KiCad's unconnected items | complete |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| main | 159 | 6969 | 2187 mm (31 %) | 37 | 100 | 3 |
| the recognition | 177 | 7534 | 2528 mm (34 %) | 48 | 99 | 3 |
| and to one side | 177 | 7716 | 1576 mm (20 %) | 24 | 101 | 3 |

OpenESC-20x20 differs from run to run on main alone (38 and 36
unconnected items in two runs of main's binary; the first round had 39
and 36 on its two sides): its supply list and its ladder's attempts are
the same on every side and what follows the ladder ends differently. The other eight boards
have the same counts on all three sides.

## The line

What main said of xESC2 (`p9-main/trial-xesc-c`, complete, 0
unconnected): nothing. `power_widths_action` named a net on a power path
with 10 mm of connected track at the class's width or narrower; the
phases have 5, 22 and 8 mm under the least width in runs of 2 to 6 mm,
and `+VM` (29 of 165 mm) was no power path. The summary line named `+VM`
as the net with the most left narrower and was ranked for review.

Now (`class_view/wide_tracks.rs`): every net on a power path with 1 mm or
more of track under its least supply width counts; one line per board
names the four with the most, each with the length under the width of
its track's length, the narrowest width and where the longest run is
(the layer, the place, the net's nearest pad), counts the rest, and
gives the `net_classes` entry. `supply_widths` in verdict.json has every
net with `necked_mm`, `narrow_run_mm`, `narrow_run_width_mm` and the new
`narrow_run_at`. It is no gate: the board stays `complete`.
`fab-kicad-board` works out the same line from the board it is given
(the project's rules and the board's parts give the nets) and shows it
as its first next action, `fab-manifest.json` has it as
`thin_power_paths`. On the board the trial released
(`trial-1210/work/xesc/c/out/result`, routed by the trial's binary) the
release now starts with `9 nets on a power path have track thinner than
their least supply width: PHASE_V_RAW 68.8 of 68.8 mm under 0.25 mm
(narrowest 0.127 mm, the longest run 68.8 mm on In1.Cu at (141.5, 90.4)
near R25:1); ...` (`fab-xesc-c-old/verdict.json`).

xESC2 routed by the branch (`p9-f2/trial-xesc-c`):

| net | widest step mm | track mm | under 0.25 mm on main, mm | on the branch | longest run at 0.127 mm, mm | near |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `+VM` (no power path on main) | 1.15 | 166.5 | 28.7 | 17.4 | 6.5 | C16:1 |
| `PHASE_U_RAW` | 0.8 | 40.1 | 5.5 | 1.6 | 0.9 | R23:1 |
| `PHASE_V_RAW` | 0.8 | 63.5 | 21.7 | 7.2 | 2.0 | U1:42 |
| `PHASE_W_RAW` | 0.8 | 46.2 | 7.6 | 2.5 | 1.8 | R27:1 |
| `Net-(J6-Pin_1)` | 1.7 | 56.8 | 18.4 | 6.4 | 3.8 | R4:1 |
| `Net-(J7-Pin_1)` | 1.7 | 30.8 | 1.9 | 0.0 | | |
| `Net-(J8-Pin_1)` | 1.7 | 17.9 | 0.0 | 0.0 | | |
| `+VG` | 0.55 | 34.0 | 13.7 | 9.0 | 6.2 | U1:29 |
| `+3V3` | 0.55 | 36.2 | 8.8 | 5.3 | 1.7 | C42:1 |
| `Net-(U3-SW)` | 0.6 | 5.6 | 0.0 | 0.0 | | |

The board is complete with 0 unconnected items on both sides (123 vias).
Its verdict's first `next:` line, and word for word the first of
`fab-kicad-board` on that result (`fab-xesc-f2/verdict.json`, exit 0,
released):

```
next: 7 nets on a power path have track thinner than their least supply width: +VM 17.4 of 166.5 mm under 0.25 mm (narrowest 0.127 mm, the longest run 6.5 mm on B.Cu at (138.7, 89.4) near C16:1); +VG 9 of 34 mm under 0.25 mm (narrowest 0.127 mm, the longest run 6.2 mm on F.Cu at (148.2, 90.1) near U1:29); PHASE_V_RAW 7.2 of 63.5 mm under 0.25 mm (narrowest 0.127 mm, the longest run 2 mm on B.Cu at (144.1, 83.7) near U1:42); Net-(J6-Pin_1) 6.4 of 56.8 mm under 0.25 mm (narrowest 0.127 mm, the longest run 3.8 mm on F.Cu at (134.4, 83.9) near R4:1); and 3 more. ...
```

diyBMS on the trial's placement (`p9-f2/trial-diybms-a`, complete): the
six relay contact nets are widened up to 1.9 mm; five have no track
under 0.5 mm, `Net-(J2-Pin_2)` keeps 7.6 of 21.6 mm at 0.25 mm on B.Cu
near J2:2 and is named in the line.

## Not verified, not done (second round)

- The tiers through run.py, the short tier, layouts from schematics and
  the fingerprints of `build/github-layout-v16`: the nightly's. The rows
  are `scripts/direct.py`'s (the prepared inputs routed directly,
  `PCB_MAKER_LEDGER_SHORT=1`, a cold cache per run, one thread, the
  route's own verdict with KiCad's check).
- The designers' current is not known: "thin" is under twice the class's
  width, the least supply width, not under what the load needs. xESC2's
  `+VM` keeps 17 mm at 0.127 mm; the line says so and the board is
  released all the same.
- A local re-route at the width was not built (above).
- The widest step is still a net's median pad; a supply's class width is
  not carried along a path.
- A ground on the return of a path stays a supply (twice the class's
  width). Bipolar transistors, relays whose coil nothing tells, jumpers
  of three pads and gate drives are not read.
- One-sided growth is tried at the least width only, in pieces of 1 mm.
- OpenESC-20x20 does not repeat from run to run (above); its one item
  more is within that. Wonkle (two nets on a power path) has 358
  unconnected items for main's 359 and ends `incomplete` where main's
  run was `cut`: one item on one board, no evidence either way.
- Windows: nothing here was run there.
