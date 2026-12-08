# An outline the tool sizes (2026-12-03)

A project imported from a schematic has no outline; its starter
constraints say `"outline": {}` and the tool sizes the board. The agent
trial of 2026-11-30 (machdyne's eis, `build/scratch/trial-1130`) found
three defects: the place check said `complete` at 75.5 x 50.5 mm, the
layout of the same project used 84.5 x 56.5, one added `near` entry gave
100 x 74 (the designer's board is 80 x 40) and nothing said so; the
sizing took 146 s of the placement's 600 s, so the layout placed without
the race over skeletons at the default budget; and nothing related the
size to need.

## How it worked

`place-kicad-board` drew the outline at `default_area_factor` times the
parts' area (2 on two copper layers, 1.5 on more) and never changed it.
`layout-kicad-board` (`size_outline`) placed the board at that size with
a full placement, routed a probe (the first route with 60 s of
negotiation, no clean-up), and while the probe left a connection open
grew the area by a quarter, up to three times; where no size routed
completely it took the one with the fewest open. "4 tried" meant four
placements and four probe routes, all out of the placement's share.

## What the stored runs say

The probe's open count is not a measure of size. The eight eis layouts
of the trial and the from-schematic runs of 2026-09-29 (`build/from-schematic`),
open terminals after the probe by size:

| run | 1.0 x | 1.25 x | 1.56 x | 1.95 x | used |
| --- | ---: | ---: | ---: | ---: | --- |
| eis r0, r2, t1 (one placement) | 4 | 0 | | | 84.5 x 56.5 |
| eis r4 | 3 | 0 | | | 84.5 x 56.5 |
| eis r1 (seed 101) | 10 | 1 | 3 | 2 | 84.5 x 56.5 |
| eis r3 (one `near` added) | 5 | 2 | 8 | 1 | 100 x 74 |
| eis r6 | 12 | 13 | 1 | 5 | 94 x 63 |
| eis t3a (a part moved 4 mm) | no place | 2 | 1 | 1 | 100 x 74 |
| CM5_MINIMA_3 | 7 | 5 | 1 | 0 | 143.5 x 95.5 |
| interf_u | 78 | 87 | 4 | 0 | 191.5 x 128 |
| kit-dev-coldfire | 36 | 15 | 13 | 18 | 172.5 x 115 |

More area gave more open connections in six of the steps above, the
size chosen for one project took three values, and the layouts at the
grown sizes were not complete more often for it (eis: 5 of 8 complete;
CM5 and kit-dev incomplete at 2.1 and 1.6 times the designer's area).
The sizing cost 110 to 303 s of work on eis, where the placement's whole
share is 600.

The first size is already about the designer's. A 20 s place check of
each judged project with main (`probe.sh`, `table0.py`):

| project | layers | parts | first size mm | full (front) | room's smallest | designer mm | area / designer |
| --- | ---: | ---: | --- | ---: | --- | --- | ---: |
| eis | 4 | 119 | 75.5 x 50.5 | 0.68 | 74.5 x 50 | 80 x 40 | 1.19 |
| hdmi-mipi-bridge (holds dropped) | 4 | 121 | 64.5 x 43 | 0.62 | 61 x 40.5 | 68 x 45 | 0.91 |
| pico-ice (holds dropped) | 4 | 95 | 64.5 x 43 | 0.48 | 54 x 36 | 22.9 x 61 | 1.99 |
| fructus (holds dropped) | 4 | 161 | 100 x 68 | 0.45 | 87.5 x 59.5 | 85 x 56 | 1.43 |
| CM5_MINIMA_3 | 6 | 84 | 100 x 70.5 | 0.36 | 75.5 x 51 | 61.2 x 64.2 | 1.79 |
| complex_hierarchy | 2 | 68 | 100 x 69.5 | 0.51 | 86 x 59.5 | 100.7 x 80 | 0.86 |
| ecc83-pp | 2 | 15 | 68 x 45.5 | 0.51 | 58.5 x 39.5 | 52.1 x 46.4 | 1.28 |
| ecc83-pp_v2 | 2 | 15 | 61 x 41 | 0.52 | 53 x 35.5 | 48.3 x 41.9 | 1.24 |
| interf_u | 2 | 23 | 137 x 91.5 | 0.47 | 115 x 77 | 115.6 x 108.2 | 1.00 |
| kit-dev-coldfire | 4 | 160 | 138 x 92 | 0.68 | 136 x 90.5 | 157.5 x 91.4 | 0.88 |
| multichannel_mixer | 2 | 114 | 152 x 101.5 | 0.50 | 129 x 86 | 110 x 111 | 1.26 |
| pic_programmer | 2 | 63 | 157 x 105 | 0.45 | 126.5 x 84.5 | 160 x 99.1 | 1.04 |
| sonde xilinx | 2 | 25 | 94.5 x 63 | 0.45 | 76.5 x 55.5 | 80.4 x 43.2 | 1.71 |
| StickHub | 2 | 94 | 55 x 37 | 0.51 | 47.5 x 32 | 16.5 x 40 | 3.08 |
| video | 4 | 184 | 220 x 146.5 | 0.64 | 210.5 x 140.5 | - | - |

The three trial projects with a given outline (hdmi-mipi-bridge,
pico-ice, fructus) have no automatic size in their own constraints; for
this judge their copies got `"outline": {}` and lost the entries that
hold parts at absolute poses (`place`, `fixed`), since a sized rectangle
does not contain poses taken from another board.

## What changed

- **One size, computed.** The placer's preparation settles the size
  (`settle_outline`, `board_placer/place/prepare.rs`): the area's size,
  each side raised to the room's `smallest_outline_mm` at that size
  (held parts' area, large parts side by side, the largest part, a row,
  an edge's parts in single file). It is a function of the board and the
  constraints: no placement, no route, no seed. The place check and the
  layout call the same preparation, so they agree. On the judged
  projects the room's smallest lies under the area's size everywhere,
  so the size is the first size of the table above.
- **No growth by probe.** `size_outline` keeps only the `shrink` search
  (an entry the user writes). The layout's placement has its whole
  share, and the race over skeletons runs at the default budget.
- **Said.** `sized_outline` in `board-placer.json` and in the verdict of
  a place check and a layout: `size_mm`, `area_size_mm`, `area_factor`,
  `utilization`, `raised_for`, `smallest_outline_mm`, `pin` (the
  `outline` entry with this width and height) and `summary`, the line on
  stdout. A place check of eis at the pin wrote the board of the
  unpinned check, byte for byte.

A lever tried and removed: placing again on `room.suggested_outline_mm`
when a placement left parts without a place. On CM5_MINIMA_3 at 20 s of
work it enlarged the board three times, to 140.5 x 99 mm at 18 % full,
and J101 (held at an edge) had no place at any of them: area was not
what it lacked. The verdict's hints name the part and the constraint, as
on a board with a given outline.

Not done: a routing-room estimate. The repository has none (the verdict's
`room` is area, strips, rows and edges), and the stored probes give no
data to fit one to. Whether the area's size completes as often as main's
grown sizes is what the judge measures; its `grown` arm lays every
project out at a quarter more area (`area_factor` 1.875 and 2.5), which
is the evidence for or against a larger default factor.

## Judge

`experiments/sized-outline/judge.py` (run from
`build/scratch/sized-outline/`, tables in `tables.md` there): place
checks of the new binary at seeds 1, 101, 201; the short tier with the
new binary against the nightly of 2026-12-02 by `placement_digest`;
layouts at the default budget, main `a66acf9a` against this branch, 15
projects at three seeds, work rates pinned (`3.15e6,150e6`), 2 threads a
layout.

The from-schematic benchmark itself (`benchmarks/from-schematic/run.py`)
does not run on this machine: its demos
(`benchmarks/real/external/_downloads/kicad-src/demos`) are absent. The
judge lays out the projects its run of 2026-09-29 imported
(`build/from-schematic/*/project`), with today's binaries.

Results: not in at the time of writing; see the tables.
