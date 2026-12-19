# A decoupling capacitor at every IC (2026-12-16)

**2026-12-19: the dealing is removed again, the half turn stays.** In the
nightly sweep the merge lost connections on nine boards and gained four;
taken apart, the dealing carries the losses and the half turn the gains
("The nightly sweep, 2026-12-19", at the end). What follows is the record
of 2026-12-16 as it was written.

The design review's `power.decoupling-far` (an IC whose supply pins on a
rail have no capacitor of the rail within 15 mm) fired on 15 of the
tool's layouts where the designers' boards are clean
(`build/scratch/design-review/only-ours-final.json`). This package was to
make the placer put the capacitors where a designer does, without
constraints: one at every supply pin, turned to it. Outcome: the placer
now deals one capacitor of a rail to every IC on it and turns each
capacitor's pad on the rail to its pin; a capacitor at every further
supply pin of an IC was built with it, lost a board's completion and was
removed. `experiments/decoupling/seats.py` is the measuring script.

## What the review found

On the nightly's layouts of 2026-12-16 (main 526be5ee) the 15 boards have
45 findings, every one an IC with no capacitor of its rail anywhere near
(16 to 105 mm), none a capacitor that is near and measured wrongly: the
automatic relation let a capacitor take the first supply pin of any IC
of its rail, and the placer gathered a rail's capacitors at a few ICs
(nonSNES SNSP-CPU-01: 8 of 18 ICs without, k30-SBC 6 of 17). It is the
cause [decap-pins.md](decap-pins.md) counted as "the rail's capacitors
all went to other ICs", and the one the trial board of
[decoupling.md](decoupling.md) showed first.

## The mechanism

`board_placer/decoupling.rs`, `deal`, on with `auto_decoupling` (the
default), from the netlist only (docs/placer.md, "Constraints and
automatic relations"):

- Per rail one capacitor below 4.7 uF is dealt to each IC with a supply
  pin on it, to that IC's first pin on the rail: a capacitor of the IC's
  own schematic sheet first (the footprints' `path`), else the next in
  the board's order. A bulk capacitor goes to an IC the small ones did
  not reach. A dealt capacitor's relation names that one pin (2.5 mm body
  to pin, 5 mm for bulk, as before).
- The rail's other capacitors keep the relation they had: the first
  supply pin of any IC of the rail.
- A capacitor a `near` entry holds at an IC's body is that IC's one;
  every other constraint on a capacitor takes it out, as before.
- `pcb_placer::facing::face_pins`, after the refinement: a two-pin part
  with an automatic relation to a pin whose other pad lies more than
  0.2 mm nearer to the pin it ended at makes a half turn about its body's
  centre where its angles allow it and it stays legal.
- The report (`decoupling_at_pins`, `board-placer.json`'s `decoupling`)
  still measures each capacitor against every IC of its rail.

No new config key. `decoupling_near` (every pin of every IC, nothing
dealt) is as it was.

## Tried with it and removed: a capacitor at every further pin

The first version dealt in rounds: one capacitor to every IC, then one to
every IC with a second group of supply pins on the rail (pins within 2 mm
of each other one group, the group farthest from the first next), and so
on. On DSP-ADAU1452 (one IC with supply pins on all four sides), layouts
at the default budget:

| variant | result | KiCad unconnected | work s |
| --- | --- | --- | --- |
| before (main 526be5ee) | complete | 0 | 985 |
| every pin group, with the half turn | incomplete | 4 (all at U201: three signals and AVDD) | 1220 |
| every pin group, without the half turn | incomplete | 5 | 1264 |
| one capacitor per IC, with the half turn | complete | 0 | 1180 |

One board at one seed, so no proof; but it is the third time a
capacitor held at every supply pin of an IC cost connections at that IC
(the seats of 2026-11-30, the pins dealt of 2026-12-10), and the rule was
that a lever that loses is removed. On the other boards run with it
(ligra, capybully, k30-SBC, SNSP-CPU-1CHIP, MokyaLora, ghoul, BAGEL,
OpenFC, Explorer, coco2, stm32_chiffre) it kept every completion;
MokyaLora had 31 of 49 supply pins within 3 mm of a capacitor with it
against 27 without. An
agent that wants a capacitor at each pin of one IC writes `near` entries
with `pin_of`.

## Before and after

14 boards: ten of the review's list and four where the designer's board
has the finding too or neither has (BAGEL, OpenFC, Explorer, coco2).
`layout-kicad-board` on the nightly's inputs and `layout.json`, default
budget (1500 s of work), `RAYON_NUM_THREADS=2`, at most four side by
side. Before: the nightly's layouts of 2026-12-16; the base binary
(`pcb-maker-main-526be5ee`) run again at two threads gave the same board
byte for byte on the four boards it was run on (ligra, capybully,
stm32_chiffre, katia), so the others were not repeated. After: this
branch. DSP-ADAU1452 and MokyaLora were run with the round version
limited to its first round, which placed ligra and capybully byte for
byte as the branch's head does.

Review findings: `review-kicad-board`'s `power.decoupling-far`. IC rails:
per IC and rail with a capacitor, the nearest capacitor of the rail to any
of the IC's supply pins on it, pad to pad (`seats.py`; over 15 mm is the
review's rule). Pins: each supply pin against the nearest capacitor of
its rail.

| board | complete | unconnected | review findings | IC rails over 15 mm | IC median mm | pins within 3 mm | pin median mm | work s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| ligra_back | complete | 0 | 1 -> 0 | 1 of 7 -> 0 of 7 | 4.0 -> 2.7 | 2 of 10 -> 4 of 10 | 7.0 -> 3.9 | 333 -> 82 |
| katia | incomplete | 2 -> 5 | 3 -> 0 | 3 of 12 -> 0 of 12 | 3.8 -> 2.9 | 3 of 34 -> 13 of 34 | 5.7 -> 3.3 | 1471 -> 1454 |
| capybully | complete | 0 | 1 -> 0 | 1 of 6 -> 0 of 6 | 2.3 -> 2.6 | 5 of 10 -> 8 of 10 | 2.9 -> 2.6 | 1110 -> 912 |
| stm32_chiffre_36keys | complete | 0 | 1 -> 0 | 1 of 4 -> 0 of 4 | 2.4 -> 2.3 | 5 of 8 | 2.6 | 609 -> 658 |
| SNSP-CPU-01 | incomplete | 8 | 8 -> 0 | 8 of 18 -> 0 of 18 | 6.2 -> 2.7 | 4 of 49 -> 11 of 49 | 15.8 -> 8.7 | 1300 -> 1349 |
| SNSP-CPU-1CHIP | complete | 0 | 6 -> 0 | 6 of 12 -> 0 of 12 | 20.2 -> 2.5 | 3 of 35 -> 9 of 35 | 26.4 -> 10.2 | 474 -> 431 |
| MokyaLora | complete | 0 | 4 -> 0 | 4 of 22 -> 0 of 22 | 2.6 -> 2.3 | 19 of 49 -> 27 of 49 | 4.1 -> 2.8 | 1012 -> 1435 |
| k30-SBC | complete | 0 | 6 -> 0 | 6 of 17 -> 0 of 17 | 12.6 -> 4.4 | 0 of 37 -> 1 of 37 | 14.7 -> 7.2 | 541 -> 488 |
| ghoul | complete | 0 | 6 -> 2 | 6 of 13 -> 2 of 13 | 5.1 -> 2.4 | 3 of 16 -> 7 of 16 | 5.1 -> 3.3 | 917 -> 1143 |
| DSP-ADAU1452 | complete | 0 | 1 -> 0 | 1 of 6 -> 0 of 6 | 2.3 -> 2.4 | 4 of 10 -> 5 of 10 | 3.5 -> 2.8 | 985 -> 1180 |
| BAGEL-MK1.1-Avocado | complete | 0 | 0 | 0 of 23 | 2.2 -> 1.9 | 18 of 23 -> 23 of 23 | 2.2 -> 1.9 | 301 -> 433 |
| OpenFC | complete | 0 | 1 -> 2 | 1 of 16 -> 2 of 16 | 6.4 -> 3.8 | 2 of 34 -> 7 of 34 | 7.3 -> 5.9 | 461 -> 207 |
| Explorer | complete | 0 | 9 -> 8 | 9 of 29 -> 8 of 29 | 12.2 -> 3.5 | 6 of 46 -> 10 of 46 | 9.9 -> 8.0 | 162 -> 173 |
| coco2 | complete | 0 | 6 -> 0 | 6 of 22 -> 0 of 22 | 6.7 -> 4.0 | 0 of 22 | 6.7 -> 4.0 | 424 -> 417 |
| all | 12 of 14 both | 10 -> 13 | 53 -> 12 | 53 of 207 -> 12 of 207 | | 74 of 383 -> 130 of 383 | | 10100 -> 10362 |

- The same 12 boards complete. katia is incomplete on both sides with 2
  and 5 unconnected items (+1V1 on both; the others on different signal
  nets); SNSP-CPU-01 with 8 on both.
- The 12 findings left are rails with fewer capacitors free to move than
  ICs: Explorer's A+2V5 and A-2V5 (one capacitor each for seven ICs; the
  designer's board has the finding too), OpenFC's +4v5 (one for three),
  ghoul's +3V3 (six free capacitors for nine ICs, the others fixed by its
  constraints) and 5V_Post.
- The through-hole boards (k30-SBC, coco2, the two SNSP) have a
  capacitor at every IC and still few pins within 3 mm: a DIP's capacitor
  ends 4 to 7 mm from the pin, and an IC's further pins get none.
- The half turn: of the capacitors with a supply pin of their rail
  within 4 mm of the pad on the rail, the pad on the rail is the nearer
  one for 197, level for 33 and the ground pad for 3; before 101, 22
  and 48.
- The router: of the 110 capacitors whose pad on the rail lies within
  3 mm of a supply pin on the same side, 82 are joined to that pin by
  tracks that stay within a millimetre of the two pads' box; the other
  28 reach the rail another way (a pour, a via, the next pad). Not
  changed.

## Identity

Boards without a capacitor the tool pulls (no `decoupling_at_pins`),
laid out with the branch against the nightly's result: spell_tome_bottom,
d20_pcb, E-Fidget-Lite, bumwings_v001R64_rp2040zero_sd and ULK are byte
for byte the same board. A board with such capacitors can change even
where nothing is dealt (every rail with one IC): a capacitor that ended
with its ground pad towards the pin is turned.

## What is left

- A capacitor at every supply pin of an IC with several (the goal's
  other half) is not done; see above. What would have to come with it is
  room for the IC's signal escapes, not another way of dealing.
- The dealing does not see where a fixed capacitor of the rail lies:
  ghoul's fixed capacitors serve ICs that then get a second one while
  U10 and U11 get none.
- A rail with one capacitor for several ICs ties it to the first IC in
  the board's order; a designer would put it at the regulator or in the
  middle.
- `docs/design-review.md`'s firing counts over the 109 boards were not
  measured again; the next nightly's layouts will show them.
- One seed per board. The nightly is the broad judge.

## The nightly sweep, 2026-12-19: the dealing removed

The nights after the merge (e18ea68e) lost four strict passes and gained
four; a bisect and a clean revert of the merge on main named it for
thirteen boards. Each half was then switched off alone on those boards
(`layout-kicad-board` on the nightly's inputs and `layout.json`,
`RAYON_NUM_THREADS=2`, one seed; main's code with a local switch;
`build/scratch/decap-fix/`). KiCad's unconnected items:

| board | before the merge | main (dealing and half turn) | dealing only | half turn only (this branch) |
| --- | --- | --- | --- | --- |
| ecad-viewer video | 0 | 135 | 93 | 0 |
| WLED_Matrix | 0 | 1 | 0 | 1 |
| poly_corne_split42_right | 0 | 5 | 7 | 4 |
| poly_kybd_split72_right | 0 | 6 | | 1 |
| SmartSpin2k_Panelized | 3 | 40 | 41 | 7 |
| RP2040_base | 4 | 24 | 37 | 2 |
| MegaDrive | 54 | 89 | | 67 |
| Quanta75_BareRP2040 | 3 | 6 | | 2 |
| eurorack-pmod | 5 | 16 | 12 | 4 |
| 0xCB-1337 pcb-panel | 14 | 0 | | 0 |
| vaio_re | 4 | 0 | | 2 |
| MIDAS-MK1 | 1 | 0 | | 0 |
| MIDAS-MK1.1 | 1 | 0 | | 0 |
| all | 89 | 322 | | 90 |
| complete | 4 | 4 | | 4 |

Before: the nightly of 2026-12-16; main: the nightly of 2026-12-19 (the
merge reverted on main gives the "before" column again but for eurorack,
10, and vaio_re, 5). The last column is this branch's binary on all
thirteen boards; main's code with the dealing switched off gave the same
thirteen numbers. "Dealing only" was run on six boards. One seed each:
single boards moving by a few connections are not evidence, the columns'
direction is.

What the runs show:

- **The dealing carries the losses.** On the six boards run with the
  dealing alone it is as bad as main or worse (video 93, SmartSpin2k 41,
  RP2040_base 37, eurorack 12, corne 7); without it video, SmartSpin2k,
  RP2040_base, eurorack, Quanta75 and MegaDrive are back at or near
  their numbers from before the merge.
- **The half turn carries the gains.** The 0xCB panel and the two MIDAS
  boards complete with the half turn alone; vaio_re goes from 4 to 2
  with it and completed only with both.
- **The half turn is not free.** WLED_Matrix has one IC, so nothing is
  dealt there: its placement with the dealing off is main's byte for
  byte (placement digest bf638987...) and with the half turn off the one
  from before the merge (5e252e8b...); the turned capacitors alone make
  its 0 a 1. corne (4) and kybd_split72 (1) stay incomplete with the half
  turn alone and complete without the merge. Three boards lose their
  completion by one to four connections, three gain it by one to
  fourteen: near-miss boards moving both ways.
- **How the dealing reaches a board, where it was followed.** On video
  the first thing it changes is the skeleton, which has no capacitors in
  it: a capacitor dealt to an IC that cannot grow (held at an edge,
  hollow) has no part to keep its room, where before the rail's other
  ICs kept it; that takes 0.66 mm2 (2.7 um of margin) from each of the
  19 ICs of +3.3V, and with it two of three seeds' skeletons leave a
  part without a place after their whole share of the work (302 s
  against 23 to 81 s), the seeds are placed plain, and three seeds are
  run instead of five. With the room shared as before the dealing the
  skeleton's bodies are the same to the last digit. So video's collapse
  is the skeleton's sensitivity (docs/placer.md, "A race over
  skeletons"), set off by the dealing, not capacitors in the way. On
  RP2040_base the dealing moves room the other way (three ICs of its
  rails get none) and the skeleton that fell back before is kept; the
  board is worse with it. On SmartSpin2k (nine copies with their own
  nets, `Board_N-/3V3`: nothing is dealt across copies) the first copy's
  placement takes twice the work (327 s against 164 s, four seeds
  instead of six) and the open nets are four of the motor driver's
  (A1, B1, BRB, DriverDIR) in each copy, at the IC that had no capacitor
  before. That last one fits "a capacitor at an IC costs its signal
  escapes" (above, and twice before); it was not tested further.
- **A looser limit does not save it.** With the dealt capacitor held
  within 5 mm instead of 2.5 mm: SmartSpin2k 66, RP2040_base 34,
  eurorack 7.

The dealing is removed (`board_placer/decoupling.rs` is the file from
before the merge; the report measures against the relation's anchors
again); `facing::face_pins` and the measuring script stay. The review's
finding the dealing was built for (`power.decoupling-far`, 53 to 12 on
the 14 boards above) is open again.

What is left:

- The half turn's own cost (WLED_Matrix, corne, kybd_split72) is not
  explained. It turns on the distance to the pin alone; whether a turn
  that lengthens the capacitor's ground connection on a board without a
  ground pour is what costs was not tested.
- A capacitor at every IC needs the room for it to be part of the
  placement of the ICs (the skeleton's room is by area only, and a
  dealt capacitor's seat is on the side of the IC's first supply pin):
  dealing on top of the present skeleton lost on every dense board it
  was followed on.
- eurorack's "before" is not one number: 5 in the nightly of 2026-12-16
  and 10 with the merge reverted on today's main. `PCB_PLACER_DEBUG`
  changes its placement (another digest at the same work, the same 4
  unconnected items) and no other board's of the three compared; not
  looked into.
