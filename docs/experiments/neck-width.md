# Power tracks at 0.127 mm under a 0.5 mm class (2026-12-22)

Branch `neck-width`, from main `145b062a`. A user of the tool routes five
two-layer boards with `net_classes: [{"name": "Power", "nets":
["3V3_DUT", "GND"], "track_width_mm": 0.5}]` and finds power tracks of
0.127 mm on two of them. They ask for a minimum track width per net class.

Scripts and outputs: `build/scratch/neck-width/` (`duts.sh`, `run.sh`: the
runs; `seg.py`, `pads.py`, `sum.py`, `cmp.py`: the measurements).

## Where the thin segments came from

Main's binary writes the user's boards of esp32-c3 and esp32-s2 again byte
for byte, so these are the user's segments. All are the router's own necks:
within `neck_reach` (1.5 mm) of the centre of a pad narrower than the
class's track plus its clearance (0.5 + 0.2 mm here) the search uses the
board's neck width, the project's `min_track_width` of 0.127 mm. Nothing
asked whether the class's track fits there.

| Board, net | Thin track | Pad | Room at the pad |
|---|---|---|---|
| esp32-c3 GND | 26 segments, 11.2 mm, x 76.3 to 78.8, y 44.0 to 46.5 | U2.19, the module's ground pad in nine pieces of 0.7 x 0.7 mm, 0.35 to 0.45 mm apart; 0.7 is less than 0.7 only by the rounding of the box | no other net's copper between the pieces: 0.5 mm fits, all of it |
| esp32-s2 GND | 5 segments, 2.2 mm, around (70.3, 52.3) | U2.30 (0.4 x 0.8 mm at 0.85 mm pitch), linked to the ground pad U2.64 beside it | the other neighbour's copper is 0.65 mm from the pad's centre: up to 0.9 mm by the clearance, so 0.5 fits, all of it |
| esp32-s2 3V3_DUT | 2 segments, 2.2 mm, (81.55, 39.36) to (80.18, 37.73) | U2.3 (0.4 x 0.8 mm at 0.85 mm pitch) between U2.2 (GND, in the pour) and U2.4 | 0.9 mm by the clearance at the pad; past the pad the track runs diagonally by U2.4's corner, 0.354 mm from its line: 0.307 mm there. The neck ran on for 1.8 mm behind the pad's edge |

The other three boards have pads as narrow, but no neck on a power net.

**The reason for the zone.** The search keeps a map per width; the neck is
one more class, not a width per place. It also lets a net leave a
fine-pitch row where its class cannot. Both stay: the change is on the
emitted copper.

## Part 1: a neck as wide and as short as its place asks

`board_router/neck_widen.rs`, a pass over the emitted routes of every net
and board, before the supplies are widened. Every track under its class's
width takes, in pieces of 0.25 mm, the widest width that keeps the final
model check's clearances, at most the class's. The rule is in
[router.md](../router.md#necks-at-narrow-pads).

What the records gave: the supplies' widening
([power-width.md](power-width.md)) starved thermal spokes and cut pours
where a track grew beside a poured pad, because the pour model counted the
fill with the narrow track. So a piece comes no closer to a poured pad's
spokes than the net's copper is, and keeps open a passage of another net's
fill that was open. The first version of that second rule held the 3V3_DUT
neck at 0.2 mm for no reason (a "passage" to the net's own pad, and one to
a pad behind another track); only the nearest copper on each side counts
now, and copper the net joins within 3 mm bounds no passage.

## Part 2: `min_track_width_mm`

A floor per entry of `net_classes`, a rule and not a preference; unset, no
floor. Above the class's track width (or, where the entry names none, above
the width a net of it has) it is a config error, exit 2.

Where it holds:

| Pass | How |
|---|---|
| first route, trouble repair, clean-up, escapes, corridors, straightening | the net's neck class has the floor's width (`NetRules::width_floor`, as for a custom rule's minimum) |
| the pads' stubs, and the stubs necked off another net's copper | the same neck width |
| part 1's widening, the supplies' widening, its undoing | never under the routed or the class's width |
| the narrow-signal step | floored per net (new) |
| a ball grid's fan-out stub | floored (new) |
| a pair's coupled run | raised to the larger floor of its two nets (new) |
| length pass | meanders at the routed track's width |
| copper reuse | a track under the floor is not kept (new) |
| neck repair, its hatch variants | tracks at the floor where it is wider than the minimum connection (new); the round-contact bridge is not drawn for a net whose floor is wider (new) |
| open repairs | plane escape and pad bridge kept a net's floor already; the terminal launch does now (new) |

Not changed: `via_in_pad.rs` (`enclosed_of`) judges whether a pad is closed
at the board's neck width, not the net's floor. It draws no track.
The board's own tracks in keep mode stay as the input has them.

**KiCad holds it too.** The result's `.kicad_dru` gets
`(rule "pcb-maker min_track_width Power" (condition
"A.hasNetclass('Power')") (constraint track_width (min 0.25mm)))`. Checked
with kicad-cli 10: a segment set to 0.49 mm by hand under a floor of 0.5 is
a `track_width` error that names the rule. KiCad takes the last rule that
matches, so ours stands behind a fab's general minimum, but ahead of the
project's rules where one of them sets a width of its own (an opt, a
maximum, a larger minimum). There KiCad's DRC keeps the project's rule, and
only the router holds the floor.

**An open under a floor** is in the verdict's reason with the net, the
class, the floor and the pads (`verdict/width_floor.rs`).

**Thin power tracks.** `power.thin-track` and the verdict's line on the
power paths name no net that is nowhere narrower than its floor.

## The five boards

Status complete, no unconnected item, no DRC finding and no parity issue in
KiCad's report in every row of the table. Under 0.5 mm: length, then the
net's narrowest width.

| Board | Run | 3V3_DUT under 0.5 | GND under 0.5 | Vias | Copper mm | Routing work s |
|---|---|---|---|---|---|---|
| esp32-esp32 | before = part 1 = floor 0.25 = floor 0.5 | 0 (0.5) | 0 (0.5) | 43 | 1368 | 22.1 |
| esp32-s2 | before | 2.16 mm (0.127) | 2.20 mm (0.127) | 55 | 1412 | 25.3 |
| | part 1 | 1.08 mm (0.30) | 0 (0.5) | 55 | 1412 | 25.3 |
| | floor 0.25 | 1.08 mm (0.30) | 0 (0.5) | 50 | 1428 | 23.7 |
| | floor 0.5 | 0 (0.5) | 0 (0.5) | 50 | 1426 | 24.6 |
| esp32-s3 | before = part 1 = floor 0.25 = floor 0.5 | 0 (0.5) | 0 (0.5) | 51 | 1423 | 22.9 |
| esp32-c3 | before | 0 (0.5) | 11.21 mm (0.127) | 37 | 1327 | 24.5 |
| | part 1 | 0 (0.5) | 0 (0.5) | 37 | 1327 | 24.5 |
| | floor 0.25, floor 0.5 | 0 (0.5) | 0 (0.5) | 39 | 1300 | 25.7 |
| esp32-c6 | before = part 1 = floor 0.25 = floor 0.5 | 0 (0.5) | 0 (0.5) | 37 | 1341 | 21.7 |

"=" is equality of the figures in the row, not of the files.

The largest floor that completes each board is the class's own 0.5 mm, the
most a floor may be. With class and floor both at 1.0 mm esp32-s2 stays
open: "3V3_DUT is held to net_classes[Power].min_track_width_mm 1: no way
out at that width at U2.3, open at C5.1", after 309 s of routing work. The
advice there first named a terminal launch of 1.0 mm that the copper check
refuses; such a launch is no longer proposed.

These boards still have their vias in the exposed pads. Without them more
rests on the tracks into those pads; that combination was not run.

## The sweep boards

Ten sweep boards, then the nightly's short tier. Before: the night of
2026-12-22 (main's code). After: part 1 alone. "Open" is KiCad's
unconnected items, with the new findings behind it. The thin track is
the track under the width of the project's Default class, whatever its net.

| Board | Before: status, open, new | After | Default mm | Thin before mm | Thin after mm | Copper mm | Vias | Work s |
|---|---|---|---|---|---|---|---|---|
| BAGEL-MK1.1-Avocado | complete 0 | complete 0 | 0.127 | 108.8 | 14.8 | 1927 / 1927 | 243 / 243 | 256 / 256 |
| MIDAS-MK2 | complete 0 | complete 0 | 0.127 | 0.0 | 0.0 | 4767 / 4767 | 370 / 370 | 413 / 413 |
| TelemetryOnboard | complete 0 | complete 0 | 0.25 | 175.9 | 36.9 | 2620 / 2620 | 135 / 135 | 426 / 426 |
| qfwfq | complete 0 | complete 0 | 0.25 | 47.6 | 3.6 | 2821 / 2821 | 50 / 50 | 536 / 536 |
| homebrew_486 | complete 0 | complete 0 | 0.2 | 300.2 | 24.2 | 27607 / 27610 | 1128 / 1128 | 1071 / 1071 |
| little_red_rover | complete 0 | complete 0 | 0.25 | 315.1 | 178.3 | 3105 / 3109 | 125 / 125 | 392 / 392 |
| mainboard | complete 0 | complete 0 | 0.2 | 247.3 | 15.5 | 4117 / 4447 | 205 / 141 | 394 / 591 |
| silkscreen_pcb | complete 0 | complete 0 | 0.2 | 98.3 | 23.1 | 4346 / 4346 | 230 / 230 | 326 / 326 |
| ULK | complete 0 | complete 0 | 0.2 | 0.0 | 0.0 | 3282 / 3282 | 110 / 110 | 246 / 246 |
| ligra_back | complete 0 | complete 0 | 0.25 | 0.0 | 0.0 | 732 / 732 | 8 / 8 | 79 / 79 |
| 1337-v4.0 | complete 0 | complete 0 | 0.2 | 13.7 | 4.9 | 1412 / 1412 | 56 / 56 | 605 / 609 |
| PCB | complete 0 | complete 0 | 0.1 | 0.0 | 0.0 | 1713 / 1713 | 86 / 86 | 551 / 551 |
| USB_Keypad | incomplete 0 connection_width 8 | incomplete 0 connection_width 8 | 0.127 | 0.0 | 0.0 | 2053 / 2053 | 130 / 130 | 1140 / 1140 |
| WLED_Matrix | incomplete 1 connection_width 2 | incomplete 1 connection_width 2 | 0.127 | 0.0 | 0.0 | 2529 / 2529 | 154 / 154 | 1418 / 1418 |
| framework_mobo_lefthalf | incomplete 0 clearance 2, hole_clearance 4 | incomplete 0 clearance 2, hole_clearance 4 | 0.15 | 170.8 | 21.9 | 1268 / 1268 | 111 / 111 | 366 / 368 |
| MIDAS-MK1.1-revA | complete 0 | complete 0 | 0.09 | 0.0 | 0.0 | 4808 / 4808 | 151 / 151 | 1420 / 1420 |
| OpenFC | complete 0 | complete 0 | 0.09 | 0.0 | 0.0 | 1225 / 1225 | 152 / 152 | 279 / 279 |
| reCamera_S101_v1.1 | complete 0 | complete 0 | 0.1016 | 0.0 | 0.0 | 655 / 655 | 83 / 83 | 247 / 247 |
| spell_tome_bottom | complete 0 | complete 0 | 0.2 | 0.0 | 0.0 | 214 / 214 | 7 / 7 | 30 / 30 |
| eternal-keypad | complete 0 | complete 0 | 0.254 | 0.0 | 0.0 | 2817 / 2817 | 32 / 32 | 136 / 136 |
| main | incomplete 0 clearance 8 | incomplete 0 clearance 8 | 0.25 | 0.0 | 0.0 | 2601 / 2601 | 38 / 38 | 987 / 987 |
| Blue_Line | complete 0 | complete 0 | 0.2 | 0.0 | 0.0 | 230 / 230 | 26 / 26 | 11 / 11 |

No board loses completion, an item or a finding: 18 of 22 complete before
and after, the other four with the same findings. Thin track falls from
1478 to 323 mm.

Castor and Pollux's mainboard is another route (vias 205 to 141, copper
4117 to 4447 mm, work 394 to 591 s). The logs part after the first
widening: the refinement starts from the widened copper, finds 5 pour pads
cut off where it found 3, and routes on from there.
It also has one more `copper_sliver` warning, and more
starved pads connected solid.

With part 2 in the binary and no floor set, ten boards (the user's five,
1337, spell_tome, framework_mobo, ULK, Blue_Line) are byte for byte those of
part 1. The other 17 were not run with it.

## What is left

- Little Red Rover keeps 178 mm of thin track; why was not looked into.
- `via_in_pad.rs` (`enclosed_of`) should judge with the net's floor.
- A floor together with the exposed pads' vias forbidden was not run.
- A layout under a floor that cannot be met spends its full budget (309 s
  on esp32-s2) before it says so.

