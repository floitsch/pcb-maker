# The pairs' pass within the budget (2026-12-16)

Package `pairs-budget`, on main 55697181. The pass that tries the recognised
differential pairs after the route ([pairs-default.md](pairs-default.md))
had two weaknesses:

1. On a board whose route used its whole budget nothing was tried; each
   pair's `why` said "the route used its budget of work, none was left for
   coupling". Those are the boards with the most pairs.
2. The board routed again for its pairs ran a whole ladder, also after
   attempts that could not gain.

## What changed

- **A reserve of the pairs' own.** The probe and the commit of the pairs it
  coupled have 5 % of the budget, at least 8 and at most 40 s of work. A
  board that used its budget has its pairs tried between its tracks all the
  same and may end that much past the budget. A commit KiCad rejects is
  tried once more without the pairs its report names. An incomplete board
  is tried too; the acceptance is unchanged (no more unconnected items, no
  more errors of any type).
- **The second route ends early.** The board routed again ends at its first
  attempt that is no worse than the routed board by KiCad. Two stricter
  gates were tried and removed: ending after first attempts that left more
  open than the routed board, and ending after first attempts that coupled
  nothing new. Each lost 0xCB-1337 v4.0 its coupled pair (a later seed
  round wins such boards back).

## Before and after

Route mode on the placements of the night of 2026-12-16, 400 s of ladder
budget, 2 threads, four side by side, cold cache; base main 55697181, after
the branch's tip (binary of e638e21f). Pairs are coupled / partly /
single-ended. KiCad's error counts of the base runs were trimmed for disk
space and are not compared.

| board | status | unconnected | pairs before | pairs after | work s before | after |
| --- | --- | ---: | --- | --- | ---: | ---: |
| 0xCB-1337 pcb | complete | 0 | 0 / 2 / 1 | 0 / 2 / 1 | 389 | 389 |
| capybully | complete | 0 | 1 / 0 / 0 | 1 / 0 / 0 | 641 | 641 |
| MIDAS-MK2.1 | complete | 0 | 2 / 0 / 0 | 2 / 0 / 0 | 752 | 622 |
| Quanta75 stamp | complete | 0 | 1 / 1 / 7 | 1 / 1 / 7 | 794 | 731 |
| glasgow | incomplete | 51 | 0 / 0 / 1 | 0 / 0 / 1 | 428 | 441 |
| jetson-nano-baseboard | incomplete | 5 | 2 / 6 / 68 | 2 / 6 / 68 | 442 | 527 |
| katia | incomplete | 3 | 0 / 0 / 6 | 0 / 0 / 6 | 421 | 479 |
| protoesp | incomplete | 1 | 0 / 1 / 0 | 0 / 1 / 0 | 383 | 386 |
| RP2040_base | incomplete | 36 | 0 / 0 / 6 | 0 / 0 / 6 | 423 | 439 |
| bumwings (no pair) | complete | 0 | - | - | 51 | 51 |
| spell_tome (no pair) | complete | 0 | - | - | 9 | 9 |

Layouts (default budget): MotionCubeViewAllForces 487 -> 161 s of work with
the same result; 0xCB-1337 v4.0, ATAT1800 and woagboard unchanged.

No status, no unconnected count and no pair's outcome changed. What changed
on the boards that used their budget is that the pairs are now tried and the
reasons are the pairs' own. On jetson, of the 68 pairs left single-ended:

| reason | pairs |
| --- | ---: |
| the coupled run found no path between the kept tracks | 33 |
| fewer than two parts with the pair's pads side by side (placement) | 27 |
| the hard repair's budget ran out before the run | 6 |
| a coupled route no better than the routed one, a stub, a rejected commit | 5 |

So on a board like this the reserve buys the diagnosis, not copper: a pair
routed single-ended first is rarely given room afterwards. The cost is the
reserve and KiCad's checks of the candidates (jetson 85 s, katia 58 s,
others 3 to 16 s).

## What is left

- **Pairs first.** 33 pairs on jetson find no path between the other nets'
  tracks. Coupling them needs the pairs routed before, or negotiated with,
  the nets around them without losing completions (the negotiated mode
  loses them, pairs-default.md), for instance the recognised pairs as the
  first nets of the normal route with their fallback per pair.
- **Placement** stays the other half ([pair-rows.md](pair-rows.md)).
- jetson's pass cost more than the 40 s cap of the reserve; the checks of
  the candidates are outside it.
- The layout runs of 0xCB-1337 v4.0, ATAT1800 and woagboard show the base's
  work to the second; they were not checked for having exercised the new
  code.
