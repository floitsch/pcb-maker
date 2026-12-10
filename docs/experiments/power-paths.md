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
