# The side of a part, as a designer chooses it (2026-12-15)

Since the tool's own outline is tried compact first
([compact-outline.md](compact-outline.md), merged 2026-12-15) a board
laid out from its schematic came out with most of its small parts on the
back: at 1.25 times the parts' area the front is over the room's 70 %,
and the choice of sides ([side-assign.md](side-assign.md)) then levels
both sides. This package measured what the designers of the same boards
do, and changed what the tool does on the compact size.

Scripts: `experiments/sides/` (`census.py` the designers' sides against
the tool's, `pin.py`, `arm.sh`, `q.sh` and `arms.py` three ways to
choose sides on the pinned compact size, `final.sh` and `backs.py` the 22
boards before and after). Outputs: `build/scratch/sides` (`runs/<arm>/`,
the binaries) and `build/scratch/compact-outline/runs/sides1`,
`short/sides1`.

## What the designers do

The 22 boards of the compact-outline comparison, the designer's own
board against the tool's layout of main (`runs/mech5`, the binary of
compact-outline.md's table), part by part (`census.py`; a part's kind
from its reference, its pads and its footprint's name; the designer's
fuller side is called the main side, so a board built on the back
counts as its mirror):

| Kind | Designers: main side | other side | share | Tool: front | back | share |
| --- | --- | --- | --- | --- | --- | --- |
| capacitor | 423 | 112 | 21 % | 166 | 369 | 69 % |
| resistor | 407 | 69 | 14 % | 134 | 342 | 72 % |
| through-hole connector or switch | 241 | 50 | 17 % | 291 | 0 | 0 % |
| diode, LED | 234 | 56 | 19 % | 157 | 133 | 46 % |
| other through-hole part | 278 | 8 | 3 % | 286 | 0 | 0 % |
| other surface-mount part | 194 | 31 | 14 % | 205 | 20 | 9 % |
| surface-mount connector or switch | 125 | 46 | 27 % | 171 | 0 | 0 % |
| IC or transistor under 32 pads | 115 | 23 | 17 % | 74 | 64 | 46 % |
| inductor, crystal, fuse | 37 | 5 | 12 % | 19 | 23 | 55 % |
| IC of 32 pads and more | 24 | 2 | 8 % | 26 | 0 | 0 % |

Per board:

- **Fifteen of the 22 designers build on one side**: seven with no part
  on the other side at all (irtoy, Duel, USB_Keypad, diyBMS,
  0xcb-static, bumwings, coco2), eight with one to six parts there, and
  those are what a hand or a case decides (a connector, a switch, a
  battery clip, two LEDs, a through-hole part): nrfmicro, spell_tome,
  OtterPill, aioc, main, slab, TelemetryOnboard, Bus Pirate 6. Several
  of them sit on less area than the tool's compact size (irtoy and aioc
  on 0.72 and 0.81 of it).
- **Two put one kind of part on the other side for the user**:
  stm32_chiffre its 43 key switches, MokyaLora its keypad's switches and
  LEDs (36 and 42 of 95 parts there).
- **Five use both sides for room** (kolibri, UPduino, xESC2,
  homebrew_486, OpenFC): 30 to 50 % of the parts, about half of the
  capacitors (111 of 192), resistors and small ICs; the capacitors
  between two rails are there in proportion (60 of 102), not first. The
  large ICs stay on the main side (24 of 26) and so do the through-hole
  parts that no hand reaches (278 of 286).
- **The tool of main** has 9 of the 22 on one side (the keyboards, the
  through-hole boards, UPduino and the three that grew to the designers'
  size) and on the other 13 sends most of the small parts to the back,
  69 % of all capacitors and 72 % of all resistors: on eight boards
  whose designer has at most six parts there, 14 to 103.

The rules that follow, in a designer's order:

1. A board is built on one side while that side holds it. The second
   side costs a second assembly pass; where it is used, a few parts there
   cost as much as many.
2. What a hand reaches (connectors, switches, displays) and what is
   through-hole or large is on the main side, or where the case puts it:
   a mechanical decision, not one of area.
3. Where one side does not hold the board, the small parts go to the
   other: passives and small ICs, a third to a half of the parts, both
   sides in use.

Rules 2 and 3 are what `side_assign.rs` does since side-assign.md
(connectors, switches and ICs of 32 pads stay; a two-way partition of
the rest; both sides equally full). Rule 1 is where the tool differed:
it used the back wherever the front passed 70 % by the room's count, and
on its own compact size that is every board with surface-mount parts.
Decoupling capacitors beneath their IC and tall parts on one side were
candidates of the brief: the census shows neither as a rule of these
designers (rail-to-rail capacitors go to the other side in proportion;
the boards carry no heights), so nothing was built for them.

## Does one side hold the compact board?

The 14 boards on which main's tool moved parts at the compact size, each
on that size pinned (`"outline": {"width", "height"}`, `pin.py`) at the
compact attempt's budget (500 s of work), 2 threads, a cold cache,
`arm.sh` with a switch of the measurement binary (`PCB_SIDES_MODE`,
never committed): `front` no part moves; `least` only the area that
brings the front to the room's 70 % moves, and beyond it parts that cost
no net (`experiments/side-assign/least-move.patch`); `balance` main's
choice (run for five boards; for the others main's own attempt in
`runs/mech5`, which is the same choice in the unpinned flow).

| Board | Outline mm | least: on the back | front / back | verdict | work s | front: front | verdict | work s | balance: on the back | verdict | work s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| spell_tome_bottom | 40 x 27 | 13 | 68 / 16 % | complete | 19 | 84 % | complete | 33 | 17 | complete | 18 |
| nrfmicro | 44.5 x 30 | 12 | 70 / 8 % | complete | 119 | 78 % | complete | 103 | 14 | complete | 105 |
| irtoy | 43.5 x 29 | 12 | 70 / 11 % | complete | 35 | 80 % | complete | 53 | 25 | complete | 38 |
| otterpill | 42 x 28 | 28 | 70 / 14 % | complete | 297 | 84 % | 2 open | 486 | 34 | 12 open | 346 |
| aioc | 33.5 x 22.5 | 14 | 67 / 17 % | complete | 45 | 85 % | complete | 58 | 39 | complete | 43 |
| kolibri | 47.5 x 32 | 43 | 69 / 14 % | complete | 158 | 82 % | complete | 217 | 64 | complete (mech5) | 226 |
| USB_Keypad | 45 x 30 | 31 | 70 / 13 % | complete | 75 | 83 % | complete | 138 | 68 | complete (mech5) | 428 |
| xesc | 59 x 39.5 | 44 | 70 / 13 % | complete | 85 | 83 % | complete | 128 | 74 | complete (mech5) | 170 |
| slab-pcb-left | 155.5 x 103.5 | 66 | 70 / 9 % | 4 open | 461 | 78 % | complete | 225 | 76 | complete (mech5) | 395 |
| homebrew_486 | 162.5 x 108.5 | 63 | 70 / 9 % | complete | 499 | 79 % | complete | 440 | 75 | complete (mech5) | 458 |
| TelemetryOnboard | 86 x 57.5 | 49 | 70 / 11 % | complete | 438 | 81 % | complete | 265 | 103 | complete (mech5) | 260 |
| OpenFC | 52.5 x 35 | 21 | 69 / 4 % | 1 open | 251 | 72 % | 2 open | 257 | 88 | complete (mech5) | 309 |
| bp6 | 90 x 60 | 128 | 65 / 17 % | 1 open | 341 | 82 % | complete | 390 | | 26 open (mech5) | 387 |
| MokyaLora | 89.5 x 60 | 69 | 68 / 6 % | complete | 293 | 74 % | complete | 394 | 275 | complete (mech5) | 457 |
| complete | | | | 11 of 14 | | | 12 of 14 | | | 12 of 14 | |

- **One side holds the compact board on 12 of the 14**, with the front
  72 to 85 % full by the room's count, in about the work the two-sided
  layout takes (3187 s over the 14 for 3115 with `least`). "A compact
  board is a two-sided board" (compact-outline.md) was the trigger's
  doing, not the boards': the designers' one-sided boards read 68 to
  98 % by the same count (designer-area.md).
- **Moving the least is not a middle way.** It still puts 12 to 128
  parts on the back (the area over 70 % is small parts), which costs the
  second assembly pass all the same, and it completes one board fewer
  than either end (slab 4 open, OpenFC and Bus Pirate 6 one each), as
  side-assign.md found on the designers' outlines.
- **Which choice completes a board is not readable before the layout**:
  OpenFC completes balanced and on neither other arm, Bus Pirate 6 only
  on one side, OtterPill only with the least moved; the fronts' fill
  does not separate them (72, 82, 84 %). One seed each: single boards
  here are the noise docs/handover.md describes, the counts are not.

## The mechanism

On an outline the user gives, the back is the only room there is, and
the tool uses it as before: nothing changed there. On an outline the
tool sizes, the tool has two answers to a board that does not come out,
the back and a larger board, and it now takes them in a designer's
order:

1. **The compact size with every part on the front**
   (`prepare.rs::lower_on_front`, `side_assign::kept_on_front`). The size
   is the one the choice of sides settles, as before; the parts stay
   where the input has them. `sides` in `board-placer.json` and the
   `next:` line say that the front is over the target, that the tool
   kept to one side first and how many parts it would move
   (`sides.kept_on_front`).
2. **The compact size with the sides chosen**, where the first layout
   does not end complete (or leaves parts without a place) and the
   choice has parts for the back: main's balanced choice, a third of the
   budget again. The verdict says `sized_outline.compact` with
   `compact_attempt.one_sided`: what one side left; its files are in
   `<out>/compact-attempt-one-side/`.
3. **The designers' size**, as before, with the budget that is left: at
   least two thirds after one attempt (a board with nothing to choose:
   through-hole, keyboards), one third after two.
   `compact_attempt.before` is the one-sided attempt's record then.

The place check takes the same steps on parts without a place. No
setting: `placer.allow_back` (the existing one) names parts that may go
to the back at once, and the `front`, `back`, `edge` and `place` entries
decide a part's side as before; an outline with a size, a factor or
`shrink` of the user's is not the tool's and none of this runs.

Why the layout and not a level: the fronts that complete on one side and
the ones that do not have the same fill, and compact-outline.md found
the same of every cheaper signal. Why not the least move: see above.

## Evidence

### The 22 boards before and after

`layout-kicad-board <project> <board> <out> auto <project>/layout.json`
at the default budget (1500 s of work), 2 threads, four side by side, a
cold cache each (`final.sh`, compact-outline.md's `lay.sh`): `mech5` is
compact-outline.md's own table (its branch with main merged, the code of
this package's base), `sides1` this branch (`build/scratch/sides/pcb-maker-x3`;
OtterPill again with `pcb-maker-x5` after the fix below; `x3` is the
code handed back but for that fix, the wording of two lines and the
record's `before` field, which it wrote into `outcome`). "On the back"
is counted from the routed board (`backs.py`).

| Board | Parts | mech5: outline mm | / designer | on the back | verdict | work s | sides1: outline mm | / designer | on the back | verdict | work s | sides1: the size and sides |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| nrfmicro | 24 | 44.5 x 30 | 2.43 | 14 | complete | 144 | 44.5 x 30 | 2.43 | 0 | complete | 150 | compact, one side |
| spell_tome_bottom | 25 | 40 x 27 | 0.16 | 17 | complete | 18 | 40 x 27 | 0.16 | 0 | complete | 51 | compact, one side |
| irtoy | 35 | 43.5 x 29 | 1.38 | 25 | complete | 38 | 43.5 x 29 | 1.38 | 0 | complete | 94 | compact, one side |
| otterpill | 43 | 53 x 35.5 | 2.48 | 0 | complete | 448 | 53 x 35.5 | 2.48 | 0 | complete | 933 | designers' size: compact one side left incomplete: 2 unconnected items in KiCad; both sides left incomplete: 12 unconnected items in KiCad (832 s) |
| duel | 45 | 57.5 x 38.5 | 0.52 | 35 | complete | 131 | 57.5 x 38.5 | 0.52 | 35 | complete | 131 | designers' size, compact not tried |
| aioc | 49 | 33.5 x 22.5 | 1.24 | 37 | complete | 394 | 33.5 x 22.5 | 1.24 | 0 | complete | 97 | compact, one side |
| kolibri | 69 | 47.5 x 32 | 2.99 | 64 | complete | 226 | 47.5 x 32 | 2.99 | 0 | complete | 217 | compact, one side |
| main | 80 | 147 x 98 | 0.94 | 0 | complete | 90 | 147 x 98 | 0.94 | 0 | complete | 90 | compact, one side |
| USB_Keypad | 81 | 45 x 30 | 0.60 | 68 | complete | 428 | 45 x 30 | 0.60 | 68 | complete | 631 | compact, both sides after one side left incomplete: new DRC errors: track_dangling 2 (203 s) |
| diybms | 91 | 125.5 x 83.5 | 0.99 | 0 | complete | 191 | 125.5 x 83.5 | 0.99 | 0 | complete | 191 | compact, one side |
| upduino | 111 | 63 x 41 | 1.89 | 0 | incomplete, 17 open | 1170 | 63 x 41 | 1.89 | 0 | incomplete, 17 open | 1170 | designers' size, compact not tried |
| 0xcb-static | 112 | 133 x 89 | 0.49 | 0 | complete | 233 | 133 x 89 | 0.49 | 0 | complete | 233 | compact, one side |
| xesc | 114 | 59 x 39.5 | 1.62 | 74 | complete | 170 | 59 x 39.5 | 1.62 | 0 | complete | 218 | compact, one side |
| stm32_chiffre_36keys | 117 | 143 x 95.5 | 0.84 | 0 | complete | 309 | 143 x 95.5 | 0.84 | 0 | complete | 309 | compact, one side |
| slab-pcb-left | 126 | 155.5 x 103.5 | 1.09 | 76 | complete | 395 | 155.5 x 103.5 | 1.09 | 0 | complete | 286 | compact, one side |
| homebrew_486 | 127 | 162.5 x 108.5 | 0.78 | 75 | complete | 458 | 162.5 x 108.5 | 0.78 | 0 | complete | 440 | compact, one side |
| bumwings_v001R64_rp2040zero_sd | 129 | 211 x 140.5 | 0.92 | 0 | incomplete, 1 open | 947 | 211 x 140.5 | 0.92 | 0 | incomplete, 1 open | 947 | designers' size: compact left incomplete: 2 unconnected items in KiCad; new DRC errors: copper_edge_clearance 3, invalid_outline 2 (454 s) |
| TelemetryOnboard | 140 | 86 x 57.5 | 0.57 | 103 | complete | 260 | 86 x 57.5 | 0.57 | 0 | complete | 424 | compact, one side |
| coco2 | 156 | 209 x 139.5 | 0.76 | 0 | complete | 283 | 209 x 139.5 | 0.76 | 0 | complete | 283 | compact, one side |
| OpenFC | 164 | 52.5 x 35 | 1.50 | 88 | complete | 309 | 52.5 x 35 | 1.50 | 88 | complete | 566 | compact, both sides after one side left incomplete: 2 unconnected items in KiCad (257 s) |
| bp6 | 227 | 98.5 x 66 | 1.80 | 0 | complete | 905 | 90 x 60 | 1.49 | 0 | complete | 390 | compact, one side |
| MokyaLora | 443 | 89.5 x 60 | 0.78 | 275 | complete | 457 | 89.5 x 60 | 0.78 | 0 | complete | 394 | compact, one side |

```
mech5:  20 of 22 complete,  9 boards on one side, 951 parts on the back, area 177868 mm2, work 8005 s
sides1: 20 of 22 complete, 19 boards on one side, 191 parts on the back, area 176767 mm2, work 8245 s
complete: lost 0, gained 0; area after / before: sum 0.99; area / designer, median: 0.96 both
against main before the compact size (main5): 19 complete, area 0.74 of it
```

- **Ten boards went from two sides to one on the same outline, all
  complete**: nrfmicro, spell_tome, irtoy, aioc, kolibri, xESC2, slab,
  homebrew_486, TelemetryOnboard, MokyaLora (14 to 275 parts on the back
  before). Nineteen of the 22 are on one side now; the designers have
  seven with nothing and fifteen with at most six parts on the other.
- **Bus Pirate 6 stays on the compact size** (90 x 60 mm for 98.5 x 66,
  one side, 390 s of work for 905): with the sides chosen its compact
  attempt had left 26 connections open.
- **Two boards took the second step and completed with parts on the
  back**, as main lays them out: OpenFC (one side left 2 connections
  open after 257 s; 566 s in all for 309) and USB_Keypad (one side left
  two dangling tracks after 203 s; 631 s for 428). On the pinned size at
  a third of the budgets USB_Keypad completes on one side: the same
  near miss either way.
- **OtterPill took all three steps** (one side 2 open, both sides 12
  open, complete on the designers' size): 933 s of work for 448. It is
  the cost case: 832 s on the compact size that no attempt completes.
- **No completion and no area lost**; work 3 % up in the sum. The eight
  boards with nothing to choose (keyboards, through-hole boards, Duel
  and UPduino whose compact size is not tried) repeat main's run to the
  work second.
- The parts on the back, pooled over the 22, against the designers'
  other side (`census.py` on `sides1`): capacitors 90 for 112, resistors
  70 for 69, small ICs 11 for 23, diodes and LEDs 12 for 56, large ICs
  none for 2; the parts on the same side as the designer has them went
  from 1557 to 1993 of 2480.

One seed and one run per board, as the package rules ask: the ten boards
that moved the same way are the result, the single near misses are not.

A fault found by this run and fixed after it: the second attempt handed
its work on with the first attempt's counted twice (OtterPill: 1317 s
reported for 832), which left the designers' size 500 s where it had 668
coming. `sides1`'s OtterPill row is the run with the fix; the other 21
boards make at most one failed attempt and are not touched by it.

### The short tier

The short tier's tasks bring their own outline, so nothing of this runs
on them. One layout each from the prepared inputs of the night of
2026-12-15 at a third of the budget (compact-outline.md's `short.sh`),
compact-outline.md's `m5` against this branch (`short/sides1`,
`pcb-maker-x3`):

| Board | m5: verdict, open, new errors, vias, mm | sides1: verdict, open, new errors, vias, mm | Routed board |
| --- | --- | --- | --- |
| 0xCB-dev__0xCB-1337__1337-v4.0 | complete, 0, 0, 65, 1450 | complete, 0, 0, 65, 1450 | identical |
| CDFER__Business-Cards__USB_Cable_Tester__PCB | complete, 0, 0, 85, 1889 | complete, 0, 0, 85, 1889 | identical |
| CDFER__Business-Cards__USB_Keypad | incomplete, 0, 6, 155, 1981 | incomplete, 0, 6, 155, 1981 | identical |
| CDFER__Business-Cards__WLED_Matrix | incomplete, 3, 0, 139, 2672 | incomplete, 3, 0, 139, 2672 | identical |
| CRImier__MyKiCad__framework_mobo_lefthalf | incomplete, 0, 6, 105, 1330 | incomplete, 0, 6, 105, 1330 | identical |
| ISSUIUC__ISS-PCB__MIDAS-MK1.1__MIDAS-MK1.1-revA | complete, 0, 0, 277, 4108 | complete, 0, 0, 277, 4108 | identical |
| OpenDrone-hw__OpenFC-Lite__OpenFC | complete, 0, 0, 174, 1479 | complete, 0, 0, 174, 1479 | identical |
| Seeed-Studio__OSHW-reCamera-Series__reCamera_S101_v1.1 | complete, 0, 0, 72, 696 | complete, 0, 0, 72, 696 | identical |
| bitshiftcrazy__spell_tome__spell_tome_bottom | complete, 0, 0, 7, 258 | complete, 0, 0, 7, 258 | identical |
| duckyb__eternal-keypad__eternal-keypad | complete, 0, 0, 32, 3069 | complete, 0, 0, 32, 3069 | identical |
| duckyb__urchin__main | incomplete, 0, 8, 40, 2609 | incomplete, 0, 8, 40, 2609 | identical |
| tomunderwood99__CharlieBoard__Blue_Line | complete, 0, 0, 26, 230 | complete, 0, 0, 26, 230 | identical |
| sum | 8 complete, 3 open, 1177 vias, 21771 mm | 8 complete, 3 open, 1177 vias, 21771 mm | |

The twelve routed boards are byte-identical.

### The gate

On 409763d4 (the code as handed back): `cargo fmt --check`,
`cargo clippy --workspace --all-targets -- -D warnings`,
`bash scripts/check.sh --fast` and
`cargo test --release --test agent_walkthrough` all exit 0. The three
steps on one board were run by hand on OtterPill at a budget of 12 s
(`build/scratch/sides/t/otter`: one side and both sides leave parts
without a place, the designers' size completes, `compact_attempt.before`
and both directories are there).

## What is left

- **A board that needs both attempts has a third of its budget for the
  designers' size.** None of the 22 got there with less than it needed;
  a large board that completes only on the designers' size after 500 s
  and more of work would. The two attempts could share one third.
- **The one-sided attempt is not cut short.** OtterPill and OpenFC spent
  486 and 257 s on one side before the next step; nothing cheaper than
  the layout says a side will not do (above).
- **Duel**: its compact size is not tried (the room's raise sets the
  size), so the designers' size chooses sides as main does and 35 parts
  go to the back of a board whose designer used one side. The rule
  "one side first, then the back" on that size has no second size to
  fall back on and was not built.
- **The mechanical rule** (rule 2) is by reference and footprint name
  (`reached_by_hand`); a display or a keypad's LEDs facing the user
  (MokyaLora) are not known to the tool and need the agent's `back` or
  `front` entry.
- **Heights** are not in the boards the tool reads; "tall parts on one
  side" was not measurable here.
- The free-sides tasks on the designers' outlines (side-assign.md) take
  the same code as before and were not run again.
