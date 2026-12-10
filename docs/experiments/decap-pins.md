# Decoupling at the pins: the trial's gap, measured again (2026-12-10)

The trial of 2026-12-09 reported supply pins with a capacitor within 3 mm
(`score-kicad-board`'s `decoupling.within_3mm`) as 27 % on our aioc
against 82 % on the designer's, 24 % against 59 % on smartknob. This
package was to find why the tool's capacitors end farther from the pins
and make the placer cure it. Outcome: the 27 against 82 was a measuring
difference, the gap that is left is smaller (22 % against 34 % of the
supply pins over ten boards; its causes are counted below), two placer
changes were built and neither raised the measure, and nothing in the
placer changed. `experiments/decoupling/pins.py` is the diagnosis script.

## The measure

`decoupling.within_3mm`: every IC supply pin against the nearest capacitor
of at most 1 uF on its rail (a regulator's pins against its bulk
capacitors too), pad centre to pad centre.

The trial's binary (main at df859d9a) did not read a part's value from a
KiCad 6/7 board (`fp_text value`), so on a designer's older board every
capacitor counted as a small one; on our KiCad 10 board the 4.7 uF ones
did not. 54e761b7 (the value read from `fp_text`, made for
`economy.unique_parts`) removed the difference. With main at 5fdd6bfe on
both boards:

| board | ours (trial's layout) | designer | trial's report, ours against designer |
| --- | --- | --- | --- |
| aioc | 3 of 11 (27 %) | 3 of 11 (27 %) | 27 % against 82 % |
| smartknob | 4 of 17 (24 %); seed 2: 3 (18 %) | 10 of 17 (59 %) | 24 % against 59 % |
| lumenpnp | 2 of 50 (4 %) | 1 of 52 (2 %) | 4 % against 2 % |
| bitaxe | 15 of 39 (38 %) | 13 of 39 (33 %) | 39 % against 36 % |
| opentendo | 0 of 13 | 0 of 13 | not given |
| kolibri | 12 of 22 (55 %); seed 101: 17 (77 %) | 16 of 24 (67 %) | not given |

aioc's designer has all six capacitors within 3 mm of a supply pin; four
are 4.7 uF, which the measure counts at a regulator's pins only, and its
regulator's footprint has eleven pads (nine pins and two paste apertures)
where the measure's regulator has at most eight.
Ours has two of the six within 3 mm (three 4.7 uF on the other side, 3.2
to 5.1 mm away). So the board is not as well decoupled as the designer's,
and the measure does not show it.

The nightly's short tier of 2026-12-10 (main 8ded3bf6), the same binary on
both sides:

| board | ours | designer |
| --- | --- | --- |
| MIDAS-MK1.1 | 14 of 46 (30 %) | 29 of 46 (63 %) |
| OpenFC | 2 of 37 (5 %) | 7 of 37 (19 %) |
| WLED_Matrix | 2 of 4 | 4 of 4 |
| framework_mobo_lefthalf | 0 of 3 | 1 of 3 |
| USB_Keypad | 2 of 4 | 2 of 4 |
| 1337-v4.0 | 1 of 8 | 0 of 8 |

The other six boards have no capacitor the measure counts. Over the six
trial boards and the first four of this table: 54 of 242 supply pins
(22 %) on ours, 84 of 246 (34 %) on the designers'. The gap is on the
boards whose designer put a capacitor at each pin of a fine-pitch IC
(smartknob, MIDAS, OpenFC, WLED_Matrix); on the others there is none.

## Where the pins without a capacitor are

`pins.py` on the layouts above (the six trial boards, MIDAS, OpenFC,
WLED_Matrix, framework), each supply pin of the measure (243: the
script's rails give kolibri one pin more than the score's):

| cause | pins | whose |
| --- | --- | --- |
| a capacitor within 3 mm | 54 | |
| no capacitor of at most 1 uF on the pin's rail | 66 | the netlist's and the measure's; the designers' boards have the same pins (OpenFC 30, lumenpnp 15) |
| the pin is not one the tool pulls capacitors to: a second or later supply pin of its IC on the rail | 59 | the placer: the anchors are each IC's first pin |
| the pin is an anchor, a capacitor is pulled and ended outside its limit (2.5 mm body to pin, 5 mm for bulk) | 23 | the placer: up to nine capacitors at one pin (lumenpnp; eight on MIDAS and kolibri, five at smartknob's U5:18) |
| the pin is an anchor, the capacitor is inside its limit and 3.0 to 3.6 mm away pad to pad | 22 | the placer's limit against the measure's |
| the pin is an anchor, the rail's capacitors all went to other ICs | 17 | the placer: any IC of the rail will do |
| the nearest capacitor is on the other side | 2 | the side assignment |

Every capacitor between a rail with an IC supply pin and ground was
pulled, but three of MIDAS's that its constraints hold; none was pulled
to a pin of another rail. The 59 include pins no capacitor can reach on
a rail with fewer capacitors than pins.

## What was tried

Place checks (`place-kicad-board`, 2 threads) of aioc, smartknob, bitaxe,
kolibri (the trial's projects) and MIDAS, OpenFC, WLED_Matrix (the short
tier's inputs), then `score-kicad-board` on the placed board. Supply pins
with a capacitor within 3 mm, of 176, at the default seed:

| | aioc | bitaxe | kolibri | MIDAS | OpenFC | smartknob | WLED | all |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| main | 3 | 13 | 15 | 12 | 1 | 5 | 2 | 51 |
| pins dealt | 3 | 13 | 17 | 18 | 1 | 5 | 3 | 60 |
| pins dealt, 2.9 mm pad to pad | 2 | 11 | 16 | 9 | 1 | 6 | 2 | 47 |
| `decoupling_near` (the existing switch) | 4 | 12 | 17 | 18 | 2 | 8 | 4 | 65 |
| the designer | 3 | 13 | 16 of 24 | 29 | 7 | 10 | 4 | 82 of 178 |

**Pins dealt.** The small capacitors of a rail dealt in rounds (one for
each IC, then one for each IC with a second pin, and so on), a capacitor
of round r pulled to the r-th pin of whichever IC it ends at, an IC's
pins taken far apart first. Only the pins were dealt, the ICs stayed
free (dealing the ICs lost on 2026-11-30, [decoupling.md](decoupling.md)).
It changes a board only where a rail has more small capacitors than ICs:
aioc, bitaxe, smartknob and OpenFC placed byte for byte as before; the
candidate pins went from 18 to 37 on MIDAS, 11 to 22 on kolibri, 1 to 4 on
WLED_Matrix. On those three, at placer seeds 1, 101, 201:

| | kolibri (22 pins) | MIDAS (46) | WLED (4) | pooled (216) |
| --- | --- | --- | --- | --- |
| main | 15, 17, 15 | 12, 19, 25 | 2, 4, 3 | 112 (52 %) |
| pins dealt | 17, 18, 17 | 18, 14, 12 | 3, 4, 2 | 105 (49 %) |

Main alone spans 12 to 25 of 46 on MIDAS over three seeds: one capacitor
at the BGA's ten +3V3 balls is five pins, and whether one goes there is
the IC choice, which the dealing leaves as it was. The capacitors did end
nearer to the pin each was pulled to (within 3.0 mm of it, seeds 1 and
101: MIDAS 19 and 23 to 21 and 27 of 45, kolibri 19 and 19 to 23 and 30 of
38, WLED 2 and 1 to 4 and 6 of 11), but the measure did not follow. In a
layout of MIDAS (the short tier's row, one run) main's 156 of 156
connections, 277 vias and 4107 mm became 155 of 156, 230 vias and
3607 mm: one connection open on a board that completes on main. Removed.

**The limit pad to pad.** The same with the relation measured from the
capacitor's pad on the rail, 2.9 mm (or what the footprints and the grid
allow), in place of 2.5 mm from its body. Lower on four boards of six at
the one seed run. A likely reason, read in the code and not measured:
the legaliser picks a part's spot and angle without its near relations
unless `follow_anchors` is on, and a relation from a pad depends on the
angle where one from the body does not. Removed.

## What is left

- The cause with the most leverage is the IC a capacitor goes to: an IC
  left without (17 pins here, and the seed spread above). Holding a
  capacitor at every IC is the bet of 2026-11-30 and cost the sweep
  subset 17 % more unconnected items. Not tried: starting each capacitor
  at a different IC in the global placement without holding it there.
- Any change to the decoupling relations needs several placer seeds on
  the boards it moves: one seed of MIDAS says nothing.
- The measure counts no capacitor above 1 uF at a pin that is not a
  regulator's, and a regulator is an IC of at most eight pads: aioc's
  designer scores 27 % with every capacitor at a pin.
- `decoupling_near` is still a switch; it had the highest count at the
  one seed above and was not run at more.
