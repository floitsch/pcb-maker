# Supplies on planes (2026-12-04)

Branch `supply-planes`. The question: on a board with inner layers, do
supplies connect the way designers connect them (each pad a short stub and
a via to a plane, planes for the rails that need them), and if not, why.

Scripts: `experiments/supply-planes/` (`census.py`, `summary.py`,
`plan_census.py`, `strip_zones.py`, `queue_judge.sh`). Outputs:
`build/scratch/supply-planes/`.

## Summary

- Designers pour more than one supply inside on 20 of 55 boards with four
  layers or more; the poured nets are supplies by the tool's own
  recognition in 89 of 102 cases, 33 of them only by a power-input pin
  (no rail's name). The automatic planes knew names only and one supply.
- Where the board has its pours (the designer tier keeps the designer's
  zones), our supply pads still reach them differently: a via within 1 mm
  of 37 % of the supply pads of poured nets against the designers' 68 %
  (ground 28 % against 57 %), 4.2 mm of surface supply track a pad against
  1.5 (ground 3.4 against 1.1).
- The cause found on cynthion: a signal via through another net's pour
  paid `plane_cut_cost` once per pour pierced (nine times `via_cost`
  through two planes). The connect rungs then lost their probes to
  `pours=tracks` (186, 159 and 182 unfinished nets against 88), and
  `pours=tracks` routes the supplies as surface chains. Of the 51
  designer-tier boards with four layers or more on the night of
  2026-12-04, 18 kept a `pours=tracks` attempt.
- Changed: the automatic planes tell supplies as the supply widths do
  (name or power-input pin) and give further supplies of eight pads a
  region of the supply layer where their pads lie apart.
- Changed on 2026-12-08: a via through an inner pour pays no cut. The
  night of 2026-12-10 lost six strict passes of the designer tier to it
  ("The fourth round"). The branch `designer-regress` holds the revert; it
  is not merged (the coordinator's decision at the end of that round).
- Tried on 2026-12-10 and not kept ("The fifth round"): three prices for a
  via among pins that do not depend on planes. Each keeps MokyaLora's vias
  out of the field and completes it; none keeps the expansion tier's
  completions. The nearest, a price on the short links a via would cut,
  completes three of the six lost boards, leaves the expansion tier at 513
  unconnected with one strict pass fewer, and leaves hdmi-mipi-bridge one
  link short.
- Tried and removed: regions on a layer of their own on six layers.

## Census

`census.py --corpus` reads the 109 designer boards
(`benchmarks/real/external/github`), the four trial boards' upstream files
and the night's results (`build/nightly/2026-12-04/sweep`, `designer`);
`summary.py` prints the tables below. A supply is told as
`supply_widths::supply` tells one (a ground by `quality::ground`, else
`quality::rail_name` or a pad of pin type `power_in`), with three pads or
more; the census script repeats that rule in Python. A zone counts as a
pour from a tenth of the board's box (the router's `POUR_SHARE`), as a
piece of a split layer from 2 %. "Via within 1 mm" is the distance from the
pad's rectangle to the nearest via of its net; through-hole pads are left
out. The designer tier keeps the designers' zones, so the reach tables
compare routing on the same pours; "not a supply" in the rank table are
nets like `AUX_VBUS_IN`, `MCU_V` or motor phases that neither a name nor a
pin marks.

Designer boards with four copper layers or more: 55 (of 113 designer boards read; 4 trial boards among them)

### Inner-layer pours of the designers

| | boards |
| --- | ---: |
| any inner pour | 52 |
| a ground pour on an inner layer | 49 |
| a non-ground pour (a tenth of the board) on an inner layer | 38 |
| no inner pour at all | 3 |
| an inner layer split among two non-ground nets or more (pieces of 2 % of the board or more) | 20 |

Non-ground nets poured on inner layers per board (pieces of 2 % or more):

| nets | 0 | 1 | 2 | 3 | 4 or more |
| --- | ---: | ---: | ---: | ---: | ---: |
| boards | 16 | 19 | 5 | 5 | 10 |

The poured non-ground nets by how the tool tells a supply, and their rank by pads among the board's supplies:

| kind | nets | pads (median) | pads (min) |
| --- | ---: | ---: | ---: |
| name+pin | 50 | 45.00 | 6 |
| name | 6 | 14.50 | 5 |
| pin | 33 | 19.00 | 7 |
| signal | 13 | 22.00 | 8 |

| rank by pads | 1 | 2 | 3 | 4 or lower | not a supply |
| --- | ---: | ---: | ---: | ---: | ---: |
| poured nets | 37 | 19 | 8 | 25 | 13 |

Boards that pour a non-ground net inside but not their supply of the most pads: 2

Boards with two non-ground nets or more inside:

| board | layers | ground layers | non-ground nets poured inside | split layer | supplies by pads |
| --- | ---: | ---: | --- | --- | --- |
| 0xCB-dev__0xCB-1337__pcb | 4 | 0 | +1V1, +3V3, /RGB_PWR | yes | /RGB_PWR, +3V3, +5V |
| 0xCB-dev__0xCB-1337__pcb-panel | 4 | 0 | Board_0-+3V3, Board_0-/RGB_PWR, Board_1-+3V3, Board_1-/RGB_PWR, Board_2-+3V3, Board_2-/RGB_PWR, Board_3-+3V3, Board_3-/RGB_PWR | yes | Board_3-/RGB_PWR, Board_2-/RGB_PWR, Board_1-/RGB_PWR |
| ISSUIUC__ISS-PCB__BAGEL-MK1 | 4 | 0 | /Switch 1/Reg_V, /Switch 2/Reg_V, /Switch 3/Reg_V, /Switch 4/Reg_V, /Switch 5/Reg_V, /Switch 6/Reg_V, MCU_V | yes | MCU_V, /Switch 6/Reg_V, /Switch 5/Reg_V |
| ISSUIUC__ISS-PCB__BAGEL-MK1.1-Avocado | 4 | 1 | /Switch 1/Reg_V, /Switch 2/Reg_V, /Switch 3/Reg_V, /Switch 4/Reg_V, /Switch 5/Reg_V, /Switch 6/Reg_V, MCU_V | yes | MCU_V, /Switch 6/Reg_V, /Switch 5/Reg_V |
| ISSUIUC__ISS-PCB__MIDAS-MK2 | 4 | 1 | +3V3, +3V3_ISO | yes | +3V3, +3V3_ISO, Net-(D302-A) |
| ISSUIUC__ISS-PCB__MIDAS-MK2.1__MIDAS-MK2.1-revA | 4 | 1 | +3V3, +3V3_ISO | yes | +3V3, +3V3_ISO, Net-(D302-A) |
| OpenDrone-hw__OpenESC-30x30__4in1-panel | 6 | 4 | +3V3, /CSA+, /ESC1/MotorA, /ESC2/MotorA, /ESC2/MotorC, /ESC3/MotorA, /ESC3/MotorC, /ESC4/MotorA | yes | +BATT, +3V3, +10V |
| OpenDrone-hw__OpenFC-Lite__OpenFC | 6 | 3 | +1.1V, +3.3V, +5V | yes | +3.3V, +5V, +4v5 |
| antmicro__jetson-nano-baseboard__jetson-nano-baseboard | 8 | 2 | 3V3_SYS, 5V0_SYS, VIN | yes | 5V0_SYS, 3V3_SYS, 1V8_SYS |
| byrantech__laptop__motherboard | 6 | 2 | +3.3V, +3.3V_PCIE, +5V, VDD | yes | +5V, VDD, +3.3V_PCIE |
| greatscottgadgets__hackrf__hackrf-one | 4 | 1 | VAA, VCC | yes | VCC, VAA, /mcu/usb/power/VIN |
| hackclub__OnBoard__koeg-board-pcb | 4 | 1 | /left/VSW, /left/leds/LED_PWR, /right/VSW, /right/leds/LED_PWR | yes | /right/leds/LED_PWR, /left/leds/LED_PWR, /right/V_SYS |
| ohdsp__DSP-ADAU1452__DSP-ADAU1452 | 4 | 2 | /ADAU1452/DVDD, /ADAU1452/IOVDD, Net-(C402-Pad1), VAA | yes | /ADAU1452/DVDD, VCC, VDD |
| oro-os__link__link | 8 | 5 | +12V, +3V3, +5V, /External Ethernet/3V3A, /System Ethernet/3V3A | yes | +3V3, /System Ethernet/3V3A, /External Ethernet/3V3A |
| tengigabytes__MokyaLora__MokyaLora | 6 | 3 | /Display/LED_SOURCE, VCC_1V8, VCC_3V3, VUSB | yes | VCC_1V8, VCC_3V3, VSYS |
| trial cynthion | 6 | 3 | +1V1, +2V5, +3V3, +5V, AUX_VBUS_IN, CONTROL_VBUS_IN, VCCRAM | yes | +3V3, VCCRAM, +1V1 |
| trial eis | 4 | 1 | /PWR1V2, /PWR3V3, /PWR5V0 | yes | /PWR3V3, /PWR1V2, /PWR5V0 |
| trial hdmi-mipi-bridge | 4 | 1 | +3V3, +5V | yes | +3V3, +5V, Net-(Y2-EN) |
| trial pico-ice | 4 | 1 | +3V3, VBUS | yes | +3V3, VBUS, /VIO_BANK_2 |
| vd-rd__sbc_allwinner_a13__module | 4 | 1 | +1V5, +3V3, IPS | yes | +1V5, +3V3, IPS |

### How supply pads reach copper (SMD pads of supply nets; distance from the pad's rectangle to the nearest via of its net)

All supply nets, the 50 boards of four layers or more that all three have:

| boards | nets | boards | SMD pads | via in pad | via within 1 mm | within 2 mm | pads of parts with 40 pads or more: via within 1 mm | vias per pad | surface track mm per pad | inner track mm per pad | per board median: via within 1 mm | vias per pad | surface mm per pad |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| designers | ground | 50 | 8669 | 7 % | 54 % | 72 % | 46 % | 1.51 | 1.03 | 0.15 | 0.58 | 1.19 | 0.68 |
| designers | supply | 50 | 6781 | 6 % | 46 % | 60 % | 47 % | 0.56 | 3.68 | 1.16 | 0.47 | 0.52 | 2.76 |
| ours, layout sweep | ground | 50 | 8669 | 1 % | 32 % | 44 % | 23 % | 0.32 | 2.91 | 0.47 | 0.38 | 0.33 | 2.36 |
| ours, layout sweep | supply | 50 | 6781 | 0 % | 30 % | 42 % | 32 % | 0.43 | 6.16 | 1.79 | 0.29 | 0.44 | 5.67 |
| ours, designer tier (their placement) | ground | 50 | 8669 | 1 % | 26 % | 34 % | 12 % | 0.21 | 3.49 | 0.33 | 0.16 | 0.14 | 3.29 |
| ours, designer tier (their placement) | supply | 50 | 6781 | 0 % | 28 % | 41 % | 30 % | 0.29 | 5.43 | 1.10 | 0.26 | 0.29 | 4.44 |

Only the nets the board pours on an inner layer:

| boards | nets | boards | SMD pads | via in pad | via within 1 mm | within 2 mm | pads of parts with 40 pads or more: via within 1 mm | vias per pad | surface track mm per pad | inner track mm per pad | per board median: via within 1 mm | vias per pad | surface mm per pad |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| designers | ground | 44 | 7484 | 7 % | 57 % | 76 % | 48 % | 1.53 | 1.12 | 0.16 | 0.58 | 1.21 | 0.91 |
| designers | supply | 34 | 2933 | 9 % | 68 % | 86 % | 63 % | 0.69 | 1.51 | 0.54 | 0.71 | 0.62 | 1.48 |
| ours, layout sweep | ground | 45 | 7565 | 1 % | 35 % | 46 % | 24 % | 0.35 | 2.79 | 0.47 | 0.39 | 0.39 | 2.28 |
| ours, layout sweep | supply | 33 | 2767 | 0 % | 41 % | 55 % | 42 % | 0.51 | 4.48 | 1.80 | 0.52 | 0.58 | 4.25 |
| ours, designer tier (their placement) | ground | 45 | 7565 | 1 % | 28 % | 36 % | 13 % | 0.23 | 3.41 | 0.36 | 0.16 | 0.14 | 3.22 |
| ours, designer tier (their placement) | supply | 33 | 2767 | 0 % | 37 % | 52 % | 38 % | 0.34 | 4.23 | 1.13 | 0.35 | 0.33 | 3.39 |

Only the nets the designer pours inside and we do not (same boards, our results):

| boards | nets | boards | SMD pads | via in pad | via within 1 mm | within 2 mm | pads of parts with 40 pads or more: via within 1 mm | vias per pad | surface track mm per pad | inner track mm per pad | per board median: via within 1 mm | vias per pad | surface mm per pad |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| designers | ground | 1 | 2 | 0 % | 0 % | 0 % | - | 0.00 | 6.85 | 0.00 | 0.00 | 0.00 | 6.85 |
| designers | supply | 7 | 181 | 16 % | 49 % | 66 % | 31 % | 0.51 | 1.70 | 0.46 | 0.58 | 0.55 | 1.30 |
| ours, layout sweep | ground | 1 | 2 | 0 % | 0 % | 0 % | - | 0.00 | 20.70 | 0.00 | 0.00 | 0.00 | 20.70 |
| ours, layout sweep | supply | 7 | 181 | 0 % | 20 % | 34 % | 17 % | 0.27 | 6.69 | 1.27 | 0.22 | 0.33 | 5.55 |
| ours, designer tier | ground | 1 | 2 | 0 % | 0 % | 0 % | - | 0.00 | 14.60 | 0.00 | 0.00 | 0.00 | 14.60 |
| ours, designer tier | supply | 7 | 181 | 0 % | 19 % | 32 % | 19 % | 0.20 | 3.88 | 0.73 | 0.19 | 0.22 | 3.36 |

### The trial boards (designer's board)

| boards | nets | boards | SMD pads | via in pad | via within 1 mm | within 2 mm | pads of parts with 40 pads or more: via within 1 mm | vias per pad | surface track mm per pad | inner track mm per pad | per board median: via within 1 mm | vias per pad | surface mm per pad |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| trial pico-ice | ground | 1 | 71 | 1 % | 63 % | 85 % | 33 % | 0.52 | 0.49 | 0.00 | 0.63 | 0.52 | 0.49 |
| trial pico-ice | supply | 1 | 76 | 0 % | 61 % | 74 % | 68 % | 0.50 | 1.70 | 1.50 | 0.61 | 0.50 | 1.70 |
| trial hdmi-mipi-bridge | ground | 1 | 114 | 0 % | 96 % | 100 % | 100 % | 1.50 | 0.89 | 0.00 | 0.96 | 1.50 | 0.89 |
| trial hdmi-mipi-bridge | supply | 1 | 134 | 0 % | 75 % | 81 % | 93 % | 0.62 | 1.38 | 0.80 | 0.75 | 0.62 | 1.38 |
| trial eis | ground | 1 | 85 | 0 % | 76 % | 88 % | 71 % | 0.71 | 1.18 | 0.00 | 0.76 | 0.71 | 1.18 |
| trial eis | supply | 1 | 121 | 0 % | 50 % | 69 % | 57 % | 0.56 | 2.02 | 1.01 | 0.50 | 0.56 | 2.02 |
| trial cynthion | ground | 1 | 219 | 4 % | 85 % | 95 % | 96 % | 0.96 | 0.89 | 0.00 | 0.85 | 0.96 | 0.89 |
| trial cynthion | supply | 1 | 243 | 0 % | 69 % | 89 % | 79 % | 0.56 | 1.28 | 0.15 | 0.69 | 0.56 | 1.28 |

### Our pours on the same boards (the night's designer tier)

| | count |
| --- | ---: |
| designer pours a non-ground net inside | 34 |
| we pour a non-ground net inside | 34 |
| designer pours non-ground nets inside that we do not | 8 |
| non-ground nets the designer pours inside | 80 |
| of them poured by us | 67 |

Pads of the further supplies (not the board's supply of the most pads) on
the designers' boards that pour a supply inside, poured against not:

| pads | poured inside | not |
| --- | ---: | ---: |
| 3 to 4 | 0 | 127 |
| 5 to 7 | 3 | 80 |
| 8 to 15 | 22 | 46 |
| 16 to 31 | 19 | 21 |
| 32 or more | 8 | 2 |

The supply of the most pads is poured on 37 of 39 such boards. The
threshold for a region (`SPLIT_PADS`, 8) is where the share leaves the
noise: 4 % below it, 32 % from 8 to 15 pads.

On the night's tiers the automatic planes fire on one board
(hackclub krishveercard, `GND on In1.Cu; +5V on In2.Cu`); every other board
of four layers or more has a zone and keeps it. `plan_census.py` over the
designer, expansion and sweep tiers: that board's plan is unchanged, so no
benchmark board changes its plan. The plan matters for boards from a
schematic (the trials).

## Why the connect rungs lost

cynthion, the designer's placement, copper stripped
(`build/scratch/two-sided/route/designer-stripped.kicad_pcb`), six layers,
automatic planes GND on In1 and +3V3 on In4. Probes of 18.8 s of search
work each, then a ladder of 150 s (`build/scratch/supply-planes/exp/`):

| Run | Probe: connect (exclusive) | connect | connect (plane stubs) | tracks | Kept | KiCad unconnected | Supply track on F and B mm | Supply vias | Supply pads with a via within 1 mm |
| --- | ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: | ---: |
| main (`a-default`) | 159 | 186 | 182 | 88 | tracks | 33 | 1245 | 81 | 30 % |
| main, `plane_cut_cost` 1 (`b-cut1`) | 93 | 66 | 125 | 88 | connect | 28 | 736 | 165 | 55 % |
| vias free of the cut (`c-viafree`) | 87 | 78 | 107 | 88 | connect | 32 | 686 | 167 | 55 % |
| the same, further supplies' regions on In3 (`d-v2`) | 90 | 94 | 129 | 88 | tracks | 33 | as main | as main | as main |
| the designer | | | | | | 0 | 506 | 347 | 77 % |

(Main at the full budget, `build/scratch/dense-route/route/main`: 21
unconnected, 1328 mm, 77 supply vias, 32 %.)

A probe counts the nets unfinished after equal work. With planes on In1
and In4 every through via of a signal pierces both, and the search priced
it `via_cost` times `plane_cut_cost` squared: 72 steps instead of 8. The
signals stayed on the layer they started on, the negotiation was slow, and
the probes handed the ladder to `pours=tracks`, which has no planes to
price and routes GND and +3V3 as chains of surface track. With the price
at 1, or with only the vias freed, the connect rung leads its probe and
the kept attempt has the supplies on the planes: about half the surface
supply track and twice the supply vias. A via's hole in a plane is a point,
not a cut: KiCad's fill closes around it, and where a row of vias does
perforate a pour, the pour analysis, the islands' reroute and the stitching
see it as before. Tracks on another net's pour pay `plane_cut_cost` as
before.

The 150 s ladders are single runs of a short budget; the difference of 28,
32 and 33 unconnected is not a result. The judge below is.

The plane-stubs rung (every pour pad's stub and via fixed before the
signals, `fix_plane_stubs`) exists and was not changed: it trails the plain
connect rung in these probes (107 against 78), and the ladder runs it only
when the connect attempt leaves pour pads open.

## What changed

1. **A via through an inner pour does not pay the plane cut**
   (`pcb-router/src/router/search/expand.rs`, both via prices, `via_cut`).
   No setting. Until 2026-12-08 the branch freed the via on every layer;
   the outer layers' pours are priced again ("The second round").
   On 2026-12-10 the branch `designer-regress` put the product over all
   pierced pours back ("The fourth round"); that revert is not merged.
2. **One recognition of a supply** (`pour_plan.rs` `planned_pours`):
   `supply_widths::supply`, a rail's name or a power-input pin, three pads.
   machdyne/eis (`/PWR3V3`, `/PWR1V2`) now plans `GND on In1.Cu; /PWR3V3 on
   In2.Cu; /PWR1V2 on In2.Cu (a region around 6 pads)`; before, `GND on
   In1.Cu` alone.
3. **Regions for further supplies** (`split_region`): a supply of eight
   pads or more after the plane's gets a pad region (the existing
   `add_pours` region form, box of the pads' centres plus 1 mm) on the
   plane's layer when the box of all its pads, else of its largest cluster
   (pads within 4 mm, four at least), holds no pad of the plane's supply or
   of an earlier region's, meets no earlier region and covers at most a
   third of the board. Generated region zones are written with priority 1
   (they were of priority 0 and KiCad ordered them against a whole-board
   zone by uuid). The pour model had this already: several zones a layer,
   the higher priority cut out of the lower (`lower/planes.rs`); nothing in
   it changed. On cynthion the plan is `GND on In1.Cu; +3V3 on In4.Cu; +5V
   on In4.Cu (a region around 6 pads)`: +1V1 and VCCRAM have +3V3 pads in
   their boxes and stay tracks. A designer's hand-drawn split (cynthion's
   In3 among five supplies) is beyond a box per rail.

`add_pours` and `automatic_planes: false` are the overrides, as before.

## Tried and removed

- **Regions on a layer of their own** (six layers: the inner layer before
  the plane's, separable only against one another). cynthion planned VCCRAM
  (27 pads) and +5V on In3; the connect probe went from 78 to 94 unfinished
  nets, behind tracks (88), and the ladder kept `pours=tracks` (`d-v2`).
  The regions take a signal layer's room under the array. Removed.

## Judge

Queued: `experiments/supply-planes/queue_judge.sh <main> <changed> 0.542`,
tables in `build/scratch/supply-planes/judge.md` (rewritten after every
stage; `judge.done` at the end):

1. Route mode, 6 threads, defaults: cynthion (designer's placement,
   stripped), eis and hdmi-mipi-bridge from the stored placements
   (`build/scratch/pair-links/trials/eis-br-s1/placed`, `hdmi-br-s1/placed`)
   with their copper zones removed by `strip_zones.py` so that each binary
   plans its own planes. Columns: planes, kept attempt, unconnected, new
   findings, supply track on F and B, supply vias, pads with a via near.
2. Fingerprints tier at the nightly's settings. The fingerprints change
   wherever a via crosses another net's pour (the golden file of the f1
   fixture changed for that reason and was rewritten).
3. Expansion tier, 6 x 1.
4. Designer tier, 6 x 1, `--quality`, scale 0.542, on the tasks of
   `build/scratch/supply-planes/designer-tasks.txt`: no board's plan
   changes, so the list is the tier's 51 boards of four copper layers or
   more, where the inner pours are and the via price can move the rung.

Rule: cynthion not more open with clearly less supply track on F and B;
eis and hdmi not worse; expansion and fingerprints pooled not worse
(unconnected, strict, new errors); the designer-tier boards pooled not
worse.

## The first judge (2026-12-04)

`build/scratch/supply-planes/judge.md`, main fc398b75 against the via free
on every layer: hdmi-mipi-bridge 2 -> 0 unconnected, eis complete on both
with two supply pours, cynthion the same board on both sides; the expansion
tier 569 -> 515 unconnected but 27 -> 25 passes (28 -> 26 strict); the 51
designer boards 231 -> 237 unconnected, 34 -> 32 strict. Not merged.

## The second round (2026-12-08)

Scripts and outputs: `build/scratch/supply-planes-2/` (`diag.py`,
`vias.py`, `screen.sh`, `screen2.sh`, `screen.md`, `screen2.md`,
`causes-*/causes.md` from `scripts/nightly-causes.py --run`).

### Why boards got worse with the via free everywhere

The eleven boards that got worse in the first judge (six of the expansion
tier, five of the designer tier), from the stored runs: the kept attempt,
its vias and the router's open terminals with their reasons (`diag.py`),
the vias of poured nets and of signals (`vias.py`), and the census of open
causes on both sides.

| Cause | Boards | Which |
| --- | ---: | --- |
| The kept attempt went from `pours=tracks` to a connect rung (its probe now leads), with half as many vias again; signal pads at dense parts end without a path (`no_path_hard:board`) | 3 | ZSWatch (164 -> 271 vias, 3 -> 6 open), rpi_cm5_dronecarrier (157 -> 271, 1 -> 15), vaio_re (364 -> 463, 3 -> 9) |
| The same kind of attempt with more vias; one or two signal pins of a dense part without a path | 5 | musicbrain-busboard (241 -> 254 vias), facade60 (first attempt 113 vias, 2 open), koeg-board (288 -> 318), poly_corne_split42_right (798 -> 866), MokyaLora (the connect attempt 224 -> 280 vias and 2 open, then `pours=tracks` kept with 1) |
| No cause in the change: the work deadline or the order of the rungs | 2 | Wonkle (361 -> 372 skipped at the deadline), 4in1-mini (`pours=tracks` kept on both sides, 36 -> 37) |
| A pour pad off its pour's main piece that the pour model counted joined (the router complete, KiCad one item) | 1 | CleverHand (C2.2 on GND, the F.Cu ground pour in five pieces); also one of vaio_re's nine items |
| Starved thermals | 0 | |

So the pours were not perforated into islands (one item on each of two
boards); the open items are signals (`open:no_path_hard:board` is the
census cause of nearly all the new items). Free vias are more vias,
of signals as of supplies, and on a board whose pours lie on the layers
the signals route on (the expansion tier's two-layer boards) every one of
them takes a channel of the other signal layer. Through an inner plane
it takes nothing.

### Screening (expansion tier, hdmi in route mode; a temporary environment switch, removed)

| A via through other nets' pours pays | Expansion unconnected (main 569) | Passes / strict (main 27 / 28) | hdmi unconnected |
| --- | ---: | --- | ---: |
| nothing (the branch until now) | 515 | 25 / 26 | 0 |
| nothing for a search to the net's own plane, the product otherwise | 574 | 28 / 29 | 2 (`pours=tracks` kept) |
| the largest layer's cut instead of the product | 542 | 27 / 28 | 1 |
| the same, nothing for a search to the net's own plane | 518 | 27 / 28 | 1 |
| **the cut of the outer layers' pours only** | **506** | **28 / 29** | **0** |

The last rule on the eight designer boards that moved in the first judge,
against the night of 2026-12-08: unconnected 84 -> 75, passes 1 -> 2,
strict 3 -> 3 (poly_corne_split42_right 4 -> 0 and a pass, the a13 module
3 -> 0, MokyaLora and vaio_re as on main, koeg-board 0 -> 2 and its strict
pass lost again, 4in1-mini 36 -> 37). The rule is the one kept (`via_cut`).
Still open under it: CleverHand's pad (a pour-model miss, independent of the
price, not fixed here), rpi_cm5_dronecarrier (1 -> 16, worse under every
variant but main's price), koeg-board.

### The second judge

`experiments/supply-planes/queue_judge2.sh` (started by
`build/scratch/supply-planes-2/start_judge.sh`), tables in
`build/scratch/supply-planes-2/judge/judge.md`: main (the night of
2026-12-08's binary; its tier logs are the night's own, the expansion tier
rerun with that binary gave the same 46 boards) against `mine` (this
branch) and `plan` (`supply-plan-only`: changes 2 and 3 without the via
price), the stages and settings of the first judge, scale 0.558.

### The second judge's result (2026-12-09)

`build/scratch/supply-planes-2/judge/judge.md`. `mine`: expansion 569 -> 506,
passes 27 -> 28, strict 28 -> 29; hdmi 2 -> 0; cynthion 1 -> 1; but the 51
designer boards 227 -> 231 unconnected, passes 32 -> 29, strict 34 -> 30
(lost: BAGEL-MK1.1-Avocado, DSP-ADAU1452, koeg-board, poly_kybd_split72_left
and _right, each one or two short; gained: poly_corne_split42_right).
`plan` equals main on both tiers; in route mode cynthion goes 1 -> 2 with it
(`pours=tracks` kept, supply track on F and B 781 -> 1452 mm), so the plan
changes alone are no win either. Neither merged.

## The third round (2026-12-09): the lost passes are not stable on main

From the stored runs (`build/scratch/supply-planes-3/diag.py`), the five
lost boards:

| Board | Main kept | Mine kept | What differs |
| --- | --- | --- | --- |
| BAGEL-MK1.1-Avocado | the tracks rung's seed round (2 seeds), 0 open | tracks at pitch 0.075, 2 router-open (1 item) | the first attempt is the same on both (`pours=tracks`, 8 open, 274 vias); the seed round ran one seed on mine and ended at 2 |
| DSP-ADAU1452 | the narrow-signal step, 2 router-open, 0 items | the narrow-signal step, 4 (1 item) | the same rungs in the same order; mine's rungs end better (8, 14, 13 open against 23, 26, 22), the last step worse |
| koeg-board | connect at pitch 0.075 (third attempt), 0 | a seed round of the plane-stubs rung, 4 (2 items) | the probe led with plane stubs instead of plain connect; the pitch rung was never run |
| poly_kybd_split72_left | the probed rung, connect (exclusive planes), 0 | the probed rung, connect (plane stubs), 4 (2 items) | another connect rung led the probe |
| poly_kybd_split72_right | the probed rung, connect (plane stubs), 2 router-open, 0 items | the narrow-signal step, 4 (2 items) | another connect rung led the probe (plain connect, 12 open) |

The first judge's main cause (a `pours=tracks` attempt replaced by a connect
rung with far more vias) holds for none of the five: the vias are 254
against 256, 104 against 76, 318 against 288, 787 against 798, 687 against
747. On three boards a different connect rung leads a near-tied probe; on
two the same rungs end one pin apart. All open items are single signal
pins of a dense part (`no_path_hard:board`).

A null perturbation on main's own binary (`noise.sh`, `noise.md`:
`tuning.bend_cost` 0.1001 and 0.0999 instead of 0.1) on the same boards:

| Board | Main | bend 0.1001 | bend 0.0999 |
| --- | ---: | ---: | ---: |
| BAGEL-MK1.1-Avocado | 0 | 2 | 1 |
| DSP-ADAU1452 | 0 | 0 | 0 |
| koeg-board | 0 | 2 | 0 |
| poly_kybd_split72_left | 0 | 1 | 2 |
| poly_kybd_split72_right | 0 | 4 | 0 |
| poly_corne_split42_right | 4 | 1 | 1 |

Six of the ten perturbed runs of the five boards lose main's own strict
pass. A tenth of a percent of the bend cost moves these boards as far as
the via price did, so no rule on the price or on the ladder's order follows
from them: neither direction (a rule in the ladder for near-tied probes; the
free via for a supply's own search only, which in the screening kept hdmi
at 2 open because its connect rungs need the signals' vias through the two
planes) has a cause to stand on. What can be judged is the pooled count.

**The pooled judge** (`experiments/supply-planes/queue_pooled.sh`, tables in
`build/scratch/supply-planes-3/judge/judge.md`): main and the change each
under the same two perturbations, expansion tier and the 51 designer boards,
pooled with the second judge's unperturbed runs (three runs a side).

## The fourth round (2026-12-10): the night's six strict passes

Branch `designer-regress`. Scripts: `experiments/designer-regress/`
(`six.sh`, `queue.sh`, `table.py`, `near.py`, and the rule tried in
between as `exclusive-plane-via.patch`). Outputs:
`build/scratch/designer-regress/` (the binaries in `bin/`); the
coordinator's bisect in `build/scratch/bisect-1210/`.

The night of 2026-12-10 (main 8ded3bf6, the first night with the via price
merged) lost six strict passes of the designer tier (109 boards, scale
0.542): BAGEL-MK1.1-Avocado, DSP-ADAU1452 and MokyaLora 0 -> 1 unconnected,
koeg-board and poly_kybd_split72_left 0 -> 2, poly_kybd_split72_right
0 -> 5; it gained poly_corne_split42_right (4 -> 0). The tier's unconnected
items went 2712 -> 2669, its strict passes 78 -> 74. Five of the six are
the boards the second judge lost. All six had passed every night from
2026-11-27 to 2026-12-09.

### The responsible change

The via price. In route mode on the same placements at scale 0.542
(`run.py --tier designer --quality --budget-scale 0.542 --only` the six):

| Binary | BAGEL-MK1.1-Avocado | DSP-ADAU1452 | MokyaLora | koeg-board-pcb | poly_kybd_split72_left | poly_kybd_split72_right | Strict |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 9e43def3 (before `dense-regress` and the via price) | 0 | 0 | 0 | 0 | 0 | 0 | 6 of 6 |
| e237bd7e (`dense-regress` merged, the old price) | 0 | 0 | 0 | 0 | 0 | 0 | 6 of 6 |
| df859d9a (the via price merged: inner pours free) | 1 | 1 | 1 | 2 | 2 | 5 | 0 of 6 |
| main (61fd0071), free through exclusive planes only (tried, below) | 0 | 1 | 0 | 1 | 1 | 0 | 3 of 6 |
| main (61fd0071), the product again (this branch) | 0 | 0 | 0 | 0 | 0 | 0 | 6 of 6 |

(KiCad's unconnected items; strict passes of the boards run.)

e237bd7e is `dense-regress` merged, the last commit before the via price:
the six complete on it as on 9e43def3, MokyaLora and BAGEL with the same
work to the tenth of a second (315.8 s, 546.9 s). The budget is not the
cause (8ded3bf6 at the old scale 0.558 completes MokyaLora only), and the
placer's `side-assign` cannot act in route mode.

### The mechanism, on two boards

**MokyaLora** (six layers, the designer's pours on all six). Before, the
plain connect rung's probe ended with no net unfinished, its continuation
was the first attempt and completed (224 vias). With the inner pours free
that probe ends with 23 unfinished: from its thirteenth round two nets stay
in conflict up to the highest present price. The open link is
`Net-(U2C-GPIO18)`, R73.1 to U2.18, 1.8 mm apart on B.Cu, with
`no_path_hard:board`. Before, every resistor of the two rows between the
display's connector and U2 reached its pin by a straight track, and the
display's nets left the resistors on B.Cu to the other side. Now
`/Display/TFT_DB10` takes a via at (129.8, 98.3), 1.2 mm beside R73.2,
and its track down B.Cu from there crosses the way `/Display/TFT_DB11`
took out of R71.2; DB11 leaves towards U2 instead and takes its own via at
(132.6, 98.4), in the middle of the 1.5 mm between R73.1 and U2.18, down
to In1; GPIO17 and GPIO19 change to F.Cu in the same field. At both
via positions the fills of the stored board lie on F.Cu and on the four
inner layers and not on B.Cu, the parts' side: the fill does not come
between the pads of a pin field. The via there had paid the cut five times
(up to 243 times its cost; each layer's cut is 1 to 3 by its coverage) and
now pays it once, for the far outer layer. With the inner pours free a pin
field over planes is priced like open board, and a via takes the channel
on every layer. The exclusive rung then
led the probes (1 unfinished) and ended with the same link open, as did
`pours=tracks` after it.

**BAGEL-MK1.1-Avocado** (four layers, 28 pours). The kept kind of attempt
is `pours=tracks`, which has no pour to price: its probe (10 unfinished)
and its first attempt (8 open, 274 vias) are the same on both sides. Before,
the connect rungs' probes left 23, more than twice the leader's, and stayed
out; the ladder gave the leader a seed round of two seeds, and seed 2
completed. With the inner pours free the connect probes leave 17, stay in
(`tuning.leader_first` keeps a rung whose probe is within twice the
leader's), and the ladder keeps work for them: the seed round has one seed
(1 open), and the four connect attempts that follow end at 8, 8, 5 and 5
open. The price did not make the board harder to route; it made rungs that
do not finish look better after their probes' 30 s and took the work from
the one that does.

The other four are of these two kinds (the stored runs): on DSP-ADAU1452
and koeg-board the same or another connect rung leads and ends with one or
two signal pins of a dense part without a path (`no_path_hard:board`, 132
against 105 and 320 against 292 vias in the first attempt); on the two
poly_kybd boards another connect rung leads a probe (left: the exclusive
rung's probe went from 142 unfinished, the leader that completed, to 316).

### Is it noise?

The third round's answer stands as far as it goes: a tenth of a percent of
`tuning.bend_cost` on the old price loses two and four of the six
(`build/scratch/supply-planes-3/judge`, strict passes of the six: old price
6, 2, 4 over the unperturbed run and the two perturbations; inner pours
free 1, 4, 4), and pooled over the three runs the 51 boards' strict passes
are 93 against 93. So the six are near misses, and the old price's six of
six is the best of its three runs. What the pooled count does not say is
that the unperturbed run is the one the nightly and a user get, and that
there the loss has two causes one can point at, both of which act on any
dense board: vias in the pin fields, and the ladder's work going to connect
rungs that probe better and finish worse.

### What was tried in its place: free through exclusive planes only

The rule: a via pays the cut for every pour on a layer that carries tracks
(the outer layers, and an inner pour that is not exclusive carries them at
the plane cut), and nothing through an exclusive plane, which carries none
and closes around the hole. In the plain connect, plane-stubs and tracks
rungs the price is then the old one; only the exclusive rung (one inner
plane a net, two from six layers) has the free via, and it is the rung
hdmi-mipi-bridge completes on. The patch:
`experiments/designer-regress/exclusive-plane-via.patch`.

It restores three of the six, not the five asked for: MokyaLora and BAGEL
run as before the change (the plain connect probe at 0 again, the seed
round with two seeds again), poly_kybd_split72_right completes;
DSP-ADAU1452, koeg-board and poly_kybd_split72_left end one short. With
the free via the exclusive rung's probe is another probe: 7 -> 32
unfinished on MokyaLora, 142 -> 362 and 163 -> 374 on the two poly_kybd
boards, 10 -> 1 on koeg-board (where it now leads and ends one short where
the plain rung at pitch 0.075 completed), and on DSP-ADAU1452, where it led
before and after, the final step leaves a pour pad apart. Not kept.

### Both sides

The expansion tier in route mode (46 boards, `--tier expansion --threads
1`; main's binary gives the night's numbers again, and the
product again gives the night of 2026-12-09's on every one of the 46
boards):

| Expansion tier, route mode | Boards | Unconnected | Passes | Strict |
| --- | ---: | ---: | ---: | ---: |
| the night of 2026-12-09 (old price) | 46 | 569 | 27 | 28 |
| main, `build/bin/pcb-maker-main-88b73000` (inner pours free) | 46 | 506 | 28 | 29 |
| free through exclusive planes only (tried) | 46 | 487 | 26 | 27 |
| the product again (this branch) | 46 | 569 | 27 | 28 |

So the revert keeps none of the tier's 569 -> 506: 63 unconnected items
and one strict pass go back. Seven boards differ between main and the
revert: panels_g4's driver_cplex_rp2040 37 -> 105 (68 items, more than
the tier's net 63),
ducktop2's bms 1 -> 7, magnetorquer_control_board 0 -> 1 (the pass),
ZSWatch, epdInky and tuxkeychain one each, and rpi_cm5_dronecarrier
16 -> 1 the other way. The rule tried in between keeps the unconnected
items (487) and loses two passes against main, one against the old price:
CleverHand's pad on a ground pour in five pieces (the pour-model miss of
the second round, on the exclusive rung now) and magnetorquer and bms as
with the old price.

The designer tier, from the nights and the table above: main 74 strict
with the six lost and poly_corne_split42_right gained (4 -> 0, the
plane-stubs rung on both nights, 798 and 812 vias); the revert returns the
six, and poly_corne_split42_right is to be expected back at 4 (not run).

hdmi-mipi-bridge in route mode (`experiments/designer-regress/queue.sh`,
as the second judge ran it; the second judge had 2 unconnected with the
old price and 0 with the inner pours free, on the exclusive rung at pitch
0.05):

| hdmi-mipi-bridge, route mode | Kept attempt | Router's open terminals | KiCad unconnected | Vias |
| --- | --- | ---: | ---: | ---: |
| free through exclusive planes only (tried) | the rung pours=connect (exclusive planes) pitch=[0.05] | 0 | 0 | 228 |
| the product again (this branch) | the rung pours=tracks pitch=[0.075] | 2 | 2 | 166 |

So the rule tried in between keeps hdmi and the revert does not. With the
product the exclusive rung's probe leaves 15 nets against 11 of
`pours=tracks`, which leads and is kept with two links open, as before
the branch; with the via free through the exclusive planes that probe
leaves 11, leads, and its rung completes at pitch 0.05.

### The package's proposal (not merged)

On the branch `designer-regress` (d7a23ce7) the via pays the product over the pours it pierces again (`expand.rs` as
before 5b1bccfc; the plan changes 2 and 3 stay, which the second judge
found equal to main on both tiers). What the revert gives up is in the
table: hdmi-mipi-bridge in route mode, one strict pass and most of one
board's open connections on the expansion tier (panels_g4's
driver_cplex_rp2040, 105 -> 37 of the tier's 63), and
poly_corne_split42_right.

What a next attempt has to solve first, from the two mechanisms: the price
of a via inside another part's pin field has to exist without the planes
(today the inner pours' cut is the only thing that prices it), and the
ladder has to tell a rung that probes within twice the leader's from one
that finishes. With those two, the free via through a plane can be judged
again; hdmi and cynthion still say the supplies need it.

### The coordinator's decision (2026-12-10)

The revert is not merged; main keeps the via free through inner pours.

- The six boards are near misses on both sides. The third round's pooled
  judge (the bend cost moved by 0.1 % each way) kept 2 and 4 of the six
  with the old price and pooled the 51 designer boards to 93 strict
  against 93. The unperturbed night is one sample of that.
- The other tiers moved the other way on the same night: the expansion
  tier 569 -> 506 unconnected and one strict pass more, the full sweep
  72 -> 75 strict, hdmi-mipi-bridge complete in route mode.
- The MokyaLora mechanism is real and is the thing to fix: a via inside a
  pin field was only ever priced by the planes under it. The next package
  (`pin-field-vias`) gives that price a source that does not depend on
  planes, and is judged on these six boards and the expansion tier.

## The fifth round (2026-12-10): a price for a via among pins

Branch `pin-field-vias`. The task was the fourth round's first open point:
a via among the pins of a part was only ever priced by the pours it
pierced, so give it a price that does not depend on planes, and judge it on
the six boards and the expansion tier. Three prices were tried, one after
the other; none met the bar (four of the six complete, the expansion tier
not above about 520 unconnected with no strict pass lost, hdmi-mipi-bridge
still complete), and the branch ends with the router as on main. The three as patches on main 7e6e4d62:
`experiments/pin-field-vias/` (`share-field.patch`, `short-link.patch`,
`contested-pads.patch`; each with its unit and routing test in
`router/pin_field.rs`; the first and the third with the temporary
environment switch their weights were tried through), the commits
bac91d6d, 03fe505c (1f0654a3 with its switches) and 25ef9610 of the
branch. Scripts there too; outputs in `build/scratch/pin-field-vias/`.

What the router had to build on: the present price and the history (per
node, the same for a via and a track), the pin-row cost (tracks between
adjacent pads of one part), the thermal guard (tracks and vias in a pour
pad's spoke corridors), the plane cut, and `dense-regress`'s neck field (a
narrower track inside a grid array's via field, reverted). None prices a
via by what it takes from other nets' pads. All three variants are one more
factor on the via's price in `expand.rs`, read per node behind a bit of
`via_marks`, as the plane cut and the guard are; no setting.

### The three prices

1. **The share of the pads' directions** (`share-field.patch`). A via keeps
   another net's track centre `keep` away from its own centre (half its
   diameter, the clearance and half a track). From a pad at the distance
   `d` that disc covers `asin(keep / d) / pi` of the pad's directions, a
   half where it reaches the pad. The field is the sum over the pads within
   four keep-outs, of nets with two terminals or more, without pads that
   join a pour and without the via's own net's; the via costs `1 + 2 x
   field` times its price (a pad whose exits are all taken needs a via of
   its own and the room for it). Fixed for a router's life.
2. **The short links a via would cut** (`short-link.patch`). Per net, the
   edges of the minimum spanning forest over its terminals that are no
   longer than half a via's price (4 mm: the way around over another layer
   costs such a link four times its length or more). A via of another net
   whose centre is within `keep` of a link's straight track costs
   `thermal_guard_cost` (10) times its price, as a track that starves a
   thermal spoke does. Fixed for a router's life.
3. **The share, of contested pads only** (`contested-pads.patch`). The
   field of 1, built at each iteration's end from the pads of the nets the
   iteration left open or in conflict within the pad's reach: nothing
   before the first iteration ends and nothing after a negotiation without
   conflicts, so that a via and a short link fighting for a node beside the
   link's pad are told apart (the via pays, the track does not).

### The mechanism on MokyaLora

Route mode on the designer's placement, scale 0.542, one thread (the rows
of the old price, of main's and of the share through `run.py`, the others
the same inputs routed directly). "In the
field": vias in the box of the two resistor rows and U2's pins (x 128.9 to
133.4, y 96.4 to 101.7; `vias.py`).

| Binary | Kept attempt | KiCad unconnected | Vias | In the field |
| --- | --- | ---: | ---: | ---: |
| e237bd7e (the product over the pours) | continuation of `pours=connect` | 0 | 224 | 1 |
| df859d9a (inner pours free, as main) | `pours=tracks` | 1 | 217 | 6, with (129.8, 98.3) and (132.6, 98.4) |
| 1, the share, weight 2 | continuation of `pours=tracks` | 0 | 176 | 0 |
| 1 at weight 1 | continuation of `pours=connect` | 0 | 249 | 0 |
| 1 at weight 4 | `pours=tracks` | 1 (`Display/TFT_nCS` at R64.2) | 204 | 0 |
| 2, short links, price 10 | continuation of `pours=tracks` | 0 | 194 | 3, neither of the two |
| 2 at price 3 | continuation of `pours=tracks` | 0 | 192 | 1 |
| 2 with links to 2.8 mm only | a seed round | 1 (`Display/TFT_DB10` at R70.2) | 208 | 2 |
| 3, contested pads, weight 2 | continuation of `pours=tracks` | 0 | 195 | 0 |
| 3 at weight 4 | continuation of `pours=tracks` | 0 | 196 | 2 |

So each of the three keeps the two vias out and routes `Net-(U2C-GPIO18)`.
The weights beside the stated ones were one run each to see that the
result does not hang on the constant; it does not, except that the second
row of resistors is 3.5 mm from U2 and the short links have to reach it.

### The six boards and the expansion tier

KiCad's unconnected items of the six (the share: `six.sh`, `run.py`; the
short links: the same prepared inputs routed directly with `tier.sh`,
which does not give the strict verdict):

| Binary (scale 0.542) | BAGEL-MK1.1-Avocado | DSP-ADAU1452 | MokyaLora | koeg-board-pcb | poly_kybd_split72_left | poly_kybd_split72_right | Complete |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| df859d9a (inner pours free, as main) | 1 | 1 | 1 | 2 | 2 | 5 | 0 of 6 |
| 1, the share | 2 | 0 | 0 | 1 | 2 | 2 | 2 of 6 |
| 2, short links | 1 | 1 | 0 | 0 | 0 | 1 | 3 of 6 |
| 3, contested pads | not run | | | | | | |

The expansion tier in route mode. `run.py`'s memory ledger queued for an
hour behind other packages' runs, so the variants were compared on the
tier's 46 prepared boards routed directly (`tier.sh`: one thread a board,
a cold cache, `PCB_MAKER_LEDGER_SHORT=1`; the tier's settings skip KiCad's
check, so the count is the router's open terminals, which is not KiCad's
count of items: main has 1056 of the one and 506 of the other):

| Expansion tier, routed directly | Open terminals | Complete boards | Vias |
| --- | ---: | ---: | ---: |
| main, `build/bin/pcb-maker-main-eb8263e5` | 1056 | 28 | 4546 |
| 2, short links, price 10 | 1072 | 26 | 4390 |
| 2 at price 3 | 1104 | 25 | 4407 |
| 3, contested pads | 1285 | 24 | 4368 |

and through `run.py` (KiCad's items, the fourth round's table has the old
price at 569 / 27 / 28 and main at 506 / 28 / 29):

| Expansion tier, `run.py` | Boards | Unconnected | Passes | Strict | Vias |
| --- | ---: | ---: | ---: | ---: | ---: |
| main (the fourth round's run) | 46 | 506 | 28 | 29 | 4546 |
| 1, the share | 46 | 753 | 25 | 26 | 4135 |
| 2, short links, price 10 | 46 | 513 | 27 | 28 | 4390 |

What moved, by variant:

- **The share** is a tax on every via near a pad, and on two layers every
  change of layer is near a pad: a tenth of the tier's vias go (4546 to
  4135) and sixteen boards get worse (mainboard 19 to 87, Wonkle 364 to
  449, OpenDeck 12 to 34, driver_cplex_rp2040 37 to 58), three lose their
  pass (backplane, CompassTag, anthracite-bottom).
- **Contested pads** is the same tax where it hurts most: on a board that
  does not finish nearly every net is in conflict, so nearly every pad is
  contested (Wonkle's vias 651 to 471, mainboard's open terminals 201 to
  329, OpenRX-Mono's 12 to 46). It leaves alone only the boards that
  needed nothing.
- **Short links** moves boards both ways. Better: rpi_cm5_dronecarrier 17
  to 4 open terminals (its vias 254 to 163; the board every earlier variant
  of the via price made worse), driver_cplex_rp2040 39 to 23, bms 1 to 0,
  tuxkeychain 8 to 5. Worse: mainboard 201 to 232, node_v6_0_0 11 to 18,
  OpenRX-Mono 12 to 18, and three boards that were complete end one or two
  short (backplane, nervous-ecg, anthracite-bottom; at price 3 the same
  three). On backplane and anthracite-bottom the open net is a net of two
  or three pads at a part's pins that stays in conflict with the
  neighbouring pin's net on the surface (`no_path_hard:board`), where on
  main both route without a via; on nervous-ecg two pins of U3 stay in
  conflict with ground. Why they no longer fit was not followed further.
  `cuts.py` on the stored MokyaLora boards says the same from the other
  side: 27 of the old price's 224 vias stand on another net's short link
  and 31 of the 217 with the inner pours free. Vias on short links are
  ordinary in routes that complete; the ones that hurt are few.

Through `run.py` the short links lose the strict passes of backplane (0
to 1), nervous-ecg (0 to 2) and anthracite-bottom (0 to 1) and gain those
of bms (1 to 0) and LC_PAMV4b (1 to 0).

hdmi-mipi-bridge in route mode (`hdmi.sh`, six threads, as the fourth
round ran it; main completes it on the exclusive rung at pitch 0.05, the
old price left 2):

| hdmi-mipi-bridge, route mode | Kept attempt | Router's open terminals | KiCad unconnected | Vias |
| --- | --- | ---: | ---: | ---: |
| 2, short links, price 10 | the rung pours=tracks pitch=[0.075] | 1 | 1 | 172 |

The open link is `Channel 1/HDMI1_CLK_N` at the ball U1.C2. The exclusive
rung's probe leaves 15 nets, as it did with the old price and as
`pours=tracks`' does (11 with the via free through the planes in the
fourth round's run); it still leads, and its attempts end at 7 and 1
open.

The short tier was not run: no variant got as far as being a candidate.

### What follows

- A price by position alone does not separate the via that takes a pin's
  only way from the via a dense part needs beside its own pins. The share
  cannot (753), and the short link, the narrowest geometric statement of
  "the via stands on the only short way", still loses completions.
- Making the price depend on the negotiation's state (contested pads) made
  it worse, not better: the state is "in conflict", and that is everywhere
  on the boards that need vias most.
- The short links are the variant worth a second look if the direction is
  kept. Against the bar they miss each count by one: three of the six
  where four were asked, the expansion tier at 513 unconnected with one
  strict pass fewer (three lost, two gained), hdmi-mipi-bridge one link
  short. They repair rpi_cm5_dronecarrier (16 to 4) and most of
  driver_cplex_rp2040 (37 to 20), and their losses are single
  connections. What they lack is the brief's second half, a price that
  goes once the link is routed or has another way; as built, a routed
  link's corridor stays priced for good.
- The other cause of the fourth round is untouched and independent of any
  via price: BAGEL-MK1.1-Avocado (two of the three variants leave it open)
  loses to the ladder's work going to connect rungs that probe well and do
  not finish.

## Not done

- A second supply layer on six layers, and splits shaped by hand like the
  designer's In3: the box per rail does not reach them.
- The ground side of the reach table (0.23 vias a ground pad against 1.5):
  the via price is one cause; outer-layer ground pours that reach a pad
  without a via are another and were not separated.
- The plane-stubs rung as the default way to connect: not tried beyond the
  probes above.
