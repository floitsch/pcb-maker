# Net-tie footprints: a pad inside another net's pad (2026-12-03)

Trial 2026-12-03 (greatscottgadgets/cynthion-hardware): every run kept 8
unconnected items on four current-sense resistors,
`cynthion:R_0603_1608Metric_Current_Sense`: solder pads 1 and 4 (0.8 x
0.95 mm rounded rectangles), sense pads 2 and 3 (0.15 x 0.5 mm strips)
lying inside them with the inner edges flush, `(net_tie_pad_groups "1, 2"
"3, 4")`. The verdict offered a `via_in_pad` patch; that run printed `no
via size keeps its clearances` and returned the same board.

## Cause

The lowering made each pad an obstacle of its net. A sense pad has no
point that keeps its track's clearance from the solder pad around it, so
the router's access was `no_legal_access` and the via-in-pad plan listed
the pads as closed, whatever the footprint declares. The existing net-tie
handling covered a tie's copper graphic (`net_tie_copper`), not pads that
touch each other.

## What KiCad does (kicad-cli 10.0.8)

Hand-made boards of that footprint, one track variant per copy, 4 or 5
rotations, 3 runs each (the generators were `gen.py`, `gen2.py`, `gen3.py`
under `build/scratch/net-ties/probe`, not kept in the tree):

| Case | Outer pad a rectangle | Outer pad a rounded rectangle |
| --- | --- | --- |
| The two pads, declared | no finding | no finding |
| The two pads, undeclared | `shorting_items`, `solder_mask_bridge` | the same |
| Track of the sense net from the sense pad across the flush edge, 0.08 to 0.25 mm wide | no finding (0 of 180) | `shorting_items` at random: 80, 83 and 94 of 180 in three runs of one file |
| Track of the sense net beside the solder pad, not touching the sense pad | no finding where the nearest point of the solder pad lies on the sense pad's edge, else `clearance` | `clearance`, always |
| Track of the sense net crossing the solder pad from outside | `shorting_items` | `shorting_items` |
| Any such track, undeclared | `shorting_items` | `shorting_items` |

KiCad's exclusion (`DRC_ENGINE::IsNetTieExclusion`) asks whether the
collision's position lies in a pad of the track's net of that footprint;
for a rounded rectangle that position is not stable. The designer's board
has 4 `shorting_items` on its 8 sense tracks.

## The rule

Two pads of one footprint and of two nets whose copper touches on a layer
are mates (`OwnCopper::mates`), declared or not. A pad its mates wall in
gets the exits a pad walled by a copper graphic gets
(`lower/own_copper.rs`): straight corridors from its centre across the
mate, fenced. The mate's obstacle is cut back by the corridors (model
only), the fence carries the mate's net, vias keep out. The verdict sets
apart KiCad's findings between the mate (by uuid) and the tracks in the
corridors (`walled_pads`, `tie_declared`), and run.py's strict rule takes
them as the footprint's (`tied_pad_crossing`). The via-in-pad plan no
longer lists such pads as closed.

Advice: a closed pad no via size fits in is recorded
(`vias_in_pads.closed[].no_via_fits`); the `via_in_pad` patch and the
opt-in sentence are offered only for pads a via fits in.

## Census (stored data)

`build/scratch/net-ties/census.py` over the 109 sweep sources of the
nightly of 2026-12-03 (pad boxes, so touching is an upper bound): 21 boards
have a footprint that declares a net tie (13 boards) or has touching pads
of two nets (9). None of them has an open item or a closed pad at such a
footprint in the sweep; the designer tier has one (OpenESC-30x30's U4).
Of the trial boards (the first 40 board files of trials 1128 to 1130, and
1203's) cynthion has a pad inside another net's pad; pico-ice (trial
1128) declares bridged solder jumpers, no pad inside another.

## Known limits

- The track may turn inside the corridor's free strip a few hundredths of
  a millimetre before it has the outer pad's clearance: KiCad then reports
  a `clearance` between that pad and the track (cynthion, 150 s of work: 4
  such findings, 0.106 to 0.122 mm of 0.127). They are set apart with the
  crossing's.
- A mate on several copper layers (a through-hole pad around an SMD one)
  walls nothing: the inner pad stays as before.
