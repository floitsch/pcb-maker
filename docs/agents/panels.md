# Panels: copies of one circuit and several boards in one file

Answers: how a panel of copies is placed and which constraint entry names which copy, how to check which board each part belongs to before a layout (`--check-sub-boards`), and what the verdict's `panel_copies`, `sub_boards`, `board_outlines` and `outline_waists` say.

Entry point and cookbook: [../agents.md](../agents.md).

## Panels of copies

A panel of copies of one circuit (KiKit's tabbed copies, the verdict's
`panel_copies`) is placed as its designer would: the placer places the
first copy (`panel_copies.copies[0]`) in its region and copies that
placement to every other copy by its turn and offset; a copy whose
surroundings differ (an edge constraint, a board edge or a fixed part in
reach: `cell_classes`) is placed from its own copy only where many of the
copied parts are not legal in it (`by_cell_classes`), and what is left
(the copied parts not legal where they land, the parts in no copy) is
placed after it. What you can influence:

- **Which footprint an entry names.** The copies share their references
  (SmartSpin2k: nine `C9`). `fixed`, `back`, `front`, `hollow` and the
  patterns of `region`, `group`, `apart` and `row` name every footprint of
  the reference; an `edge`, `rotation` or `place` entry names one (its
  `uuid`, or in turn, the n-th entry the n-th footprint in board order:
  [constraints.md](../constraints.md)); a `near` or `relative` entry names
  the reference's first footprint in board order (by reference, then
  uuid: any copy's), and its anchor (`pin_of`, `part_of`, `below`, ...)
  the anchor reference's footprint sharing the most nets with it (on a
  KiKit panel, whose copies' nets are apart, the same copy's).
- **A `near`, `relative` or `apart` between two parts of one copy holds
  in every copy**, whichever copy's parts it names: the first copy is
  placed with it carried to its own parts of the same circuit, and the
  copies copy it. One `{"part": "C9", "pin_of": "U1:5", "max_mm": 1}`
  is enough for all nine.
- **An `edge`, `region`, `place` or `rotation` entry holds in the copy
  whose footprint it names**: the copied part that does not keep it is
  placed again after the copying, in its copy's region (where its region
  lets it keep the constraint). So does a `near` or `relative` towards a
  part outside the copy (a shared connector, another copy's part).
- **A stranded edge connector on a single-piece panel** can use a nearby
  slot that straddles an inferred cell boundary. The search keeps its
  side, rotation, authored regions and edge limit. Its centre stays within
  the cell's depth and at least a quarter of its width remains within the
  cell along the edge. The board outline, cutouts and clearance still
  apply to every proposed pose.
- `describe-kicad-board` lists each footprint's `uuid` and its place
  (`at`: `[x, y, angle]`, mm and degrees), and
  `panel_copies.copies[]` each copy's region and its references in the
  first copy's order: the r-th reference of every copy is the same part.
  A panel's frames, tabs and V-cuts take no parts ([placer.md](../placer.md),
  "Panels"); connectors may reach over them.

## Check the assignments before a layout: `--check-sub-boards`

**Panel assignments.** Add `--check-sub-boards` to the layout command
to check the configured outline and sub-board assignments before the
placement and routing search. The check prints JSON to stdout and
leaves `<out-dir>` available for the layout. Exit 1 means that
`next_actions` has an assignment to review. On panels of separate
boards, supply the placed project with `--reference`, or group parts
into `region` constraints with `"origin": "absolute"`. Use the
`sub_boards` boxes as a starting point and verify any piece inferred
to be a frame. Rerun the check with the same layout config and updated
inputs. Exit 0 means the assignment check found no blocking issue or is
disabled (`enabled: false`). Check `unassigned` for parts that still lack
ownership. KiCad DRC and placement legality are checked in the layout.

On a panel that retains source-sheet metadata, `sub_boards.sheet_ownership`
lists movable parts by sheet file and instance path. A
`suggested_sub_boards` entry proposes a physical piece for a witnessed
sheet subtree, including children without their own fixed parts.
Confirm the destination and copy its `constraint` into `sub_board`
in the placement brief. Each entry identifies the piece by a point
inside it, including where its bounding box overlaps a fabrication rail.

```sh
jq '[.sub_boards.sheet_ownership.suggested_sub_boards[]? | .constraint]' panel-check.json
```

A `suggested_region`
needs at least two fixed electrical witnesses on one piece, agreement with
existing assignments, and a separately witnessed group on another piece.
Append the confirmed rows to `constraints.json` under `region` and rerun
the check. To collect the proposed rows from a saved report:

```sh
jq '[.sub_boards.sheet_ownership.groups[] | .suggested_region // empty]' panel-check.json
```

For a group with no suggestion, use its `unresolved_parts` as the starting
list for a region once the board's mechanical brief identifies its piece.
Review `unclassified_parts` separately. The preview lists all outline
boxes, including pieces without assigned parts. Those can be boards or
panel rails. The preview leaves every proposed assignment for you to confirm.
Once explicit groups locate two sheets on separate pieces, net names shared
across sheets no longer place unassigned parts by association. `movable_held`
counts movable parts actually held on their assigned pieces by the configured
placement, including those with explicit regions.

## The panel fields of the verdict

### `panel_copies`

Placement and layout with the placer's `panel_copies` on (the default; `false` turns it off) where the board holds copies of one circuit (docs/placer.md, "Panel copies"): `count`, `parts_per_copy`, `movable_per_copy`, `detected_by` (`net islands`, `numbered references`, `repeated references`), `regions_from` (`fixed parts`, `outline pieces`, `slices`), `replicated` (false: the seed kept placed the board as a whole, the copies' surroundings differing), `shared_parts` (movable parts in no copy, placed after the copies), `moved_after_replication`, `cell_classes` (the copies grouped by their surroundings, the most constrained first: per class its `copies`, the first the one placed for it, and its counts of `constraints`, `outline_pieces` and `obstacles`), `by_cell_classes` (each class was placed from its own copy), and per copy its `region`, `rotation` and `offset` from the first and its `references` in the first copy's order: the mapping (the r-th reference of every copy is the same part of the circuit; where references repeat, the region tells the instances apart). Also where the outline falls into two pieces or more and no part lies on any (a netlist import's stack without `--reference`, every part off the pieces): `count` 0, `pieces`, `tabs`, `cut_by`, `frames` by their shape (pieces spanning nine tenths of the panel along a side with at most a fifth of its area: a frame or rails), `sub_boards` the other pieces' boxes with no parts, `parts_assigned` 0 and every movable part in `unassigned`; nothing is held or kept off (the placement is the one without it), and the first next action is "give --reference or a region per board: the outline falls into N pieces (cut by ...) and M of the M movable parts lie on no board ..." (where more than a tenth of the movable parts have no board and the parts tell fewer than two). `pieces`, `movable` and `parts_assigned` are in every report. Absent otherwise; also in `placed/board-placer.json`.

### `sub_boards`

Placement and layout with the placer's `sub_boards` on (the default; `false` turns it off) where the outline falls into two pieces or more once its tabs are taken out (necks under 2 mm where the parts on the two sides are copies of one board: more than half of the smaller side's parts repeat a reference of the other, or, where a side holds no parts, most of the board's parts are copies; a neck with different parts on its sides is a waist of one board, `outline_waists`; also rows of three or more non-plated holes of at most 1 mm, at most 1.25 mm apart, drilled as footprint pads across a wider bridge, and V-cut lines: a line on a user layer with a "V-CUT" or "V-SCORE" text at one end; pieces only tabs join) and parts lie on two of them (a panel of different boards), or a piece holds no part (a frame or rail) (docs/placer.md, "Sub-boards in a panel"). `cut_by` says what cut the outline (`narrow outline`, `mouse bites`, `V-cuts`); `frames` the boxes of the pieces no fixed part, reference place or placed input puts a part with pins on (a panel's frame or rails; at most half the area of the pieces with parts): no part is placed on a frame or within 1.5 mm of a tab, and `kept_clear_mm2` is the area so kept free (the room advice names it: room is made on the boards, not on the frame). `count`, `from` (what told each part's sub-board: `fixed parts`, `reference board` (`--reference`), `placed input`, `nets`), `split_nets` (nets of one name with parts on several sub-boards: one net per sub-board to the placer, and to the router where no copper of theirs runs over a tab), `unassigned` and `unassigned_parts` (movable parts nothing puts on a sub-board; with more than a tenth of them the placement holds none, the run is `incomplete` (exit 1) with the boards' parts mixed as the first problem of its `reason`, and the first next action asks for `--reference` or region constraints; no `suggested_outline_mm` and no room advice then, the parts being short of room only because two boards' parts share one), `conflicts`, `held` (the parts were held in their sub-board's region: two sub-boards or more and at most a tenth of the movable parts without one, also where no net lies on two), `tabs` (the tabs' boxes, kept free of parts with a 1.5 mm margin where the parts are held or the board has a frame), and per sub-board its `region`, `parts` and `movable`. `overhang_connectors` and `overhang_designer` count the movable parts that may reach over the tabs and frames: on a panel (a frame or rails, or copies) a connector (by footprint name, the USB-C pads, or a J/P/CN/USB reference whose courtyard reaches past its pads on one side) whose pads and copper keep the edge margin off the tabs and frames themselves, and with `--reference` a part the designer's placement put into the kept area, as far as it reached there (docs/placer.md, "Panels"). Panels of copies are placed as `panel_copies` says; they also report `sub_boards` (with `copies: true`, never "boards mixed") where the cuts find pieces: each copy keeps off every copy's frames and tabs, carried into its own frame, so that the copies stay alike (not along a board edge where a copy's part is held); `keepout_margin_mm` is 1.5, or null where the copies are too small for the margin (the grown keepouts would take more than 0.3 of a copy) and nothing is kept off. KiCad's unconnected items between two sub-boards of a net on several by design (split by the parts whose board is known, or holding two parts of one reference; one item per such net and sub-board beyond the first: what joining the boards would take, which KiCad reports on the designer's own board too) are moved to `unconnected_across_sub_boards` in drc.json and not counted; items across of other nets count (the placement put their parts on two boards). Absent otherwise; also in `placed/board-placer.json`.

### `board_outlines`

Route and layout, when the board file holds two separate board outlines or more (Edge.Cuts loops that do not touch: several boards in one file): `outlines`, their `boxes`, and `unconnected_across`, KiCad's unconnected items whose two ends lie on two different outlines (each end on the outline that holds its place, else the nearest), which no track or pour can join; `unconnected_across_items` names them, each by its two ends' uuids in KiCad's report. The open connections' actions say so first, and a pour's action says that `keep_whole` keeps a piece whole within one outline only.

### `outline_waists`

Route and layout, when the outline has necks under 2 mm without mouse bites or a V-cut whose sides are no copies of one board: the board is checked and routed as one across them. Per neck `neck` (its box), `parts` (per side) and `repeated` (references the sides share); `unconnected_across` counts KiCad's unconnected items across the necks, and with any a next action says how to mark a tab if the file is a panel (a row of non-plated holes of at most 1 mm drill at most 1.25 mm apart, or a V-cut line with a V-CUT label).
