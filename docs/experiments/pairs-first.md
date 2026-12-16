# Pairs first (2026-12-16)

Package `pairs-first`, on main 59688f06. After
[pairs-budget.md](pairs-budget.md) the recognised differential pairs were
tried only after the route, between tracks that were already there: on
jetson-nano-baseboard 33 of 76 pairs "found no path between the kept
tracks". The old negotiated mode (`"diff_pairs": true`) routes the coupled
runs with the board and couples well, but loses connections. This package
asked why it loses them, and routes the recognised pairs' coupled runs
with the board where the board cannot end worse for it.

Tools and outputs: `build/scratch/pairs-first/` (`scripts/route1.sh`,
`all.sh`, `table.py`, `boards.txt`; runs under `runs/<tag>/`).

## Why the negotiated mode loses connections

Route mode, `--strip`, the placements of the night of 2026-12-16, 400 s of
ladder work, 2 threads, cold cache, the base binary (59688f06) with
`"diff_pairs": true` and `PCB_ROUTER_LINK_TRACE=1`:

| board | default | `"diff_pairs": true` | the open items |
| --- | --- | --- | --- |
| Quanta75 stamp | complete | 1 open, 4 of 9 coupled | GND's zone to a via |
| osprey | complete | 2 open, 1 of 2 coupled | DEC3 (a capacitor to U1.D23), PNTX (J3 to U1.A8) |
| jetson | 5 open | 21 open, 15 of 76 coupled | 46 terminals after the first attempt |
| zpn_devboard | complete | complete, 8 of 11 coupled | |

There is not one cause but three, and none of them is the budget alone:

1. **A settled link is never questioned.** The give-up rule counts a
   link's own rounds in conflict or without a path. On Quanta75 the seven
   links left after the probe were settled with no conflict for 25 rounds
   while five other nets stayed in conflict at the price cap; the repair
   then treats the links as fixed copper. A run is `2 w + g` wide with its
   clearance and has fixed leads and stubs before its pads, so at the cap
   a narrow net fights its narrow neighbours, not the run. The nets that
   end open are not the pairs': a decoupling capacitor and a signal at
   osprey's BGA, a ground piece on Quanta75.
2. **What the route's end does to a pair is late.** A link that routed is
   offset into two tracks after the router has finished, and refused where
   that copper breaks a clearance ("its copper is 0.012 mm from USB2-",
   "a pad's stub does not reach the run": three of Quanta75's nine, one of
   osprey's two). Its pair then routes single-ended with every other track
   kept: the same lateness as the pass after the route, with the board
   already full. With the pairs planned by default, osprey's open items
   were the pairs' own nets (USB-Di+ at J1, USB-Do+ from U4 to U1.AD6).
3. **On a board that takes its budget in one attempt nothing can be taken
   back.** Jetson's link probe took 113 s of the 400 and the route could
   not afford to start again without the 36 links it had given up; 20 of
   47 links were still unsettled after the hard repair. One attempt is the
   whole route there, so whatever the pairs cost stays.

A link given up at the first round is still not the board without pairs:
osprey's first attempt with one pair given up in the probe left 10
terminals open where the default's leaves 1 (its other attempts leave 5
and 9: an attempt's count on such a board moves that much by itself). So
no rule inside the route makes "at worst as today" hold; only the board
routed without the pairs does.

## The mechanism

In route mode's default route (`pairs_first`, docs/router.md "Pairs
first"), on a board routed from nothing:

- the recognised pairs are planned as coupled runs from the first round,
  and a link in trouble is given up in the route as well as in the probe
  (cause 3's unsettled links; the rule is "Giving up on a link");
- the ladder of that route ends with its first attempt where KiCad
  reports an unconnected item on it; the board is then routed as today,
  without pairs, with the work that is left (30 s at least), and that
  board is kept unless it has more unconnected items (causes 1 and 2: the
  pair that cost a connection is routed single-ended from the first
  round, on a board where nothing stands yet);
- a board whose ladder probes its rungs (four copper layers and 120
  connections: nine of the twelve boards with pairs below) is routed as
  before, because its
  leader takes the rest of the budget and no work would be left for the
  board without the pairs (cause 3);
- the pass after the route is unchanged and runs on whichever board was
  kept.

No setting was added. `"diff_pairs": false` and `true` mean what they
meant; a layout's routes, routes beside kept copper and repairs do not
plan pairs first.

### Tried and removed

**Giving a settled link up for a net left open near it** (cause 1 inside
the route): a standing link with copper within 2 mm of the box of an open
terminal and its net's nearest connected terminal was given up when the
negotiation ended with nets without a path and after the hard repair, and
the open nets and the pair's nets were searched again. On osprey it did
not fire: the nets the repair left open (GND at J3, a resistor's net,
USB-Di-) had no link near. On Quanta75 it did not fire either. On jetson
(before the probed-ladder rule) it gave 28 links up after the repair, 121
nets were searched again and 87 completed: the route ended with 33
unconnected items by KiCad (the default 5) and 1 of 53 links coupled. A
pair's nets released into a finished board find no more room than a pair
tried after the route. Removed with its unit test.

**The route with the pairs on every board** (no probed-ladder rule; with
the rule above still in): zpn_devboard 11 / 0 / 1 complete (default
7 / 3 / 2), framework 2 / 2 / 7 complete (1 / 1 / 9), reCamera 2 / 1 / 2
complete (1 / 0 / 4), and jetson 31 unconnected (5). Three boards gain and the board with the most pairs
loses 26 connections with nothing to fall back on, so the rule stays;
what would lift it is under "What is left".

## Before and after

Route mode, `--strip`, the placements of the night of 2026-12-16
(`build/nightly/2026-12-16/sweep/<board>/layout/placed`), 400 s of ladder
budget, 2 threads, three side by side, cold cache; before is the binary of
59688f06, after the branch's code (binary of the commit before the
formatting and the unit test). Pairs are coupled / partly / single-ended
by the copper; KiCad findings are all entries of its report.

| board | the route with the pairs | unconnected | KiCad findings | pairs before | after | largest skew of a coupled pair, mm | work s before | after |
| --- | --- | ---: | ---: | --- | --- | --- | ---: | ---: |
| jetson-nano-baseboard | as before (probed ladder) | 5 | 503 | 2 / 6 / 68 | 2 / 6 / 68 | 0.08 | 527 | 527 |
| zpn_devboard | as before (probed ladder) | 0 | 9 | 7 / 3 / 2 | 7 / 3 / 2 | 2.85 | 393 | 393 |
| framework_mobo_lefthalf | as before (probed ladder) | 0 | 81 | 1 / 1 / 9 | 1 / 1 / 9 | 0.07 | 429 | 429 |
| reCamera S101 | as before (probed ladder) | 0 | 115 | 1 / 0 / 4 | 1 / 0 / 4 | 0.07 | 363 | 363 |
| Quanta75 stamp | planned, kept | 0 | 303 | 0 / 0 / 9 | 3 / 0 / 6 | - -> 11.29 | 340 | 297 |
| osprey | planned, then routed without | 0 | 220 | 0 / 0 / 2 | 0 / 0 / 2 | - | 381 | 380 |
| katia | as before (probed ladder) | 3 | 460 | 0 / 0 / 6 | 0 / 0 / 6 | - | 479 | 479 |
| protoesp | planned, then routed without | 1 | 516 | 0 / 1 / 0 | 0 / 1 / 0 | - | 386 | 410 |
| RP2040_base | as before (probed ladder) | 36 | 177 | 0 / 0 / 6 | 0 / 0 / 6 | - | 439 | 439 |
| MIDAS-MK2.1 | as before (probed ladder) | 0 | 322 | 2 / 0 / 0 | 2 / 0 / 0 | 0.03 | 248 | 248 |
| 0xCB-1337 pcb | as before (probed ladder) | 0 | 22 | 0 / 0 / 3 | 0 / 0 / 3 | - | 319 | 319 |
| capybully | as before (probed ladder) | 0 | 115 | 0 / 0 / 1 | 0 / 0 / 1 | - | 258 | 258 |
| spell_tome (no pair) | - | 0 | 53 | - | - | - | 2 | 2 |
| bumwings (no pair) | - | 0 | 130 | - | - | - | 44 | 44 |

No board has more unconnected items and none loses its completion. The
written board is byte for byte the base's on 13 of the 14 (the two without
pairs, the nine with a probed ladder, and osprey and protoesp, whose
first attempt with the pairs left 4 and 6 unconnected items and whose
route without them, on 336 and 347 s, ended on the base's board).
Quanta75 is the one board that changes: three USB pairs coupled in a
complete route for less work, where the pass after the route had coupled
none of nine.

So the yield is small, and the reason is the rule for large boards: nine
of the twelve boards with pairs have a probed ladder, among them every
board with more than nine pairs. The cost where the pairs do not hold is
one first attempt (osprey 63 s, protoesp 53 s of 400).

## What is left

- **Large multilayer boards** are where most pairs are, and they are
  routed as before. zpn, framework and reCamera gained with the pairs
  planned and jetson lost; nothing known before the route tells them
  apart. The ladder's probes could: half the probed rungs with the pairs
  planned and half without, the leader chosen by its standing as it is
  now, costs no second route. On jetson the links would also have to stop
  costing 113 s of probe.
- **The copper refused after the route** (cause 2) is still decided when
  nothing can move. Checking a link's offset copper when the negotiation
  ends, while the other nets can still give way, is the place for it.
- A coupled pair of the first route can have its lengths far apart
  (Quanta75: 11.3 mm): the pass's skew judgement holds for what the pass
  commits, not for what the route coupled.
- A layout's own routes do not plan pairs first.
