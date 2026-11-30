# Decoupling from the netlist (2026-11-29)

A trial agent took antmicro's hdmi-mipi-bridge from schematic to a
fab-released board in 13 minutes and would not sign it off electrically:
28 % of the capacitors within 3 mm of a supply pin against the designer's
72 %, a regulator's supply pin 29 mm from the nearest capacitor. Neither
way the tool offered helped: the constraints template's `near` entries
could not be kept, and `"decoupling_near": true` "did not show in the
numbers". From a schematic there is no designer's board to copy proximity
from, so the tool has to know which capacitor belongs at which pin.

The board: two TC358743 (BGA-64, 0.65 mm, 6 x 6 mm), four regulators
(IC1 to IC4, five pads), two more ICs with supply pins (U3, U6), 40
capacitors between a supply net and ground, four layers, 68 x 45 mm. All
numbers below are pad centre to pad centre from
`experiments/decoupling/caps.py` (every capacitor between ground and a net
with an IC supply pin against the nearest such pin; 36 of the 40, the four
regulator output capacitors have no `power_in` pin on their net), which
gives the same 72 % and 28 % as `score-kicad-board`.

## Diagnosis

**What the tool did.** `auto_decoupling` was on in every run: each
capacitor between a rail and ground got one relation, "within 2.5 mm, body
to pin, of the first supply pin of any IC on the rail" (5 mm for 4.7 uF
and more; values such as `C_10u_0603` did not parse, so every capacitor
here was a small one). `decoupling_near` changed that to every supply pin
at 1 mm and made near parts follow their anchors in the legaliser.

1. **No capacitor was anyone's.** "Any IC on the rail" lets all ten +3V3
   capacitors satisfy their relation at two ICs. Run 1: all ten at U3 and
   U6, none at the four regulators (IC3's pins 28 and 29 mm from the
   nearest). Run 3: both +5V capacitors at one of the two ICs, the other's
   pin 58.9 mm away. Of 32 supply pins with a capacitor on their net, 8
   (run 1) and 12 (run 3) had one within 3 mm; the designer's board 24.
2. **The pull ended at 3.5 mm.** 2.5 mm from the capacitor's body to the
   pin is kept at 3.0 to 3.5 mm pad to pad for an 0402, more with the pad
   on the rail turned away. Inside that the relation pulls nothing: run 1's
   capacitors at the BGAs sit 3.1 to 4.5 mm from their balls with the
   relation kept, a median of 3.5 mm. With `decoupling_near` (1 mm) the
   limit cannot be kept at a ball, so the capacitors are pulled all the
   way: 47, 58, 56 % at three seeds in a place check against 28, 42, 22 %
   without, and 42 % in run 3's layout. It did show; it could not seat a
   capacitor at each pin (point 1).
3. **The template's 1.5 mm is inside the package.** A ball of the BGA's
   second row lies 1.585 mm inside the courtyard and bodies keep 0.5 mm:
   2.085 mm from a capacitor's body at best, the figure the place check
   printed. Third-row balls (C3, C6, F4) allow 2.73 mm. 28 of the
   template's 40 entries were to balls.
4. **And a capacitor a constraint names is placed with the skeleton.** Any
   part a user relation names is a skeleton part (`pcb_placer::skeleton`),
   placed before the passives. With the template's 40 entries the skeleton
   had 62 parts instead of 22, and the capacitors ended 3.6 to 4.4 mm
   (body) from their balls: farther than without any entry. With feasible
   limits (below) a place check kept 14, 15 and 18 of 40 at three seeds
   with the skeleton race and 36, 37, 37 without it
   (`"skeleton_race": null`). That is why loosening to 3 and 4 mm in the
   trial still missed 13, different ones each time.

**The designer's board.** All 40 capacitors on the front, as the BGAs:
the 72 % is not back-side placement. At each BGA the 470 pF and 100 nF
0402s sit 2.2 to 3.0 mm from their second- and third-row balls, the
4.7 uF 0603s beside them at 2.7 to 3.5 mm; that needs the capacitors'
courtyards 0.2 mm or less from the BGA's, where the placer keeps 0.5 mm.
Four 100 nF (C27, C31 at C3; C30, C34 at B1) are 5.4 to 5.7 mm away. Each
regulator has a 10 uF 1.7 mm from its input pin, U3 and U6 a 100 nF at
2.7 mm on +3V3 and one at 2.0 mm on +5V. Two 100 nF and 47 pF pairs on
+3V3 are 6 to 11 mm from any supply pin. With the placer's 0.5 mm between
bodies about 22 of the 36 can come within 3 mm pad to pad (the six at
third-row balls cannot, a second capacitor at a ball hardly): 61 %.

## The mechanism

In `board_placer/decoupling.rs`, on by default (`auto_decoupling`), from
the netlist and the footprints only (docs/placer.md, "Decoupling"):

- **Seats.** Per rail the capacitors are dealt over the ICs with supply
  pins on it, largest value first, each to the IC with the fewest
  capacitors for its pins so far; a bulk capacitor to a regulator first
  where ICs are level; at an IC to its pins in turn, smallest first.
  Capacitors a user's relation holds at an IC count there. A supply pin is
  told by the pin's electrical type (`power_in`, `power_out`), by the
  net's name where the pad has none, and never by a logic input tied to a
  rail unless the rail has nothing else. Values are read out of fields
  such as `C_10u_0603`.
- **Distance.** The relation is pad to pad. Two limits were built and
  judged (below): **pull**, the closest the two footprints allow (the
  pin's depth in its IC's body, the bodies' spacing, the pad's depth in
  the capacitor's body: a QFN pin 1.2 mm, a second-row ball 2.5 mm, a
  third-row ball 3.2 mm), so that every capacitor is pulled until its
  package stops it; and **room**, the earlier 2.5 mm from the capacitor's
  body (5 mm for bulk), or the closest possible plus a grid step where
  the footprints do not allow 2.5 mm. The branch's head is **room**.
- **Report.** `board-placer.json`'s `decoupling` per seat; the verdict's
  `decoupling_at_pins` and one printed line per IC, measured on the board
  written: `decoupling U1: 12 capacitors 2.4 to 4.6 mm from their supply
  pins (pad to pad; the footprints allow 1.9 to 3.3 mm), the farthest C27
  from U1:C3`. Numbers, no score, nothing to miss.
- **Template.** `describe-kicad-board --constraints-template` writes
  `max_mm` 1.5 (3 for bulk) or what the footprints and the grid can keep
  where that is more (the pin's depth, the spacing, a capacitor's width
  for each one given the pin before it, a grid step, rounded up to
  0.5 mm): 3 and 3.5 mm at this BGA, 2 mm at a pin half a millimetre
  inside its package. Without the grid step a place check without the
  skeleton race missed 11 to 16 of the 40 by 0.07 to 0.5 mm, with it 3
  or 4. Under the skeleton race the entries are still missed (diagnosis,
  point 4): that is not fixed here.
- **Removed.** `decoupling_near` and `decoupling_mm` (a config that sets
  them is refused). Following the anchors in the legaliser on top of the
  seats gave 61, 58, 58 % against 56, 64, 64 % without (place checks,
  three seeds, pull).

Place checks of the trial board at seeds 1, 101, 201, capacitors of 36
within 3 mm:

| | seed 1 | 101 | 201 |
| --- | --- | --- | --- |
| before | 10 | 15 | 8 |
| before, `decoupling_near` | 17 | 21 | 20 |
| seats, room | 14 | 17 | 16 |
| seats, pull | 20 | 23 | 23 |
| seats, pull, near parts following their anchors | 22 | 21 | 21 |
| the designer | 26 | | |

## Judged

Off is main at 0aee6b8a, on is this branch; placer seeds 1, 101, 201.

### The trial board, full layouts with the defaults (run 1's brief)

`layout-kicad-board work bridge <out> auto work/layout.json
--placement-seed N`, three at once on three threads each, 1500 work
seconds, no row cut by the wall clock.

| seed | | KiCad unconnected | capacitors within 3 mm (of 36) | supply pins with one within 3 mm (of 32) | farthest pin of a seated IC |
| --- | --- | --- | --- | --- | --- |
| 1 | off | 0 | 10 (28 %) | 8 | IC3:3 29.2 mm |
| 1 | room | 0 | 17 (47 %) | 17 | 5.6 mm |
| 1 | pull | 0 | 20 (56 %) | 19 | 4.7 mm |
| 101 | off | 2 | 15 (42 %) | 16 | U3:8 33.2 mm |
| 101 | room | 2 | 16 (44 %) | 16 | 5.4 mm |
| 101 | pull | 0 | 21 (58 %) | 20 | 4.9 mm |
| 201 | off | 3 | 13 (36 %) | 12 | IC2:3 29.8 mm |
| 201 | room | 1 | 14 (39 %) | 14 | 5.5 mm |
| 201 | pull | 8 | 18 (50 %) | 17 | 6.0 mm |
| designer | | 0 | 26 (72 %) | 24 | |

Off's seed 1 is run 1 again (173 vias, 2459.9 mm). The supply pins still
far on our boards are those of U2 and U5 (TPD8S009, ESD arrays the tool
pulls to their connectors, 10 to 24 mm from a +3V3 capacitor; the
designer's are 10 mm away too): no capacitor is seated there, before or
now.

With either limit no regulator pin is left bare: the farthest capacitor
of a seated IC is 5 to 6 mm from its pin where a pin was 29 to 33 mm from
any. The share within 3 mm rises a little with room (35 to 43 % on the
mean) and clearly with pull (55 %); the designer's 72 % needs courtyards
closer than the placer's 0.5 mm. Completion: off is complete at one seed
of three, room at one (3 open items in all against off's 5), pull at two
(8 in all, all at seed 201). The brief's bar, complete at each seed, is
met by no side, main included.

### From-schematic projects

The KiCad demo sources are no longer under `benchmarks/real/external`, so
`benchmarks/from-schematic/run.py` finds no schematic. Instead the stored
imported projects of the eight demos that passed
(`build/from-schematic/<demo>/project`, the starter `layout.json`
unchanged) were laid out with main and with pull (room was not run on them):

| demo | off | on | capacitors within 3 mm, off to on |
| --- | --- | --- | --- |
| ecc83-pp | complete | complete | none |
| ecc83-pp_v2 | complete | complete | none |
| sonde xilinx | complete | complete | 0 to 0 % (median 3.9 to 4.5 mm; through-hole, 3.0 mm at best) |
| pic_programmer | complete | complete | 0 to 0 % (median 10.4 to 9.4 mm) |
| complex_hierarchy | complete | complete | 0 to 0 % (median 8.0 to 4.6 mm) |
| StickHub | complete | complete | 15 to 29 % |
| multichannel_mixer | complete | complete | 20 to 80 % |
| interf_u | complete | complete | none |

The `build/july-*` runs were not repeated.

### The tiers

The tier boards do not take their decoupling from the designer's board:
most have no `near` entries and rely on the automatic relations (the
short tier's place checks differ on 6 of the first 7 boards looked at;
MIDAS has 49 automatic seats). So the tiers are a real test of this
change, not an identity check.

`experiments/keep-arrangement/judge.sh short`, three seeds; the sweep
subset was not run.

| short tier, 12 boards | seed 1 | 101 | 201 | pooled |
| --- | --- | --- | --- | --- |
| unconnected, off | 3 | 6 | 2 | 11 |
| unconnected, pull | 8 | 5 | 8 | 21 |
| unconnected, room | 2 | 3 | 5 | 10 |
| strict passes, off | 10 | 10 | 10 | 30 |
| strict passes, pull | 9 | 9 | 9 | 27 |
| strict passes, room | 10 | 8 | 8 | 26 |

Pull: 3 boards worse, none better (WLED_Matrix 8 to 15 items over the
seeds, MIDAS 3 to 5 and its strict passes 2 to 0, reCamera 0 to 1). Room:
2 boards better (WLED_Matrix 8 to 5, MIDAS 3 to 2), 2 worse (framework
0 to 2 at one seed, OpenFC 0 to 1 at one seed), strict passes lost on four
board-seeds (USB_Keypad, framework, MIDAS, OpenFC, one each) and gained
on none.

## Verdict

- The diagnosis stands and the seats cure its worst part: no supply pin
  is left without a capacitor, on the trial board and on the stored
  from-schematic projects.
- **Neither limit meets the merge rule.** Pull loses the short tier
  outright (11 to 21 unconnected). Room keeps the unconnected items (11
  to 10) and loses four strict passes of 30, each by one or two items at
  one seed; whether that is the seats or the tier's seed noise was not
  measured (no off-against-off run, no sweep subset).
- What would settle it: the sweep subset for room at three seeds (about
  five hours), and room with the seats but each capacitor free to take
  any pin of its IC, to tell the dealing from the distance.
- Not done: capacitors a `near` entry names are skeleton parts and end
  farther from a BGA than unnamed ones; taking them out of the skeleton
  touches every tier board with `near` entries and needs its own
  judgement. `pcb-placer`'s `follow_anchors` has no caller left. On a
  panel of different boards sharing a rail's name a seat can pair a
  capacitor with another board's IC; that relation is dropped when the
  sub-boards are split.

## Follow-up: seat-free, and what the lost passes are (2026-11-30)

**Seat-free** (commit "decoupling experiment (seat-free)", the branch's
head, made to be dropped): a capacitor is dealt to an IC as before, but
where the IC has several supply pins on the rail it is near whichever is
nearest (body to pin, the room limit).

| short tier, 12 boards | seed 1 | 101 | 201 | pooled |
| --- | --- | --- | --- | --- |
| unconnected, off | 3 | 6 | 2 | 11 |
| unconnected, room | 2 | 3 | 5 | 10 |
| unconnected, seat-free | 5 | 7 | 3 | 15 |
| strict passes, off | 10 | 10 | 10 | 30 |
| strict passes, room | 10 | 8 | 8 | 26 |
| strict passes, seat-free | 9 | 9 | 9 | 27 |

Seat-free loses USB_Keypad (seed 101), framework (seed 201) and MIDAS
(seed 1; 3 to 8 items over the seeds) and gains nothing: freeing the pin
is no cure. On the trial board no IC has two typed supply pins on a rail,
so seat-free places it byte for byte as room does: the room rows above
stand (0, 2, 1 unconnected; 47, 44, 39 % within 3 mm; 17, 16, 14 pins of
32 covered).

**The four board-seeds room lost**, from the stored results:

| board, seed | what is open or new | at a seated supply pin or capacitor? |
| --- | --- | --- |
| USB_Keypad, 101 | nothing open; one `connection_width` on the GND zone | no |
| framework, 201 | J1:A2 to U1:4 and J1:A3 to U1:5 (TC1_TX1+/-) | no: a signal pair of U1; U1's one seat is at pin 22 |
| MIDAS, 201 | U104:33 to U106:K5 (MEM_RST_N) | no: a signal between two seated ICs |
| OpenFC, 101 | two +3.3V tracks (B.Cu, In3.Cu) not joined | on a seated rail, between tracks, not at a pad |

None is a supply pin walled in by its capacitor. Framework says most: it
has one decoupling capacitor and one supply pin, its relation changed
only from "body within 2.5 mm" to "pad within 2.9 mm" of the same pin,
and the board lost a pass at one seed in room and in seat-free alike. A
change that small moving a strict pass says the short tier's strict count
answers to any perturbation of the placement; three seeds of twelve
boards do not separate the seats from that.

## The sweep subset decides: the seats are not merged (2026-11-30)

Room (seat-free reverted) against main 0aee6b8a on the 25 boards of
`experiments/keep-arrangement/sweep-subset.json`, `judge.sh sweep`, both
sides run after the nightly, no row without a result.

| seed | unconnected off -> on | per cell off -> on | strict off -> on | pass off -> on | first open off -> on | work s off -> on |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 681 -> 807 | 500.8 -> 568.8 | 12 -> 12 | 11 -> 11 | 965 -> 1086 | 23986 -> 23689 |
| 101 | 645 -> 783 | 413.0 -> 537.6 | 10 -> 9 | 9 -> 8 | 964 -> 1045 | 23887 -> 22745 |
| 201 | 683 -> 753 | 454.1 -> 551.1 | 11 -> 11 | 10 -> 10 | 1035 -> 1135 | 22903 -> 24028 |
| pooled | 2009 -> 2343 | 1367.9 -> 1657.6 | 33 -> 32 | 30 -> 29 | 2964 -> 3266 | 70777 -> 70461 |

Worse at each seed, beyond main's spread (645 to 683): +17 %. 3 boards
better, 12 the same, 10 worse. The boards that move most, summed over the
seeds: OpenESC-30x30 4in1 233 to 398, MegaDrive 107 to 174, OpenRX panel
232 to 294, nonSNES 24 to 55, protoesp 3 to 7; better: eurorack-pmod 25
to 13. What is open on the four that lose most is signal nets, not the
seats: 4in1 161 to 266 signal items and 72 to 132 on rails, 20 of the 398
touching a seated capacitor's pad or its supply pin; OpenRX 217 to 261
signal, 7 of 294 at a seat; MegaDrive 102 to 166 signal, 1 of 174 at a
seat; nonSNES 15 to 46 signal, 1 of 55. A capacitor held at every IC
takes the room at the ICs that the signal escapes need.

So the seats (in either distance, with or without the pin free) are not
merged; they stay on branch `decoupling`. What is merged is the part that
changes no placement (branch `decoupling-report`):

- the verdict's `decoupling_at_pins`, the `decoupling <IC>:` lines and
  `board-placer.json`'s `decoupling`, computed over main's relations: each
  capacitor the tool pulls with the supply pin it ended nearest to, per IC
  the count and the distances, and the ICs that are a candidate and got
  none (`decoupling IC3: none of its rail's capacitors lies nearer to
  IC3:1 than to another IC's supply pin`): the trial's bare regulators are
  now said, not cured;
- the template's limits the footprints and the grid can keep.

Not in it: the value parsing (it moves `C_10u_0603` to the bulk limit and
with it placements), the seats, and the removal of `decoupling_near` and
`decoupling_mm`, which stay.
