// Copyright (C) 2026 Toit contributors.

//! The placer's configuration.

use super::*;
use pcb_placer as core;

/// A net's weight in the placer's wirelength by its pin count, the same
/// weight in the global placement, the anneal, the legaliser, the
/// refinement and the relation repair: `min(1, 3 / (pins - 1))`, a net of
/// up to four pins 1, a 20-pin rail 0.16 (the placer since its start; the
/// nets designers keep short count three times on top). The other
/// weightings measured (`net_weight`: `sqrt`, `flat`, `rail`) were removed
/// on 2026-11-04 (docs/placer.md, "Net weights").
pub fn net_weight(pins: usize) -> f64 {
    (3.0 / (pins as f64 - 1.0).max(1.0)).min(1.0)
}

/// The placer settings: the keys an agent sets at the top level, the tuning
/// of the machinery in `tuning` (docs/architecture.md, "Settings"). A
/// top-level key that moved into `tuning` is refused with where it lives
/// now (`settings_with_moved_keys!`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(remote = "Self", deny_unknown_fields, default)]
pub struct KiCadBoardPlacerConfig {
    /// References that must keep their pose, in addition to locked
    /// footprints, footprints without nets, and footprints on the board edge.
    pub fixed: Vec<String>,
    /// Glob patterns (`*` and `?`) of references that stay fixed.
    pub fixed_patterns: Vec<String>,
    /// References a layout continuing a previous board (`--reuse-routes`)
    /// keeps at the poses the input has them: placed already, by the
    /// previous run. Held like `fixed` ones, but not the request's holds:
    /// the warnings about fixed parts on each other or on the board's
    /// marks leave them out, and the reports count them apart.
    #[serde(skip)]
    pub kept_poses: Vec<String>,
    /// The copper a layout continuing a previous board keeps (tracks and
    /// vias of the nets that keep theirs), each as the outline no pad of
    /// a part placed anew may enter: the copper grown by the board's
    /// clearance. The placer does not see tracks otherwise; these are
    /// lowered as pad keepouts on their sides (`add_kept_copper`).
    #[serde(skip)]
    pub kept_copper: Vec<KiCadKeptCopper>,
    /// References that may move even though a default rule would fix them.
    pub free: Vec<String>,
    /// Reference patterns of the front-side SMD footprints the placer may
    /// put on the back when the front is over its area target (also for a
    /// same-side region conflict or a single unplaced part). Empty (the
    /// default): the tool chooses among all free SMD parts but connectors
    /// and switches, on a board whose free parts are all on the front.
    /// Explicit sides (`front`, `back`) and held poses still apply.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allow_back: Vec<String>,
    /// Try one placement seed with the initial pose of a movable,
    /// signal-dense footprint estimated from the held interfaces.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub signal_anchor_seed: bool,
    /// Wall-clock time by which placement returns its best result (set by
    /// the layout from its budget; placement of a 404-part panel ran past
    /// 25 minutes).
    #[serde(skip)]
    pub deadline: Option<std::time::Instant>,
    /// Placement work each seed may do, in seconds of an idle machine (see
    /// `core::work_per_second`): set by the layout from its budget, so that
    /// a busy or a slower machine places the same way.
    #[serde(skip)]
    pub work_seconds: Option<f64>,
    /// Of the layout's placement budget, the work spent before this
    /// placement (an outline with `shrink`, sized by trial placements): `work_seconds` is
    /// what it left. Only said (the race over skeletons' summary).
    #[serde(skip)]
    pub work_seconds_taken: f64,
    /// For an outline the tool sizes (`"outline": {}` alone): the factor
    /// of the compact size tried first, in place of the designers'
    /// (`COMPACT_AREA_FACTOR`; `sized_outline.compact`). Set by the place
    /// check and the layout for their first attempt; a placement that
    /// leaves parts without a place at it does not search larger
    /// rectangles (the caller goes on at the designers' size).
    #[serde(skip)]
    pub compact_outline: Option<f64>,
    /// On the compact size the tool keeps every part on the front first
    /// (`side_assign::kept_on_front`); set for the attempt that follows
    /// where the board does not come out on one side: the sides are
    /// chosen as on any outline whose front is over the room's target.
    #[serde(skip)]
    pub compact_both_sides: bool,
    /// Placement constraints: a `constraints.json` path (relative to the
    /// source directory) or the constraints inline.
    pub constraints: Option<KiCadConstraintsSource>,
    /// Millimetres of wirelength one millimetre of a missed near or
    /// relative constraint costs.
    pub constraint_weight: f64,
    /// The largest copper clearance of the board's rules: bodies are never
    /// placed closer than this (pads may sit on a body's edge). Read from
    /// the project when not given: its classes' largest, and a custom
    /// rule's between the pads of every two nets on some layer (the rules
    /// report's `pad_clearance_mm`: OpenESC's 0.16 mm on the outer layers).
    pub copper_clearance_mm: Option<f64>,
    /// The board's copper-to-hole clearance: a non-plated hole keeps it
    /// from other parts' copper. Read from the project when not given.
    pub hole_clearance_mm: Option<f64>,
    /// The board's copper-to-edge clearance: pads of parts held at an edge
    /// keep it. Read from the project when not given.
    #[serde(default)]
    pub copper_edge_clearance_mm: Option<f64>,
    /// When nothing else fits, bodies may shrink to their fabrication
    /// outline and pads (courtyards overlap). Read from the project when
    /// not given: allowed unless KiCad's DRC treats a courtyard overlap as
    /// an error.
    pub tight_bodies: Option<bool>,
    /// Whether the project makes a hole inside another part's courtyard an
    /// error (`pth_inside_courtyard` or `npth_inside_courtyard`); `None`:
    /// read it from the project. Where it does not, a part's holes and pads
    /// on the other side keep only the copper clearance from that side's
    /// pads (leads through the board still keep off bodies).
    pub holes_in_courtyards_error: Option<bool>,
    /// Whether the project makes the board's silkscreen over a part an
    /// error (`silk_overlap` or `silk_over_copper`); `None`: read it from
    /// the project. Where it does not, the board's silkscreen marks are no
    /// obstacle at the placer's last level (KiCad's legality), only a
    /// preference at the others.
    pub silk_over_parts_error: Option<bool>,
    /// Decoupling capacitors (small capacitors between a supply rail and
    /// ground) are pulled to the supply pins of the ICs on their rail,
    /// unless a constraint already names them.
    pub auto_decoupling: bool,
    /// How close (body to pin) a decoupling capacitor below 4.7 uF is
    /// pulled to its IC's supply pin; `None` (the default): 1 mm with
    /// `decoupling_near`, else 2.5 mm. At 2.5 mm (first pins only) a third
    /// of the capacitors ended within 3 mm of their pin where designers put
    /// 60 % there (quick tier). Bulk capacitors (4.7 uF and more) 5 mm.
    pub decoupling_mm: Option<f64>,
    /// Decoupling at the pins (default off; docs/placer.md, "Decoupling at
    /// the pins"): each decoupling capacitor is pulled to the nearest of
    /// every supply pin of its rail on the ICs (an RP2350's ten +3V3 pins),
    /// not only to each IC's first pin on the rail, at 1 mm
    /// (`decoupling_mm`); and near relations follow their anchors in the
    /// legaliser (`follow_anchors`: a part near another is legalised right
    /// after it, from its annealed place moved as far as its anchor moved,
    /// and pays for the relation at each spot). The trial's rp2350-dual-usb
    /// went from 14 % of its capacitors within 3 mm of a pin to 50 %; on the
    /// eleven dense boards the capacitors' median fell on nine and rose on
    /// the two OpenESC boards, KiCad's unconnected within the noise (summed
    /// medians 974 to 987), so by the agreed rule it is a switch.
    pub decoupling_near: bool,
    /// On a board of several pieces (two boards side by side), the parts
    /// a net joins to fixed parts on one piece stay on that piece. On:
    /// zpn_devboard passes (its parts had spread over an empty breakaway,
    /// 129 open after the first route); nothing changes on the quick tier.
    pub keep_on_pieces: bool,
    /// On a board divided into breakaway modules (slots and rows of holes
    /// whose tabs pass a few tracks, protoesp; or separate outline loops,
    /// the Modular Hub), each movable part stays in the module the netlist
    /// assigns it (a partition seeded by the parts that stay where they
    /// are, each module's parts within its area, the fewest tracks over
    /// the tabs): docs/placer.md, "Modules of one board". No change on a
    /// board without modules.
    pub keep_in_modules: bool,
    /// Panel-aware placement (on since 2026-10-26; false turns it off):
    /// where the board holds
    /// copies of one circuit (the same footprints, nets that map one to
    /// one; told apart by net islands, numbered or repeated references),
    /// the first copy is placed with the ordinary placer inside its region
    /// (from the copies' fixed parts, the outline's pieces, or slices of
    /// the board), the placement is replicated to every copy by the
    /// transform its fixed parts give (a translation and a quarter turn),
    /// and the replicated parts that are not legal where they land and
    /// the parts in no copy are placed after it. `board-placer.json` and
    /// the verdict report the copies (`panel_copies`; docs/placer.md,
    /// "Panel copies"). Boards without copies place as with
    /// it off.
    pub panel_copies: bool,
    /// Sub-boards of a panel of different boards (on by default; false
    /// turns it off): where the outline falls into pieces once its tabs
    /// are taken out and nets of one name lie on several of them (the
    /// OpenESC 4in1 panel), each part whose sub-board is known (a fixed
    /// part's place, the reference board's, nets no evidence splits)
    /// stays in its sub-board's region, the same-named nets pull each
    /// sub-board's pins only, and no part sits on a tab. Panels of copies
    /// (`panel_copies`) are placed as such. `board-placer.json` and the
    /// verdict report the sub-boards (`sub_boards`; docs/placer.md,
    /// "Sub-boards in a panel").
    pub sub_boards: bool,
    /// The reference board (the layout's `--reference`): where its
    /// footprints lie says which sub-board each part belongs to. Set by
    /// the layout, not read from the configuration.
    #[serde(skip)]
    pub sub_board_reference: Option<PathBuf>,
    /// The project's `solder_mask_to_copper_clearance`: covered copper
    /// keeps it from a mask opening. Read from the project when not given.
    pub solder_mask_to_copper_mm: Option<f64>,
    /// The board's own texts (header pin names, a title) and silkscreen
    /// graphics (a logo, a frame around a group) stay where the input put
    /// them: each is a placement obstacle on its side with a keepout's
    /// semantics (texts on F.SilkS, B.SilkS, F.Cu and B.Cu by their box
    /// from font size, thickness and justification; graphics on the
    /// silkscreen by their strokes, in clusters, leaving out a cluster that
    /// spans most of the board; a part meets a silkscreen mark without its
    /// routing halo; a mark on a movable part at its input position
    /// belongs to that part and is none: `attached_marks` in
    /// `board-placer.json`), and a part that finds no room off them at a level
    /// lies on them (`parts_on_marks` in `board-placer.json`); the layout
    /// routes around copper texts instead of moving them afterwards, and
    /// the polish moves only the parts' reference and value labels.
    /// Movable parts whose
    /// silkscreen or pads lie on a mark are reported (`labels.overlaps` in
    /// `board-layout.json`, the verdict's next_actions); fixed parts on a
    /// mark get a warning. On; off: the behaviour before 2026-10-21 (the
    /// marks are no obstacles, the polish moves them off the parts).
    pub keep_board_marks: bool,
    /// The board's marks that belong to a movable part, taken from the
    /// input (`attach_marks`: the mark's place among the board's marks,
    /// the part); set by the layout for the lowerings of the placed board,
    /// where the parts no longer lie where the input had them.
    #[serde(skip)]
    pub attached_marks: Option<Vec<(usize, usize)>>,
    /// A race over skeletons (on since 2026-11-05 where a seed's placement
    /// work reaches `min_work_seconds`; `null` turns it off; docs/placer.md,
    /// "A race over skeletons" and "The skeleton's budget"): each seed
    /// places the skeleton
    /// first, every part but the free passives (two-pad resistors,
    /// capacitors, inductors, ferrites and fuses by reference or
    /// footprint, and resistor or capacitor arrays; `skeleton_passive`),
    /// the passives absent and each skeleton part's body grown by the area
    /// of the passives it owns (`room` times their tight bodies, else
    /// their bodies, with the least spacing), the two nets of a two-pin
    /// passive one net where both have at most `join_pins` pins and no
    /// pour carries either, from the first level at which the whole board
    /// fits by area; then holds the skeleton and places the passives
    /// around it, from the skeleton's relaxation level on but no looser
    /// than the first level without the small parts' halos (2,
    /// `PASSIVES_FIRST_LEVEL`; "The passives' first level").
    /// A region the lowering gives an outline's piece keeps no passive in
    /// the skeleton. The skeleton
    /// takes at most `work_share` of the seed's work, the passives the
    /// rest; where the skeleton or the passives leave parts without a
    /// legal place the seed is placed plain with its full work, charged on
    /// top. Its global placements stop where their overflow stalls and
    /// never turn a part longer than the board. `plain_share` of the seeds
    /// place plain (0: none). The race ranks the seeds' placements as it
    /// ranks any. Below `min_work_seconds` of placement work (the short
    /// tier's 200 s) every seed places plain, as with the switch off: with
    /// half of 200 s OpenFC's skeleton skips to the tight levels on a
    /// quarter of its seeds and the race keeps those. Not on panels of
    /// copies or sub-boards. Defaults: `room` 1, `work_share` 0.5,
    /// `join_pins` 8, `plain_share` 0, `min_work_seconds` 500.
    #[serde(default = "default_skeleton_race")]
    pub skeleton_race: Option<KiCadSkeletonRace>,
    /// Differential pairs' series parts as rows of two (unset, in a layout:
    /// the pairs the tool recognises, the ones the router couples by
    /// default, and every pair KiCad's name rule pairs where the router's
    /// `diff_pairs` is on; true: every such pair; false: none;
    /// docs/placer.md, "Pair chains", "Pair rows"): two free parts
    /// of one footprint with two pads each on the two lines of a pair
    /// between two stages of its chain (`TX_P` and `TX_N` and the nets
    /// behind the parts: a pair's AC-coupling capacitors or series
    /// resistors) and that no constraint
    /// names, are placed as a `row` of two, side by side across their pads,
    /// so that the pair's pads at them lie side by side and the router can
    /// couple the pair through them (router.md, "Pair points and links").
    /// The pitch is the pair's track width plus gap (its rules' or net
    /// class's), at least the courtyards' width and the pads' clearance;
    /// the row turns so that each side faces its own nets' far pins (the
    /// pair's source and destination), any quarter turn where they tell no
    /// direction. `constraints[]` reports each as `pair_row` with its pitch
    /// and how it faces (`detail`). Boards without such parts place as with
    /// it off.
    #[serde(default)]
    pub pair_rows: Option<bool>,
    /// The router's configuration the escape demand's measurements and
    /// the pad exits lower with (set by the layout and the place check).
    #[serde(skip)]
    pub measure_router: Option<KiCadBoardRouterConfig>,
    /// Room around grid arrays (on): around each grid array whose inner
    /// balls the router's fan-out serves with dog-bones in the diagonal
    /// gaps (`bga_fanout`; a BGA at 0.8 mm or coarser whose class via is
    /// too large for a gap: Glasgow's U30; none where the inner balls leave
    /// by vias in their pads or every ball on the surface), other
    /// parts keep off a band on the array's side for the outer rings'
    /// surface escapes (the rings that leave on the surface, a track and
    /// a clearance each, then the class via and its clearances), and off
    /// the far side under the array and a band beyond it for the via
    /// ring (a track and a clearance per ring deeper than the surface
    /// rings), where only the array's own decoupling capacitors may sit,
    /// outside the fan-out's via sites. Fixed parts stay where they are
    /// (reported). Nothing changes on a board without a grid array
    /// (docs/placer.md, "Room around grid arrays").
    pub bga_room: bool,
    /// Length maxima (on): for each net with a `length` rule and a
    /// maximum (the project's `.kicad_dru`, as the router reads it), every
    /// two of its pins on different parts are kept within 0.8 times the
    /// maximum, octilinearly, by a penalty in the global placement, the
    /// anneal, the legaliser and the refinement, and beyond the maximum
    /// by a penalty steep enough that no wirelength pays for it (the
    /// router cannot make a net shorter than its pads lie apart). Nothing
    /// changes on a board without such a rule.
    pub length_maxima: bool,
    /// Length minima (off; measured on the firestarter and oro's link,
    /// docs/placer.md, "Length minima"): for each net with a `length` rule and a
    /// minimum whose pins lie on two parts (the project's `.kicad_dru`, as
    /// the router reads it), the two parts' pins are kept at least half
    /// the minimum apart, octilinearly, by a penalty in the global
    /// placement, the anneal, the legaliser and the refinement: closer,
    /// the route and the meanders on its straight tracks cannot make up
    /// the minimum. Reported per net in board-placer.json's
    /// `length_rules`. Nothing changes on a board without such a rule.
    pub length_minima: bool,
    /// The router's rules the two above read (via-in-pad admissions, net
    /// classes and via sizes; the length rules), set by the layout where
    /// either applies.
    #[serde(skip)]
    pub router_rules: Option<std::sync::Arc<KiCadBoardRouterConfig>>,
    /// The differential pairs' track widths and gaps by positive net, for
    /// the pair rows' pitch (`pair_rows`; set by the layout and the place
    /// check from the router's rules where the switch is on).
    #[serde(skip)]
    pub pair_geometry: std::collections::BTreeMap<String, PairGeometry>,
    /// The rows already placed, if the layout is reading back its own board.
    #[serde(skip)]
    pub placed_pair_rows: Option<Vec<super::PairRow>>,
    /// With `pair_rows` unset: the rows of the pairs the tool recognises
    /// (`pcb_kicad_route::pair_recognition`) only. Set by the layout and
    /// the place check where the router couples the recognised pairs after
    /// the route (its default).
    #[serde(skip)]
    pub pair_rows_recognised: bool,
    /// Pads without a way out (off; docs/placer.md "Pads without a way out"):
    /// after each seed's placement, every pad is tested for a way out as the
    /// router sees the board (a legal lattice path from its nodes on the
    /// statics at the class width, the placement lowered as the layout routes
    /// it); a part with a pad another part, a keepout or the board edge
    /// closes is moved or turned (it or the parts that close the pad, within
    /// `reach_mm`, the cheapest of `candidates` poses in wirelength that
    /// leaves fewer pads closed around it), and the pads left closed are
    /// reported (`pad_exits` in board-placer.json, the verdict's next
    /// actions). Needs the router's configuration (the layout and the place
    /// check give it).
    /// `PCB_PLACER_PAD_EXITS=1` turns it on with the defaults
    /// (`reach_mm` 1, `candidates` 16), `0` off.
    #[serde(default)]
    pub pad_exits: Option<KiCadPadExits>,
    /// The tuning of the placer's machinery: not for an agent's everyday
    /// use (docs/architecture.md, "Settings").
    pub tuning: KiCadPlacerTuning,
}

/// A piece of kept copper as the placer keeps pads off it
/// (`KiCadBoardPlacerConfig::kept_copper`).
#[derive(Clone, Debug)]
pub struct KiCadKeptCopper {
    /// The outline pads stay out of, board coordinates, mm.
    pub outline: Vec<[f64; 2]>,
    /// The front's copper, the back's, or both (a via).
    pub side: KiCadKeptCopperSide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KiCadKeptCopperSide {
    Front,
    Back,
    Both,
}

/// The placer settings' `tuning` group: settings of the placer's machinery
/// an agent does not need (docs/architecture.md, "Settings"). The KiCad
/// placer's own: the halos and the relaxation's start, the race's seeds,
/// the lowering's switches and the placement costs it adds.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct KiCadPlacerTuning {
    /// Minimum gap between two courtyards on colliding sides.
    pub spacing_mm: f64,
    /// Footprint origins are snapped to multiples of this.
    pub grid_mm: f64,
    /// After normal placement, explicit pad-to-pad near constraints may
    /// move a seated source part off the grid while preserving legality.
    pub refine_pad_near: bool,
    /// Movable parts keep the angle the board gives them; otherwise each
    /// may take any quarter turn of it (and square angles too when it
    /// stands at an odd one).
    pub keep_rotation: bool,
    /// Through-hole parts with at least four pins (connectors, headers)
    /// whose body comes within this distance of the outline stay where the
    /// designer put them: at the edge, where they are reachable.
    #[serde(default = "default_edge_keep_mm")]
    pub edge_keep_mm: f64,
    /// Share of the whitespace taken by filler charge: 1 packs the parts as
    /// tightly as halos allow, 0 spreads them over the whole board. 0 by
    /// default: the spare room then lies between the parts, where routing
    /// needs it (routed in route mode, Sisu's placement left 11 open in
    /// KiCad at 0 and 20 at 0.6; OpenESC mini 62-70 against 80-86 over two
    /// seeds; wirelength within 3 %).
    pub whitespace_fill: f64,
    /// Every footprint keeps a halo of `pins / pins_per_halo_track` tracks
    /// (at `track_pitch_mm`, capped at `maximum_halo_mm`) free around its
    /// courtyard so its pins can escape.
    pub track_pitch_mm: f64,
    /// Pins per track of halo (see `track_pitch_mm`); 0 gives no part a
    /// pin-count halo.
    pub pins_per_halo_track: f64,
    /// Factor on the routing halos the pin counts ask for (not on
    /// `halo_overrides_mm`): less room for escapes, shorter wires.
    pub halo_scale: f64,
    /// The largest pin-count halo, in mm, before `halo_scale`.
    pub maximum_halo_mm: f64,
    /// Per-reference halos replacing the pin-count rule (routing feedback).
    pub halo_overrides_mm: BTreeMap<String, f64>,
    /// Share of the free board that bodies, halos and spacing may claim.
    pub maximum_utilization: f64,
    /// Distance movable courtyards keep from the board edge (at least the
    /// copper-to-edge clearance, since pads may reach the courtyard).
    pub edge_margin_mm: f64,
    /// The global placement's seed for the first of the
    /// `placement_seeds`; seed k of the race uses this plus k.
    pub seed: u64,
    /// Where the project lets courtyards overlap, a part may reach over
    /// other parts' pads on its side at the last placement levels, keeping
    /// only copper apart (as katia's designer put connectors partly over
    /// hot-swap socket pads). Off by default: such pads may carry a body.
    pub overlap_far_side_pads: bool,
    /// On a panel of copies joined by tabs (one outline piece), each
    /// copy's movable parts stay in its copy's region (see
    /// `keep_copies_apart`): the copies are told apart by their nets. On:
    /// boards whose nets form one group do not change.
    pub keep_copies: bool,
    /// A footprint without a courtyard whose pads stand in rows of pins
    /// (three or more at most 2.6 mm apart, holding three quarters of its
    /// pads, or one of them four pads long where the footprint draws a
    /// part no smaller than its pads' box: a QFP, an SOIC, a header, a
    /// card socket, a shielded connector) blocks with the whole box of its
    /// pads, as a body there would; other courtyard-less footprints (a
    /// key switch, a hot-swap socket) block with their pads alone. On:
    /// hackrf's header and SOIC sat inside a turned LQFP-144's pad ring,
    /// homebrew_486's second ISA slot between the first's rows, eis's
    /// mounting hole and resistors inside its microSD socket.
    pub solid_pin_rows: bool,
    /// A footprint's solder-mask openings on its own side (graphics on
    /// F.Mask or B.Mask) keep other footprints' pads and bodies off also
    /// where the footprint blocks with its courtyard's shape rather than
    /// its whole body (the body's box holds them; a courtyard-less part
    /// blocks with them already): SNSP-CPU-01's J2 (a 12 x 5 courtyard
    /// around four pins, a 22 x 32 mm F.Mask polygon beside it) held T1
    /// and C61, and KiCad reported solder_mask_bridge for each of their
    /// pads. They keep the bodies' spacing (at least the copper clearance)
    /// or KiCad's mask margin where that is larger (`mask_opening_growth`).
    /// On.
    pub mask_openings: bool,
    /// Placements tried with different seeds (in parallel); the best is
    /// kept: fewest illegal parts, least missed constraints, least wire.
    pub placement_seeds: usize,
    /// The placement's orientation search starts from a canonical pose
    /// (`core::orient`): every movable part that may turn at the first of
    /// its angle options (in a fixed order), so that the placement is the
    /// same whether the board holds 0 degrees (an import from a schematic)
    /// or the designer's angles (a stack). On; off: the parts start at
    /// the angles the board holds.
    pub orientation_search: bool,
    /// Escape demand in placement (on; `null` turns it off): where each
    /// part's nets leave its body, and the channels between parts that
    /// must carry them, shape the global placement's density, the rotation
    /// choice, the legaliser and the refinement; in a layout the
    /// refinement corrects the estimate by the global route's overflow
    /// attribution (docs/placer.md, "Escape demand").
    #[serde(default = "default_escape_demand")]
    pub escape_demand: Option<KiCadEscapeDemand>,
    /// Ratsnest crossings as a placement cost (on since 2026-10-24; `null`
    /// turns it off): per net the minimum spanning tree
    /// of its pins, and the pairs of tree lines of different nets that
    /// cross. The legaliser and the refinement pay `weight` mm of
    /// wirelength per crossing the moved part's nets make, and the
    /// layout's race ranks the seeds' placements by their crossings beside
    /// the congestion score. Keys `weight`, `legalise`, `refine`,
    /// `rank_seeds`, `anneal`, `per_layer` (defaults 3 mm, on, on, on, on
    /// since 2026-10-28, off; docs/placer.md, "Ratsnest crossings").
    #[serde(default = "default_ratsnest_crossings")]
    pub ratsnest_crossings: Option<KiCadRatsnestCrossings>,
    /// Bus-group moves (off by default; `{}` for the defaults): banks of
    /// parts of one footprint that share a bus (`min_shared` nets of up
    /// to `bus_net_pins` pins between two, at most `max_bank` parts), and
    /// each other part with its passives (up to `passive_pins` pins and
    /// `passive_area_mm2`: those a relation binds to it, a decoupling
    /// capacitor, and those sharing a net within `reach_mm`), move as
    /// units. After the global placement each bank takes the order and
    /// arrangement (in place, side by side along x or y) that lowers its
    /// nets' wirelength plus crossings (`arrange`); the anneal shifts,
    /// turns, swaps and reorders groups each stage (`anneal`,
    /// `anneal_moves` tries per group, a bank's members moving only with
    /// it: `rigid_banks`), and the refinement does so legally, each unit
    /// placed whole (`refine`), all judged by wirelength plus their nets'
    /// crossings. Defaults: `min_shared` 4, `bus_net_pins` 24,
    /// `passive_pins` 4, `passive_area_mm2` 16, `reach_mm` 3, `arrange`,
    /// `anneal`, `rigid_banks` and `refine` true, `anneal_moves` 2,
    /// `max_bank` 16 (docs/placer.md, "Bus-group moves").
    #[serde(default)]
    pub bus_groups: Option<KiCadBusGroups>,
    /// The far side under a via in a BGA's pad stays free (on): where the
    /// router's via-in-pad rule admits a footprint (the designer's vias in
    /// its pads, or the router's `via_in_pad`), each enclosed pad's via
    /// goes through the board, and other parts on the other side keep off
    /// it as off a through-hole pin, with the clearances a via needs
    /// (docs/placer.md, "The far side of a via in a BGA's pad").
    /// Nothing changes on a board without such a footprint.
    pub via_in_pad_far_side: bool,
}

impl Default for KiCadPlacerTuning {
    fn default() -> Self {
        Self {
            spacing_mm: 0.5,
            grid_mm: 0.635,
            refine_pad_near: false,
            keep_rotation: false,
            edge_keep_mm: default_edge_keep_mm(),
            whitespace_fill: 0.0,
            track_pitch_mm: 0.65,
            pins_per_halo_track: 8.0,
            maximum_halo_mm: 4.0,
            halo_scale: 1.0,
            halo_overrides_mm: BTreeMap::new(),
            maximum_utilization: 0.6,
            edge_margin_mm: 0.5,
            seed: 1,
            overlap_far_side_pads: false,
            keep_copies: true,
            solid_pin_rows: true,
            mask_openings: true,
            placement_seeds: 3,
            orientation_search: true,
            escape_demand: default_escape_demand(),
            ratsnest_crossings: default_ratsnest_crossings(),
            bus_groups: None,
            via_in_pad_far_side: true,
        }
    }
}

pcb_kicad_route::settings_with_moved_keys!(
    KiCadBoardPlacerConfig,
    "placer",
    KiCadPlacerTuning,
    &[]
);

/// A differential pair's track width and gap where its coupled run is (the
/// custom rules' or the net class's, as the router takes them) and the
/// larger clearance of its two nets, millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PairGeometry {
    pub width: f64,
    pub gap: f64,
    pub clearance: f64,
}

impl KiCadBoardPlacerConfig {
    /// The decoupling capacitors' tolerance (`decoupling_mm`): 1 mm with
    /// `decoupling_near`, 2.5 mm without, unless set.
    pub fn decoupling_tolerance(&self) -> f64 {
        self.decoupling_mm
            .unwrap_or(if self.decoupling_near { 1.0 } else { 2.5 })
    }

    /// Whether the series parts of a pair's two lines are placed as rows
    /// (`pair_rows`), every chain's: the setting; unset, off here (the
    /// layout and the place check resolve it with the router's pairs,
    /// `pair_rows_with`, and ask for the recognised pairs' rows with
    /// `pair_rows_recognised`).
    pub fn pair_rows_on(&self) -> bool {
        self.pair_rows.unwrap_or(false)
    }

    /// `pair_rows` for a layout whose router plans the pairs or not
    /// (`pairs_planned`: its `diff_pairs`): the setting where it is given,
    /// else with the pairs. A row is there for the router's coupling: with
    /// requested pairs it took eis from 4, 0 and 0 of 12 pairs coupled to
    /// 10, 6 and 5 (docs/experiments/pair-placement.md). Where the router
    /// leaves the pairs to its default the layout rows the recognised
    /// pairs' parts instead (`pair_rows_recognised`,
    /// docs/experiments/pair-rows.md).
    pub fn pair_rows_with(&self, pairs_planned: bool) -> bool {
        self.pair_rows.unwrap_or(pairs_planned)
    }
}

impl KiCadBoardPlacerConfig {}

impl Default for KiCadBoardPlacerConfig {
    fn default() -> Self {
        Self {
            fixed: Vec::new(),
            fixed_patterns: Vec::new(),
            kept_poses: Vec::new(),
            kept_copper: Vec::new(),
            free: Vec::new(),
            allow_back: Vec::new(),
            signal_anchor_seed: false,
            deadline: None,
            work_seconds: None,
            work_seconds_taken: 0.0,
            compact_outline: None,
            compact_both_sides: false,
            constraints: None,
            constraint_weight: 50.0,
            copper_clearance_mm: None,
            hole_clearance_mm: None,
            copper_edge_clearance_mm: None,
            tight_bodies: None,
            holes_in_courtyards_error: None,
            silk_over_parts_error: None,
            auto_decoupling: true,
            decoupling_mm: None,
            decoupling_near: false,
            keep_on_pieces: true,
            keep_in_modules: true,
            panel_copies: true,
            sub_boards: true,
            sub_board_reference: None,
            solder_mask_to_copper_mm: None,
            keep_board_marks: true,
            attached_marks: None,
            skeleton_race: default_skeleton_race(),
            pair_rows: None,
            measure_router: None,
            bga_room: true,
            length_maxima: true,
            length_minima: false,
            router_rules: None,
            pair_geometry: Default::default(),
            placed_pair_rows: None,
            pair_rows_recognised: false,
            pad_exits: None,
            tuning: KiCadPlacerTuning::default(),
        }
    }
}

fn default_edge_keep_mm() -> f64 {
    3.0
}

fn default_escape_demand() -> Option<KiCadEscapeDemand> {
    Some(KiCadEscapeDemand::default())
}

/// `KiCadBoardPlacerConfig::escape_demand`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct KiCadEscapeDemand {
    /// Millimetres of wirelength one track of channel overflow costs in the
    /// legaliser and the refinement.
    pub weight: f64,
    /// Factor on the global placement's inflation of a part's charge on a
    /// side (its demand there times the track pitch over the layers).
    pub inflate: f64,
    /// The rotation choice ranks the angles within this share of the
    /// shortest wirelength by how free their dense sides face.
    pub turn_tolerance: f64,
    /// The refinement corrects the estimate by the global route's overflow
    /// attribution per part (`pcb_global::Incremental`).
    pub measured: bool,
    /// Kept refinement moves between two measurements.
    pub measure_every: usize,
    /// The share of a boundary's capacity above which its usage counts in
    /// the measured attribution.
    pub threshold: f64,
    /// A guard (0.6 by default; `null` turns it off): where at least this
    /// share of the board's footprints is fixed, escape demand is not
    /// applied (the placement is the one without it). The movable parts of
    /// such boards are mostly passives among fixed parts, whose nets leave
    /// towards the fixed parts they belong to (docs/placer.md, "Escape demand").
    pub fixed_share: Option<f64>,
}

impl Default for KiCadEscapeDemand {
    fn default() -> Self {
        Self {
            weight: 2.0,
            inflate: 1.0,
            turn_tolerance: 0.05,
            measured: true,
            measure_every: 20,
            threshold: 0.5,
            fixed_share: Some(0.6),
        }
    }
}

fn default_skeleton_race() -> Option<KiCadSkeletonRace> {
    Some(KiCadSkeletonRace::default())
}

fn default_ratsnest_crossings() -> Option<KiCadRatsnestCrossings> {
    Some(KiCadRatsnestCrossings::default())
}

/// `KiCadBoardPlacerConfig::ratsnest_crossings`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct KiCadRatsnestCrossings {
    /// Millimetres of wirelength one crossing costs in the legaliser and
    /// the refinement (calibrated on the placement ablation's data: 2 to
    /// 3 mm order the variants and our placements best).
    pub weight: f64,
    /// The legaliser pays for the crossings a spot adds.
    pub legalise: bool,
    /// The refinement pays for them.
    pub refine: bool,
    /// The layout's race ranks the seeds' placements by the sum of their
    /// ranks by the congestion score and by the crossings.
    pub rank_seeds: bool,
    /// The anneal pays for them too (the nets of up to 16 pins, until the
    /// term's work reaches half the anneal's own), and half its swaps
    /// trade a part with one like it (the same footprint, or both with
    /// many pins): where the order of parts along a bus is decided. On
    /// by default since 2026-10-28 (the placer-default rule: -10.8 %
    /// weighted over five seed pairs on the dense boards, p 0.002; the
    /// short tier's one lost pass, framework_mobo_lefthalf at the tier's
    /// seed, checked at the five seeds: 4 strict passes on, 3 off;
    /// docs/placer.md).
    pub anneal: bool,
    /// A guard (off by default): the weight scales by two over the
    /// routing layers (unchanged on two layers, two thirds on three, half
    /// on four): with more layers a crossing costs a via and a layer
    /// change rather than a detour (docs/placer.md, "Ratsnest crossings").
    pub per_layer: bool,
}

impl Default for KiCadRatsnestCrossings {
    fn default() -> Self {
        Self {
            weight: 3.0,
            legalise: true,
            refine: true,
            rank_seeds: true,
            anneal: true,
            per_layer: false,
        }
    }
}

/// `KiCadBoardPlacerConfig::bus_groups`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct KiCadBusGroups {
    /// Two parts of one footprint form a bank when they share this many
    /// bus nets.
    pub min_shared: usize,
    /// Nets of up to this many pins are bus nets.
    pub bus_net_pins: usize,
    /// Passives: at most this many pins and this body area.
    pub passive_pins: usize,
    pub passive_area_mm2: f64,
    /// A passive goes with a part whose body lies within this gap.
    pub reach_mm: f64,
    /// After the global placement, each bank takes the order and
    /// arrangement that lowers its nets' wirelength plus crossings.
    pub arrange: bool,
    /// Group moves in the anneal and the refinement.
    pub anneal: bool,
    pub refine: bool,
    /// In the anneal a bank's members move only with their bank.
    pub rigid_banks: bool,
    /// The anneal's group moves per group a stage.
    pub anneal_moves: f64,
    /// Larger banks are not banks.
    pub max_bank: usize,
}

impl Default for KiCadBusGroups {
    fn default() -> Self {
        let settings = core::groups::Settings::default();
        Self {
            min_shared: settings.min_shared,
            bus_net_pins: settings.bus_net_pins,
            passive_pins: settings.passive_pins,
            passive_area_mm2: settings.passive_area,
            reach_mm: settings.reach,
            arrange: settings.arrange,
            anneal: settings.anneal,
            refine: settings.refine,
            rigid_banks: settings.rigid_banks,
            anneal_moves: settings.anneal_moves,
            max_bank: settings.max_bank,
        }
    }
}

impl KiCadBusGroups {
    pub fn settings(&self) -> core::groups::Settings {
        core::groups::Settings {
            min_shared: self.min_shared,
            bus_net_pins: self.bus_net_pins,
            passive_pins: self.passive_pins,
            passive_area: self.passive_area_mm2,
            reach: self.reach_mm,
            arrange: self.arrange,
            anneal: self.anneal,
            refine: self.refine,
            rigid_banks: self.rigid_banks,
            anneal_moves: self.anneal_moves,
            max_bank: self.max_bank,
        }
    }
}

/// The nets whose spanning trees count for the crossings (escape demand's:
/// two pins or more, not carried by a pour).
pub fn crossing_nets(lowered: &LoweredPlacement) -> Vec<bool> {
    let mut pins = vec![0usize; lowered.problem.net_weights.len()];
    for component in &lowered.problem.components {
        for pin in &component.pins {
            pins[pin.net] += 1;
        }
    }
    pins.iter()
        .zip(&lowered.poured)
        .map(|(pins, poured)| *pins >= 2 && !poured)
        .collect()
}

/// The lowering's escape fact (`core::escape::Escape`): the track pitch,
/// the routable layers, and the nets whose escapes count (two pins or
/// more, not carried by a pour).
pub(super) fn escape_fact(
    config: &KiCadEscapeDemand,
    pitch: f64,
    lowered: &LoweredPlacement,
    measured: Option<std::sync::Arc<core::escape::MeasuredFactory>>,
    exit_rules: Option<(f64, f64)>,
) -> core::escape::Escape {
    let mut pins = vec![0usize; lowered.problem.net_weights.len()];
    for component in &lowered.problem.components {
        for pin in &component.pins {
            pins[pin.net] += 1;
        }
    }
    core::escape::Escape {
        pitch,
        layers: lowered.routing_layers.max(1.0),
        counted: pins
            .iter()
            .zip(&lowered.poured)
            .map(|(pins, poured)| *pins >= 2 && !poured)
            .collect(),
        weight: config.weight,
        inflate: config.inflate,
        turn_tolerance: config.turn_tolerance,
        measured,
        measure_every: config.measure_every,
        // The walled pads, by the rules the board routes with (a track and
        // a via with their clearances); without them (a placement with no
        // router configuration) none.
        walled: match exit_rules {
            Some((between, via_room)) => lowered
                .problem
                .components
                .iter()
                .map(|component| core::escape::walled_pins(component, between, via_room))
                .collect(),
            None => Vec::new(),
        },
    }
}

/// The placement's share of a layout's budget: 40 % of `total_seconds`
/// (the race after it leaves the final route `RACE_MIN_FINAL_SHARE` at
/// least).
pub const PLACEMENT_SHARE: f64 = 0.4;
