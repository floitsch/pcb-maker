# The verdict: exit codes and the pass rule

Answers: what the exit code and `verdict.status` mean, what the printed `next:` lines are, which inputs are refused, and which KiCad findings count against a run (the pass rule, the reference board, the footprints' and the input's own findings, pads walled by their own footprint). The fields of `verdict.json` are in [verdict-fields.md](verdict-fields.md).

Entry point and cookbook: [../agents.md](../agents.md).

## Exit code and `<out-dir>/verdict.json`

Every run of `route-kicad-board`, `layout-kicad-board`,
`place-kicad-board` and `fab-kicad-board` ends with an exit code and a
verdict that say the same. The other commands have an exit code and no
`verdict:` line. `pcb-maker --help` describes the exit codes; a
command's own help names them in one line.

## The printed list

Stdout ends with the `verdict:` line and `next:`
lines made from `next_actions`: ranked (what must be settled before
anything else, then what decides the verdict and its levers, then
quality, then reviews), each cut near 160 characters, the lines of one
kind merged into one with their count (`4 pours are in many pieces: ...`),
and everything the input brought along on parts and marks the run does
not move folded into one last `next: nothing to do: N findings are the
input's own: ...`. A line that was cut or merged ends with the entries
that have the full text: `(next_actions[3])`, `(next_actions[7-10])`,
`(next_actions[0,13,14])` index `next_actions` in `verdict.json`.
`drc-kicad-board` prints its lines the same way and stores the full
ones as `next_actions` in its report.

## Where to start in `verdict.json`

`status`, `exit_code` and `reason`;
then `kicad_unconnected_items` (KiCad's unconnected items, the verdict's
count; `unconnected_terminals` and `open_connections` are the router's
own counts), `new_findings`, `constraints_missed`, `unplaced` and `cut`;
then `next_actions`. The other keys are the evidence the next actions
name.

| Exit | `verdict.status` | Meaning | What to do |
| --- | --- | --- | --- |
| 0 | `complete` | The run finished and the result passes. | Use it. |
| 1 | `incomplete` | The run finished and wrote its result, but connections are open, there are new DRC errors, constraints are missed or parts found no place. | Read `next_actions`. |
| 1 | `router_complete_unverified` | KiCad's check was skipped (`PCB_SKIP_NATIVE`, `skip_native_verification`; `kicad_checked: false`) and the router's own count finds nothing open. Not a pass: KiCad's connectivity and DRC decide, and they did not run. | Check the board (`drc-kicad-board`) before using it. |
| 2 | `usage_error` | Bad arguments or input: a missing file, invalid JSON, an unknown key or part, an output directory that exists, a constraint no placement can keep (also a `place` that puts a held part's pads on another held part's pads of other nets: the message names both parts and how far the part can move, [constraints.md](../constraints.md#what-comes-back)). Nothing was routed. | Fix the input the message names. |
| 3 | `cut` | Incomplete, and the wall clock (not the work) cut the run short (`cut`): the result depends on the machine's load. | Rerun on a less loaded machine or with a larger budget. |
| 4 | `internal_error` | An internal error or a panic; also a KiCad check that ran but left no readable report (`drc.json`) for the verdict to rest on. | Report it with the input; where kicad-cli died of a signal the next action says it is KiCad's: run again into a new output directory. |

`decoupling_at_pins` (a layout and a place check; printed as `decoupling
<IC>:` lines) says per IC how the decoupling capacitors the tool pulls to
supply pins by itself ended: `capacitors` that lie nearest to this IC's
supply pins, `nearest_mm` and `farthest_mm` pad to pad on the board
written, which capacitor and pin the farthest is (`farthest`,
`farthest_pin`), and `closest_possible_mm`, the closest the two footprints
allow on one side (a ball inside a grid array is millimetres from its
package's edge). `capacitors` 0 names an IC with a supply pin on such a
rail that no capacitor ended nearest to: the tool pulls a capacitor to
whichever IC of its rail suits, so an IC can be left without; a `near`
entry for one capacitor at that pin is the cure. It is a measurement, not
a constraint: nothing in it makes a run incomplete. Capacitors a `near`
entry names are not in it; they are in `constraints`. `board-placer.json`'s
`decoupling` has every capacitor with its candidate pins
([placer.md](../placer.md), "Constraints and automatic relations").

A process killed by a signal (a harness's timeout, out of memory) has no
verdict; its exit status is the signal's (128 + n in a shell). Its output
directory holds no report either: route mode routes into a hidden
staging directory beside the output and renames it to the output when it is done, the
report written last, and the verdict and the report are each written
whole (a temporary file renamed into place), so a killed run's best
attempt so far cannot pass for a result. Errors and incomplete results
print one line on stderr.

## Boards the reader refuses

Boards the reader refuses (exit 2, `usage_error`, one line naming
the place). A board, footprint library, schematic or
netlist that does not parse is the input's error, as are: lists nested
more than 1000 levels deep (KiCad's own files nest a dozen); a
coordinate, size or angle that is not a finite number (`NaN`, `inf`,
`1e999`, which Rust reads as numbers), named with its item (`a gr_line's
start coordinate 1 is inf`, `the footprint J3's at coordinate 1 is
18e999`; a word such as `inf` where a name is read, a KiCad 5 net or a
tstamp, stays a name); a board outline (Edge.Cuts) that spans more than 2000 mm (a stray
Edge.Cuts item far from the board: the message gives the extent and
the corners); a lattice the memory cannot hold (the outline's extent at
the router's coarsest pitch, a floor on its maps, against
`PCB_MAKER_MEMORY_MB` or the router setting `memory_mb`, the cgroup,
the address space limit or the machine's available memory: the verdict's
first next action names the extent, the pitch and the nodes; fix the
outline and run again into the same output directory); a footprint form
without its name (`(footprint)`); a board id that is no file stem (`..`,
a path separator, a leading `~` or `$`); and a footprint taken from a
`--footprints-from` board whose library nickname or name is no file
name (`../../x:../../y`, which would be written outside the output
directory). A library footprint file that holds no footprint is reported
missing (exit 1), and a netlist's footprint name that climbs out of its
library (`lib:../../x`) is not found. A custom rule condition nested more
than 200 levels deep does not parse and is reported unmodelled, as other
conditions that do not parse are. What the reader leaves out without an
error is listed in `board-router.json`'s `warnings` and leads the
verdict's next actions: copper (segments, arcs, vias, zones) on a copper
layer the board's stack lacks (`In3.Cu` on a two-layer board; the router
ignores it there and the written board moves it to Cmts.User) and text
boxes of fewer than three corners.

## The pass rule

**The pass rule**: KiCad's own DRC on the result decides, not the router's
count. A result is complete when KiCad reports no unconnected item and no
error that the reference board does not have at the same place
(`new_findings_strict` is empty). A finding is the reference's when it has
the same type and either the same items (every item's uuid, the same set)
still the same distances apart (a part's own finding, such as two holes of
one footprint too close, goes with the part wherever it is placed), or
items at the same positions within 0.05 mm (a fixed part's, an outline's);
each reference finding answers for one finding of the result. A finding
of one item has no distances to keep: it is the reference's only where
its item lies within 0.05 mm of the reference's, and never where KiCad
gives the item no place (a zone it reports at (0, 0), as for a
`connection_width` on a pour, unless the finding has a position of its
own): the same uuid alone does not match. A finding between items of one footprint only (its pads and
graphics, whose geometry and nets no placement or route changes: a
mounting hole's ring of overlapping pads) is the reference's. **Without
a reference** (a layout from a schematic: there is no designer's board)
such a finding is the footprint's own and does not count either
(`footprint_findings`), except a short between two of its pads
(`shorting_items`: the schematic's nets on its pads, which stays judged;
a short between a pad and the footprint's own copper graphic without a
net is the footprint's and does not count: a bridged solder jumper's or a
net tie's strip over its pads, which KiCad reports against each pad where
the footprint does not declare `net_tie_pad_groups`): a library footprint
whose pads lie closer to its own holes than the project's rule (GND pads 0.19 mm from their locating
holes against a 0.25 mm hole clearance) would otherwise fail every layout and refuse
the fab release. `next_actions` names them and the exact custom rule
that makes KiCad's own DRC accept them, for the board's `.kicad_dru`, at
the smallest value KiCad measured rounded down to 0.01 mm: `(rule "J1 own
hole_clearance" (constraint hole_clearance (min 0.19mm)) (condition
"A.memberOfFootprint('J1') && B.memberOfFootprint('J1')"))` (a new file
starts with `(version 1)`), or a KiCad exclusion for a type no custom
rule sets. `fab-kicad-board` releases with them (`footprint_own` and
`footprint_note` in fab-manifest.json, the note last in the verdict's
next_actions, tagged), and `drc-kicad-board` prints them on its last `next:` lines
and does not fail on them. A finding on one pad alone
that is the pad's own geometry against a board-wide minimum counts as its
footprint's too (`pad_own`): its annular ring (`annular_width`), its hole
(`drill_out_of_range`) or its padstack (`padstack`: a hole that leaves no
copper, an SMD pad with copper on both sides); so does a footprint's courtyard that is no closed shape
(`malformed_courtyard` on "Footprint U5").
KiCad checks a pad's ring and hole with no second item, so the rule for
them names `A` alone: `(rule "U3 own annular_width" (constraint
annular_width (min 0.1mm)) (condition "A.memberOfFootprint('U3')"))` (a
condition on `B` never holds there); a hole over a maximum, and a
padstack, get an exclusion. So does a finding KiCad reports against the
board minimum (`(board minimum hole clearance 0.2500 mm; ...)`): KiCad says so where the rule that holds (a footprint's own
clearance) is below the board setup's minimum, and applies the minimum,
which no custom rule goes below (kicad-cli 10: a rule at 0.1 mm, also with `(severity ignore)`, leaves the
findings; a lower `min_hole_clearance` takes them away, for the whole
board). A via's finding names no footprint and stays
judged.

## Pads walled by their own footprint

Pads walled by their own footprint (`walled_pads`). Some footprints draw copper over their own pads: an
inverted-F antenna's polygon over its feed pad, a microphone's ring over
its ground pads. Unless the footprint is a net tie, KiCad keeps such a
graphic copper of no net: it joins nothing, and any track or via that
touches it is a finding (`shorting_items`, or `clearance` at 0 mm), so a
pad it walls in cannot be connected without one. The router wires each
such pad through a corridor it cuts in the graphic (`walled_pad_exits`,
on; `false` leaves them unwired, reported as dead pads), and the verdict
sets apart exactly the findings between that graphic (by uuid) and the
written tracks and vias of the pad's net in that corridor; any other
contact with the graphic (another net's track, a track of the pad's net
away from the corridor) stays the run's. stdout says, before the
verdict line, one line per pad: `walled pad: AE1.1 [ANT] wired through
AE1's own fp_poly on F.Cu: KiCad shows shorting_items 2
(verdict.walled_pads)`, and `next_actions` one line per footprint with the
two ways on: accept the findings as forced by the footprint (KiCad's own
DRC keeps reporting them; exclude them in its DRC dialog), or rework the
footprint. KiCad 10 accepts the connection cleanly (kicad-cli, routed
boards) when the footprint is a net tie of the pads its copper touches,
`Net tie pad groups "1,2"` in the footprint's properties
(`(net_tie_pad_groups "1,2")` in the file; also for pads of one net, a
microphone's ground pads), or, where the copper touches one pad only,
when that copper is part of the pad: a custom pad (`pad ... custom`)
whose `primitives` hold the graphic. A net tie group of one pad does not
help. The line names the one that fits: `walled pads of AE1: AE1.1 [ANT]
(KiCad shows shorting_items 2), AE1.2 [GND] (KiCad shows shorting_items
2), wired through AE1's own fp_poly on F.Cu: ... rework the footprint:
mark AE1 a net tie of the pads its copper touches: Net tie pad groups
"1,2" in the footprint's properties ((net_tie_pad_groups "1,2") in the
board file), ...`.

The same holds for a pad that another net's pad of its own footprint walls
in (a Kelvin sense resistor's sense pad inside its solder pad, a net tie's
pads): it is wired across that pad, `walled_pads` lists it with
`graphics` of kind `pad <number>` and `tie_declared`, and the findings
between that pad and the crossing track do not count. Where the footprint
declares the tie, KiCad allows the crossing but kicad-cli 10.0.8 reports it
as `shorting_items` against a rounded-rectangle pad at random (run to run
on one file), so the count there varies; undeclared, the line offers the
`net_tie_pad_groups` to add.

## The input's own findings

The input's own findings (without a reference only; `input_findings`). A finding is the input's, and does not count,
when it is of a type that is not electrical between two nets and every
item of it is the input's: a pad, graphic or courtyard of a part the run
kept where the input has it (its position, rotation and side unchanged:
the fixed parts, and in route mode every part), the board edge, the
input's own board graphics (`gr_*` on any layer: Edge.Cuts, Margin, a
copper ring) or the input's zones, unchanged but for their fill. One item
the run wrote (a track, a via, a pour it added, a part it placed, an
outline it changed) and the finding is the run's. The verdict tells them
by uuid: before it judges, it compares the input board with the result
(`input_items`). The types it may excuse (`INPUT_KINDS`):
`copper_edge_clearance` (a connector's pads over the outline, a card's
GND ring at its edge), `solder_mask_bridge` (a mask opening over copper
of another net: a fiducial's over the designer's zone, two stacked switch
footprints), `courtyards_overlap`, `pth_inside_courtyard`,
`npth_inside_courtyard` and `malformed_courtyard`; with the footprint's
own (`annular_width`, `drill_out_of_range`, `padstack` above) and the
cosmetic types (silkscreen) that do not count anyway. Never excused this
way, even with both items the input's: `shorting_items`, `clearance`,
`hole_clearance`, `hole_to_hole`, `items_not_allowed`,
`connection_width`, `track_width`, unconnected items and every other
type: two fixed parts of two nets too close still fail the run and
refuse the release. Their
next action says that the parts are kept where the input has them, and to
move one in the input (or free it from `fixed`) or accept the finding
knowingly, not "move the parts apart". Where only some
of a type's findings lie between such parts, those are said to be the
input's and the others the run's (`1 of them lie between parts kept where
the input has them (HC1: fixed) ...; the other 3: move those nets' parts
apart`), and route mode, which keeps every part, says that
none is the route's to move: a finding with a track or via of the route
is the router's, one between the input's parts alone the input's. A
`clearance` or `shorting_items` finding of a track or via against a pad
is said as what it is (`each is a track or via against a pad (D6:1,
D8:1): ... a limit of the tool, not of the placement`): the router keeps
its own copper clear of every pad as it reads it, so KiCad reads copper
or a rule there that the router's model lacks. No constraint cures it and
no part has to move; look at the pad in KiCad and report the board. A
project's rules the router does not keep have a next action of their own
(`rules.unmodelled` in the result's `board-router.json`, a key only a
project with such rules has). `next_actions` names them and
how KiCad's own DRC accepts them, for the board's `.kicad_dru` (checked
with kicad-cli 10): an edge clearance of
footprints, `(rule "input edge_clearance" (constraint edge_clearance (min
0mm)) (severity ignore) (condition "A.memberOfFootprint('J2') ||
A.memberOfFootprint('M1')"))`; of the board's own copper graphics, by
their net, `(rule "input GND graphics edge_clearance" (constraint
edge_clearance (min 0mm)) (severity ignore) (condition "A.Type ==
'Graphic' && A.NetName == 'GND' && !A.memberOfFootprint('*')"))`;
courtyards, by their pairs (either order), `(rule "input courtyards"
(constraint courtyard_clearance (min 0mm)) (severity ignore) (condition
"(A.Reference == 'H4' && B.Reference == 'J2')"))`. A copper finding
crossing the outline is reported whatever the minimum, so the rule needs
`(severity ignore)` (`(min 0mm)` alone leaves them).
No custom rule changes a solder mask bridge (`bridged_mask`,
`solder_mask_expansion` and `clearance` with `(severity ignore)` leave them as they are): those, and a reference no rule can name (a
blank one, a `*`), get an exclusion in KiCad's DRC dialog. With a
reference nothing changes: the reference decides by place (run.py's
strict rule too). **`drc-kicad-board` and `fab-kicad-board`** judge a
board on its own: every part is kept and every zone and board graphic is
the board's, tracks and vias never are. On a layout's result that also
excuses a mask bridge or an edge clearance of a part the layout placed,
or of a pour it added, which
the layout's verdict counts; `--input <project-dir>` (the project the
board was laid out or routed from) gives both the layout's rule. Neither
excuses a short or a clearance between two nets: the release gate still
refuses a board on the designer's own shorts. A
`copper_edge_clearance` is the reference's where its copper item is
(KiCad names whichever piece of the outline is nearest beside it). A type the
reference has 199 times or more (KiCad's report stops at a cap: 199 and
499 are the counts seen, so such a count is a floor) is listed in
`preexisting_unknown`: of it only the findings the reference has at the
same place are subtracted. Warnings, excluded findings and cosmetic
types (`silk_*`, `text_*`, library findings, `missing_courtyard`,
`isolated_copper`) do not count. A layout or placement must also place
every part and keep every constraint. Without KiCad's check
(`PCB_SKIP_NATIVE`, `skip_native_verification`) a route is never
`complete`: `router_complete_unverified` at best (exit 1). The router's
count is built to agree with KiCad's connectivity (docs/router.md,
"KiCad's connectivity": pads of one number on two sides are two
terminals, nets named by numbers and net codes are resolved, copper
graphics with a net are terminals, the pour model connects only what
KiCad's refilled fill connects, and the emitted tracks are checked as
KiCad joins them). It still checks no other DRC rule, and the pour model is a
model: run KiCad's check before using the board. A check that ran
but whose report is missing or unreadable when the verdict reads it is an
internal error (exit 4), never a verdict on the router's count. The old
rule (errors beyond the reference's count of their type anywhere on the
board: a new error of a type the reference has was hidden) is kept as
`new_findings` for comparisons; the benchmarks report both
(`benchmarks/agent-tasks/run.py`: `pass` and `pass_strict`).

## The reference board

**The reference board** is where pre-existing findings come from (a
fiducial near a hole, a rule the designer tightened later): `--reference
<project-dir>` names it. Route mode defaults to the input project (its
board as given); layout mode to none, since its input is not a placed
board. `--reference none` counts every error. The reference is checked
(one more KiCad DRC, kept as `reference-drc.json`) only when the result has
errors that count. The reference's findings do not count in the run's
verdict, but `fab-kicad-board` judges the board on its own: where some of
them are between two nets (a clearance, a hole clearance, a short; not
within one footprint), a next action says that the release refuses them. A reference with its tracks stripped (a board as handed
to the router) says what the fixed geometry brings on its own; the
benchmarks' strict rule uses the designer's board stripped so
(`strip-kicad-tracks`: tracks, vias and small zones), and its rule 2 (run.py) also leaves out a solder mask bridge between a track
and a designer's mask opening that bridges on that board or on the
designer's own (benchmarks/agent-tasks/README.md, "How to measure"); the
verdict here does not.

Read `verdict.json` for the routing or layout decision. The native
summary in `result/verification.json` sets `complete` only when
`erc_violations`, `drc_design_violations`, `schematic_parity_issues`
and `selected_net_unconnected_items` are all zero. An existing schematic
ERC finding can therefore leave that flag false on a fully routed layout.
Use `erc.json` to inspect the schematic finding. The summary's
`schematic_parity_checked` is true after a native parity check or an exact
verification cache match for such a check. Board-only verification leaves
it false and applies the existing completion policy.

**A board from KiCad 6 or 7 with automatic net names.** Those versions
named a net without a label after a pad (`Net-(C3-Pad1)`); KiCad 8 and
later name it after a pin (`Net-(U3-BST)`), so KiCad's parity check
reports every pad of such a net as a `net_conflict` on a board that
joins exactly the schematic's pads. The verdict compares these nets by
their pads: a board net and a schematic net that both carry a generated
name and join the same pads are one net, listed in
`renamed_automatic_nets` and not counted. A pad in another net, a net
split or joined, and a written name that differs (`VBUS` against `+5V`)
are differences and make the result `incomplete` as before
([verdict-fields.md](verdict-fields.md)).

The other commands exit 0 when done, 1 when their result is incomplete
(`repair-kicad-silkscreen` with findings left, `import-kicad-netlist` with
footprints missing or with symbol pins on named nets that their footprint
has no pad for, `fab-kicad-board` refused by the DRC), 2 on usage or
input errors and 4 on internal errors.

## `next_actions`: the order and what the actions say

What to do next, factual, every action in full (the printed `next:` lines are their ranked short form, [The printed list](#the-printed-list)), in this order: (1) on a panel whose parts' boards nothing tells (`sub_boards.unassigned`), the call for `--reference`; (2) the input check's and the placement's warnings about what you gave (a keepout over a held part, a `keep_whole` region, a value below the project's minimum, a missing kicad-cli where the run went on without it, copper on a layer the stack lacks); (3) what this run left to act on: parts without a place and the outline to try, the wall clock's cut, a search at under half the reference's rate whose first route took the whole budget (below), open connections (where nets fought, which pads no track enters, the nets KiCad finds unconnected, what the evidence for density is, below) followed by the hot spot with the parts nearest it, a search at a loaded machine's rate, pads no via fits, starved thermals, the new DRC errors by type (the largest four each with KiCad's rule, the nets or items, and the setting or step for that type), constraints missed, the project's rules the router does not keep, parts on the board's texts, silkscreen fields without a clean spot, pours in many pieces, the nets on a power path that keep a signal's width over a long run (`... on a power path keep a signal's width over a long run: /Motor X/A1 26 mm at 0.25 mm (its pads take 1 mm)`, with the `net_classes` entry that gives them a width: the tool widens such a net only where room is left and does not know its current), the differential pairs in one line (by default: how many were recognised, how many are coupled, partly or single-ended, the first reason, the largest skew and that the impedance is not controlled; with `diff_pairs` set false: how many there are by net name and the setting), a layout's parts inside the pads of a footprint without a courtyard and without rows of pins (one with rows of pins or a row of four contacts keeps its pads' box clear; KiCad's DRC has no courtyard to check there, so the board is complete; the line gives the `keepout` entry for constraints.json that keeps parts out of each such footprint's pads' box, for where a body covers it), decoupling, the reference's capped or failed check, a skipped KiCad check, the steps that did not run; (4) last, the input's own observations, each starting with `nothing to do (the input's): ` (its tag: nothing this run did or can change; a complete run can still carry schematic parity review actions): fixed parts on the board's own texts and silkscreen graphics, fixed parts on top of each other, the findings within one footprint (`footprint_findings`) and the input's own (`input_findings`), and with `--reference` the reference's findings between two nets that the release still refuses. Observations of one kind that repeat per part fold into one line at the first one's place: `nothing to do (the input's): 4 fixed parts lie on 12 of the board's texts and silkscreen graphics (6.25u stabilizer on 8, J3 on 2, SW42 on 1, M2.5 on 1): all stay where the input put them (input_observations has each part's marks)`, `3 pairs of fixed parts overlap (C8 and U2 (courtyards), C16 and U2 (courtyards), M1 and U2): ...`, the first five named and the rest counted (`and 7 more`); a name that repeats (a panel's copies share their references) is named once with its count (`C2 and U1 (courtyards) 9 times`). Only pads on each other cost a connection: an overlap of courtyards or bodies alone (parts under a socket or module on purpose) says its pads are apart and that it costs none.

**Open connections in a layout**: the placement is the layout's, so `inspect-routing-run --reference`'s `reference.connected` (the designer's route on the designer's placement) is no evidence for it; the action says so, with KiCad's unconnected items on the designer's board where the reference was checked, and the layout's own routes of its placement (the footprint moves tried and kept, `moves`); in route mode (the input's placement) the designer's route is the evidence.

**The rate first**: where a layout searched at under half the reference's rate and nothing ran after its first route (no move, no final ladder, nothing cut), the rate's action leads the open connections and says so: `this run searched at 0.39 of the reference's rate ...; the placement and the first route used 1502 of the 1500 s of work the layout's budget counts (total_seconds), so no move and no final ladder ran`. At a rate that is no reason the open connections' action says it instead (`connections are open (the placement and the first route used ...: a larger total_seconds in the layout config gives them their time)`).

**The hot spot**: the worst of `diagnostics.hot_spots` on an open net (else the worst), its layer, point and open nets, the tile's pads on them (else on the nets in conflict; up to four, `REF:NUMBER (x, y)` in mm, the rest in `diagnostics.hot_spots[i].pads`) and the other nets still in conflict there, and the five parts nearest its point on its layer, each with its side and the distance from the point to what of it is on that layer (`over it` inside): its pads on the layer (a through-hole pad on every layer) and, on an outer layer, its body (courtyard, else the pads' box) when it lies on that side, so that a key switch on the front over a back-side MCU's hot spot counts by its pins only: `hot spot 2 (diagnostics.hot_spots[2]: B.Cu at 202.75, 149.46, on the open nets +1V1; their pads in its tile U1:23 (202.70, 149.50); in conflict there with +3V3): the parts nearest it on B.Cu are C16 (back, 0.7 mm), U1 (back, 0.8 mm), ...`, then what moves them (in a layout `place`, `apart` or a `keepout`; in route mode the input). Where KiCad names an unconnected item on one of the hot spot's open nets, that open link leads the action (the one of those nets' items nearest the hot spot), whose far end may lie elsewhere, with a `near` to paste: `KiCad's open link on Display/TMDS_D0_C_N runs from J1:11 to R8:2, 10.6 mm apart (its unconnected item). To bring R8:2 closer to J1:11, add {"minimize":true,"pad":"2","part":"R8","pin_of":"J1:11"} to constraints.json's near list`: the free part of the two (of two free ones the one with fewer pads) to the other's pin; with both fixed it says so; in route mode the input to change. The hot spot follows with its distance to the link's nearer end (`; hot spot 0 (...) lies 0.4 mm from J1:11: the parts nearest it ...`); farther than 5 mm it is said to be where nets fought, not where this connection is missing, and its parts are not offered. Without an open link (no hot spot on an open net, or KiCad's item is no pad pair) the hot spot gets its distance to the nearest end of KiCad's unconnected items (zones' items left out) the same way. Where the board file holds several separate outlines, a line before the open connections' says how many of KiCad's unconnected items join copper on two of them (`board_outlines`).

**Starved thermals** name the pads (`U1.57 on F.Cu`) and say what `solid_starved_thermals` did for them on the board written: connected solid and undone by KiCad's check (its unconnected items and findings solid and with spokes; `solid_starved` in board-router.json), kept, or not tried on this board; then the first pad's advice (without the solid connection where it was undone). A layout with at least three measured capacitors and fewer than 60 % within 3 mm of a same-rail supply pin reports the median and the farthest measured pins. `decoupling_near_suggestions` lists capacitors beyond the near limits used by a fresh schematic template when the schematic assignment agrees with the placed board’s template on which IC they serve. Each entry gives the capacitor, the exact supply pin, the suggested `max_mm` and the measured body-to-pin distance. The example in `next_actions` uses the same pair. Fixed capacitors and capacitors with an existing `near` entry keep their established placement intent. The same-rail measurements remain available when there is no schematic pairing.
