# The machine: speed and load, memory ledger and KiCad's DRC cache

Answers: why a run waits (`memory ledger: waiting to reserve ...`), how runs on one machine share its memory, where KiCad's DRC results are cached and how to turn the cache off, and why KiCad's checks run without the user's global libraries.

Entry point and cookbook: [../agents.md](../agents.md).

## Speed and load

Budgets are work, in seconds of a reference machine (a Ryzen 5950X,
idle): `total_seconds` 1500 is the work that machine does in 1500 s. The
same inputs give the same board on a slower machine, on a loaded one and
at any thread count (`RAYON_NUM_THREADS`); only the wall clock differs.
Nothing has to be set for that. One exception is known: KiCad's check
names a missing connection between a zone and a pad by other items from
run to run, and on a board whose last repairs work on such a connection
two runs can end with different copper there (both are checked by KiCad
as usual). What KiCad's check otherwise reports differently from run to
run on one file is made the same before anything reads it: the items
that name a missing connection between pads, vias and tracks, and a
`solder_mask_bridge` under a mask-only item (a text or a line on a mask
layer) over copper of several nets, which `drc.json` lists once per such
item, with the item alone, where KiCad lists it once per copper item it
happened to meet, other items in the next run.

- A run measures the machine in its first second and prints it (`work
  rate: ... (reference); measured ... 0.35 and 0.16 of the reference`).
  A layout then says what its budget is here (`layout: the budget is a
  ceiling of 1500 s of work ..., not the expected run time: ... All of
  the budget, one thread's work at a time, would take about 4300 to
  9400 s of wall clock on this machine ...; a stuck run is cut by the
  wall guard after 36000 s (exit 3)`; `predicted_wall_seconds` in
  `status.json` has the two figures). That is the ceiling's wall clock,
  not an estimate of the run: a layout ends when its board is done (a
  two-layer board of 49 parts used 82 s of its 1500), work on several
  threads counts each thread's, so threads side by side shorten it, and
  the measurement follows the load of that second. Plan a timeout from
  the wall guard's figure, or watch `work_seconds` of
  `work_budget_seconds` in `status.json`. The result does not depend on
  any of it.
- The wall clock stops only a run that is stuck: a layout at
  `wall_guard` (8) times its budget, times the slowdown measured at the
  start (at most 4); route mode's phases at 8 times their work, likewise
  stretched; fixed caps of single steps (KiCad's check of an input, a
  local repair's search) at 4 times their idle allowance, likewise
  stretched. A machine that turns four times slower during a run stays
  inside them. A run that is cut says `wall guard: the wall clock cut
  the run short`, exits 3 and lists the cut in the verdict (`cut`): do
  not compare its board with another run's. That holds for the repairs
  after the route too (since 2026-12-10): a repair that a deadline or a
  step's safety stop ended or refused is listed as `repair`, a kicad-cli
  run past its timeout or a check's safety stop as `kicad`, and a
  layout's step after its routes (a repair, the saving of the fills)
  that its deadline skipped as `layout` (since 2026-12-15). Route mode's
  `deadline_seconds` counts KiCad's checks, which are not work there: a
  deadline of three times the budget passes inside the repairs of a
  board whose check takes ten seconds, and the run is then cut. With
  `PCB_ROUTER_NO_WALL_GUARD` no deadline is set from `deadline_seconds`
  and the steps' safety stops are off: work and counts alone end the
  run (kicad-cli keeps `PCB_KICAD_TIMEOUT`).
- Waiting in the memory ledger (below) is wall clock, not work: it
  changes when a run ends, not what it produces (`ledger_wait_seconds`).
- What still depends on the machine: a board whose router needs more
  memory than the machine has is refused (an input error, not another
  board); `layout-kicad-board` with a free dimension probes as many
  sizes side by side as memory and threads allow, which decides which
  sizes it tries.
- `PCB_WORK_RATE=<expansions/s>[,<placer units/s>]` applies other rates
  than the reference's (an experiment: the same budget then buys other
  work, and another board).

## The memory ledger

**In effect on Linux only.** The machine's memory and a process's
resident size are read from Linux's `/proc`. On macOS and Windows both
are unknown: the reservations are written and `pcb-maker ledger` lists
them, but the ledger has no capacity, so no run waits for another, and
what this section and "Speed and load" say follows from the machine's
memory does not apply there. `PCB_MAKER_MEMORY_MB` is the limit to set
by hand. On Windows the ledger's default file is in the user's temporary
directory, and the cache below is under `%LOCALAPPDATA%\pcb-maker\cache`
when neither `XDG_CACHE_HOME` nor `HOME` is set.

**Memory: the machine's ledger**. `route-kicad-board`,
`layout-kicad-board`, `place-kicad-board` and `drc-kicad-board` reserve
their memory in one ledger file per machine (`PCB_MAKER_LEDGER`, default
`$XDG_RUNTIME_DIR/pcb-maker-ledger.json`, else
`/tmp/pcb-maker-ledger.json`; `off`: none) before they allocate: what the
process holds and its routers' estimated peak (their lattice maps and
600 MB, with a 1.25 margin), 2.2 GB more while kicad-cli runs. Every kicad-cli
that loads a board runs inside a reservation:
`drc-kicad-board`, `place-kicad-board` and `inspect-routing-run
--native-check` reserve KiCad's 2.2 GB up front, every other command
that runs kicad-cli (`export-kicad-fab`, `fab-kicad-board`,
`import-kicad-netlist`) reserves it at its first check, and `pcb-maker
ledger` marks a reservation's check `[KiCad's check: 2253 MB, reserved]`
or `running`. Once a run has waited for a kicad-cli it reserves what its
checks take (1.25 times the largest so far and 128 MB, at least 512 MB)
in place of the 2.2 GB.

**When a run starts.** A run starts when both hold, or when no other
run holds memory:

- the reservations of every run on the machine and its request fit the
  ledger's capacity, the machine's memory less 6 GB
  (`PCB_MAKER_LEDGER_MARGIN_MB`);
- the memory available now, less what the admitted runs have reserved
  and not yet used, covers the request and 2 GB kept free.

Nothing else is held back for other programs: what they use is gone
from the memory available, and no allowance for what they might take is
added. On a machine of 16 GB with 9 GB available, three layouts of
800 MB start at once. `pcb-maker ledger` shows the capacity, the
reservations and the second figure.

**When a run waits.** It says so at once on stderr and in `status.json`
(`waiting`), with what it waits for, when the wait ends and how to run
without the ledger:

```
memory ledger: waiting to reserve 778 MB for a router of 6 MB of maps at 0.1 mm: 35800 MB of 58065 MB reserved by 10 other runs; the memory available less what the other runs have reserved and not yet used is 0.1 GB, short of the 758 MB it would take of it and the 2.0 GB kept free (it starts when the memory is there and ends with exit 4 after 600 s without it; pcb-maker ledger lists the runs; PCB_MAKER_LEDGER=off runs without the ledger; waited 0 s)
```

The wait of a run that has not started is bounded:

- **The memory is not there**: it looks again every 2 s and starts when
  it is; after 600 s it ends with exit 4 and a verdict whose error names
  what held the memory. Nothing was started, so nothing is lost: rerun
  when fewer runs share the machine. It does not start regardless,
  because running into memory that is not there ends with the kernel
  killing a process, perhaps another program's.
- **The memory is there, but an older request waits** (`behind an older
  request`: another run that asked first and does not fit yet, usually a
  benchmark harness's large board; docs/benchmarks.md, "Memory ledger"):
  it lets that one go first for at most 60 s, then goes ahead and says
  so (`warning: the memory was there and it went ahead of an older
  request after 60 s`). `drc-kicad-board`, `inspect-routing-run
  --native-check` and `place-kicad-board` hold their memory for seconds
  and do not wait behind an older request at all (`pcb-maker ledger`
  marks them `[short]`).

`PCB_MAKER_LEDGER=off` runs without the ledger: the run neither waits
nor is seen by the others. Use it for a single run on a machine whose
memory you know; with several runs side by side it gives up what keeps
them from exhausting the machine together. `PCB_MAKER_LEDGER_SHORT` is
not needed to get a run started (since 2026-12-10; it remains for the
harness and tests: `1` makes a route's or a layout's requests skip the
order at once, `0` makes a short command's wait in it).

Routers that would run side by side run fewer at a time when the ledger
has no room for all, which does not change the result.

**While a run runs.** The reservation is also a limit of the process's
own. A run that needs more (a finer lattice, a KiCad check) asks first
and goes on when the capacity has the room and the memory available
leaves 2 GB after it; it waits for that without a bound, since ending
it would lose its work. A run that grows past its reservation is given
more while the ledger has room; otherwise it runs on and
waits in the ledger for the room (`memory ledger: the process grew to
... it runs on and waits for the room` on stderr; its request counts as
old as its admission, so newer requests leave it its room), and ends
with exit 4 and a verdict whose error names the reservation (rerun when
fewer runs share the machine), rather than being killed by the kernel,
only when the machine's memory available falls below 2 GB, or after
600 s without room when the memory available less what the other runs
have reserved and not yet used does. A request larger than the ledger's
capacity runs only alone.
A harness that reserved for the process and handed
it the reservation (run.py) sets the least of the process's own
(`granted_mb`). A run's reservation
goes with the process, also when it panics or is killed (the ledger drops
the reservations of dead pids). `pcb-maker ledger` (`--json`) lists the
live reservations: pid, megabytes, what a waiting run waits for, age and
the run's command, board and output directory.

## KiCad's DRC is cached

**KiCad's DRC is cached.** Every DRC (15-25 s and 2.2 GB on a large
board) is kept in `$XDG_CACHE_HOME/pcb-maker/drc/` (`~/.cache/pcb-maker/drc/`
without it) under a hash of everything it reads: the board's bytes and file
name, the KiCad files of the project (`.kicad_pro`, `.kicad_dru`,
schematic sheets, project libraries and library tables), the user's global
library tables, `KICAD*` environment variables, the `kicad-cli version` and
the DRC's arguments. A rerun on unchanged inputs (the reference board, an
attempt that ends with the same board, a second run of the same task)
takes the stored report: KiCad's exact bytes, validated as a fresh report
is; only its `date` is the first run's. `PCB_MAKER_CACHE_DIR=<dir>` keeps
the cache in `<dir>/drc/`, `PCB_MAKER_NO_CACHE=1` turns it off. Processes
side by side share it safely (entries are written whole, then renamed);
it keeps at most 2000 entries and 2 GB, dropping the least recently used.
KiCad's own libraries are not hashed (only the `lib_footprint_*`
warnings, which never count, read them); after changing them without a new
KiCad version, delete the directory. The stderr line `board check: ...`
and `drc_cache` in the verdict count the calls and hits.

## KiCad's DRC runs without the global libraries

**KiCad's DRC runs without the global libraries.** kicad-cli's DRC
otherwise loads every footprint library of the global `fp-lib-table`
first (about 2.7 s, 9 CPU s and 2 GB per call, for the `lib_footprint_*`
warnings alone), so pcb-maker runs it with `KICAD_CONFIG_HOME` set to
`<cache root>/kicad-config/` (the root as for the cache: `PCB_MAKER_CACHE_DIR`,
else `$XDG_CACHE_HOME/pcb-maker`, else `~/.cache/pcb-maker`), which holds
empty `fp-lib-table` and `sym-lib-table`. Every finding but the
`lib_footprint_*` warnings is the same. The user's configuration is kept
when the project sets a `lib_footprint_*` severity to `error`, and with
`PCB_MAKER_KICAD_USER_LIBS=1`. ERC runs the same way (its library rules
`lib_symbol_issues`, `lib_symbol_mismatch`, `footprint_link_issues`):
these three warnings depend on the libraries installed, so
`verification.json` leaves them out of `erc_violations` and counts them by
type in `erc_library_warnings`.
