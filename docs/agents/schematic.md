# From a schematic to a board project

Answers: how a schematic or a KiCad netlist becomes a board project (`import-kicad-netlist`, `layout-kicad-schematic`), what the import's report lists (missing and substituted footprints, pin and clearance findings), and how footprints, a stackup, mechanical parts and an outline are taken from an existing board.

Entry point and cookbook: [../agents.md](../agents.md).

## First board from a schematic

Five commands, each with what it answers and what to do on its exit code.
`S` is the schematic, `B` the board id (the file stem of the board to
write), `work` and `out` are new directories. Exit 2 is always a usage or
input error (the message on stderr says which argument), exit 4 an
internal error to report.

```sh
pcb-maker import-kicad-netlist S.kicad_sch work B
pcb-maker place-kicad-board  work B place work/layout.json
pcb-maker layout-kicad-board work B out auto work/layout.json
pcb-maker drc-kicad-board out/result B drc.json
pcb-maker fab-kicad-board out/result B release --profile jlcpcb --input work
```

1. **Import: does every part have a footprint with a pad for every pin?**
   It writes `work/B.kicad_pcb`, `work/constraints.json` (every part
   movable, the outline sized from the parts) and `work/layout.json`, and
   prints a JSON report. The board has as many copper layers as the
   project's own board beside the schematic (`S.kicad_pcb`), else two;
   `--layers N` sets the count.
   - Exit 0: go on. Edit `work/constraints.json` first when you know
     where connectors or the outline go ([../constraints.md](../constraints.md)).
   - Exit 1: stderr names the cause. `missing` (footprints no library
     has) or `blocking.completion` (a symbol pin without a pad). The
     project's own board beside the schematic already supplies such
     footprints by itself (below); when another board of this design
     exists (an older revision, a board under another name), import
     again into the same directory with
     `--footprints-from <that board.kicad_pcb>`; otherwise add the
     library or fix the pin as the message says ("A board to take
     footprints from", below).
   - To keep an existing board's outline and mounting holes, add
     `--outline-from <that board.kicad_pcb>` (where the project's own
     board has an outline, a stderr line gives its size and this
     option with the path; the import does not take it by itself); to
     also keep its
     connectors and other mechanical parts where they are,
     `--mechanical-from <that board.kicad_pcb>` instead (delete a
     part's `place` entry in `constraints.json` to release it).
2. **Place check: do the parts fit, and do the constraints hold?** No
   routing; seconds to a few minutes. On an outline the tool sizes it
   checks the compact size first, with every part on the front (a yes
   there says the parts fit; the layout may still go on with parts on
   the back, or at the larger size, where the board does not route so,
   and says so).
   - Exit 0: go on.
   - Exit 1: the `next:` lines name the edit (parts on the back, a larger
     outline as a ready `"outline"` entry, a looser constraint). Edit
     `work/constraints.json` and run it again with a new output directory.
3. **Layout: is the board placed, routed and clean in KiCad's DRC?** The
   line at its start gives the budget and the wall guard; `out/status.json`
   shows progress. The project is `out/result/`, the verdict
   `out/verdict.json` ([verdict.md](verdict.md)).
   - Exit 0 (`verdict: complete`): go on; the `next:` lines are
     observations (parts on the back, supply widths, decoupling). Where
     the tool sized the outline, `sized_outline` in the verdict has the
     size, whether it is the compact one, and the `outline` entry that
     pins it for later runs. The compact size is laid out with every
     part on the front first; where that did not complete, its attempt
     is in `out/compact-attempt-one-side/` and the board has parts the
     tool chose on the back (a `next:` line lists what to add to `front`
     for one-sided assembly); where the compact size did not complete
     at all, its attempt is in `out/compact-attempt/` and the board is
     on the larger size (the first lines of the run say so, and that a
     third of the budget went to each attempt).
   - Exit 1 (`incomplete`): act on the first `next:` lines, in their
     order; `out/verdict.json` has each in full under `next_actions`,
     often with a ready command (another `--placement-seed`, a `near`
     entry). Each new run takes a new output directory.
   - Exit 3: the wall guard cut the run on a loaded machine; run it again.
4. **Check: what does KiCad's DRC say of the result?** The same counts as
   the verdict and the release.
   - Exit 0: no error that counts and nothing unconnected. Exit 1: the
     line lists the errors by type; `drc.json` has each.
5. **Release: the fabrication files.** Gerbers, drill files, BOM and
   positions under `release/`.
   - Exit 0: released. Exit 1: refused, with the findings that block
     ([check-and-fab.md](check-and-fab.md)).

The rest of this file is the detail: the one-command form, the report's
fields, donor boards for footprints, stackup and mechanics, and the
footprint and clearance checks.

## What the import takes from an existing board

- **The project's own board supplies what the libraries cannot.** Where
  `P/B.kicad_pcb` lies beside the schematic, a part whose footprint no
  library has, or whose library footprint has no pad for a symbol pin on
  a named net (KiCad 10 names a USB connector's shield pad `SH`, a
  schematic of 2023 says `S1`), takes that board's footprint, when the
  board's is better. Every other part uses the libraries. One stderr
  line and `footprints_from_project_board` (`board`, `parts`: `J8:
  <footprint> (the library's version has no pad for symbol pin S1)`) say
  which. To have the library's footprint for such a part, make it fit
  (add the library, or correct the symbol's pin numbers): a part the
  libraries serve is never taken from the board. `--footprints-from
  <board>` takes every part's footprint from a board, the project's or
  another (below).
- **The project's own board gives the copper layer count.** Without
  `--layers` (and without a `--stackup-from`, `--mechanical-from`,
  `--outline-from` or `--footprints-from` board, whose count is used),
  the board has as many copper layers as `P/B.kicad_pcb`: a four-layer
  design is not laid out on two. `copper_layers_from` says so, and one
  stderr line where the count is not two. Only the count is taken: the
  thickness and the layer stack come with `--stackup-from <board>`.
- **An existing board's outline**: `--outline-from <board>` takes its
  Edge.Cuts and mounting holes and holds nothing else;
  `--mechanical-from <board>` also holds its connectors, switches,
  indicators, parts over the edge and locked parts where they are (both
  below). Without either, `"outline": {}` in `constraints.json` sizes
  the board from the parts: the tool tries a compact board first (1.25
  times the parts' area with their spacing; every part on the front,
  and parts on both sides where that layout does not end complete) and
  goes on at the size
  designers use at the median (2 times on two copper layers, 1.5 on
  more) where parts find no place on it or the layout on it does not
  end complete; `sized_outline` in the verdict says which size the board
  is on and why (`compact`, `compact_attempt`), with the `outline` entry
  that pins it. The outline of the project's own board is
  not taken without asking (it would bind a board of your own, and a
  dense board need not fit the designer's outline with this placement):
  where that board has one, `outline_from_candidate` (`board`,
  `width_mm`, `height_mm`) and one stderr line name the option ("the
  project's board P/B.kicad_pcb has an outline of 32 x 16 mm: add
  --outline-from P/B.kicad_pcb to keep it").

## One command: `layout-kicad-schematic`

When the mechanical brief is ready, run import and ordinary layout together.

```sh
pcb-maker layout-kicad-schematic hardware/board.kicad_sch board run \
  --constraints constraints.json --mechanical-from hardware/board.kicad_pcb \
  --layout-config layout.json
```

Create a fresh output directory by passing its path as `run`. The
mechanical donor and the layout config are optional. The command places
the supplied constraints in `run/project` before import so the importer
can apply any `add` entries and explicit mechanical poses. Layout reads
that same brief. A supplied layout config can omit `placer.constraints`
or point it at `constraints.json`.

When a donor has a locked schematic footprint, give it an absolute
`place` entry with a matching `front` or `back` assignment. To let that
part move, explicitly name it in the layout config's `placer.free`.
The workflow stops at import if it finds an unapplied donor hold. The
donor's unlocked mechanical parts do not stop it: the supplied brief
decides them (`mechanical_from.not_held` lists the ones it
leaves free; see `--mechanical-from` below).

Read `run/workflow.json` for the current stage, exit code, next actions
and report paths. If import stops, `run/import.json` and `run/import.log`
record what it found and `run/project` retains the generated files.
The initial layout streams to `run/layout.log`. Read `outputs.result`
and `outputs.layout_verdict` in the workflow report for the selected
project and verdict.

The workflow's `schematic_parity` records the check against the staged
schematic that accompanies the returned PCB. If the importer assigned
different footprint IDs, `footprint_identity` points to `footprint_id_changes`
in `import.json` for each source and imported ID. Verify against the
original KiCad project when its exact assignments are required.

When native checks leave one to three opens, the workflow can spend
the remaining modeled budget on one advised recovery. It first
considers the result's prepared row-escape advice and can apply its
exact pad list to the current router settings. An explicit list takes
precedence. Otherwise it can use an alternate placement seed suggested
by the result. Both strategies use the same imported project and brief.
Explicit seeds, route reuse and reserved recovery are honored. The
candidate must satisfy placement constraints, close every native
open in both copper states and introduce no active errors or parity
findings. `placement_retry` records the strategy, budget, work,
decision and both results. On a tie or a failed check, the first
result stays selected.

If the board is already connected and has one supported body-to-pin
distance miss, the layout can check a neighboring position on the
selected grid with its existing tracks and vias. This keeps the applied
grid, halos and footprint faces. When `spacing_mm` is omitted, the trial
may use the placer's courtyard-clearance model. A candidate must meet
every placement constraint and preserve native quality in both stored
and refilled copper. `body_near_grid_retry` records the result and modeled
work. The verdict links to the final placement report and playback and
identifies the pre-retry placement report.

The schematic workflow can also retry at a new pose on a finer local
pitch with the two inferred routing halos varied. Explicit grid and halo
settings take precedence for that search. The retry reuses eligible
copper and keeps the original brief, rules and other poses. The
`placement_retry.body_near_reseat` receipt records the measured gap,
requested limit and trial pose. A skipped retry reports why, including
when the geometry was ineligible or the search ran out of work.

`stored_delivery` reports the returned copper's verification scope.
With the default `save_zone_fills`, a refill-only completion is
incomplete at the workflow level until stored copper is verified.
The first action shows how to save fills and check them in a separate
directory. With `save_zone_fills: false`, the workflow can complete
with the reported refill-only scope. An unapplied donor hold also
returns exit 1.

When an unplaced RF module has a native antenna keepout and no existing
location constraint, the placement verdict can suggest the same
`edge` entry as the constraints template. Try it only when the enclosure
allows the antenna to extend beyond the board. The command reports the
edit in `next_actions` and leaves the brief intact.

Use the separate import when you still need to inspect footprints or
draft the constraints.

```sh
pcb-maker import-kicad-netlist <project>/<name>.kicad_sch <project-dir> <board-id> [--layers 4]
```

does what KiCad's "Update PCB from Schematic" does for a new board, on
`--layers` copper layers. Without an explicit count, the importer uses the
`--stackup-from` board's count, the mechanical board's count, the
`--footprints-from` board's count, the count of the project's own board
(`<name>.kicad_pcb` beside the schematic) or two layers, in that order.
The report records `copper_layers` and `copper_layers_from`. The import includes the following schematic data.

- every symbol's footprint from the project's and the user's
  `fp-lib-table` (KiCad's own libraries without one), with its fields (an
  `LCSC` field ends up in the BOM) and its DNP and BOM flags (a KiCad 5
  footprint's `virtual` becomes `exclude_from_pos_files`, and the symbol
  says whether the part is in the BOM). The user's
  table is KiCad 10's (else 9's) under `KICAD_CONFIG_HOME`,
  `~/.config/kicad` (Linux), `~/Library/Preferences/kicad` (macOS) or
  `%APPDATA%\kicad` (Windows). KiCad's own libraries are the folder
  `KICAD10_FOOTPRINT_DIR` (else `KICAD9_FOOTPRINT_DIR`,
  `KICAD8_FOOTPRINT_DIR`) names, else the first of
  `/usr/share/kicad/footprints`, `/usr/local/share/kicad/footprints`,
  `/Applications/KiCad/KiCad.app/Contents/SharedSupport/footprints` and
  `%ProgramFiles%\KiCad\<version>\share\kicad\footprints` that exists;
  set `KICAD10_FOOTPRINT_DIR` for an install elsewhere;
- pads on their nets, footprints linked to their symbols, so KiCad's
  schematic parity check passes. Pads in older libraries that lack an ID
  get a deterministic UUID per footprint instance and pad. Re-importing
  the same design preserves the pad identities reported in native DRC;
- the schematic, project file and the project's own libraries copied
  next to the board.

The import copies the input's companion `.kicad_dru` to
`<project-dir>/<board-id>.kicad_dru`. For a netlist without a companion
file, it also looks for the rules of the schematic named in the netlist.
An existing output rules file takes precedence and is retained on
re-import. To use revised rules from the source, update the output
rules file or import into a fresh directory.

A KiCad netlist (`.net`, from `kicad-cli sch export netlist`) works in
place of the schematic; its footprints come from the libraries of the
netlist's folder and of the project the netlist names as its source. A
same-stem `.kicad_pro` beside the `.net` supplies the project rules under
the chosen output board ID. An existing output `.kicad_pro` takes
precedence. A file that is not a KiCad netlist is an input error (exit 2). Footprints
from KiCad 5 and 6 libraries (`module`, `fp_text reference`, arcs given by
centre and angle) are brought to today's form, so KiCad loads the board
and reads the schematic's reference, not the library's. Libraries outside
the project folder (`${KIPRJMOD}/../lib`) are used but not copied. All
footprints sit at one point and there is no outline. Next to the board it writes, unless they exist:
- `constraints.json`: `"move_all": true`, `"outline": {}` (sized from the
  parts: the compact size first, in the place check and in the layout
  alike, and the designers' size where the board does not come out on
  it; `sized_outline` reports the size with the entry that pins it), and the plug-in connectors (USB, RF, audio and barrel jacks,
  D-sub, network, video, card edges, terminal blocks by footprint name)
  on `"edge": "any"`, facing out; so is a connector by its reference (`J`,
  `P`, `CN`, `CON`, `X`) whose courtyard reaches beyond its pads on one
  side (a right-angle header or socket; the report's `edge_connectors`
  marks it `by its body`). Designers put 69 % of those at the edge, so
  take out the entry of one that belongs inside the board (a horizontal
  FFC or battery connector). Switches, mounting holes and connectors
  without such a side get no entry: add `edge` (or `place`) entries for
  the ones the enclosure fixes. Edit it: it is where what the user wants goes. With
  `--near-decoupling` (off by default) it also holds the
  decoupling capacitors' `near` entries that `describe-kicad-board
  --constraints-template` writes for the imported board (each at a supply
  pin of the IC the schematic draws it nearest to; the report's
  `near_entries` counts them). They are hard constraints a layout can
  miss ([benchmarks.md](../benchmarks.md));
  the placer's own pull (`decoupling_near`) is softer.
- `layout.json`, which uses it, so that
  `pcb-maker layout-kicad-board <project-dir> <board-id> <out-dir> auto <project-dir>/layout.json`
  lays the board out.

**A keyboard: `constraints.starter.json`.** When the netlist holds a key
matrix, the import also writes `constraints.starter.json` beside
`constraints.json` (rewritten on every import; `constraints.json` never
is). From the netlist alone it finds the switches (footprint or symbol
named `SW`, `KEY`, `MX`, `Choc`, `hotswap`, or a two-pin part on a row and
a column), each key's diode (a two-pin `D` part on a net with that switch
alone), the rows and columns (a switch's two nets, directly or through its
diode: rows by their names, `ROW0`, `r2`, `col_3`, else the side with
fewer nets) and the halves of a split keyboard (two matrices no switch
joins, or columns named for a hand, `col_L1` and `col_R1`). The file is
the import's starter constraints plus:
- a `row` per matrix row, its keys in column order at the key pitch
  (Choc 18 x 17 mm, else 19.05 mm, or the switch body where it is wider);
  rows over the same columns, one after the other, are one grid
  (`columns`, `row_pitch_mm`); keys larger than the pitch (1.5u, 2u, an
  ISO enter) stay out of the rows, `near` their neighbour, the keys after
  them `relative` right of the keys before; a row whose columns have a gap
  (thumb keys of both hands on one row) is a row per piece;
- each row `relative` below the one before (short rows, the thumb keys,
  up to 10 mm below);
- each diode `near` its key (3 mm);
- per half, a `region` in words (`"at": "left-half"`) with its rows and its
  controller (the part with the most pins on the half's lines);
- `comment`: what was inferred and what needs your decision (key pitch and
  stagger, thumb clusters, the controller's edge, the outline, the switches
  outside the matrix).

Copy it to `constraints.json` and edit it there. The report's `starter`
says what was found: `matrix` (row and column nets), `switches`,
`diodes`, `halves` (each with its rows, columns, switches, controller),
`unassigned` (switch-like parts outside the matrix: reset and power
switches), `wide`, `alternates` (a second footprint on the same key), or
`why` no file was written (keys wired each to its own pin: no matrix).

The report lists what needs a look:
- `missing`: footprints not found in any library (the board leaves them
  out), or unreadable, one line per footprint and reason with the parts
  that share it (`8 parts: D27, D29, ... (LLP1006-2M:VISHAY-LLP1006-2M
  not found: ...)`, a single part's `R2 (...)`;
  `missing_parts` counts the parts), each with where it was looked for: no library of
  that name (add it to the schematic project's `fp-lib-table`, or put its
  `.pretty` folder in the schematic's folder or in `<project-dir>`, the
  output), a table entry whose folder is not there (the message names the
  table's folder), or the library without that footprint; or give
  a board that has them (`--footprints-from`, below). The board of the
  schematic's own name beside it has been asked already
  (`footprints_from_project_board`); when the folder's only board has
  another name, the first line on stderr and `footprints_from_candidate`
  name it with the option to add. Then
  import again into the same directory: the board is written anew,
  `constraints.json` and `layout.json` are kept (the report still names
  both, and lists them in `kept`). The kept `constraints.json` was written
  for the parts the first import found: what the starter of this import
  has that the kept file lacks is in `kept_lacks` and on stderr (`edge:
  {"edge":"any","flush":true,"opening_outwards":true,"part":"J5"}`: an
  edge connector that was among the missing parts). Add those entries,
  or delete `constraints.json` before importing again;
- `substituted`: footprints found in another library, under KiCad 9's
  name (`DSUB-25_Female` is now `DSUB-25_Socket`), under KiCad 10's (a
  vendor prefix: where the library lacks the name, its one footprint
  whose name ends in `_<name>`, so
  `Package_SON:WSON-8-1EP_2x2mm_P0.5mm_EP0.9x1.6mm_ThermalVias` becomes
  `Package_SON:Texas_DSG0008A_WSON-8-1EP_2x2mm_P0.5mm_EP0.9x1.6mm_ThermalVias`,
  "(KiCad 10's name: a vendor prefix)") or in an add-on library under
  its Plugin and Content Manager nickname (`Espressif:` as
  `PCM_Espressif:`); the board and the copied schematic use the name
  found;
- `add_on_libraries`: footprints taken from KiCad's add-on libraries,
  which the import reads from the Plugin and Content Manager's folder
  (`KICAD10_3RD_PARTY`, else `~/.local/share/kicad/10.0/3rdparty` on
  Linux, `~/Documents/KiCad/10.0/3rdparty` on macOS and Windows; 9.0
  after 10.0) also without a table entry, under the folder's name and
  `PCM_<name>`. Used, not copied into the project. Add-on libraries
  schematics name that KiCad does not ship, and where `missing` says to
  get them: `Espressif` (the ESP32 modules: the Plugin and Content
  Manager's "Espressif KiCad Library", or
  github.com/espressif/kicad-libraries);
- `relocated_libraries`: libraries a `fp-lib-table`
  names at a folder that is not there (a path on the designer's machine,
  `/home/seb/dev/eurorack-pmod/hardware/libs/custom/AudioJacksFixed.pretty`),
  found by their last folders under the schematic's folder or one of its
  three parents (`<checkout>/hardware/libs/custom/AudioJacksFixed.pretty`)
  and used from there;
- `unmatched_pins` lists schematic pins missing from the selected footprint.
  `unmatched_pin_details` identifies each part, footprint, pin, and net.
  Its `connection` field distinguishes a named net, an explicit
  no-connect pin, and an unwired pin. For a named net, check the footprint
  variant and pin numbering before routing. Then re-import and check parity.
  With an own-reference `--footprints-from` match, the detail can include
  `donor_pin_numbering`. A `unique_candidate` is one donor pad number
  present in the selected footprint, absent from the schematic pin list,
  and on the same authored net. Repeated physical pads of that number are
  shown separately, with their source IDs and footprint-local positions.
  `ambiguous` and `no_candidate` give the reason mapping evidence was
  insufficient. Review any candidate against the source symbol and
  footprint before correcting the source. The importer keeps the original
  numbering. `layout-kicad-schematic` surfaces unique matches in
  `workflow.json.pin_numbering_review`.
- For KiCad's `footprint_filters_mismatch`, open the named symbol in the
  schematic and compare its assigned footprint with its footprint filters.
  Check the package and pad numbers first. If the assignment is wrong,
  correct the footprint. If the custom footprint is intentional, add a
  filter specific to its library and name to the corresponding symbol
  and run schematic parity again.
- `donor_connectivity`: when a footprint donor is supplied, compares
  electrical groups on shared, unambiguous reference and pad numbers.
  Renaming a net or relabeling an isolated terminal as a no-connect
  preserves connectivity. A `different` report gives counts and examples
  of split, merged or isolated groups to review before layout. The
  imported board uses the schematic or netlist's connections. The report
  counts pads found on only one side and excludes repeated references and
  conflicting duplicate pad numbers from comparison;
- For an authored footprint ID without a library nickname, an
  unambiguous same-reference donor with the same name supplies the model.
  The board keeps the schematic's footprint ID and the importer stages a
  local library copy of the model;
- `clearances` lists the footprint clearance overrides applied for gaps
  below the net class clearance that meet the board minimum;
- `clearance_conflicts` names the footprint, measured pad gap and
  required clearance when a board minimum or explicit rule requires more
  spacing, or when `--keep-footprint-clearances` retains an inherited
  net class requirement. Check the footprint and the named rule before
  laying out the board;
- Pass `--keep-footprint-clearances` to keep the clearance policy of the
  supplied footprints. `footprint_clearance_policy` records the choice.
  For each footprint with a supplied override or an eligible own-pad
  gap, `footprint_clearance_evidence` records the supplied value if
  present, the measured gap and rule, the proposed value, and whether
  import applied it. The same diagnostic check runs in either mode;
- `footprint_findings` reports KiCad errors on the pads or drills of one
  footprint from the importer's existing isolated DRC. Each group gives
  the reference, library footprint, finding type, count, and KiCad's
  measured and required values where reported. Read the evidence and
  check the part drawing and the project's fabrication rules before
  routing. This check covers built-in hole clearance, hole-to-hole,
  annular width, drill size and padstack errors. A zero-width annulus
  on an unnumbered plated hole with no net prompts a check of the
  part drawing's plating specification. A plated electrical pad needs
  the required copper annulus around its drill. Placement, board geometry
  and custom-rule findings remain for the final KiCad check;
- `added`: the parts of `constraints.json`'s `add` (below).
- `schematic_parity` (from a schematic): KiCad's schematic parity check on
  the imported project: `findings`, `by_type`, and `introduced`, the
  findings the source project's own board (the one beside the schematic,
  `compared_with`) does not have, or all of them without such a board.
  They are also on stderr. `missing_footprint` findings repeat `missing`.
  An import that changes nothing the schematic says has none; one that
  has is a footprint the libraries chose with other pads, or an import
  defect.
- `blocking` (absent when nothing blocks): what the import already knows
  about the layout to come, the source project's own defects included
  (`all_in_source_project`). `completion`: symbol pins on a named net that
  their footprint has no pad for, by part (`J1: symbol pins S2, S3, S4
  (GND) have no pad in <footprint> (its pads: ...)`): the board lacks
  those connections, no layout of it is `complete`, and **the import
  exits 1**. `reuse`: the other parity findings that will keep
  `--reuse-routes` from continuing a board laid out from this project (a
  layout can still be complete; exit 0). `fix` says what to change, and
  for pins without a pad it names `--footprints-from` with a board made
  from this schematic, or says that the project's own board has no
  better footprint for these parts. Both are on stderr.

**A board to take footprints from: `--footprints-from <board.kicad_pcb>`.**
Designers keep footprints in personal libraries that do not travel with
the project, and libraries change after a board is made (a courtyard that
grew, a hotswap socket redrawn). The project's own board fills the gaps
by itself (the short version above): only the parts the libraries leave
out or leave with a pin without a pad, by the rules below for those
parts. For the board's version of every part, or for a board elsewhere
(an older revision, a colleague's), give it:

```sh
pcb-maker import-kicad-netlist <project>/<name>.kicad_sch <project-dir> <board-id> --footprints-from old/<name>.kicad_pcb
```

- **The schematic decides, the board supplies.** A footprint the schematic
  names and a library has under that name is used, also where the board's
  part of that symbol has another one (a part changed in the schematic
  after the board was made): `schematic_footprints_kept` lists these
  (`R6: lib:R_0603 (the schematic's, from the library; the board's R6 has
  lib:R_0402)`). Only where no library has the schematic's footprint does
  the board's stand in under its own name; then the copied schematic is
  set to it, and `schematic_footprints_overridden` and stderr say so
  (`R7: lib:A -> lib:B (no library has lib:A)`).
- The importer assigns each footprint on that board to at most one symbol.
  A path unique in both files follows the symbol even after renumbering.
  When a path repeats, the importer matches unique references within that
  path, then matches unique references among the remaining parts. If the
  symbol still needs a model and its library lacks it, the importer can
  copy an unambiguous donor model of the same name. It restores library
  form by bringing the footprint to the front at the origin, removing
  its rotation and dropping pad nets. An exact qualified ID from the
  symbol's own donor footprint can be kept when the current KiCad
  library lacks the model. The importer adds it to the staged project
  library or copies every existing model under that nickname into a
  project-local library before adding it. Equivalent models can share
  the authored ID when their hidden properties have different positions
  on individual footprints. The board instances keep those positions and
  the property values. With a schematic as input, several parts can also
  share a land pattern when each part's own donor agrees exactly with
  that symbol's hidden `Datasheet`, `Description`, `LCSC`, `MFG` and
  `MFGPN` fields. Each PCB footprint retains its own field forms.
  The shared library model has standard Reference and Value defaults.
  Beyond that, **one land pattern is one model**: donor footprints of
  one ID whose pads, courtyard, body and other graphics, zones, 3D model
  and attributes (apart from the fitted and BOM flags, which the symbol
  sets) are the same share the authored ID and one library model, however
  the designer moved, turned, justified or hid their reference, value and
  hidden texts, and whatever their fields say (`C1: lib:C_0402 (the
  board's C1; one model for the land pattern, this instance keeps its own
  texts and fields)`). The library model has `REF**` and the footprint
  name as reference and value and only the fields all instances agree on;
  each PCB footprint keeps its own texts, and its fields come from its
  symbol. A visible text with fixed contents is artwork and still tells
  models apart. Footprints of one ID that differ in pads, courtyard,
  graphics, 3D model or attributes get individual models in
  `from_board.pretty` (`Name`, `Name_2`, ...: one per distinct land
  pattern, not per instance). These choices appear in
  `footprints_from_board`.
  A symbol without a footprint takes the board's footprint of it too.
- A schematic's footprint table can point to a missing legacy `.mod`
  library. Import into a separate output project with `--footprints-from`
  to restore the nickname there for exact, unambiguous models from each
  symbol's own donor footprint. The importer stages a native `.pretty`
  library and preserves the original table. If the legacy file exists or
  its location cannot be resolved, the donor model gets a separate ID.
  To use the models from a legacy library itself, convert that library to
  KiCad's `.pretty` format first.
- To keep a schematic export portable, the importer copies regular
  footprint models from a native `.pretty` library referenced by a
  project-relative path outside the source folder. The copied project's
  table keeps the library nickname and points to the local copy. A
  different library already available at the output path keeps precedence
  in the output table.
- Where the board has the symbol's footprint, **the board's version is
  used over the library's**: the board is what was made and checked, the
  library is what changed since. The count is `board_versions`;
  `drifted_footprints` lists the ones whose library version differs from
  the board's by more than a fifth on a side or in pad count, with both
  sizes (`lib:SW (64 parts: SW1, ...): library 15.93 x 12.20 mm, 10 pads;
  board 12.85 x 11.60 mm, 6 pads`). Where the board's footprint has another
  name than the schematic's (the board was changed after the schematic, or
  the schematic after the board), the board's is used under its own name
  and listed in `substituted`. The copied schematic links the selected model
  for each symbol, on every unit of a multi-unit symbol.
  `schematic_footprint_link_conflicts` lists links the
  importer could not update, such as a symbol in a modern shared sheet
  whose instances use different footprint IDs on the board. Import without
  `--footprints-from` to use the library versions.
  When the symbol's own donor instances share a footprint ID and differ
  only in User.Drawings shapes or supported Fab reference text
  presentation, the importer keeps that ID and preserves each instance's
  drawings and text on the board. For a Fab reference at the same anchor,
  the instance angle can differ. `footprints_from_board` records that choice.
  Nested footprint groups share a model when their names and member trees
  agree after resolving item UUIDs. Each instance keeps its own group links
  and child IDs. Different or unresolved group membership keeps models
  distinct.
  A missing model for a two-terminal rectangular SMD footprint can retain
  its authored ID when every donor belongs to its own schematic symbol and
  differences are limited to one nanometre per local pad-centre or solid
  silkscreen line coordinate, line direction, and the presentation of
  standard hidden Fab fields. The comparison preserves one exact donor
  model in the project library and each instance's own geometry on the PCB.
- A symbol's own footprint (and a `from_board` part's) **keeps the board's
  ids** (the footprint's, its pads' and drawings'), as KiCad's "Update PCB
  from Schematic" does: the project's DRC exclusions name items by them,
  so a finding the designer excluded (two courtyards that overlap by
  design, a key socket over the edge) stays excluded on the new board
  where the part stays where the designer put it. A copy of a footprint
  (another part of that name) gets ids of its own.
- `missing` then says when the board lacks a part as well.

**An authored fabrication stackup** can be copied with
`--stackup-from old.kicad_pcb`. This imports the board thickness and the
complete copper, dielectric and finish definitions. The donor's active
copper layers and authored stackup must agree with each other and with
any `--layers` value. The import report records the donor and its SHA-256.
A donor without a stackup section (a board whose stackup was never
edited, what KiCad's Python API writes for a new board) has KiCad's
default stackup for its copper layers: its thickness and layer count are
taken, the board written has no section either, and the report's
`stackup_from.stackup` says so.
The standalone from-schematic workflow takes the same option. Its
prepared package and saved-board scorer check the whole stackup. They use
KiCad's nanometre precision for thickness and the physical order of its
numbered dielectric layers. Material and electrical properties must match.

**The outline alone: `--outline-from <board.kicad_pcb>`.** Takes the
board's Edge.Cuts (the board's own and those of a footprint that carries
the outline, which is held where it is), its mounting holes and spacers
at their poses (those of the schematic held with a `place` entry, the
board-only ones carried over), and its copper layer count. No other part
is held, whatever its kind, its place or the donor's lock; rule areas and
board texts stay behind; the plug-in connectors get the starter's `edge`
entries as without a donor. `--mechanical-hold REF[,REF...]` adds single
parts at the donor's poses. The report is `mechanical_from` with
`outline_only: true`; everything below about a second import and about
board-only footprints holds for it too (pass `--outline-from` again). It
cannot be combined with `--mechanical-from` (exit 2).

**A mechanical brief from a board: `--mechanical-from <board.kicad_pcb>`.**
A starter board or the designer's finished board supplies its board-level
Edge.Cuts and rule areas, its texts that belong to no footprint (see
below) and, at its poses and sides, the parts a mechanical brief means:

- mounting holes and spacers (a round hole of 2 mm or more on a part with
  at most one net, or a footprint named for mounting);
- parts whose courtyard (without one: pads and fabrication outline)
  reaches more than 0.3 mm over the board edge;
- connectors, switches and controls, and indicators, told by the footprint
  ID and the symbol's library (`Connector_*`, `Button_Switch_*`,
  `LED_*`, a name with `Conn`, `Receptacle`, `Header`, `FFC`, ...), or by
  a connector's reference (`J`, `P`, `CN`, `X`) together with a place
  within 2 mm of the edge;
- locked footprints, as the designer's statement of a position. A
  designer also locks a part to keep it under its tracks (a routed
  board's BGA), and the import cannot tell which: the parts held by the
  lock alone are in `mechanical_from.held_by_lock_alone` and on stderr,
  for you to release the ones that are no mechanical parts;
- the references you name: `--mechanical-hold U1,U4`.

Each held part is native-locked at the donor's pose on the imported
board, gets an absolute `place` entry and its side in the new
`constraints.json`, and is in `mechanical_from.locks` with its `reason`.
`mechanical_from.brief` has one line per held part (`J2 held at 136.999
94.303 180 on F.Cu: it reaches 2.25 mm over the board edge`). To release
one, delete its `place` entry in `constraints.json` and import again (the
second import keeps your constraints and drops the native lock); without a
new import, delete the entry and also list the reference in `placer.free`
in `layout.json`. `placer.free` alone does not release a part that has a
`place` entry.
`mechanical_from.not_held` lists what could be held and is not, with the
reason: a mechanical part the kept constraints give no
pose, a part of the donor that the schematic does not have, and a part
with a connector's reference that no rule above holds (its footprint and
symbol library name no connector and it is more than 2 mm from the edge:
`J3 ... 2.30 mm from the board edge by its pads and fabrication outline
(the footprint has no courtyard) ...: left free; --mechanical-hold J3
holds it at this pose`). A footprint without a courtyard is measured by
its pads and its fabrication outline. A board-only
mounting hole (unnetted, non-plated) comes along locked even when the
donor has it unlocked (`retained_board_objects`).

```sh
pcb-maker import-kicad-netlist hardware/board.kicad_sch work board \
  --mechanical-from hardware/starter.kicad_pcb
pcb-maker layout-kicad-board work board result auto work/layout.json
```

The imported project contains schematic-derived pads and nets. Parts
without a hold are movable. When a `constraints.json` exists already (a
supplied brief, a second import), it decides: a part is held where it
gives an absolute `place` entry with a side, and the mechanical parts it
gives none are listed in `not_held`. Add `--footprints-from` or `--stackup-from` explicitly
to use a PCB's footprint definitions or fabrication stackup. The
`mechanical_from` report gives the source and geometry hashes, counts of
edge items and rule areas, and each locked match's pose, side and applied
status. The board's texts that belong to no footprint (`gr_text` and
text boxes: a name on the silkscreen, a copper label, a note on a
fabrication or user layer) come over where they are, counted in
`board_texts`; one on a layer the board written lacks (an inner copper
layer of a donor with more layers) stays behind and is named in
`board_texts_left`. A layout then keeps them: a silkscreen text that a
placed part covers moves to the nearest free spot, a copper text moves
off the parts and the copper (one with a twin on the mask layer stays,
routing keeps clear of it), texts on other layers stay where they are,
and a text under a fixed part stays with a warning. Other drawings of the
donor (lines and polygons that are not on Edge.Cuts) are not carried.
When a schematic footprint carries the supplied perimeter, the
import also holds that footprint at its authored pose and reports its
exact native local shape count as `locks[].perimeter_edge_cuts`. Its
existing schematic pad assignments stay in place. A movable part with a
slot inside the board keeps its usual placement behavior. The import
also transfers locked board-only footprints that provide
unnetted non-plated drills or footprint Edge.Cuts. These retain their
native UUIDs and poses even when display references repeat. See
`retained_board_objects` for their drill and edge counts. Footprint
edges can join the main contour. The importer checks closure with
those edges at their retained positions. For a held footprint with a
closed interior cutout drawn as connected lines and arcs, an absolute
`place` entry lets the placer establish the cutout at that pose before
seating the other parts. Duplicate UUIDs on hidden
footprint metadata fields are recorded under `reidentified_metadata`.
`--mechanical-footprint UUID` explicitly transfers a board-only physical
footprint at its native pose, even if it is unlocked on the source PCB.
Repeat the option for each UUID and repeat the selection when reimporting.
This accepts unnetted, circular plated drills with concentric standard
lands on all copper layers. Their pad UUIDs, local positions, drill and
land diameters appear in `retained_board_objects[].plated_drills`.
A bare UUID also accepts a board-only footprint tagged `fiducial`, with a
single unnumbered circular copper mark and explicitly sized solder mask
opening on the same face. `retained_board_objects[].optical_fiducial`
records the pad UUID, local center, copper and mask diameters, and any
pad clearance. The mark stays netless at its authored pose and side.
Use `--mechanical-footprint UUID=NET` for an explicitly board-only
footprint whose plated drills already use one named schematic net.
The import checks the existing assignments against the requested net
and an imported schematic pad. Bound drill receipts include `net`.
Unassigned drills keep their unassigned state. Reimport repeats the
selection and checks each plated pad UUID against the donor's binding.
The same receipt sets `explicit_selection`. The transferred footprints
are locked on the imported board.
`excluded_board_objects` identifies omitted locked or selected physical objects
with their reference, available UUID and reason. These make the import
incomplete. Reconcile an omitted drill or cutout with the mechanical source.
Other unmatched locks, including
artwork, appear in `unmatched_locks`. Mixed
copper and technical rule-area layers are preserved when the generated
stack supports their names. A locked footprint must have a unique
matching reference. When both boards have schematic paths for that
reference, the paths must agree. Ambiguous or conflicting identities
appear under `conflicting_locks` and cause an incomplete import exit.

An explicit `add.from_board` can also satisfy an authored board-only
lock when both donor options read the same PCB bytes. Keep the original
reference, footprint UUID, pose, side, pad nets and physical model.
`mechanical_from.matched_additions` lists the verified copies. A renamed,
moved or missing object still requires resolving its mechanical transfer.

Pass `--mechanical-from` again when reimporting. The importer keeps
existing constraints and layout files. When the output PCB already has
an outline, it keeps its local Edge.Cuts, rule areas and board texts. The kept
constraints are authoritative for footprint poses and sides. Use a
fresh output directory to start from a different mechanical source.
Applied holds are native PCB footprint locks, so KiCad also keeps them
in place. On reimport the importer uses the current layout's absolute
pose and explicit side for each matching hold. Removing the pose or
listing the reference in `placer.free` releases that native lock.
To release a component that carries the perimeter, first transfer its
outline geometry to board-level Edge.Cuts in the existing project.
Matching board-only mechanical UUIDs keep admissible local geometry
and poses. Reimporting from the donor restores an absent donor object.

A footprint whose Edge.Cuts are part of the board's outer contour and
whose pads span at least half of the outline's box (a castellated module
drawn as one footprint with its outline, wholly or with some edges on
the board) is the board, not a part on it: the placer blocks with its
pads and copper and puts parts between them. This holds for a footprint
without a courtyard, fabrication shapes and 3D model; one that draws a
body blocks with that body, a slot or cutout a part brings is no
outline, and a small part that draws a piece of the edge where it stands
(a mouse bite, card-edge fingers) keeps its pads' box.

When front-side crowding blocks placement and movable SMD passives can
be considered for the rear, `verdict.json.rear_placement_recovery`
lists exact references in `allow_back_additions`. If the assembly
permits rear mounting, append the approved references to
`placer.allow_back` and retry. `affected_movable` counts movable parts
without a legal position. `rear_headroom_mm2` estimates rear area at the
placer’s utilization target. The retry must still pass placement and
routing checks.
When placement uses the input PCB’s supplied Edge.Cuts,
`outline_from_input` is true and the verdict keeps that outline as the
basis for recovery.

Set `placer.signal_anchor_seed` to `true` to try one alternate starting
pose for a signal-dense movable footprint connected to held interfaces.
The placer estimates its orientation and position from the pad graph and
projects the estimate to a legal body position. That footprint remains
movable during full placement. Ordinary seeds still compete on the same
layout. When the placer proposes a pose, `board-placer.json` records the
reference, estimated and projected positions, angle, seed number and
estimated work in `signal_anchor_seed`. Use `seed_kept` to identify the
placement the solver selected and `footprints` for the final positions.

**Parts the schematic does not have** (mounting holes plated on GND, a
second footprint for another switch): an `add` entry in
`<project-dir>/constraints.json`, then import again into the same
directory. `{"part": "H1", "footprint": "MountingHole:MountingHole_3.2mm_M3_Pad",
"nets": {"1": "GND"}, "x": 3.5, "y": 3.5}` adds a library footprint there;
`{"part": "H1", "from_board": true}` takes the `--footprints-from` board's
H1 with its nets, where that board has it. The parts are `board_only` (the
parity check leaves them out) and are routed like the others;
[constraints.md](../constraints.md#parts-the-schematic-does-not-have-add).
