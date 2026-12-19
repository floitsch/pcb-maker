# Protectors recognised on older boards, pulled to their lines (2026-12-19)

The two small parts of the unmerged `near-auto` branch
(054d52cf, 2026-12-16), ported alone onto main 0405163e. `near-auto` as
a whole was not merged (vaio_re lost its completion); its
`Constraints::at_pins` in the legaliser, its load-capacitor relation and
its IC pulled to a fixed crystal or inductor are **not** here. Outcome:
the review's `emc.esd-far` goes on the boards of KiCad 6 and 7 as
expected and no board loses completion, but **two boards that were
incomplete before gain one KiCad unconnected item each** (osprey_rev_a
through part 1, jetson-nano-baseboard through part 2). By the brief's
rule that is for the coordinator to decide; nothing was tuned.

## What changed

`board_placer/decoupling.rs` (`decoupling_relations`), no config key:

1. **The value in either spelling.** The protector's value was read as a
   `property "Value"` only; boards of KiCad 6 and 7 spell it
   `fp_text value`, so `quality::esd_protector` saw an empty value and
   the part had no relation. Now `kicad_nets::footprint_value`, as the
   review reads it.
2. **The lines before the rail.** A protector's anchors are the
   connector pins on the nets it guards that are no rail
   (`quality::rail_name`); the connector pins on its supply only where
   that leaves none. Before, any connector with a pin on the protector's
   rail was as good an anchor as the connector whose data lines it is
   on (the two chiffre boards' U2, once recognised, went 59 mm from the
   USB connector).

Test: `a_protector_of_an_older_board_is_pulled_to_the_connector_on_its_lines`
(`board_placer/tests.rs`). Docs: `placer.md`, `constraints.md`,
`agents/layout.md`.

## Before and after

`layout-kicad-board` on the inputs and `layout.json` of the night of
2026-12-19's sweep, default budget, `RAYON_NUM_THREADS=2`, ten side by
side, one seed. Before: that night's results (main a376c96b; the code
equals 61f15f3b's and this branch's base). After: this branch
(a6d3c6d0's source). `emc.esd-far` by `review-kicad-board` on the result
project, all of the board's findings. Scripts and outputs:
`build/scratch/esd-recog/` (`run.sh`, `collect.sh`).

| board | value spelt | complete | KiCad unconnected | open connections | esd-far | work s |
| --- | --- | --- | --- | --- | --- | --- |
| neotron-pico | `fp_text` | complete | 0 | 0 | 1 -> 0 | 547 -> 467 |
| hackrf-one | `fp_text` | complete | 0 | 0 | 2 -> 0 | 1218 -> 728 |
| stm32_chiffre_36keys | `fp_text` | complete | 0 | 0 | 0 | 478 -> 461 |
| stm32_hotswap_chiffre | `fp_text` | complete | 0 | 0 | 0 | 775 -> 468 |
| ghoul | `fp_text` | complete | 0 | 0 | 0 | 1143 -> 684 |
| osprey_rev_a | `fp_text` | incomplete | **0 -> 1** | 1 -> 2 | 1 -> 0 | 1491 -> 1487 |
| jetson-nano-baseboard | property | incomplete | **0 -> 1** | 0 -> 1 | 1 -> 3 | 1270 -> 1502 |
| RP2040_base | property | incomplete | 24 -> 8 | 33 -> 7 | 3 -> 6 | 1584 -> 1324 |
| motherboard (byrantech) | property | incomplete | 2 | 2 -> 3 | 1 -> 0 | 1557 -> 1277 |
| zpn_devboard | property | complete | 0 | 0 | 0 | 1486 (byte-identical) |
| all 10 | | 6 complete, the same six | | | 9 -> 9 | |

- No board loses completion. The six complete boards stay complete with
  no unconnected item; the five of them that changed finish in less work.
- osprey_rev_a and jetson-nano-baseboard were incomplete before without
  an unconnected item (new clearance errors: 1 and 2) and are incomplete
  after with one unconnected item each (jetson also keeps its 2
  clearance errors and gains one `items_not_allowed`).
- `emc.esd-far` in sum does not move: 5 findings gone on the four boards
  where the recognition or the anchors helped (neotron U402, hackrf D3
  D9, osprey U4, byrantech U26), 5 more on jetson and RP2040_base
  (jetson D3 gone, D6 D11 IC2 new at 22 to 44 mm; RP2040_base D1 U29 U30
  new, U43 from 21.6 to 92.1 mm). On both of those the relation is
  present and the placement kept is another one; `near-auto`'s census
  put jetson's protectors under "relation present, lost in the
  legaliser", which this branch does not touch.
- The two chiffre boards and ghoul had no `emc.esd-far` in this night
  before either (the census counted them on the night of 2026-12-16);
  their placements change because their protector now has a relation.

## Which part does it

Two binaries with one part each (`pcb-maker-part1-only`: the value's
spelling, the anchors as before; `pcb-maker-part2-only`: the anchors,
the value as a property only), the result board compared byte for byte:

| board | part 1 only | part 2 only |
| --- | --- | --- |
| osprey_rev_a | identical to after (1 unconnected) | identical to before |
| jetson-nano-baseboard | identical to before | identical to after (1 unconnected) |

- **osprey_rev_a: part 1.** Its U4 (USBLC6-2P6) is recognised now and
  comes to J1 (the finding is gone); the board, one open connection and
  a clearance error before, ends with two open connections of which
  KiCad counts one item. Part 2 changes nothing on it.
- **jetson-nano-baseboard: part 2.** Its values are properties, so
  part 1 changes nothing. With the anchors narrowed to the lines, the
  race keeps another placement (placement 2, "96.2 % fewer open
  terminals after the rip-up than the first-ranked", against placement 1
  before with the probes not separating them) and that one ends with one
  unconnected item and three protectors far.
- By the same reading of the spelling, RP2040_base's and byrantech's
  changes are part 2's and the five other `fp_text` boards' start with
  part 1 (not run apart).

Both boards are near misses on both sides (0 or 1 item), one seed each;
whether that is the mechanism or the lottery of which placement the race
keeps was not measured (no pooled seeds, by the package rules).

## Identity

Boards without a protector, the result board byte for byte the same as
the night's: Blue_Line, E-Fidget-Lite, d20_pcb (three of three). Also
zpn_devboard, whose protector's anchors do not change.

## Gate

At a6d3c6d0: `cargo fmt --check` 0, `cargo clippy --workspace
--all-targets -- -D warnings` 0, `bash scripts/check.sh --fast` 0,
`cargo test --release --test agent_walkthrough` 0 (3 passed),
`docs/config-reference.md` not stale.

## Carried over from near-auto (that branch will not be merged)

### Census: why crystals, inductors and protectors ended far

26 findings on 20 boards where the designer's board is clean (the night
of 2026-12-16, `pcb-maker-main-59688f06`): `emc.crystal-far` on 7
boards, `emc.esd-far` on 8, `power.switch-inductor-far` on 5
(`emc.track-under-crystal` on 8, not in the census).

| cause | findings | boards |
| --- | --- | --- |
| no relation: the protector's value read as a property only, the board spells it `fp_text value` (KiCad 6, 7) | 6 | neotron-pico U402, hackrf D1 D3, the two chiffre U2, ghoul D43 (**fixed here**) |
| no relation: the crystal or inductor is fixed, its IC is free | 3 | osprey Y1, koeg Y3, RP2040_base L3 |
| no relation: the board's parts have no references | 1 | krishveercard |
| relation present, kept by the anneal, lost in the legaliser | 15 | vaio_re L1 L2 L3, MIDAS-MK2 L301, OpenFC L2, a13 L5, woagboard Y2, katia Y1, byrantech Y2, link Y1, zpn U19, jetson D3 D6 D7 D11 |
| no room (no legal place at the fixed IC's pins) | 1 | protoesp Y1 |

The legaliser: on woagboard, OpenFC, katia and protoesp every violated
relation was 0.0 after the anneal and 5 to 11 mm after `legalize`, and
unchanged by the refinement and `repair_relations` (which takes free
room only). The legaliser's spot cost is displacement, escape-demand
overflow and crossings; a part's near relations count only with
`follow_anchors` (`decoupling_near`, off). Whether a seed loses the part
is a lottery (OpenFC L2: 0.0 in one seed, 8.3 mm in the next), so the
race's choice of placement decides the finding.

Load capacitors (a capacitor between a crystal's pin on a net of at most
four pads and ground, pad to pad, 112 on the sweep's boards): designers
1.8 mm in the median, 4.8 mm at the 90th percentile, 1 over 8 mm; the
night's layouts 3.8 mm, 17.8 mm, 24 over 8 mm.

### What near-auto tried beyond these two parts (not merged, not here)

- A fixed crystal or inductor whose IC is free and unnamed: the IC
  pulled within 3 mm of the fixed part's pad.
- A load capacitor within 2 mm of its crystal's pin (`NearAny`).
- `Constraints::at_pins`: these parts' near relations weigh in the
  legaliser's choice of spot (4 mm of displacement per mm missed).

They came in one step and were judged together: over 20 boards the
findings went from 22 to 18, vaio_re lost its completion (its three
inductors are the parts that moved) and no board gained one. They should
be separated and judged one at a time before any is merged. The code is
on branch `near-auto` (`git diff 59688f06 054d52cf`).

### What is left

- The legaliser loses the near relations of crystals, inductors and
  protectors (15 of the 26 findings; jetson and RP2040_base above).
- The skeleton path loses the relations of passives placed around the
  skeleton (MIDAS-MK2, OpenFC).
- `repair_relations` takes free room only; a part without a free spot at
  its pins stays far (an eviction as `evict_for` does would be the
  general repair).
- A capacitor's value is still read as a property only: on a board of
  KiCad 6 or 7 no capacitor counts as bulk (5 mm instead of 2.5). Not
  changed: it would move placements of every older board.
- A crystal is pulled to every IC pin on its nets, one relation each: an
  oscillator that clocks several ICs has relations that cannot all hold.
- krishveercard's parts have no references; nothing is recognised.
- Tracks under a crystal were not started: the review's box is the
  body's inside, where an SMD crystal's own pads lie, so a rule area
  would close its own nets out; it needs a cost in the router per net.
- `docs/design-review.md`'s firing counts were not measured again.
