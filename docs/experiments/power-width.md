# Thin power tracks the review finds on our layouts (2026-12-16)

Branch `power-width`, from main `cb4ce8b2`. The design review
([design-review.md](../design-review.md)) reports `power.thin-track` on
47 of the tool's layouts where the designer's board of the same project
has no such finding. The rule fires on a net on a power path that runs
30 % of its track at 1.8 times its narrowest width or wider and has 2 mm
or more at that narrowest width: a neck. The earlier rounds
([power-copper](power-copper.md), [power-paths](power-paths.md)) widen
the routed copper where it has room and left the rest thin.

Scripts and outputs: `build/scratch/power-width/` (`scripts/census.py`,
`tab.py`, `show.py` over the night's layouts; `scripts/route.py`,
`why.py`, `cmp.py` for the route-mode runs; `census.json`; the runs
`dbg`, `dbg2` (before, with the debug lines), `base` (before, main's
binary), `a3` (after), `a2` (the version replaced); `widen-debug.patch`,
the debug lines the census of reasons was made with).

## Census

**What is reported.** The night of 2026-12-16 (`build/nightly/2026-12-16/sweep`,
layouts from the schematics): all 47 boards still have the finding, 221
findings, 5168 mm of track at the nets' neck widths.

**How the designer carries the same net** (the net of the same name on
the designer's board; its width at half its track length against our
neck and our least supply width, twice the class's):

| the designer's track | findings | boards | of them the designer also pours the net |
| --- | ---: | ---: | ---: |
| at our least width or wider | 86 | 27 | 18 |
| between our neck and our least width | 79 | 24 | 34 |
| no wider than our neck | 39 | 13 | 9 |
| none: a pour alone, or no copper | 17 | 5 | 11 |

- 39 findings (on 6 boards every one) are on nets the designer draws
  no wider than our neck, at one width: the rule does not report a net
  drawn thin throughout, so the designer's board is silent and ours is
  not *because* part of the net was widened. That is no measuring
  difference to repair in the rule (a neck is a neck), but those 39 do
  not say the designer's copper is wider than ours.
- On 165 the designer's track is wider than our neck, on 86 as wide as
  our least width or wider.
- The designers pour 72 of the 221 nets, our layouts 14.

**Why the track stayed thin.** A first census by geometry over the 47
layouts (`census.py`: the room to the next track, via and pad on both
sides of each thin sample) found room for the least width beside 73 % of
the thin track, so the track is not thin for lack of room between other
copper. The reason is the widening's own: debug lines per piece left at
the class's width (`widen-debug.patch`, not committed: what was not
tried, or what the last check named) on 17 of the 47 boards, route mode
on the night's placements, the nets on a power path, 1131 mm:

| reason | mm | share | boards |
| --- | ---: | ---: | ---: |
| not tried: within the reach of a pad in another net's pour (its thermal spokes) | 794 | 70 % | 12 |
| another net's track on both sides (or on one and no room on the other) | 218 | 19 % | 12 |
| another part's pad | 66 | 6 % | 12 |
| a board cutout or the edge | 27 | 2 % | 3 |
| another net's via | 25 | 2 % | 9 |
| holes, a narrow pad of the net | 2 | 0 % | 3 |

Not among the kinds on these boards: a net routed at the signal width
because nothing asks (each net with a finding is recognised and partly
widened, that is what the rule needs to fire), a net the recognition
does not see (the rule cannot fire on one), a track counted where a pour
carries the net (14 of 221 nets are poured on our side).

By eye (`show.py`): ULK's `+1V5`, 106 mm along a row of switches, 50 mm
at 0.2 mm in the night's layout. Its widened stretches lie between the
switches; each thin stretch of 3 to 5 mm passes a switch's ground pad at
1.0 to 1.05 mm with nothing else within 1.2 mm on either side. The ground
is poured, the pad has thermal spokes, and the widening did not try a
piece within 1.5 mm of such a pad (the gap and the bridge width, 1 mm at
KiCad's defaults, the half width, the clearance and 0.1 mm), all round
the pad. The router's guard keeps a track out of the four spokes'
corridors only (`guards.rs`), so tracks pass poured pads at just that
distance all over a board with a ground pour.

## What was built

**Beside a poured pad a net on a power path grows where it comes no
closer to the pad** (`supply_widen.rs`, `nearer_pad`; docs/router.md,
"Supply widths"). A step of a piece (a width, and the side it grows to)
is dropped where its copper comes within the spokes' reach of a pad in
another net's pour *and* closer to that pad than the net's routed track
on the layer is anywhere. So:

- a piece that passes a pad at the guard's distance grows away from
  it: its near edge stays where the routed track's was, and the fill
  between the pad and the track is what the router left;
- a piece farther from the pad than the track's closest point is
  widened to both sides until it is as close;
- between two such pads the track keeps the class's width;
- every pad is still kept clear of all round for a supply that is on no
  power path: a board without a piece of a power path within a poured
  pad's reach is written byte for byte as before.

No knob. A project's net class or custom width rule takes the net off
the list as before.

**Tried first and replaced: held off the four spokes only.** The spokes
as lines in the frame KiCad builds them in (`Board::pad_spokes`), a
piece admitted wherever it kept half the bridge width, the clearance and
0.1 mm from each, or came no closer to a spoke than the routed track.
On the 17 boards it left 1296 of 8684 mm under the least width (the
rule kept: 1261), and PolyKybd's poly_corne_split42_right went from
complete to one unconnected item: the same route, the ground pour in
two pieces after KiCad's fill, six starved thermals for four. A piece
beside a pad and between its spokes grew to both sides there and closed
the strip of fill between the pad's gap and the track, which the spokes
on that side end in. Measured against the pad instead of its spokes
that strip keeps its width.

## Before and after

Route mode on the night's placements
(`build/nightly/2026-12-16/sweep/<board>/layout/placed`, the board's
`router.json`, `--reference none`, two threads, a cold cache per run,
the default budget of 1200 s of work; `scripts/route.py`), then
`review-kicad-board` on the result. 17 of the 47 boards and three
without the finding (d20_pcb, Blue_Line, bumwings R64). Before is main
`cb4ce8b2`: the three controls and three of the 17 by
`build/bin/pcb-maker-main-cb4ce8b2`, the others by that commit with the
debug lines (the three boards run by both are byte-identical). After is
the branch. Each cell before / after where they differ; the necks'
length is the review's (at each net's narrowest width, which moves when
a net's narrowest track changes), the track under the least width the
verdict's `necked_mm` over the nets on a power path.

| board | status | unconnected | KiCad errors | thin-track findings | necks mm (review) | path track under least mm | worst width ratio | work s | board |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 0xCB-1337__pcb | complete | 0 | 0 | 5 / 4 | 86.3 / 37.2 | 83 / 33 of 296 | 6.0 / 6.0 | 390 / 389 | differs |
| 0xCB-Static__0xcb-static | complete | 0 | 0 | 1 / 1 | 6.2 / 5.3 | 7 / 5 of 140 | 2.8 / 2.8 | 20 / 20 | differs |
| Business-Cards__USB_Cable_Tester__PCB | complete | 0 | 0 | 2 / 2 | 44.8 / 25.4 | 45 / 25 of 321 | 4.0 / 4.0 | 730 / 730 | differs |
| MyKiCad__zpn_devboard | complete | 0 | 0 | 9 / 10 | 160.6 / 105.8 | 243 / 129 of 943 | 11.33 / 11.33 | 1062 / 1061 | differs |
| ULK__ULK | complete | 0 | 0 | 2 / 2 | 14.0 / 7.9 | 12 / 5 of 214 | 7.5 / 7.5 | 134 / 134 | differs |
| ISS-PCB__BAGEL-MK1 | incomplete | 0 | 1 | 5 / 4 | 58.0 / 43.1 | 53 / 38 of 332 | 3.94 / 3.94 | 672 / 672 | differs |
| ISS-PCB__MIDAS-MK2 | complete | 0 | 0 | 10 / 6 | 262.5 / 111.1 | 250 / 98 of 987 | 14.57 / 7.09 | 1043 / 1043 | differs |
| explorer__Explorer | complete | 0 | 0 | 2 / 2 | 24.2 / 15.6 | 26 / 17 of 322 | 6.0 / 6.0 | 235 / 235 | differs |
| d20_pcb__d20_pcb | complete | 0 | 0 | 0 / 0 | 0.0 / 0.0 | 0 / 0 of 5 | 0.0 / 0.0 | 27 / 27 | identical |
| mackerel-68k__mackerel-30-proto | complete | 0 | 0 | 1 / 1 | 10.6 / 10.6 | 8 / 8 of 240 | 11.15 / 11.15 | 309 / 309 | identical |
| eternal-keypad__eternal-keypad | complete | 0 | 0 | 1 / 1 | 7.3 / 7.3 | 6 / 6 of 22 | 1.97 / 1.97 | 841 / 841 | identical |
| OnBoard__E-Fidget-Lite | complete | 0 | 0 | 3 / 3 | 27.3 / 24.5 | 47 / 40 of 221 | 4.33 / 4.33 | 14 / 14 | differs |
| OnBoard__PixelWave | complete | 0 | 0 | 3 / 3 | 31.2 / 29.3 | 23 / 20 of 293 | 4.25 / 4.25 | 648 / 647 | differs |
| slab-pcb__interchange-pcb-right | complete | 0 | 0 | 2 / 2 | 325.0 / 189.0 | 299 / 150 of 1028 | 7.48 / 7.48 | 359 / 359 | differs |
| slab-pcb__slab-pcb-left | complete | 0 | 0 | 2 / 2 | 60.7 / 194.0 | 309 / 157 of 1301 | 7.48 / 7.48 | 343 / 343 | differs |
| silkscreen-pcb__silkscreen_pcb | complete | 0 | 0 | 1 / 0 | 10.6 / 0.0 | 23 / 6 of 90 | 5.75 / 0.0 | 924 / 924 | differs |
| PolyKybd__poly_corne_split42_right | complete | 0 | 0 | 6 / 4 | 292.4 / 262.6 | 817 / 494 of 1777 | 3.94 / 3.74 | 962 / 961 | differs |
| CharlieBoard__Blue_Line | complete | 0 | 0 | 0 / 0 | 0.0 / 0.0 | 0 / 0 of 0 | 0.0 / 0.0 | 7 / 7 | identical |
| bumwings-kbd__bumwings_v001R64_rp2040zero_sd | complete | 0 | 0 | 0 / 0 | 0.0 / 0.0 | 0 / 0 of 0 | 0.0 / 0.0 | 51 / 51 | identical |
| bumwings-kbd__bumwings_v001_core | complete | 0 | 0 | 2 / 2 | 63.8 / 36.1 | 60 / 30 of 134 | 5.2 / 5.2 | 436 / 436 | differs |
| all | | | | 57 / 49 | 1485 / 1105 | 2311 of 8573 / 1261 of 8666 | | | |

- No status, no unconnected item, no KiCad error and no count of starved
  thermals changed (BAGEL-MK1 has its one error on both sides).
- The power paths' track under the least supply width: 2311 of 8573 mm
  (27 %) to 1261 of 8666 mm (15 %). The review's findings: 57 to 49
  (MIDAS-MK2 10 to 6, silkscreen_pcb 1 to 0; zpn_devboard 9 to 10: a
  net whose wide share passed 30 % and whose crossing pieces are left).
- Byte-identical: the three controls (Blue_Line and bumwings R64 have
  no net on a power path, d20_pcb's one has 5 mm of track),
  mackerel-30-proto and eternal-keypad (no piece of a power path within
  a poured pad's reach that could grow away). The other 15 differ in the
  widths and the sideways links of the nets on a power path; vias and
  the routes are the same (the work seconds are).
- The finding stays on 16 of the 17 boards: the rule asks for 2 mm at
  the narrowest width, and what is left is spread over the kinds below.

Not run: the tiers, layouts from schematics (the review's 47 are of
those; the night's sweep will show them), other seeds.

## What is left, ranked

1. **Another net's track beside the thin piece (19 % of the thin
   track).** The one-sided step fails where the routed track has a
   neighbour on each side or the free side is narrower than the least
   width. This is what a local push or re-route at the width could reach
   ([power-paths](power-paths.md) left it unbuilt, and routing every
   path at its least width from the start lost three complete boards of
   46). Not built here.
2. **The pieces between two poured pads, and those that would have to
   grow towards one.** Each leaves 1 to 2 mm at the class's width, which
   is the length the review's rule asks for (2 mm in all), so a net that
   passes several poured pads keeps its finding with a fraction of the
   thin track. Shorter pieces beside the pads (0.25 mm) would cut that;
   pieces of 0.25 mm everywhere cost twice the widening's time for 4
   points ([power-paths](power-paths.md)). The spokes as lines would
   admit more and cost a pour's connection (above).
3. **Supplies that are on no power path** (a rail by its name that feeds
   none, the grounds) keep the all-round rule. The review does not
   report them; the verdict's `supply_widths` counts their thin track.
4. **A pour for the net.** The designers pour 72 of the 221 nets. A
   supply pour where the board has free copper area was not tried:
   [supply-planes](supply-planes.md) has what pours cost.
5. **The 39 findings on nets the designer draws thin throughout** go
   away only when the whole net is widened; nothing is wrong with the
   rule.
6. Other parts' pads (6 %), cutouts (2 %), vias (2 %): the room is not
   there.
