# Room between dense parts: the evidence, and no mechanism (2026-11-29)

The question, from [escape-room.md](escape-room.md) and
[dense-qfn.md](dense-qfn.md): on pico-ice the designer keeps two fine-pitch
QFNs 19 mm apart, ours came out 9 to 13 mm apart, holding the two at the
designer's poses halves the open items, and the objective scores the
designer's poses worse. Does the objective lack a term that gives dense
parts room from each other (pads that must escape need track area around
the part; two parts whose escape regions overlap compete for it), and would
it help across boards?

**Answer: the stored data does not support it, so no mechanism was built.**
Three findings, each from stored runs only (no new layouts):

1. Over the sweep our dense parts are not closer to each other than the
   designers', at any scale of an escape length, and the pairs where ours
   are closer do not carry the open pads.
2. The free area around a dense part goes with open pads, but the
   designer's free area around the same part predicts our open pads nearly
   as well as ours does: it is the board. On the boards that fail today
   our figure equals the designer's.
3. On pico-ice itself today's main already places the two QFNs nearly as
   far apart as the designer at two seeds of three, and the open items do
   not follow.

Scripts: `experiments/dense-spacing/` (`evidence.py` measures, `tables.py`
prints every table below). Outputs: `build/scratch/dense-spacing/` (not in
git). Data: the nightly of 2026-11-29 (`build/nightly/2026-11-29/sweep` and
`designer`, 109 boards, main 5812a9e6, before the walled pads),
escape-room's judge (`build/scratch/escape-room/judge/c4`: 25 sweep boards
and the short tier, three placer seeds, off = before and on = with the
walled pads and the guard by footprints, which is main cb47dfb3's placer),
and the stored pico-ice layouts of dense-qfn and escape-room.

## The measures

All from the rules, no fitted constant:

- A **dense part**: at least 16 pads on signal nets (a net with pads on 2
  to 8 footprints; pours and rails are left out). 85 of the 109 boards
  have one, 62 have one the placer moves (206 parts), 41 have a pair of
  which at least one moves (325 pairs).
- A part's **escape width** `e = N x pitch / (4 x layers)`: a side's
  quarter of the N escapes laid side by side at the default class's track
  pitch (track and clearance) over the copper layers. pico-ice's QFNs:
  46 pads each, 0.279 mm, four layers, e = 0.80 mm.
- A pair's **need** is `e_a + e_b`, its **gap** the distance between the two
  pad boxes: below the need the two escape regions overlap. The tables
  also read the need at 2, 4 and 8 times, since any honest escape length
  is a small multiple of it.
- The **free share** of the ring of width e (and of 2 mm) around the part's
  pad box, on its side: on the board and off every other footprint's pad
  box.
- Open pads per part from board-router.json's open items.

## 1. Pairs of dense parts: ours are not closer

The nightly, ours against the designer's board of the same task:

| 325 pairs | ours | designer |
| --- | ---: | ---: |
| gap over need, median | 6.84 | 6.93 |
| pairs below the need | 31 | 39 |
| closer than the other side by more than 0.1 mm | 138 | 166 |

By the scale k of the need (pairs, mean open pads on the two parts in our
result, pairs with an open pad):

| k | ours < k need <= designer | designer < k need <= ours | both below | both above |
| ---: | --- | --- | --- | --- |
| 1 | 12, 5.2, 3 | 20, 1.1, 5 | 19, 5.8, 17 | 274, 4.9, 116 |
| 2 | 19, 7.6, 8 | 29, 4.3, 11 | 29, 5.8, 22 | 248, 4.5, 100 |
| 4 | 40, 4.2, 14 | 54, 4.5, 25 | 51, 6.5, 29 | 180, 4.4, 73 |
| 8 | 59, 3.4, 20 | 52, 1.3, 8 | 124, 6.0, 65 | 90, 5.9, 48 |

- At every scale more pairs are tight on the designer's board and loose on
  ours than the reverse, except at k = 8.
- The class the hypothesis is about (ours tight, the designer's loose)
  against the pairs loose on both sides, in mean open pads: 5.2 against
  4.9, 7.6 against 4.5, 4.2 against 4.4, 3.4 against 5.9, so more at two
  scales and fewer at two. Its pairs have an open pad at all no more often
  (25, 42, 35 and 34 % against 42, 40, 41 and 53 %); the mean at k = 2 is
  three boards (Glasgow 57 open pads on such pairs, MegaDrive 47,
  Business-Cards 40). Glasgow is the one sweep board with pico-ice's
  pattern: one pair of dense parts at 1.2 needs where the designer has
  2.1, and 66 open items against the designer's 18.
- Per part, the least gap over need of its pairs goes with its open pads
  (Spearman -0.40 over 162 parts), but ours relative to the designer's
  does not (-0.05): tight parts are on hard boards on both sides.
- The 8 boards where ours ends more than 2 items behind the designer's:
  of their pairs within 4 needs, ours are closer on 6 and farther on 14.
  The other 54: 50 and 57.

Within a board across placements (escape-room's judge, each board and side
over its three seeds, the board's unconnected items against the least gap
over need of its pairs): pooled r -0.18 over 10 groups and 30 points,
negative in 7 and positive in 3. Thirty points do not carry that.

## 2. Free area around dense parts: the board, not our placement

The nightly, 206 movable dense parts:

| free share | median ours | designer's | ours lower / higher | Spearman of our open pads with ours | with the designer's | with ours less the designer's |
| --- | ---: | ---: | --- | ---: | ---: | ---: |
| ring of width e | 1.00 | 1.00 | 24 / 38 | -0.59 | -0.50 | -0.23 |
| ring of 2 mm | 0.97 | 0.94 | 39 / 73 | -0.48 | -0.35 | -0.29 |
| nearest foreign pad box, mm | 1.53 | 0.89 | 56 / 134 | -0.41 | -0.39 | -0.20 |

- Designers stand other parts closer to their dense parts than we do
  (nearest 0.89 mm against 1.53 mm; the 2 mm ring is fuller on theirs for
  73 parts and on ours for 39).
- A crowded ring goes with open pads (-0.59), and **the designer's ring
  around the same part says nearly as much about our open pads (-0.50)**:
  the measure reads the board's crowding. What is ours alone, the
  difference, is weak (-0.23, -0.29).
- That weak part was real on the nightly's main: the 24 parts whose ring
  of width e is fuller on ours carry 3.33 open pads each against 1.27, and
  of the 8 boards behind the designer the 2 mm ring is fuller on ours on 4
  and emptier on 1 (the others: 9 and 33). The largest was SmartSpin2k's
  panel (0.67 against 0.92). The walled pads, merged since, are the term
  for it.

On today's main (the judge's on side, the mean of three seeds, the sweep
boards with a movable dense part and an open item; unconnected per cell):

| board | unconnected, on (off) | designer | free share ours less the designer's, ring e / 2 mm | pairs within 4 needs, ours closer / farther (three seeds) | least gap over need, ours / designer |
| --- | ---: | ---: | --- | --- | --- |
| Glasgow revC3 | 65.7 (77.3) | 18 | +0.01 / +0.01 | 3 / 0 | 1.22 / 2.08 |
| OpenESC 4in1-mini | 39.5 (48.0) | 37 | 0.00 / 0.00 | 7 / 0 | 0 / 0 |
| MegaDrive | 35.7 (35.7) | 77 | 0.00 / +0.01 | 39 / 38 | 0.85 / 0.71 |
| OpenESC 4in1 | 25.9 (23.6) | 15 | 0.00 / 0.00 | 0 / 12 | 0 / 0 |
| Business-Cards Batch_1 | 13.8 (14.9) | 2 | +0.03 / +0.01 | 17 / 3 | 0.90 / 0.99 |
| laptop power | 11.7 (10.0) | 0 | 0.00 / -0.09 | 0 / 0 | |
| eurorack-pmod | 8.3 (13.3) | 1 | +0.11 / -0.04 | 0 / 0 | 88 / 21 |
| SNSP-CPU-01 | 8.0 (8.0) | 39 | 0.00 / 0.00 | 18 / 22 | 1.44 / 0.83 |
| OpenRX panel | 6.4 (6.9) | 78 | -0.14 / +0.02 | 1 / 1 | 0 / 0 |
| SmartSpin2k panel | 2.3 (3.5) | 0 | -0.16 / -0.29 | 0 / 18 | 3.67 / 2.89 |

- The free share equals the designer's on the six boards with the most
  open items. It is lower on two panels: one we route better than the
  designer's placement (OpenRX), one nearly complete (SmartSpin2k).
- Pairs: ours are closer on Glasgow (one pair, 1.22 against 2.08 needs),
  the 4in1-mini (pairs on opposite sides, both at zero) and Business-Cards
  (0.90 against 0.99); farther or mixed on the 4in1, MegaDrive, SNSP and
  SmartSpin2k. On MegaDrive and SNSP the designer's least pair is below
  one need (0.71, 0.83) on boards we route better than their placement: a
  term asking for one need would push apart what the designer keeps
  together there.
- Within a board and side across seeds the free share of the 2 mm ring
  has r -0.35 with the board's unconnected items (19 groups, 57 points,
  negative in 13 and positive in 6); the ring of width e, the derived
  one, -0.24 (10 groups, negative in 6 and positive in 4).

## 3. pico-ice: the distance is there already, the gain is not

The stored layouts (dense-qfn's `layouts/`, escape-room's `screen/c4/`);
the gap between U3's and U6's pad boxes, the designer's is 11.4 mm, the
need 1.61 mm:

| placer | seed 1: gap, unconnected | seed 101 | seed 201 |
| --- | --- | --- | --- |
| the guard's miscount, demand off (dense-qfn's main) | 3.0 mm, 40 | 2.8 mm, 39 | 5.2 mm, 41 |
| the escape demand on | 8.8 mm, 37 | 11.8 mm, 24 | 10.0 mm, 35 |
| walled pads (main cb47dfb3) | 9.5 mm, 41 | 4.7 mm, 35 | 9.3 mm, 31 |
| U3 and U6 held at the designer's poses | 11.4 mm, 27 | 11.4 mm, 20 | 11.4 mm, 18 |

- The 9 to 13 mm between centres belong to the placer with the demand
  switched off by the miscount. With the demand on the gap is 8.8 to
  11.8 mm, and on main 9.5 and 9.3 mm at two seeds of three.
- Five layouts with a gap of 8.8 mm or more end at 37, 24, 35, 41, 31
  (mean 34); four with less than 6 mm at 40, 39, 41, 35 (mean 39); the
  three with the poses held at 27, 20, 18 (mean 22). The distance is
  worth about 5 of the 17 items the hold buys, and main has it already.
- On main at seeds 1 and 201 U6 stands where the designer has it (the
  same turn, 1.5 mm off along the board) and U3 3.5 mm off along the
  board, 1 mm off the middle between the headers (2.0 mm to the right
  header and 3.8 mm to the left, the designer 2.9 and 2.8) and a quarter
  turn off. What the hold buys beyond the distance is in those, or in
  what the other 78 parts do around two parts that do not move; the
  stored runs cannot tell which.
- The free share around the two QFNs is below the designer's on every one
  of our layouts, held or not (ring e 0.79 to 0.88 against 0.95 and 0.97,
  with two exceptions of U6 under the walled pads), and does not follow
  the open items either (the held layouts are no emptier).

So the earlier reading (the objective prefers our poses, 10 % less wire,
"a term is missing for what the designer's distance buys") was taken with
the demand off. It still holds that the objective scores the designer's
poses worse; what those poses buy is not the distance between the two.

## Why no mechanism

The brief's rule: pick the one measure that separates best; if nothing
separates, stop. Neither does:

- the gap between dense parts against their escape need: ours are not
  closer (138 against 166 pairs), the pairs where they are do not carry
  the open pads, and on the board that raised the question the existing
  demand already makes the distance without the gain;
- the free area within an escape length: where ours was below the
  designer's the walled pads act already, and on today's failing boards
  it equals the designer's.

A pair term at one need would also act against the designers' placements
on MegaDrive and SNSP. The failing boards stay congestion-bound in a way
these two pre-routing measures do not see, which agrees with the
congestion predictor's outcome and the cut census.

## Not verified, and what is left

- No new layout was run; every number is from stored runs. The judge was
  not run, since nothing was built.
- "Dense part" (16 signal pads, nets of 2 to 8 footprints) and the pad box
  as the body are the measurement's choices. The scale table shows the
  result does not hang on the need's scale; the count of 16 was not
  varied.
- Layers are the board's copper layers; a plane layer counts as routable
  (on pico-ice two of four are planes, which doubles e to 1.6 mm and the
  need to 3.2 mm; main's gaps are above that too).
- The outline is its bounding box, so a ring over a cutout counts as free.
- The pico-ice hold: which of U3's turn, its place between the headers,
  and the fact of two unmoving parts makes the 13 items is open. A place
  check with only U3's turn held, or only its offset, at three seeds
  would say (about an hour of work each); it is one board, so it would
  give a lead, not a rule.
