# Check a board, score it, order it

Answers: how `drc-kicad-board` checks any board with KiCad (and saves verified zone fills), what `fab-kicad-board` writes and what its gate refuses, and what `score-kicad-board` measures.

Entry point and cookbook: [../agents.md](../agents.md).

The design review (`review-kicad-board`, and the `review` lines a release prints before its verdict) is in [review.md](review.md): it informs and never blocks a release.

## Check a board with KiCad

```sh
pcb-maker drc-kicad-board <project-dir> <board-id> <report.json> [--no-refill] [--input <project-dir>] [--stitch-zone-island <out-dir> | --save-filled <out-dir> | --localize-zone-widths]
```

runs KiCad's DRC on the board and its rules (`.kicad_pro`, `.kicad_dru`;
no schematic parity), zones refilled unless `--no-refill`, through the DRC
cache ([machine.md](machine.md)), and writes KiCad's report (every severity) to
`<report.json>`. One line on stdout counts the errors that count by type,
unconnected items, warnings and cosmetic findings, then the errors that do
not count (`8 within one footprint each (not blocking)`, the board's own),
and the cache's calls and hits: the counts `fab-kicad-board` prints for the
same board, and a layout's verdict (`new_findings_strict` beside
`footprint_findings` and `input_findings`). KiCad's report file keeps every
finding.
A cosmetic type the project's severities rate an error (`isolated_copper`
in some projects) does not count either; the line then says how many of
the cosmetic findings KiCad reports as errors, by type (`155 cosmetic (41
of them errors by the project's severities, not blocking: isolated_copper
41)`), so that it agrees with what plain `kicad-cli pcb drc` prints.
Use `--no-refill` to check the copper actually saved in the PCB.
For layouts, `fill_publication` in the verdict records whether the
verified fill was saved. An unfilled board can show extra opens in a
stored-copper check. To check schematic parity as well, run
`kicad-cli pcb drc --refill-zones --schematic-parity` on the PCB in
the directory containing its matching schematic and project settings.
Exit 0 when no error counts (warnings, excluded and cosmetic findings do
not, nor a footprint's own findings and the board's own edge clearances,
mask bridges and courtyards with no track or via in them: [verdict.md](verdict.md), "The input's own findings"; an outline that is no closed shape, `invalid_outline`, always counts, also where a footprint draws it; `--input <project-dir>`: the input is that
project's board, and only the parts still where it has them, and its zones
and graphics, are the input's) and no item is unconnected, 1 otherwise, 2 for a missing project or
board, 4 when KiCad fails. After the count, `next:` lines (the short
form of the report's `next_actions`, [verdict.md](verdict.md), "The printed list") in a verdict's
order: the project's rules the router does not keep
where the check fails, then, last and in one line, the input's own: the
footprints' findings with the custom rule that accepts them, the board's
own with theirs, and a plated hole with zero annular width to review
(in the report's `next_actions` each is an entry of its own, starting
`nothing to do (the input's): ` or `review the input footprint: `). The benchmark runners (`run.py`'s designer
check, `freerouting.py`) use it when the binary has it.

Two findings give specific guidance when reviewing an imported layout.

- A solder-mask bridge between a track or via marked `<no net>` and an
  unassigned pad identifies the affected footprint. Check its schematic pin
  and the nearby routing before assigning a net or removing copper.
- For a bridge at a footprint's mask graphic, inspect the listed opening
  and copper on the same board face. If KiCad names a zone on that face,
  or a foreign-net zone outline covers the marker, check whether the
  refilled copper participates before editing the zone.
- An isolated copper zone marked `<no net>` identifies the affected layer.
  Use separate report paths for a default check and a `--no-refill` check.
  The first measures regenerated copper. The second checks the fill saved
  in the board file. Consult the design brief before assigning the plane net.

**Locate a narrow connection within a zone.** When a `connection_width`
error names only a zone, KiCad gives the zone's anchor as its position.
Use `--localize-zone-widths` on its own with a report outside the project.
The ordinary refilled DRC report gains a `zone_width_localization` section
with the finding, zone UUID, net, layer and measured chord and midpoint in
millimetres where independently witnessed. The report identifies whether the
geometry came from the saved board or a private refill. A bounded geometry
search uses the KiCad Python bindings. KiCad must reproduce the complete
original width finding set with temporary witnesses in a private board.
The source project stays unchanged and the command retains the ordinary DRC
exit status. A diagnostic reason accompanies any unconfirmed coordinates.

**Stitch a zone island.** When KiCad reports one open between two islands
of the same zone, `--stitch-zone-island <out-dir>` tries a through via
where filled copper overlaps on two layers. It uses the net's resolved via
diameter and drill and checks up to six sites with KiCad after refilling.
A layout or route verdict with a verified zone identity provides its net,
zone UUID and a command as `zone_island_recovery.retry_argv`. The command
tests the returned board with fresh refill and DRC.
A repair is kept only if the open closes with no new noncosmetic findings.
The new directory must be outside the input project. It receives a copy
of the project including its schematic, child sheets and local libraries,
the board with one additional via, and fresh `drc.json` and
`zone-island-repair.json` reports. Other pcb-maker run reports are dropped.
Use a sibling directory when the project refers to external libraries by
relative path. The requested `<report.json>` still holds the input's DRC.
Stdout reports the attempts with the net, site, layers, via dimensions, remaining opens and new
findings, even when the repair is rejected and no new directory is written.
The flag is optional and requires zone refill.

For one open within a single-layer zone, the DRC, route and layout
reports name the zone and its layer. Inspect the filled polygons on
that layer for a gap. A higher-priority pour, a keepout, or clearance
around tracks can divide a continuous zone outline into separate pieces.
KiCad can list the same UUID and position at both ends of this open.
Refill and verify the stored board after editing its copper.

**Save the checked fill.** Use `--save-filled` to hand off a project with
KiCad's regenerated zone copper saved in its board file.

```sh
pcb-maker drc-kicad-board run/result board_id build/refilled.json --save-filled build/filled-project
```

Use a fresh output directory and a separate report path outside the source
project. Use a sibling directory if the project refers to external files by
relative path. The copy keeps the project rules, schematic hierarchy and
local libraries. KiCad checks the stored source and refills a private copy.
When zone identities match, pcb-maker keeps the source footprint, track and
zone outline forms and copies KiCad's generated fill. This can include
pad/via teardrops and derived layer connections. It then opens the new file
and repeats DRC without refill. If source-form preservation cannot pass
those same checks, the handoff tries KiCad's own saved board. If a matching
schematic exists, each check includes schematic parity. These checks use
fresh, raw native DRC reports.

KiCad can choose different ratsnest endpoints for the same disconnected
copper. If that is the only difference in the uncapped reports, pcb-maker
can verify the saved fill on the authored board by proving that every
named pad, track, arc and via belongs to the same connected component
with in-memory refill and after reopening the saved file. This additional
check requires the optional KiCad `pcbnew` Python bindings for the same
version as `kicad-cli`. It applies to layout publication only if the
remaining modeled budget covers the two additional native checks. If
footprint library warnings reach a report cap, install the project's
libraries and retry with `PCB_MAKER_KICAD_USER_LIBS=1`.

A `connection_width` finding is compared by its rule, severity,
exclusion, description (limit, measured width, layer) and net, not by
the two items KiCad names: they are two of the net's items near the
neck, and which two changes with the path of the checked file (KiCad
10.0.8 names other tracks of the same joint for the same board under a
directory of another name length). Layout and route fill publication and
`--save-filled` compare the stored board with its refill this way, so
whether a fill is saved does not depend on the output directory. The
reports themselves (`drc.json`, `drc-saved-fill.json`) keep KiCad's
items and can differ in them between two output directories. Two necks
of one net on one layer with the same measured width at different
places are not told apart by this comparison.

When changed open witnesses name zone or teardrop copper, standalone
`--save-filled` can also compare the exact native filled polygon shapes
and their attachments using the captured refill and reopened board. The
proof requires an unambiguously matched set of supported, anchored
islands and the same open counts by net. If the proof cannot verify the
copy, inspect the reported witnesses and their pad or via attachments
in a private KiCad copy before retrying `--save-filled`.

The requested report captures the refill. The output contains `drc.json`
for the saved board, `drc-before-fill.json` for the source as stored, and
`fill-handoff.json` with both board hashes, counts, inherited findings and
rule types that reached a native report limit. `preserved_source_forms`
records which board form was saved. `connectivity_checks`
records whether the additional native component checks ran. When present,
`connectivity_proof` records the number of copper objects, components and
nets checked. The manifest also records elapsed checking time in `wall_seconds`.
When saving changes which footprint-library warnings fit into a capped
report, the handoff reopens the saved PCB and refills it in memory.
`drc-refilled-as-published.json` records that extra check. Every raw
finding must match the check of the saved board.
For a measured connection-width or uncoupled-length finding whose reported
track changes on reopen, the standalone handoff can retry with KiCad's
track order. It moves complete original copper forms, preserves the same
native rule measurements and affected nets, and verifies the full native
connectivity of the saved and freshly refilled board against the original
refill. `reordered_copper_forms` counts the moved forms. The width and
uncoupled-length findings stay visible in the saved board's report.
Exit 0 means the copy has zero native errors, opens and parity findings.
Exit 1 also delivers the verified copy and reports the remaining issues.
Exit 2 means invalid input. Exit 4 means saving or verification failed.
Use `--save-filled` without the other DRC options.

## Order it

```sh
pcb-maker fab-kicad-board <out-dir>/result <board-id> <release-dir> [--profile jlcpcb]
```

is a fab release gated by KiCad's DRC:
- **The checks.** KiCad's DRC as `drc-kicad-board` runs it (the DRC cache,
  zones refilled, the library-free KiCad configuration) and, with a
  schematic beside the board, its ERC (counted in the manifest, never
  blocking). While copper errors or unconnected items remain, the release
  is **refused**: exit 1, nothing exported, `verdict.json` with the counts
  in `reason` and the first findings in `next_actions` (`clearance: Track
  [GND] on F.Cu at (12.30, 4.10); Pad 2 [VBUS] of J1 ...`). With
  `--input <project-dir>` the clearances, hole
  clearances, holes too close and shorts between parts the layout kept
  where the input has them are named per type first, as the layout's verdict
  names them: the input's, not the layout's to move, with what to do;
  the rest are the layout's ("move what the layout put too close").
  Without `--input` the board is judged on its own and every part is its
  own, so the refusal's first action names `--input <the project it came
  from>` for a board pcb-maker laid out or routed.
  The order of `next_actions` is the layout verdict's: the release's own actions first (on a
  refusal what to fix, with `--input` the kept parts' findings after that
  line, then the blocking findings; released, the findings it went ahead
  with, the nets on a power path whose track is thinner than their least
  supply width (the layout verdict's line, below), the parts without an
  LCSC number, the rotations to check), last
  the footprints' own and the board's own findings that do not block,
  tagged `nothing to do (the input's): ` or `review the input footprint: `; `verdict.input_observations`
  holds those two notes.
  Warnings,
  excluded and cosmetic findings (silkscreen, text, library) do not block.
  `--allow-findings` writes the files anyway. That release is not a pass:
  exit 1, `status` `incomplete`, `fab_release.released` true, and the
  verdict line names what was let through (`released, not passed:
  --allow-findings let through 8 unconnected items, 2 errors (clearance
  2): 28 files, ...`); `next_actions` lists the findings. Exit 0 and
  `complete` mean a release whose board passed the gate.
- **The files**, all through kicad-cli: `gerbers/` (every copper layer,
  both masks, `Edge.Cuts`, and the pastes and silkscreens something lies
  on; `--layers F.Cu,B.Cu,...` to choose; silkscreen clipped by the mask;
  zones refilled), the Excellon drill files (PTH and NPTH apart, mm,
  absolute origin) and their Gerber maps; `<board-id>-gerbers.zip` of
  that folder, which is what the fab's upload takes (written without
  compression and with a fixed date, so the same files give the same
  zip); `assembly/<board-id>-pos.csv` (kicad-cli's position file: both
  sides, mm, KiCad's rotations, DNP parts left out);
  `assembly/<board-id>-bom.csv` (kicad-cli's BOM of the schematic grouped
  by value, footprint and the symbols' LCSC field when they have one, or
  without a schematic the board's footprints in JLCPCB's columns);
  `netlist/<board-id>.d356` (IPC-D-356, the fab's electrical test) and,
  with a schematic, `netlist/<board-id>.net`; `<board-id>.step` (the 3D
  model with the parts' models KiCad finds; a failure is listed in
  `skipped`, `--no-step` skips it).
- **`fab-manifest.json`**: `released`, `profile`, `kicad_version`, `drc`
  (errors by type, unconnected items, warnings, cosmetic, `clean`,
  `findings_allowed`; `footprint_own`, errors within one footprint each,
  which do not block, and `footprint_note` with the custom rule that
  accepts them, as in the verdict's pass rule ([verdict.md](verdict.md)); `input_own`, the board's
  own edge clearances, mask bridges and courtyards with no track or via in
  them, which do not block either, and `input_note`; [verdict.md](verdict.md), "The input's own findings": the board judged on its own, or with `--input
  <project-dir>` against the board it was laid out from; a short or a
  clearance between two nets always blocks), `erc` (errors, warnings, library warnings),
  `layers`, `bom_source`, `lcsc_field`, `without_lcsc` (parts without an
  LCSC part number; `without_lcsc_lines`, their BOM lines), `zip`, `skipped`, `findings`, and `files`: every file
  with its `kind`, `bytes` and `sha256`. Also `stackup` (Board Setup's Physical Stackup as the board file gives it,
  which the Gerber job file carries too: `thickness_mm`, `copper_finish`
  and per layer `name`, `kind` (`copper`, `prepreg`, `core`, the masks),
  `thickness_mm`, `material`, `epsilon_r`, `loss_tangent`; absent where the
  board states none), `controlled_impedance` (absent where nothing asks
  for it: the classes that look like a controlled impedance, a class with
  widths per layer from the custom rules or one narrower than Default, as
  rows of `describe-kicad-board`'s `classes`, the custom rules' track
  geometry on some layers only with an `opt` or a `max` (a `min` alone is
  the process's floor, such as 2 oz outer copper's),
  `rules` (`track_width`, `diff_pair_gap`,
  `diff_pair_width` with their bounds, `layers` and `condition`), and the
  `action`, which the verdict's next actions repeat: order impedance
  control on this stackup for those classes), and `polarised_parts` (the polarised parts on the
  placement file, by reference prefix `D`, `LED`, `LD`, `CR`, `ZD`, `Q`,
  `U`, `IC` or by footprint name: a diode's `D_`, an LED's `LED_`, a
  polarised capacitor's `CP_`, electrolytic or tantalum; the verdict's
  rotation line names them, the first 20 with the rest counted), and
  `thin_power_paths` (absent where the board has none: the line `N nets on
  a power path have track thinner than their least supply width: ...`,
  as a layout's or a route's verdict has it, from the board's own parts
  and tracks: the nets that carry a supply's current by their parts
  ([routing.md](routing.md), "Supply widths") with 1 mm or more of track
  under twice their class's width, each with that length, the narrowest
  width and where the longest such run is, the worst four named. It does
  not block the release and is its first next action: check the current
  before the board is made). A stackup with copper heavier than 1 oz gets a next action naming
  the layers and their weight (`F.Cu, B.Cu (0.07 mm, 2 oz)`: a fab makes
  1 oz unless the order says otherwise). `verdict.json` adds
  `fab_release` (released, findings allowed, files, zip, manifest).
- **`--profile jlcpcb`**: the layers of JLCPCB's KiCad guide (both pastes
  and silkscreens always), and beside kicad-cli's files
  `assembly/<board-id>-bom-jlcpcb.csv` (`Comment,Designator,Footprint,JLCPCB
  Part #`, every designator listed; with a schematic: without one, a
  layout's result, `<board-id>-bom.csv` itself has these columns and no
  second BOM is written) and
  `assembly/<board-id>-cpl-jlcpcb.csv` (`Designator,Mid X,Mid Y,Layer,Rotation`).
  Parts without an LCSC part number get a next action with the BOM lines
  they make (the numbers to find) and
  where the number goes: with a schematic its
  field on the symbols and Update PCB from Schematic; without one a
  footprint property `LCSC` (or `LCSC Part`, `LCSC Part #`, `JLCPCB Part
  #`, `JLC`, `LCSC#`) on the board's footprints, which the board's BOM
  reads (`without_lcsc_lines` in fab-manifest.json).
  KiCad's Gerber names (Protel extensions) are the ones JLCPCB's guide
  uses. JLCPCB's rotation offsets per package are not applied: check
  the polarised parts the rotation line names in their placement preview.
  A board with `controlled_impedance` needs impedance control on the
  order, with the JLCPCB stackup whose dielectrics match the manifest's
  `stackup` (the files are the same).

Exit 0 released, 1 refused, 2 usage or input errors (an output directory
that exists, a layer the board does not define, an unknown profile), 4 a
kicad-cli export that failed.

Without the gate,

```sh
pcb-maker export-kicad-fab <out-dir>/result <board-id> <fab-dir>
```

writes the fab files without the DRC gate: `<board-id>-gerbers.zip` (copper, mask, paste,
silkscreen, outline, drill files; zones filled as KiCad fills them),
`<board-id>-bom.csv` and `<board-id>-cpl.csv` in JLCPCB's assembly format,
and `fab-export.json` with the estimated price at common fabs. BOM lines
take the LCSC part number from a footprint property (`LCSC`, `LCSC Part`,
`JLCPCB Part #`); parts without one are listed in `without_lcsc`. Check the
rotations of polarised parts in the fab's preview: library orientations
differ between KiCad and assemblers.

## Score a board

```sh
pcb-maker score-kicad-board <project-dir> <board-id>
```

reports objective measures ([quality.md](../quality.md)); `layout-kicad-board`
puts the same report into `board-layout.json` as `quality`. It covers:
- `manufacturing.drc`: KiCad's findings by type from a `drc.json`
  beside the board; `null` with `drc_note` ("no DRC run") without one (a designer's project has none);
- decoupling capacitor distance to every IC supply pin, and each
  capacitor's distance to its nearest supply pin. Parts marked
  do-not-populate (`dnp`) count on neither side. A supply pin is one whose
  pad carries a power pin type or whose net is named like a rail, so a
  board whose pads carry no pin types (one written by a script) has fewer
  of them than the same design imported from its schematic: compare two
  boards' shares only where `supply_pins` and `capacitors` agree. On a
  rail its name shows both boards count the same pins; for a board
  without any pin type the command says so in one line on stderr and
  sets `decoupling.rail_names_only`. Decoupling capacitors
  are those of at most 1 uF between a rail and ground (the value read
  from the Value field, also as one word of a compound one:
  `C_10u_0603`); a regulator's
  pins (an IC of at most eight pads on two rails or more, an LDO's input
  and output) count its rails' bulk capacitors too, whatever their
  value;
- crystal path lengths; switching inductors (a regulator's) near
  crystals, antenna modules and analog parts (op-amps, ADCs, codecs,
  references);
- how much other copper cuts the ground pours (return paths), and every
  pour's pieces, largest piece and coverage by the router's pour model
  (`pours`, as in the verdict);
- hot parts (a regulator's tab, an exposed pad): the pad's area, the
  planes of its net over it, vias in it and track copper near it. A pour
  of that net (`add_pours`) is the cheapest heat sink;
- orientation consistency, parts near the edge, connectors facing out;
- vias in pads, tombstoning risk, KiCad DRC counts;
- the estimated price of 10 boards at common fabs, and the price
  thresholds the board crosses ([cost.md](../cost.md)).

Score the designer's board and yours side by side.
