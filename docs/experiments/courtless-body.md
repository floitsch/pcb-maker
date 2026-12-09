# The body of a footprint without a courtyard (2026-12-01)

A footprint without a courtyard blocked other parts with its copper and
holes only, unless three quarters of its pads stood in rows of pins
(`tuning.solid_pin_rows`). That is deliberate for a keyboard's switch
sockets, whose diode sits between their pads. On the trial board of
2026-11-30 (machdyne's eis) the microSD socket J3 has no courtyard and
nine of its fifteen pads in a row; main's three layouts of the trial put
13, 6 and 15 parts inside its pads' box, among them a mounting hole and
a BGA. The designer's board has none there. The verdict was `complete`.

The question: which shape is the body designers respect around a
courtless footprint, and can the placer keep it clear by a rule that
names no footprint and leaves the keyboards as they are?

Binaries: main `4c9fb120` for the place checks and eis, main `474b0f81`
for the judge, each against this branch at the same base. Everything
measured is under `build/scratch/courtless-body/`; the scripts are in
`experiments/courtless-body/` (`census.py`, `inside.py`, `judge.sh`).

## The census: what designers put inside

The 109 harvested boards (`tasks/v7`) and the three trial boards
(pico-ice, hdmi-mipi-bridge, eis) as their designers placed them: 3811
footprints without a courtyard on 94 boards, 1965 of them with three
pads or more. The lines come from the ignored test
`lower::courtless::tests::census` (one per footprint: its pads' box and
centres, its graphics' boxes by layer, the parts whose box meets them);
`census.py` makes the tables. A part is inside a shape when the centre
of its box (courtyard, else pads) is, and it is smaller than the shape;
"own side" counts parts on the footprint's side and through-hole parts.
An outline "goes around" when its lines are three quarters of its box's
perimeter long. The kinds are told by library name, for the tables only.

Footprints holding a part of the designer's on their own side, by shape
(footprints holding one / footprints that have the shape):

| kind | footprints | pads' box | fabrication outline that goes around | silkscreen that goes around | drawing layers |
| --- | ---: | ---: | ---: | ---: | ---: |
| key switch, no pin rows | 940 | 348 / 940 | 42 / 120 | 0 / 50 | 761 / 925 |
| key switch, pin rows (capacitive pads) | 49 | 0 / 49 | 0 / 1 | 1 / 47 | 31 / 45 |
| card or shielded socket | 48 | 7 / 48 | 0 / 6 | 2 / 14 | 0 / 26 |
| connector | 327 | 4 / 327 | 0 / 6 | 1 / 32 | 3 / 9 |
| IC package | 187 | 3 / 187 | 1 / 56 | 0 / 107 | 0 / 65 |
| module | 22 | 1 / 22 | 0 / 10 | 0 / 13 | 5 / 13 |
| LED, diode, crystal | 209 | 2 / 209 | 0 / 0 | 1 / 74 | 0 / 3 |
| panel tabs | 114 | 0 / 114 | 0 / 8 | 0 / 2 | 0 / 17 |
| other | 69 | 6 / 69 | 2 / 12 | 1 / 24 | 3 / 13 |

What it says:

- Outside keyboards the pads' box is respected: 23 of 976 footprints
  hold a part in it, and those are real exceptions (two whole-board
  carrier outlines with 47 and 65 parts, a shield frame, a battery
  holder over an RTC, a USB socket with its ferrite between the shell's
  lugs, fiducials).
- Key switches are the exception the present rule exists for: 348 of 940
  hold a part between their pads on their own side (bumwings' PG1350
  switches, ULK's PG1316, stabilizers).
- The fabrication outline is not the body the guess took it for. Few
  courtless footprints have one that goes around (219 of 1965), eis's J3
  has none at all (a partial silkscreen and a drawing-layer outline of
  socket and card), and a third of the key switches that draw one hold
  a part inside it (ULK: all 42, the diode inside the switch's 16 mm
  outline). A closed silkscreen outline is respected (6 of 363) but
  as rare, and J3 has none either.
- The drawing layers hold the keycap's outline on keyboards: no body.

So no graphic separates a socket from a key switch; the pads do. The
candidates on the pads' pattern (`census.py --rules`; a row is three or
more pads at most 2.6 mm apart, as `pads_in_pin_rows` has it):

| rule: the pads' box is the body where | footprints with a body | key switches among them | holding a part inside (parts) | key switches holding one |
| --- | ---: | ---: | ---: | ---: |
| three quarters of the pads stand in rows (main) | 578 | 49 | 12 (140) | 0 |
| half of the pads stand in rows | 885 | 182 | 20 (150) | 4 |
| main, or a row of 3 | 934 | 183 | 24 (281) | 4 |
| main, or a row of 4 | 748 | 49 | 18 (275) | 0 |
| main, or a row of 4 where the footprint draws a part | 654 | 49 | 18 (275) | 0 |
| **the same, unless its fabrication outline says the part is under half of the pads' box** | 651 | 49 | 16 (273) | 0 |
| main, or a row of 5 | 693 | 49 | 17 (274) | 0 |
| every footprint of 4 pads or more | 1911 | 989 | 371 (818) | 348 |

A row of three takes in PolyKybd's MX sockets with indicator LEDs (129,
four of them with a part between the pads); a row of four takes in no
key switch that main does not already have (the 49 are capacitive pads
and two pin sockets). The six footprints a row of four adds to those
holding a part are the second carrier outline (declared `hollow` in its
task, 65 parts), a USB-A and a USB-C socket with one and three resistors
between the shell's lugs, and PolyKybd's jog switch over a header (twice
the same footprint). 223 of the 275 parts are inside the three carrier
outlines.

## The rule

`pads_in_pin_rows` (`board_placer/courtyards.rs`): a courtless
footprint's pads' box is its body where rows hold three quarters of its
pads (as before), **or where one row has four pads or more, the
footprint draws a part, and no fabrication outline says the part is
smaller than its pads' box** (`contact_row_body`). A row of four
contacts at pin pitch is a connector's or an IC's contact row; the pads
around it are its shell's lugs and pegs, and the body spans them. A key
switch has two contacts and pegs.

Both conditions on the row of four came from measurements, each from
one footprint of the benchmark; they are stated as what they mean, not
by name, but the evidence for each is that one footprint.

"Draws a part" (`draws_part`: any line, circle or polygon on a
fabrication, silkscreen, drawing or user layer) came from the place
checks: PolyKybd's
AtomConnectCS is a castellated joint between boards, thirteen pads and
not one line, and with a body two of molecule_5x4_wave's twenty lost
their place at the edge (a mouse bite's hole lies 0.4 mm inside the
corner of the pads' box). It is the only one of the 20 footprint names
with a row of four that draws nothing; a footprint of pads alone has no
part on it. (`declared_pad_only_hollow` already reasons so for a
footprint the brief declares hollow.)

"No smaller by its fabrication outline" (`outline_smaller_than_pads`: an
outline on F.Fab or B.Fab that goes around and covers less than half of
the pads' box) came from the judge below: PolyKybd's jog switch is 8 mm
square by its outline, its pads (a header's row of five, lugs, around a
slot in the board) span 22 x 16 mm, its designer has a header and a
diode there, and with that box solid the three boards that carry it
lost connections at most seeds. It is the only footprint with a row of
four whose outline goes around less than 0.6 of its pads' box (0.18);
none of the footprints main gives a body has such an outline.

Not done, and why:

- The fabrication or silkscreen outline as the body: the census above.
  The body stays the pads' box, as for the footprints main already gave
  one; two courtless parts keep pads and outline apart as before
  (`Component::courtless`).
- The same condition (a part is drawn) on main's three-quarters clause:
  243 of its 578 footprints draw nothing (AtomConnect2, mouse bites);
  dropping their bodies would change boards this package did not set out
  to change.
- Telling a carrier's outline (pads around a whole board, parts inside)
  from a part: it has rows of pins and a body by the rule; its task
  declares it `hollow`, an agent has to as well.

Parts the designer holds inside such a body: where both are fixed the
placer keeps both (reported as fixed parts that overlap, as before). A
movable part held to a spot where a fixed part lies inside its body
finds no place there; among the benchmark's boards that was
molecule_5x4_wave alone, before the condition that a part is drawn.

The verdict's line (`verdict/courtless.rs`, "parts sit inside footprints
without a courtyard") now names only footprints the placer gives no
body: no courtyard and pads not in pin rows by the same function. It
gives, per such footprint, the `keepout` entry over its pads' box in
board coordinates: OpenTendo's RF modulator (`NESRE:Mod_RF`, five pins
in a row and four shield tabs, no drawing at all, so neither rule gives
it a body and KiCad's DRC has no courtyard to check) had three parts
inside its can on a complete board; with the entry the place check
leaves the box empty.

## eis

The trial's import (`trial-1130/t1b/work`), its pinned rates
(`PCB_WORK_RATE=3.4172e6,1.4839e8`), 6 threads, `--placement-seed`;
parts inside J3's pads' box counted by `inside.py --host J3` on the
result board.

| seed | main: inside J3 | main: verdict | work | branch: inside J3 | branch: verdict | work |
| ---: | ---: | --- | ---: | ---: | --- | ---: |
| 1 | 13 | 1 unconnected | 1443 s | 0 | 1 unconnected | 1369 s |
| 101 | 6 | complete | 722 s | 0 | complete | 776 s |
| 201 | 9 | complete | 762 s | 0 | complete | 720 s |

Place checks of the same input and of the import with the designer's
mechanical parts held (`t2b/work`), seeds 1, 101, 201: main 7, 8, 5 and
10, 11, 14 parts inside J3; the branch 0 in all six. The designer's
board has 0.

## The benchmark

Place checks (`place-kicad-board` on the prepared sources of the nightly
of 2026-11-30, 2 threads, both binaries; they are deterministic, one
board run twice). Without the outline condition 92 of 109 boards give
the identical board file and 17 change, all of them boards on which the
census finds a footprint newly given a body. With it the three PolyKybd
boards with the jog switch are identical to main again: 14 change, and
on those the final binary places exactly as the judged one.
At the final commit against main `474b0f81`, all 109 boards: 95
identical board files, 14 changed, the same exit codes on both sides
(two of the changed boards' place checks exit 1 on both).

Parts inside the pads' box of a footprint with a body by the rule, on
its side, in the changed placements (`inside.py --rows`):

| board | main | branch | what is left |
| --- | ---: | ---: | --- |
| coco2 | 15 | 0 | |
| laptop motherboard | 7 | 0 | |
| Business-Cards Batch_1 | 6 | 0 | |
| Quanta75 BareRP2040 | 2 | 0 | |
| Quanta75 RP2040Stamp | 2 | 0 | |
| ligra_back | 1 | 0 | |
| hackrf-one | 22 | 27 | inside U23 (an LQFP-144 that had its body before; not looked into) |
| OpenESC-20x20 4in1-mini | 47 | 47 | the carrier outline, declared hollow |
| OpenESC-30x30 4in1-panel | 117 | 113 | the carrier outlines, declared hollow |
| the other five | 0 | 0 | |

(The first rule's binary; the three PolyKybd boards left out, they place
as main does.)

## The judge

`experiments/courtless-body/judge.sh` (keep-arrangement's judge on a
list of boards: full layouts of tasks v7 with the sweep's settings, 3
boards x 2 threads a side, both sides at once), main `474b0f81` against
the branch with main merged, placer seeds 1, 101, 201, on the 17 boards
whose placement changed under the first rule. Only 4 of the 25 boards of
`sweep-subset.json` are among them, so the subset was not used. Tables
by `experiments/keep-arrangement/judge.py --set sweep --boards`;
unconnected items are KiCad's, per cell equal to the plain count here.

The first rule (without the outline condition), all 17 (16 with a result
on both sides; OpenESC-30x30 4in1-panel has none on either):

| seed | unconnected main -> branch | strict main -> branch | work s main -> branch |
| ---: | --- | --- | --- |
| 1 | 223 -> 224 | 10 -> 9 | 12100 -> 12932 |
| 101 | 182 -> 241 | 11 -> 9 | 12958 -> 12087 |
| 201 | 213 -> 206 | 9 -> 9 | 13060 -> 13507 |
| pooled | 618 -> 671 | 30 -> 27 | 38118 -> 38525 |

The three strict passes lost and 22 of the 53 items are the PolyKybd
boards with the jog switch:

| board | seed 1 | seed 101 | seed 201 | strict |
| --- | --- | --- | --- | --- |
| poly_corne_split42_right | 1 -> 5 | 5 -> 6 | 6 -> 9 | 0 -> 0 |
| poly_kybd_split72_left | 3 -> 1 | 0 -> 7 | 11 -> 1 | 1 -> 0 |
| poly_kybd_split72_right | 0 -> 5 | 0 -> 8 | 1 -> 2 | 2 -> 0 |

That is what the outline condition removes: with it these three place
as main does (place checks, identical board files), and the other 14
place as the judged binary does, so their rows stand for the final rule:

| board | seed 1 | seed 101 | seed 201 | strict passes |
| --- | --- | --- | --- | --- |
| Business-Cards Batch_1 | 127 -> 136 | 106 -> 137 | 98 -> 115 | 0 -> 0 |
| OpenESC-20x20 4in1-mini | 86 -> 72 | 63 -> 77 | 88 -> 73 | 0 -> 0 |
| Quanta75 BareRP2040 | 4 -> 3 | 5 -> 4 | 6 -> 4 | 0 -> 0 |
| laptop motherboard | 2 -> 2 | 3 -> 2 | 3 -> 2 | 0 -> 0 |
| zpn_devboard, ligra_back, neotron-pico, coco2, eternal-keypad, hackrf-one, PixelWave, Quanta75 RP2040Stamp, bumwings core | 0 -> 0 | 0 -> 0 | 0 -> 0 | 27 -> 27 |
| OpenESC-30x30 4in1-panel | no result on either side | | | |
| **sum** | 219 -> 213 | 177 -> 220 | 195 -> 194 | 27 -> 27 |

Pooled 591 -> 627 unconnected, strict passes 27 -> 27. Main's own three
seeds on these boards span 177 to 219; the branch's 194 to 220.

Batch_1 is worse at each of the three seeds (331 -> 388; main's seeds
alone span 98 to 127). One USB-A socket of that panel gets its body and
six parts leave it. Three more seeds of that board alone, the final
binary (`judge-batch/`): 114 -> 123, 131 -> 135, 112 -> 106. Over the
six seeds 688 -> 752 (9 % more, worse at five of six): a cost of about
ten items on a board that leaves a hundred open either way, and no
strict pass. The other boards together go from 260 to 239.

The short tier was not run as a tier: of its 12 boards eternal-keypad
alone changes its placement (0 -> 0 unconnected, a strict pass at all
three seeds above); the other 11 give identical board files in the
place checks.

## State

- eis: no part inside J3 at seeds 1, 101, 201, in layouts and place
  checks; completion as main's (seed 1 leaves one item open on both
  sides).
- The benchmark: 95 boards place identically, 14 change; on those strict
  passes are equal and the pooled open items are 6 % higher, inside
  main's seed spread; Batch_1 carries all of it (about ten items a
  seed), the rest is 8 % lower.
- The judge ran the first rule's binary; the final rule's equality with
  it on the 14 boards and with main on the PolyKybd three rests on place
  checks, not on a second judge.

## A shell around the pins (2026-12-09)

The trial of 2026-12-09 placed five parts inside OpenTendo's RF
modulator (`NESRE:Mod_RF`: five pins 4 mm apart and four shield tabs of
one pad number around them, no courtyard, no line on any layer), and
the layout was complete with a warning. Neither condition above gives
it a body: its pins are too far apart for a row, and it draws nothing.

The rule (`shell_around_pins`): a footprint without a courtyard that
draws no part has its pads' box as its body where pads sharing one
number (two or more, spanning a width and a height) hold every other
numbered pad's centre inside their centres' box, and there is such a
pad. Pads of one number are the legs of one piece of metal, which
covers what lies between them.

The census over the 155 task boards and the trial's 7 (3938 footprints
without a courtyard on 120 boards, 1225 of them drawing nothing): the
rule holds for 4 footprints. Three are hackrf-one's SMA sockets, which
have a body by their pin rows already; the fourth is the RF modulator.
No task board's footprint newly gets a body, and hackrf-one's place
check gives the same board file as main's.

A wider rule was counted and not taken: pads on three sides of the
pads' box, whatever their numbers, would give a body to 10 footprints
on 3 task boards, among them hackrf-one's shielding can
(`GSG-SHIELD-BMI-S-230`), whose designer placed the shielded circuit
inside. A can's frame alone has no pin inside it and stays open under
the rule taken.

OpenTendo's place check (the trial's import, default budget, complete
on both sides): main puts C4, C5, FC1, FC2 and R18 on the modulator's
pads' box, the rule none.
