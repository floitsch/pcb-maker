# Vias in pads: what the router does, what designers do (2026-12-09)

A tester who laid out an FPGA board reported "tombstones and vias in
pads". The question was whether the router puts vias into the pads of
small two-pad parts, and what the default should be.

## What the router does

Nothing changed here; this is the rule since 2026-10-21 (docs/router.md,
"Vias in pads" and "Vias in BGA pads"; docs/agents/routing.md,
`via_in_pad`):

- Every SMD pad but a footprint's exposed pad and a touch electrode is in
  `Board::no_via_pads`, and every via of every phase asks
  `StaticMaps::via_allowed`: no via's ring overlaps such a pad. Another
  net's via keeps its clearance; the pad's own net's via may touch the
  pad from outside (`grid/build.rs`, `block_vias`).
- A filled and capped via goes into a pad no track can leave (a fine-pitch
  BGA's inner balls) on a footprint the designer's board, `--reference` or
  the config's `via_in_pad` list admits. `via_in_pad: true` opens every
  SMD pad, `false` none. There is no price: a pad is closed or admitted.
- Reported: board-router.json's `vias_in_pads` (`placed`, `closed`), the
  verdict's `closed_pads` and `via_in_pad_retries`; score-kicad-board's
  `vias_in_pads` (unfilled, pads under 2 mm, not the exposed pad),
  `filled_vias_in_pads`, `vias_in_pads_at`, `vias_in_large_pads_at`.
- A benchmark row's `via_in_pad` list is an input: the parts with vias in
  small pads on the designer's board, which run.py hands the router as
  admissions. It is not a list of vias we placed
  (benchmarks/agent-tasks/README.md).

## Census

`experiments/via-in-pad/census.py --nightly build/nightly/2026-12-09`
reads the board files itself (pads as rounded boxes, a custom pad as its
anchor, so the large-pad rows are approximate) and lists every via at an
SMD pad on a layer it reaches: its drill in the pad's copper, only its
ring over the pad, its ring within 0.1 mm of the pad of its own net
(beside it, no room for a solder-mask web), or 0.1 to 0.6 mm from it (on
a stub). Vias, and in brackets the boards that have any.

The designers' own boards (109 boards, 49790 vias):

| Pad | In the pad | Ring over the pad | Beside, under 0.1 mm | On a stub |
| --- | ---: | ---: | ---: | ---: |
| Two-pad part, 0402 and smaller | 747 (26) | 214 (21) | 421 (38) | 2047 (54) |
| Two-pad part, 0603 | 295 (24) | 55 (16) | 345 (44) | 1411 (60) |
| Two-pad part, 0805 and 1206 | 821 (25) | 57 (14) | 123 (29) | 1017 (54) |
| Two-pad part, larger | 501 (13) | 15 (7) | 25 (6) | 181 (20) |
| Exposed (thermal) pad | 586 (33) | 2 (2) | 8 (5) | 69 (17) |
| BGA ball | 31 (4) | 0 | 7 (2) | 107 (9) |
| Other IC or transistor pad | 1957 (31) | 240 (36) | 663 (57) | 3483 (83) |
| Connector or jumper pad | 247 (16) | 31 (13) | 269 (32) | 1505 (61) |

Our layouts of the same boards (the sweep: 108 boards, 30063 vias; the
designer tier, route mode on the designers' placements, in the second
number where it differs: 109 boards, 23398 vias):

| Pad | In the pad | Filled, in the pad | Ring over the pad | Beside, under 0.1 mm | On a stub |
| --- | ---: | ---: | ---: | ---: | ---: |
| Two-pad part, 0402 and smaller | 0 | 0 | 0 | 1493 (55); 1408 (52) | 804 (52); 622 (49) |
| Two-pad part, 0603 | 0 | 0 | 0 | 948 (61); 763 (66) | 406 (55); 318 (56) |
| Two-pad part, 0805 and 1206 | 0 | 1 (1) | 0 | 842 (57); 549 (56) | 315 (51); 204 (41) |
| Two-pad part, larger | 0 | 16 (1) | 0 | 99 (25); 95 (24) | 72 (20); 40 (12) |
| Exposed (thermal) pad | 103 (35); 81 (29) | 0 | 0; 1 (1) | 1 (1); 0 | 11 (8); 7 (5) |
| BGA ball | 0 | 10 (2) | 0 | 39 (8); 36 (7) | 65 (6); 55 (9) |
| Other IC or transistor pad | 25 (5); 26 (4) | 0 | 13 (5); 6 (3) | 2348 (88); 2120 (88) | 1883 (86); 1759 (85) |
| Connector or jumper pad | 0 | 0 | 0 | 528 (56); 450 (52) | 882 (61); 606 (61) |

- Two-pad parts: the designers have 2364 unfilled vias in their pads on
  49 of 109 boards (1042 of them in 0603 and smaller, on 35 boards). We
  have none on either run. The 17 filled ones are Sisu_SSE-9's dome
  switches and speaker contacts, admitted by the designer's own vias.
- The 10 filled vias in BGA balls are MIDAS's eMMC, admitted likewise.
  Exposed pads hold thermal vias on both sides.
- The 25 vias in other IC pads on five boards are in large pads (an
  ESP32 module's ground pad drawn as nine pads, a Pico's castellations,
  an ESC's wire pads); the 13 ring overlaps are chamfered or custom pads
  the census takes as boxes. Not chased further.
- Where we differ from the designers is beside the pad: 3382 vias on 92
  boards stand within 0.1 mm of a two-pad part's pad of their own net
  (the designers: 914 on 67, with 1.7 times the vias). Of the vias near
  such a pad, ours touch it two times in three; the designers put four
  in five on a stub.

## The default

It stays as it is: no via in the pad of a two-pad part unless the
footprint is admitted, and the count on our boards is zero.

What the project can say about the process, over the 109 designers'
projects:

- KiCad 9 and later have the board's via defaults in the board file's
  setup, `(capping no) (filling no)` beside the tenting. 17 boards carry
  them, all `no`; the other 92 are older files without them. A board
  that said `yes` to both would state what `via_in_pad: true` states.
  The router does not read the setup's pair (only a via's own); no board
  we have would change.
- 14 projects have a `.kicad_dru`; none has a rule about vias and pads
  (the six that name both are fabs' minimum sizes and hole clearances).
- So the designer's vias in a footprint's pads remain the only statement
  the projects make, and it is the one the rule reads.

## Tried and removed: the pad's own via keeps the clearance

Since a via touching the pad is what the tester may have seen (its ring
lies in the pad's mask opening wherever the opening is larger than the
pad), one change was tried: the pad's own net's via keeps the class
clearance from the pad as another net's does (the `beside` arm of
`block_vias` dropped), so every via stands on a stub.

The expansion tier, route mode, main e237bd7e against the change
(`experiments/via-in-pad/short_check.sh`, table in
`build/scratch/via-in-pad/judge/table.md`):

| | Main | Change |
| --- | ---: | ---: |
| Unconnected | 569 | 754 |
| Passes (strict) | 27 (28) | 19 (20) |
| New errors (strict) | 4 (0) | 5 (0) |
| Boards better / same / worse | | 4 / 25 / 17 |
| Vias beside a two-pad part's pad / on a stub | 698 / 250 | 0 / 843 |

It does what it says and costs a third more open connections and eight of
28 strict passes (Wonkle 192 to 127 of 271 routed, ZSWatch 104 to 94,
five boards lose a complete route by one connection). The change is not
in the tree. The via touching its pad is how the router escapes a pad in
a tight place, and on these boards the room for a stub is not there.

Not tried: a price in place of the rule (a via within the clearance of
its own pad costs more than one on a stub, so the stub is taken where
there is room). It needs the map to tell "beside its pad" from "inside
its own exposed pad or hole" for every class (`via_inside` is built only
for boards with a touch electrode) and a new cost in the search's two via
steps; like every cost it will move the near-miss boards.
