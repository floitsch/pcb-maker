// Copyright (C) 2026 Toit contributors.

//! The router's configuration: what a router config file holds and what
//! the layout sets per attempt.

use super::*;

type ScoreNativeCandidate =
    dyn Fn(&serde_json::Value, &Path, Option<std::time::Instant>) -> (usize, usize) + Send + Sync;

/// Score a fully checked rung against the caller's DRC scope and reference.
#[derive(Clone)]
pub struct KiCadNativeCandidateRanker(pub std::sync::Arc<ScoreNativeCandidate>);

impl std::fmt::Debug for KiCadNativeCandidateRanker {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str("KiCadNativeCandidateRanker")
    }
}

/// What the routed board has when the pass after the route routes it
/// again with its recognised pairs coupled (`pair_pass`).
#[derive(Clone, Debug, Default)]
pub struct KiCadPairTarget {
    /// KiCad's unconnected items on the routed board.
    pub open: usize,
    /// KiCad's errors on it, by type.
    pub errors: std::collections::BTreeMap<String, usize>,
    /// What a probed ladder that ended because the pairs did not lead its
    /// probes spent, and why (`Ladder::pairs_lost`): it has no board, and
    /// the pass books its work.
    pub lost: std::sync::Arc<std::sync::Mutex<Option<KiCadPairsLost>>>,
}

/// A ladder of the pass that ended at its probes (`KiCadPairTarget::lost`).
#[derive(Clone, Debug, PartialEq)]
pub struct KiCadPairsLost {
    /// The ladder's work, in seconds.
    pub work_seconds: f64,
    pub why: String,
}

/// The router settings: the keys an agent sets at the top level, the
/// tuning of the machinery in `tuning` (docs/architecture.md, "Settings").
/// A top-level key that moved into `tuning` is refused with where it lives
/// now (`ROUTER_RENAMED`, `settings_with_moved_keys!`).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct KiCadBoardRouterConfig {
    /// Wall-clock seconds from the start of the command by which it
    /// returns the best board it has: no attempt starts after it and a
    /// running one stops (an agent waits for the answer). Off by default:
    /// the budgets count work, so a busy machine routes the same way.
    #[serde(default)]
    pub deadline_seconds: Option<f64>,
    /// `deadline_seconds` as a time, set when routing starts (or by a
    /// caller, such as the layout, with a deadline of its own).
    #[serde(skip)]
    pub deadline: Option<std::time::Instant>,
    /// Resolved per-connection geometry, keyed by normalized net name.
    #[serde(default)]
    pub connection_rules: BTreeMap<String, KiCadConnectionRoutingRules>,
    /// Geometry for connections without an explicit entry.
    #[serde(default)]
    pub default_rules: Option<KiCadConnectionRoutingRules>,
    /// Resolved pad clearance floors from footprint reference rules.
    #[serde(skip)]
    pub footprint_pad_clearance: BTreeMap<String, f64>,
    /// Authored plane nets proved closed on the existing input by KiCad.
    #[serde(skip)]
    pub native_closed_planes: BTreeSet<String>,
    /// Optional in-process candidate scorer. Returns hard errors and any
    /// additional native checks performed to establish the reference.
    #[serde(skip)]
    pub native_candidate_ranker: Option<KiCadNativeCandidateRanker>,
    /// Winning literal footprint rules for routed tracks and vias at fixed pads.
    #[serde(skip)]
    pub fixed_pad_route_clearance: BTreeMap<String, f64>,
    /// The config file supplies clearances the current KiCad DRC cannot
    /// prove for retained copper.
    #[serde(skip)]
    pub route_reuse_clearance_unverified: bool,
    /// Keep named input layers exactly when the reuse baseline has already
    /// passed KiCad loading. The enabled layer table can omit valid
    /// auxiliary layers used by footprint artwork.
    #[serde(skip)]
    pub route_reuse_preserve_input_layers: bool,
    /// Collect a verified native fill while checking the closed reuse rung.
    #[serde(skip)]
    pub route_reuse_capture_refill: bool,
    /// Copper-to-edge clearance from the board outline.
    #[serde(default)]
    pub edge_clearance_mm: f64,
    /// Clearance between copper and a hole.
    #[serde(default = "default_hole_clearance")]
    pub hole_clearance_mm: f64,
    /// Clearance between two holes.
    #[serde(default = "default_hole_clearance")]
    pub hole_to_hole_clearance_mm: f64,
    /// Router `max_iterations`: negotiation iterations at most (default 80).
    #[serde(default)]
    pub maximum_iterations: Option<usize>,
    /// On a board with no copper pours: with two copper layers ground is
    /// poured on both; with four or more it becomes a plane on the first
    /// inner layer and the supply with the most pads one on the last, and
    /// further supplies of eight pads or more whose pads lie apart get a
    /// region of that layer. A supply is a net with a rail's name or a
    /// power-input pin (default true; ignored when `add_pours` is
    /// given).
    #[serde(default)]
    pub automatic_planes: Option<bool>,
    /// Keep other nets' tracks off inner-layer planes entirely.
    #[serde(default)]
    pub exclusive_planes: Option<bool>,
    /// Cost factor of a track cutting a plane, and of a via through a
    /// pour on an outer layer (default 3; a via through an inner plane
    /// pays nothing for it).
    #[serde(default)]
    pub plane_cut_cost: Option<f64>,
    /// Narrowest track the board allows (neck-downs out of small pads).
    #[serde(default)]
    pub neck_width_mm: Option<f64>,
    /// The board setup's minimum connection width (`rules.min_connection`)
    /// as a floor on every track width the router chooses: class widths,
    /// the narrow-signal width, neck-downs, stubs and spokes. Set from the
    /// project when KiCad's connection_width check reports at error or
    /// warning severity (error only with `PCB_MIN_CONNECTION_FLOOR=errors`;
    /// `project_rules::connection_width_floor`, `apply_width_floor`);
    /// `None`: no floor.
    #[serde(default)]
    pub min_connection_mm: Option<f64>,
    /// The project's severity of connection_width findings (`error`,
    /// `warning`, `ignore`), for the rules summary.
    #[serde(default)]
    pub connection_width_severity: Option<String>,
    /// Differential pairs (docs/router.md, "Differential pairs"): nets
    /// KiCad pairs by name (`_P`/`_N`, `+`/`-`, `P`/`N`) route coupled at
    /// the pair's width and gap: each link between the pair's parts is a
    /// net of the route at the pair's envelope, negotiated with the other
    /// nets and offset into the two nets' tracks when written; the pads'
    /// stubs and what the coupled runs leave open are ordinary routing. Route
    /// mode defaults by need: on where the project's custom rules ask for
    /// pairs (a `diff_pair_gap` or `diff_pair_uncoupled` constraint that
    /// holds for a net KiCad pairs); `PCB_ROUTER_DIFF_PAIRS=1` (or `0`)
    /// decides where the settings name none. An explicit value always
    /// wins, and an explicit true also plans pairs in a layout
    /// (docs/router.md, "The layout's own routes"). Unset and with no
    /// rule asking, the route itself plans none and the recognised pairs
    /// are coupled after it, in a route and a layout alike, where the
    /// board gets no worse (docs/router.md, "The default: a pass after the
    /// route"); false leaves them as routed.
    #[serde(default)]
    pub diff_pairs: Option<bool>,
    /// Skip coupled routing and inferred series rows for these pairs of
    /// exact KiCad pad net names (docs/router.md, "Differential pairs").
    /// Each entry must name both complementary nets. KiCad still checks
    /// the board against its own rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diff_pair_exclusions: Vec<[String; 2]>,
    /// The excluded pairs as connection IDs, resolved against the board.
    #[serde(skip)]
    pub excluded_pair_connections: Vec<[String; 2]>,
    /// Differential pairs: a return via of the reference net beside each
    /// via of a coupled run, where one fits (docs/router.md, "Return
    /// vias"). Unset: `PCB_ROUTER_DIFF_PAIRS_RETURN_VIAS` (`0` or `1`),
    /// else on.
    #[serde(default)]
    pub diff_pair_return_vias: Option<bool>,
    /// Differential pairs: the return vias' net by name. Unset: `GND`
    /// (past a sheet path), else the poured net ending in `GND` with the
    /// most pads; a net without a pour gets none.
    #[serde(default)]
    pub diff_pair_return_net: Option<String>,
    /// Differential pairs: a link the negotiation finds no room or no path
    /// for is given up there and its pair's nets route uncoupled from then
    /// on, in the same attempt, and the hard repair tries it once more
    /// (docs/router.md, "Giving up on a link"). Unset:
    /// `PCB_ROUTER_DIFF_PAIRS_GIVE_UP` (`1` or `0`), else off (measured
    /// 2026-11-05: jetson-nano-baseboard 23 and 44 unconnected down to 10
    /// and 16 with as many pairs coupled, ducktop2's left_io 3 of its 6
    /// coupled pairs lost on one seed).
    #[serde(default)]
    pub diff_pair_give_up: Option<bool>,
    /// Route mode: `diff_pairs` defaults by need (`diff_pairs_choice`);
    /// set by route-kicad-board, not read from a file (a layout's routes
    /// keep the default off).
    #[serde(skip)]
    pub diff_pairs_by_need: bool,
    /// The pairs planned, by their two nets (positive, negative; as
    /// connection IDs), in place of those KiCad's name rule finds: the
    /// recognised pairs of the pass after the route (`pair_pass`). Set by
    /// that pass, not read from a file.
    #[serde(skip)]
    pub pair_filter: Option<Vec<[String; 2]>>,
    /// Route mode's default route plans its recognised pairs from the
    /// start (`pair_pass::pairs_first` names them in `pair_filter`;
    /// docs/router.md "Pairs first"): a coupled run is given up in the
    /// route itself, for its own trouble and where it stands in the way of
    /// a net left open (`pairs_first_on`). Set by route-kicad-board, not
    /// read from a file.
    #[serde(skip)]
    pub pairs_first: bool,
    /// A board whose ladder probes its rungs: the recognised pairs
    /// (as `pair_filter` names them) that the leading rung is probed with
    /// once more, planned as coupled runs (`Ladder::pairs_probe`;
    /// docs/router.md "Pairs first"). Where that probe leaves fewer nets
    /// unfinished than the leader's, or none, the ladder goes on as the
    /// route with the pairs planned. Set by `pair_pass::first_or_race`, not read
    /// from a file.
    #[serde(skip)]
    pub pair_race: Option<Vec<[String; 2]>>,
    /// This route is the pass that couples the recognised pairs on a
    /// routed board (`pair_pass`): the board's copper is kept as it is and
    /// the pass's caller judges the result against the board it had, so
    /// the kept-input trial and the open repair are left out.
    #[serde(skip)]
    pub pair_pass: bool,
    /// The pass's route of the whole board again: what the routed board
    /// has, which this route must reach to replace it. The ladder ends
    /// once an attempt reaches it (`Ladder::pair_gate`). Set by that pass,
    /// not read from a file.
    #[serde(skip)]
    pub pair_target: Option<KiCadPairTarget>,
    /// The project's rules for the nets of differential pairs, keyed by
    /// normalized net name like `connection_rules` (set by the project's
    /// rules, not read from a file).
    #[serde(skip)]
    pub diff_pair_rules: BTreeMap<String, KiCadDiffPairRule>,
    /// Per net (normalized like `connection_rules`): the copper layers
    /// (bits in the router's order) where a custom rule surely disallows
    /// its tracks (`disallow track`: ducktop2's solid ground layers, no
    /// track but GND's on In1, In3 and In6). Every lowering keeps the
    /// net's class off them (`RuleClass::layers`), on every rung of the
    /// ladder whatever it does with the pours (set by the project's rules,
    /// not read from a file).
    #[serde(skip)]
    pub track_disallowed: BTreeMap<String, pcb_router::LayerMask>,
    /// The nets whose track width a custom rule gives (a `track_width` opt
    /// that holds for the net on every layer; a differential pair's width
    /// from a rule on `inDiffPair()`, `with_pairs`): the narrow-signal step
    /// keeps their width and narrows only nets at their class's (set by
    /// the project's rules, not read from a file).
    #[serde(skip)]
    pub ruled_widths: std::collections::BTreeSet<String>,
    /// Length and skew rules (docs/router.md, "Length and skew rules"):
    /// the custom rules' `length` and `skew` constraints over single nets
    /// and groups of nets are kept after the route: a net shorter than a
    /// `length` minimum, or further than a `skew` maximum below the
    /// longest net of its rule, gets a meander (a KiCad tuning pattern) on
    /// a straight track of its route; a net over a `length` maximum is
    /// routed again the short way where the nets in its way can go round
    /// (the core's `repair_lengths`), and its length is checked and
    /// reported (`lengths` in the verdict),
    /// no hard bound. Route mode and layouts alike (a layout's own routes
    /// too, since 2026-10-27); on by default where the project has such a
    /// rule. `PCB_ROUTER_LENGTH_MATCHING=0` (or `1`) decides where the
    /// settings name none.
    #[serde(default)]
    pub length_matching: Option<bool>,
    /// The length reroute (with `length_matching`): a net still below its
    /// `length` minimum after the meanders is routed again alone, every
    /// other net's tracks kept and kept off by half a meander's height
    /// more than the clearance away from its pads, and meandered again;
    /// kept where it comes out nearer its target, complete and clean. Off
    /// by default (measured on the firestarter: no length finding fewer;
    /// docs/router.md, "Length minima: the placer's share and the reroute").
    #[serde(default)]
    pub length_reroute: Option<bool>,
    /// The project's `length` and `skew` rules with the nets they hold for
    /// (set by the project's rules, not read from a file).
    #[serde(skip)]
    pub length_rules: Vec<KiCadLengthRule>,
    /// Skew and length rules on some copper layers only (docs/router.md,
    /// "Skew groups' layers"): KiCad counts a net's copper
    /// on those layers alone, so a net routed elsewhere leaves the rule's
    /// group. `"designer"`: each net of such a rule prefers the side of
    /// the rule's layers the designer's board (the `--reference`, else
    /// the input) routes it on: the rule's layers where it has tracks
    /// there, the other open layers where its tracks lie only elsewhere,
    /// nothing where it has none; `"rule"`: every net of the rule prefers
    /// the rule's layers; `"off"`: no preference. A step off the preferred
    /// layers costs `layer_preference_cost` times as much (a soft
    /// disallow). Default `"designer"`.
    #[serde(default)]
    pub length_rule_layers: Option<String>,
    /// The factor on a step off a net's preferred layers
    /// (`length_rule_layers`; default 10, at least 1).
    #[serde(default)]
    pub layer_preference_cost: Option<f64>,
    /// Per net (normalized like `connection_rules`), the layers it prefers
    /// by `length_rule_layers` and why (set from the rules and the
    /// designer's board, `admit_length_rule_layers`; not read from a file).
    #[serde(skip)]
    pub length_layer_preferences: BTreeMap<String, KiCadLayerPreference>,
    /// The run's work budget and what is left of it as the attempt starts
    /// (router `run_work`; set by the ladder, not read from a file).
    #[serde(skip)]
    pub run_work: Option<(f64, f64)>,
    /// The work (seconds of an idle machine) left before the run's nominal
    /// end, as the ladder starts (set by the layout; none in route mode).
    /// The ladder's decisions of whether another attempt fits are taken in
    /// it, not in the wall clock, so that a busy machine decides the same
    /// way; the wall-clock deadline stays as the last guard.
    #[serde(skip)]
    pub deadline_work: Option<f64>,
    /// With `deadline_work`: the layout routes another attempt after this
    /// ladder (the narrow-signal attempt's continuation in the other pour
    /// mode), so the ladder keeps work for it as it keeps work for its own
    /// narrow-signal step (`narrow_step_reserve`, from its first attempt's
    /// work): its seed rounds see the work left without it (set by the
    /// layout, not read from a file).
    #[serde(skip)]
    pub keep_for_continuation: bool,
    /// The work at which a router of this attempt stops as at the
    /// deadline (router `deadline_work`, its own work counted from zero;
    /// set by the ladder from `deadline_work`, not read from a file).
    #[serde(skip)]
    pub router_deadline_work: Option<f64>,
    /// The router's work deadline and negotiation limit count all its
    /// work (router `limits_count_all`: its search, pour analyses and
    /// build); set by route mode's ladder for its first attempt and the
    /// rung probes, not read from a file.
    #[serde(skip)]
    pub limits_count_all: bool,
    /// KiCad checks only the attempts among this many best by the
    /// router's count (`CheckGate`; set by the layout for its final
    /// ladder, not read from a file).
    #[serde(skip)]
    pub kicad_check_top: Option<usize>,
    /// The caller's kept board: the router's measures (open count, vias,
    /// copper) and its checked (open count, starved thermals); the
    /// ladder's attempts are ranked against it for KiCad's checks
    /// (`CheckGate`; set by the layout, not read from a file).
    #[serde(skip)]
    pub kicad_kept: Option<(RouterMeasure, (usize, usize))>,
    /// The work one KiCad check of an attempt counts, in seconds of an
    /// idle machine, modelled from the board alone (`check_work`): the
    /// ladder adds it to its work for every check it runs, cached or
    /// not, so that its end in work does not depend on the DRC cache.
    /// Set by the layout, not read from a file; none in route mode.
    #[serde(skip)]
    pub kicad_check_work: Option<f64>,
    /// A native check limit for a reroute of already-checked provisional
    /// copper, where the caller reserves and charges the native work.
    #[doc(hidden)]
    #[serde(skip)]
    pub provisional_native_check_limit: Option<usize>,
    /// How many seeds of one attempt route at once (memory; the number of
    /// seeds, and so the result, does not depend on it).
    #[serde(skip)]
    pub seeds_side_by_side: Option<usize>,
    /// A cap on the clean-up's work budget (router `cleanup_seconds`; set
    /// by the layout for a narrow-signal attempt run alone, whose
    /// negotiation needs the work more than its length and vias do).
    #[serde(skip)]
    pub cleanup_seconds: Option<f64>,
    /// Route every attempt this many ways at once (the deterministic order
    /// plus perturbed orders, in parallel) and keep the best: fewest open
    /// connections, then vias, then copper. `None`/1: one way. In a layout
    /// more than one turns the placement race off: the placer makes its
    /// own `tuning.placement_seeds` placements (3) instead of the race's
    /// `tuning.congestion_candidates` (16), keeps its pick without ranking
    /// or probing the others, and routes that one placement this many
    /// ways (the layout says so in its log). The race decides more than
    /// the router's order does (docs/experiments/race-seeds.md): leave
    /// `seeds` unset for a layout.
    #[serde(default)]
    pub seeds: Option<usize>,
    /// A finer lattice is only tried when the routing time projected from
    /// the previous attempt stays below this. Default: 240 s, a fifth of
    /// `ladder_budget_seconds` where that is more, and in a layout 0.4 of
    /// the work left before its end where that is more (a layout of 3000 s
    /// tries the finer lattice an attempt of up to about 900 s needs).
    /// Other ways of connecting the pours are tried whatever the time
    /// while connections are open.
    #[serde(default)]
    pub refine_budget_seconds: Option<f64>,
    /// No further attempt of any kind starts after the ladder has run this
    /// long (default 1200 s; in a layout the work left before its end,
    /// at most this where it is given): ColdFire from its schematic spent
    /// 50 min in three pour rungs with their seed retries.
    #[serde(default)]
    pub ladder_budget_seconds: Option<f64>,
    /// A caller's reserved work limits the route ladder without switching
    /// it into layout continuation mode. The nominal recipe is unchanged.
    #[serde(skip)]
    pub ladder_work_ceiling: Option<f64>,
    /// A limit on this process's memory in megabytes (resident), beside
    /// `PCB_MAKER_MEMORY_MB` and the limits the process can read itself
    /// (RLIMIT_AS, the cgroup's memory.max): the ladder runs as many
    /// routers side by side as fit the tightest (`MemoryLimits`). For a
    /// harness that kills a run above a resident size it does not set as
    /// a limit (the intake's 3 GiB).
    #[serde(default)]
    pub memory_mb: Option<f64>,
    /// The search expansions a second of work stands for, instead of the
    /// reference's 3.15e6 (an experiment: the same budget then buys other
    /// work; docs/router.md, "Determinism and the wall clock").
    /// `PCB_WORK_RATE` wins over it.
    #[serde(default)]
    pub work_rate: Option<f64>,
    /// With `work_rate`: the placement units a second stands for (default:
    /// the reference's, scaled as `work_rate` scales the reference's search
    /// rate).
    #[serde(default)]
    pub placer_work_rate: Option<f64>,
    /// Seconds of negotiation per probe (default 75).
    #[serde(default)]
    pub probe_seconds: Option<f64>,
    /// Lattice lines at pin rows (router `pin_lines`; docs/router.md,
    /// "Lattice lines at pin rows" and "Lattice lines where the rows are
    /// open"): lines through the pads of fine-pitch rows the regular lattice
    /// misses (a part's rows at its own phase over a band, else single
    /// lines). Unset (the default), the route-mode ladder decides: at the
    /// probes, where the leader's probe leaves pads unfinished at rows the
    /// regular lattice misses and the leader's rung probed once more with the
    /// lines leaves a tenth fewer nets unfinished, the continuation and the
    /// rest of the ladder run with the lines ("The rows decided at the
    /// probes": RP2040_base 20 -> 5 open); else after the leader's run, when
    /// KiCad's open pads lie in parts whose rows the regular lattice misses
    /// (OpenAirScope and koeg-board pass, none lost). A layout decides at the
    /// kept placement's probe: where it left pads unfinished at such rows,
    /// the first route starts over with the lines and every route after it
    /// has them; else its final ladder decides at its probes ("A layout's
    /// rows decided by its probe's open pads"). True puts them on every
    /// attempt, false never.
    #[serde(default)]
    pub pin_lines: Option<bool>,
    /// Prepared fan-outs for BGAs (board_router/bga_fanout.rs; docs/router.md,
    /// "Prepared fan-outs for BGAs"): before routing, every
    /// ball of a grid array's inner rings (those no track between the outer
    /// balls serves) gets a stub and a via in a diagonal gap, the largest of
    /// the class's and the project's via sizes that keeps every clearance,
    /// fixed copper of the ball's net that its route may end on, on any
    /// layer; written only where the net's route uses it; an array whose
    /// class's via fits a gap is left to the search, unless two such vias a
    /// pitch apart leave no track of the class between them and a smaller
    /// size of the project's does (the plan then takes that size). Unset:
    /// on (since 2026-11-04).
    #[serde(default)]
    pub bga_fanout: Option<bool>,
    /// Pads walled in by their own footprint's copper (an inverted-F
    /// antenna's feed inside its polygon, a microphone's ground pads on
    /// its ring; docs/router.md, "A pad walled by its own footprint's
    /// copper"): KiCad keeps such a graphic copper of no net, so no track
    /// reaches the pad without touching it. Unset or true: the router
    /// wires each such pad through a corridor cut for it, and the verdict
    /// lists the finding KiCad shows there under `walled_pads`, apart from
    /// the run's errors (accept it, or rework the footprint: a net tie or a
    /// custom pad). False: such pads stay unwired, dead pads as before.
    #[serde(default)]
    pub walled_pad_exits: Option<bool>,
    /// Prepare additional BGA dog-bones for second-ring balls whose external
    /// terminals all need a layer change, on arrays with one surface channel
    /// between adjacent balls. Uses the existing project via and clearance
    /// rules. Off by default. Requires prepared BGA fan-outs to be enabled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bga_fanout_second_ring: bool,
    /// Blind, buried and micro vias (board_router/via_spans.rs;
    /// docs/router.md, "Blind, buried and micro vias"): the
    /// router routes each via as the shortest span the board allows that
    /// holds the two layers it joins, copper and a hole on those layers
    /// only (the others stay free), and writes it as KiCad's blind, buried
    /// or micro via. What allows a span: `via_spans`, else the designer's
    /// vias of that span on the board (or the `--reference` board) and a
    /// KiCad 6 or 7 project's `allow_blind_buried_vias` and
    /// `allow_microvias`. Unset: off; `PCB_ROUTER_BLIND_VIAS` overrides
    /// this.
    #[serde(default)]
    pub blind_vias: Option<bool>,
    /// The via spans the board allows, replacing the designer's and the
    /// project's (with `blind_vias` on): `F.Cu-In2.Cu` (blind or buried
    /// by its layers), `F.Cu-In1.Cu:micro` (a micro via, one dielectric
    /// deep), or a keyword: `blind` (every span from an outer layer to an
    /// inner one), `buried` (every span between inner layers), `micro` (one
    /// dielectric down from each outer layer).
    #[serde(default)]
    pub via_spans: Option<Vec<String>>,
    /// The project's smallest predefined track width (its width menu),
    /// which designers use for signals where the class width is a power
    /// width (ohdsp's DSP board: class 0.5 mm, 0.135 mm in the menu and on
    /// most tracks).
    #[serde(default)]
    pub narrow_signal_mm: Option<f64>,
    /// Route signal nets of the Default class at `narrow_signal_mm` (the
    /// ladder tries it when connections stay open at the class widths);
    /// every other class keeps its width (`narrows_class_of`, since
    /// 2026-11-06), and so do poured nets, grounds, rails and nets whose
    /// width a custom rule gives.
    #[serde(default)]
    pub use_narrow_signals: Option<bool>,
    /// The board's minimum clearance when the project rates clearance
    /// findings below errors (a designer who accepted the net classes'
    /// clearances as warnings: the A13 module's DDR fan-out keeps 0.149
    /// against classes of 0.2). The ladder's last step routes at it when
    /// connections stay open.
    #[serde(default)]
    pub relaxed_clearance_mm: Option<f64>,
    /// The project's solder-mask-to-copper clearance (`rules.
    /// solder_mask_to_copper_clearance`, KiCad's default 0): KiCad's DRC
    /// finds a solder mask aperture bridging copper of another net within
    /// it plus the aperture's mask expansion (USB_Cable_Tester: a track
    /// 0.094 mm from a battery holder's F.Mask polygon over a GND fill, at
    /// 0.05 + 0.05 mm).
    #[serde(default)]
    pub solder_mask_to_copper_mm: Option<f64>,
    /// The project's severity of solder_mask_bridge findings (`error`,
    /// `warning`, `ignore`; KiCad's default is an error). Below an error
    /// the designer accepted bridges, and the router keeps its looser
    /// mask rules of before 2026-10-15 (OpenESC 4in1-mini, warnings: the
    /// exact rule took its bridges 29 to 2 and cost 52 to 61 unconnected).
    #[serde(default)]
    pub solder_mask_bridge_severity: Option<String>,
    /// Pads KiCad finds short of thermal spokes (where only one fits, as on
    /// fine-pitch pins, or whose spokes reach only an isolated island of
    /// fill) get a solid zone connection in the result, and the board is
    /// verified again (one more KiCad check, charged as work). On
    /// unless false (since 2026-10-21: four boards of the v18 sweep failed
    /// on starved thermals alone, which this passes).
    /// False keeps the designer's thermal reliefs where KiCad finds them
    /// starved: reliefs are there for soldering.
    #[serde(default)]
    pub solid_starved_thermals: Option<bool>,
    /// The thermal spokes KiCad's DRC wants a pad to have into each zone:
    /// the project's board setup (`min_resolved_spokes`, KiCad's default
    /// 2), 0 where the project ignores starved thermals (its
    /// `rule_severities`). The pour model's starved pads are those short
    /// of it (router `min_spokes`).
    #[serde(default)]
    pub min_resolved_spokes: Option<usize>,
    /// Vias inside SMD pads. Unset (the default): no via in an SMD pad but
    /// an exposed pad (a QFN's thermal pad, which holds thermal vias as
    /// designers place them), except a filled and capped via in each pad
    /// that no track can leave between its neighbours (a fine-pitch BGA's
    /// inner balls) on a footprint whose pads the designer's board holds
    /// vias in (the board's own vias, the `--reference` board's).
    /// Elsewhere every via keeps its annular ring out of every SMD pad:
    /// another net's vias keep their clearance beyond the pad's copper,
    /// the pad's own net's may touch it from outside. Open vias in a
    /// reflowed pad take its solder down the hole (score-kicad-board's
    /// "vias in pads" counts them). A list of parts or footprints
    /// (`["U106"]`, a reference or a footprint name; an entry
    /// `{"part": "U106", "via_mm": [0.35, 0.25]}` names the via's
    /// diameter and drill) admits those footprints' enclosed pads besides
    /// the designer's; `true` lets vias into every SMD pad (a board whose
    /// vias are all filled and capped) and the enclosed pads of every
    /// footprint; `false` lets no via overlap any SMD pad, an exposed pad
    /// (whole or in pieces) and a designer's via-in-pad footprint
    /// included: for a board reflowed with open vias. Such a pad is
    /// connected by tracks and the pour on its own layer, and the design
    /// review names each open via of the board that overlaps an SMD pad.
    /// Through-hole pads hold no via either way (docs/router.md, "Vias in
    /// pads" and "Vias in BGA pads").
    #[serde(default)]
    pub via_in_pad: Option<KiCadViaInPad>,
    /// A repair's or a pass's lowering plans no new via into a pad
    /// (`plan_no_pad_vias`), whatever `via_in_pad` admits.
    #[serde(skip)]
    pub no_planned_pad_vias: bool,
    /// What route-kicad-board does with the board's own tracks and vias
    /// (`keep`, the default, or `strip`). Kept, they stay exactly as they
    /// are and other nets keep clear of them; pads they join count as
    /// connected, so the router routes only what they leave open and
    /// never rips one up (a designer's or an agent's pre-routed nets).
    /// `strip` (the command's `--strip`) removes them first: the board is
    /// routed from nothing. Copper zones stay either way. A layout strips
    /// them always (its placement moves the parts).
    #[serde(default)]
    pub existing_tracks: KiCadExistingTracks,
    /// Start a kept route at the free end of a selected pad's existing
    /// short straight track. Each entry is an exact `REF:PAD`. The source
    /// track must be the only retained item of an unmerged surface pad's
    /// copper component and start at its center on the same layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained_pad_tips: Vec<String>,
    /// Generate compatible planar launches for consecutive, explicitly
    /// named surface pads on a copper-free fixed placement.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prepared_row_escape_pads: Vec<String>,
    /// Skip the final native KiCad verification (for timing the router).
    #[serde(default)]
    pub skip_native_verification: bool,
    /// Route with widths and clearances this file asks for below the
    /// project's (a net class's, `default_rules`', `connection_rules`',
    /// the neck and narrow-signal widths, `relaxed_clearance_mm`): without
    /// it such a file is refused before any work (exit 2) with each value,
    /// the project's minimum and its source; with it the run goes on and
    /// the verdict warns (`rules.overrides` in board-router.json). KiCad's
    /// DRC still holds the board to the project's rules.
    #[serde(default)]
    pub allow_below_project_minimum: bool,
    /// How nets with copper pours are connected.
    #[serde(default)]
    pub pours: KiCadPourMode,
    /// Copper pours to add before routing, such as a ground plane on the
    /// bottom: each covers the board outline on its layers.
    #[serde(default)]
    pub add_pours: Vec<KiCadPourRequest>,
    /// Net classes to add: track width, clearance and vias for named nets,
    /// ahead of the project's own classes and written into its
    /// `.kicad_pro`.
    #[serde(default)]
    pub net_classes: Vec<crate::net_classes::KiCadNetClassRequest>,
    /// Interchangeable pins (`pin-swaps.json`; relative to the source
    /// directory). The nets on them are permuted before routing, in the
    /// board and the schematic.
    #[serde(default)]
    pub pin_swaps: Option<PathBuf>,
    /// The tuning of the router's machinery (the router core's own
    /// settings among them, by their names there): not for an agent's
    /// everyday use (docs/architecture.md, "Settings").
    #[serde(default)]
    pub tuning: KiCadRouterTuning,
    /// What the project's rules gave the router beyond its classes
    /// (`project_rules`; reported in `rules`, not read from a file).
    #[serde(skip)]
    pub project_rules: Option<crate::project_rules::KiCadProjectRulesReport>,
    /// Router `net_rules` (`project_rules`; not read from a file).
    #[serde(skip)]
    pub net_rules: Option<std::sync::Arc<pcb_router::NetRules>>,
}

crate::settings_with_moved_keys!(
    KiCadBoardRouterConfig,
    "router",
    KiCadRouterTuning,
    ROUTER_RENAMED
);

/// The router settings that moved into `tuning` under the router core's
/// name for them (old name, name in the group); the others kept theirs.
pub const ROUTER_RENAMED: &[(&str, &str)] = &[
    ("grid_pitches_mm", "pitches"),
    ("via_cost_mm", "via_cost"),
    ("bend_cost_mm", "bend_cost"),
    ("against_direction_cost", "against_direction"),
    ("neck_reach_mm", "neck_reach"),
    ("cleanup_via_cost_mm", "cleanup_via_cost"),
    ("pin_row_cost_mm", "pin_row_cost"),
];

crate::tuning_group! {
    /// The router settings' `tuning` group: settings of the router's
    /// machinery an agent does not need (docs/architecture.md,
    /// "Settings"). The `core` section overrides the router core's field of
    /// the same name (`pcb_router::Config`, docs/config-reference.md's
    /// "Router core" table) where given; the fields after it are the KiCad
    /// router's own (its ladder, the lowering, the topological engine).
    pub struct KiCadRouterTuning for pcb_router::Config {
        core {
            /// The candidate lattice pitches; the one aligning best with the
            /// pads wins (default 0.127, 0.125, 0.1).
            pub pitches: Option<Vec<f64>>,
            /// A via's cost in millimetres of track (default 8).
            pub via_cost: Option<f64>,
            /// The cost per 45 degrees of direction change, in millimetres
            /// (default 0.1).
            pub bend_cost: Option<f64>,
            /// The cost factor of a step across a layer's preferred axis
            /// (default 1.6).
            pub against_direction: Option<f64>,
            /// Negotiation's starting price of shared lattice cells.
            pub present_factor: Option<f64>,
            /// Growth of that price per iteration.
            pub present_growth: Option<f64>,
            /// The highest price of sharing (default 1e4).
            pub present_cap: Option<f64>,
            /// Connect every pour-net pad to its plane by a fixed stub and
            /// via before the signals route.
            pub fixed_plane_stubs: Option<bool>,
            /// Reach of the neck width around narrow pads (default 1.5 mm;
            /// 0 off).
            pub neck_reach: Option<f64>,
            /// Iterations negotiation waits for fewer conflicts once the
            /// price is at its cap.
            pub stall_at_cap: Option<usize>,
            /// At the price cap, the share of conflicted nets that must go
            /// before negotiation counts it as progress.
            pub stall_drop: Option<f64>,
            /// Route pour-net pads the signals cut off from their pour during
            /// the negotiation (default on).
            pub pour_islands: Option<bool>,
            /// Thermal spokes as KiCad draws and counts them (default on).
            pub kicad_spokes: Option<bool>,
            /// Straight tracks from pads short of KiCad's two spokes into
            /// their pour (default on).
            pub manual_spokes: Option<bool>,
            /// The trouble-makers' repair after the hard repair
            /// (docs/router.md, "The trouble-makers' repair").
            pub trouble_repair: Option<bool>,
            /// Escape stubs stamped exactly, straight ones along a lattice
            /// line first (docs/router.md, "Fine-pitch escapes"; on since
            /// 2026-10-26).
            pub exact_escape_stubs: Option<bool>,
            /// Passes of per-net shortening once the board is conflict free
            /// (default 4).
            pub cleanup_passes: Option<usize>,
            /// The via cost while cleaning up (default 25).
            pub cleanup_via_cost: Option<f64>,
            /// How much a two-layer pour's integrity counts (default 0: off;
            /// boards of other layer counts are not affected): the router
            /// prices a cut by what it severs of a pour (a corridor that
            /// joins the fill's pieces costs more than a nick in a wide
            /// area), also for pour nets routed as tracks, and the ladder
            /// ranks equally open attempts by the pours' integrity (`pours`:
            /// the share outside the largest piece and the piece count)
            /// before their vias and copper.
            pub pour_integrity: Option<f64>,
            /// Route pour nets first as a fixed tree on their plane layer.
            pub plane_skeleton: Option<bool>,
            /// The cost factor of a skeleton step off the plane layer
            /// (default 6).
            pub skeleton_bias: Option<f64>,
            /// Via reduction rounds after the board is complete (default 3).
            pub via_reduction_rounds: Option<usize>,
            /// Price of sharing when a via reduction round starts.
            pub via_reduction_present: Option<f64>,
            /// The via reduction keeps its budget within a round (default
            /// on).
            pub strict_via_budget: Option<bool>,
            /// The cost factor of another net's step on the spoke corridors
            /// of a pad joined to its pour by thermal spokes.
            pub thermal_guard_cost: Option<f64>,
            /// The cost of another net's step between two adjacent SMD pads
            /// of a part's pin row, in millimetres (default 2; 0: off).
            pub pin_row_cost: Option<f64>,
            /// Above 1, negotiation searches trade optimality for speed; the
            /// cleanup pass always searches exactly.
            pub heuristic_weight: Option<f64>,
        }
        /// Seconds one negotiation may run (default 900 s), counted as work
        /// (the core's `negotiation_expansions`, the clock as a guard). The
        /// ladder sets it per attempt from what is left of its budget, so
        /// that a hopeless first rung leaves time for the next (video's
        /// exclusive-plane rung ran 1180 s with 222 open, and no other rung
        /// ran).
        #[serde(default)]
        pub negotiation_seconds: Option<f64>,
        /// The first of the `seeds` (0: the deterministic order).
        #[serde(default)]
        pub first_seed: Option<u64>,
        /// An attempt that leaves connections open is routed again this many
        /// perturbed ways at once (default 4; 0: never). Many failures depend
        /// on the order: Starling fails unseeded and completes for 5 of 8
        /// seeds.
        #[serde(default)]
        pub retry_seeds: Option<usize>,
        /// Finer lattice pitches tried, in order, when the routing with the
        /// regular pitch leaves connections open. `None` means 0.075 then 0.05.
        #[serde(default)]
        pub refine_pitches_mm: Option<Vec<f64>>,
        /// With a work deadline (the layout's ladder) and a project whose
        /// final narrow-signal or minimum-clearance step applies, this share
        /// of the ladder's first attempt's work is kept back for that step
        /// from the start (`narrow_step_reserve`; 0: none, the step gets what
        /// the rungs leave).
        #[serde(default)]
        pub narrow_reserve_share: Option<f64>,
        /// Large multilayer boards: probe every rung briefly and continue the
        /// best (default on).
        #[serde(default)]
        pub probe_ladder: Option<bool>,
        /// Route mode, on a board of two rungs or more: the leading rung's
        /// variants first (its seed round, its finer pitches), then the rungs
        /// of other pour modes whose probe (or regular attempt) left at most
        /// twice the leader's unfinished nets (docs/router.md, "The leader
        /// first"; default on).
        #[serde(default)]
        pub leader_first: Option<bool>,
        /// With exclusive planes: how many of a pour net's inner plane layers
        /// stay exclusive, the ones nearest the outer layers first (the
        /// stackups designers use: one solid ground layer under the top on
        /// four layers, In1 and In4 on six; ESC mini's GND covers In1-In4 and
        /// keeping all four left the signals two layers). The ladder sets it
        /// from the layer count when not given; `None` outside the ladder
        /// keeps every covered inner layer.
        #[serde(default)]
        pub exclusive_layers: Option<usize>,
        /// A pad with a mask opening and no copper (a mask-only test point)
        /// opens the mask like a mask graphic: copper of a second net may not
        /// go under it (default true). hackrf-one's two solder mask bridges.
        #[serde(default)]
        pub mask_only_pad_openings: Option<bool>,
        /// On a panel of different boards (an outline of two pieces or more
        /// once its tabs are taken out), each net whose pads lie on several
        /// pieces with no copper of its own joining them is routed as one net
        /// per piece (default on; docs/router.md, "Nets split by sub-board").
        #[serde(default)]
        pub sub_board_nets: Option<bool>,
        /// Directory receiving the routing after every negotiation iteration
        /// as `attempt-NN/frame-NNNN.kicad_pcb` (one attempt per ladder rung),
        /// for animations and diagnostics.
        #[serde(default)]
        pub frame_directory: Option<PathBuf>,
        /// The routing engine: `lattice` (default, negotiated congestion on a
        /// lattice) or `topological` (TopoR-style: triangulation, crossings,
        /// layer assignment, any-angle tracks with arcs; pour nets as tracks).
        #[serde(default)]
        pub engine: Option<String>,
        /// Rip-up rounds of the topological engine (default 30).
        #[serde(default)]
        pub topological_rounds: Option<usize>,
        /// Weights of the topological engine (defaults in `pcb_topo::Config`).
        #[serde(default)]
        pub topological: KiCadTopologicalConfig,
        /// Pull the lattice router's tracks tight afterwards (any-angle tracks
        /// with arcs, as the topological engine draws them), wherever the
        /// result stays legal.
        #[serde(default)]
        pub tighten: bool,
        /// The pin-swap estimate's settings, for `pin_swaps`.
        #[serde(default)]
        pub pin_swap: KiCadPinSwapConfig,
        /// The repairs after routing that start from KiCad's report on the
        /// routed board (docs/router.md, "Repairs from KiCad's report";
        /// default on): a layout's local open repair, via detour, generated
        /// pad-via move and same-hatch width repair, route mode's open
        /// repair after its ladder, and the neck repair's round pad-to-via
        /// bridge in both commands. False skips them and
        /// their KiCad checks; diagnostics that change no copper still run.
        /// Not given, `PCB_KICAD_NO_POST_ROUTE_REPAIRS` set (any value)
        /// turns them off.
        #[serde(default)]
        pub post_route_repairs: Option<bool>,
        /// route-kicad-board: save and verify KiCad's zone fill on the
        /// returned PCB when the route is complete (default on). False
        /// skips that hand-off and its KiCad checks; the routed board's
        /// check still refills. A layout's is the layout setting
        /// `save_zone_fills`.
        #[serde(default)]
        pub save_zone_fills: Option<bool>,
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KiCadPourMode {
    /// Connect through the pours; if the result is not clean, route the
    /// pour nets as tracks instead and keep the better board.
    #[default]
    Auto,
    /// Pads connect to their pour; only stubs, vias and stitching are added.
    Connect,
    /// Pour nets are routed like any other net; the pour merely fills.
    Tracks,
}

/// What route mode does with a board's own tracks and vias
/// (`existing_tracks`).
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KiCadExistingTracks {
    /// Kept as they are: their connections count as made, and the router
    /// routes only what is open around them.
    #[default]
    Keep,
    /// Removed before routing: the board is routed from nothing.
    Strip,
}

/// Tuning of the topological engine; every field defaults to
/// `pcb_topo::Config`'s.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct KiCadTopologicalConfig {
    /// Millimetres one crossing costs while routing.
    #[serde(default)]
    pub crossing: Option<f64>,
    /// Millimetres a via costs while routing and assigning layers.
    #[serde(default)]
    pub via: Option<f64>,
    /// Millimetres a via costs while improving a legal board.
    #[serde(default)]
    pub improve_via: Option<f64>,
    /// Passes over all wires while improving a legal board.
    #[serde(default)]
    pub improve_passes: Option<usize>,
    /// Spacing of via sites in open areas.
    #[serde(default)]
    pub spacing: Option<f64>,
    /// Wall-clock budget of the rip-up rounds.
    #[serde(default)]
    pub seconds: Option<f64>,
    /// Route the first time layer by layer rather than TopoR's way.
    #[serde(default)]
    pub layered_start: Option<bool>,
    /// Factor on length across a layer's preferred axis (1: none).
    #[serde(default)]
    pub against: Option<f64>,
}

impl KiCadTopologicalConfig {
    pub fn apply(&self, config: &mut pcb_topo::Config) {
        if let Some(layered) = self.layered_start {
            config.layered_start = layered;
        }
        if let Some(against) = self.against {
            config.weights.against = against;
            config.costs.against = against;
        }
        if let Some(crossing) = self.crossing {
            config.weights.crossing = crossing;
        }
        if let Some(via) = self.via {
            config.weights.via = via;
            config.costs.via = via;
        }
        if let Some(via) = self.improve_via {
            config.improve_via = via;
        }
        if let Some(passes) = self.improve_passes {
            config.improve_passes = passes;
        }
        if let Some(spacing) = self.spacing {
            config.spacing = spacing;
        }
        if let Some(seconds) = self.seconds {
            config.seconds = seconds;
        }
    }
}

fn default_hole_clearance() -> f64 {
    0.25
}

/// What the project's rules give one net of a differential pair
/// (`project_rules`): per copper layer in the router's order, the pair's
/// track width and gap there, and the most uncoupled length.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KiCadDiffPairRule {
    /// The complementary net (normalized).
    pub partner: String,
    /// Per copper layer: (width, gap) in millimetres.
    pub layers: Vec<(f64, f64)>,
    /// Per copper layer: whether a custom rule disallows the pair's tracks
    /// there (`disallow track`).
    pub disallowed: Vec<bool>,
    /// Per copper layer: whether a custom rule sets the width (KiCad checks
    /// it: `track_width` on `inDiffPair()`), not the net class's diff pair
    /// width (which only KiCad's interactive router takes).
    pub width_ruled: Vec<bool>,
    /// Per copper layer: the custom rule's track width bounds (min, max;
    /// 0 and infinity where it names none or no rule sets the width).
    pub width_bounds: Vec<(f64, f64)>,
    /// The custom rules' `diff_pair_uncoupled` maximum, if any.
    pub max_uncoupled: Option<f64>,
    /// The custom rules' `skew` maximum, if any (KiCad: the nets' lengths
    /// apart, over the nets a rule matches).
    pub max_skew: Option<f64>,
    /// The custom rules' `length` (min, opt, max), if any.
    pub length: Option<(f64, Option<f64>, f64)>,
    /// Where the width and gap came from, per layer ("rule 'name'", "net
    /// class 'name'", "net class clearance").
    pub sources: Vec<String>,
    /// The custom rules (names) whose track_width, diff_pair_gap or
    /// diff_pair_uncoupled set a value here.
    pub rules: Vec<String>,
    /// The first custom rule whose `diff_pair_gap` or
    /// `diff_pair_uncoupled` holds for the net on a layer ("rule 'name'
    /// constrains diff_pair_gap"): the project asks for the pair coupled
    /// (route mode's default by need, `diff_pairs_choice`).
    pub asked: Option<String>,
}

/// One custom rule's `length` or `skew` constraint over the nets it holds
/// for (`project_rules`, `length_rules`). KiCad evaluates the rule per
/// track and via and groups what it holds for by the rule: a net's length
/// is that of its items the rule applies to (`layers`, `vias`), and a
/// `skew` compares every net of the group with the longest (within each
/// differential pair only with `within_diff_pairs`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KiCadLengthRule {
    /// The rule's name in the .kicad_dru.
    pub rule: String,
    /// `length` or `skew`.
    pub constraint: String,
    /// The bounds, millimetres.
    pub min: Option<f64>,
    pub opt: Option<f64>,
    pub max: Option<f64>,
    /// `(within_diff_pairs)`: a skew compares the two nets of each pair.
    pub within_diff_pairs: bool,
    pub nets: Vec<KiCadLengthMember>,
}

/// A net's preferred copper layers by its layer-limited length or skew
/// rule (`KiCadBoardRouterConfig::length_rule_layers`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KiCadLayerPreference {
    /// The preferred layers (bits in the router's order).
    pub mask: pcb_router::LayerMask,
    /// The preferred layers by name.
    pub layers: Vec<String>,
    /// Whether they are the rule's layers (else the other open layers).
    pub on_rule_layers: bool,
    /// Why: "the designer's board" or "the rule".
    pub source: String,
}

/// A net of a `KiCadLengthRule`: the copper layers (by name) on which the
/// rule is the one KiCad applies to its tracks, and whether it applies to
/// its vias (a through via is on F.Cu to KiCad's rules).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KiCadLengthMember {
    /// The net, normalized like `connection_rules`' keys.
    pub net: String,
    pub layers: Vec<String>,
    pub vias: bool,
}

/// Why differential pairs route coupled or not (`diff_pairs_choice`).
#[derive(Clone, Debug, PartialEq)]
pub struct KiCadDiffPairsChoice {
    pub on: bool,
    /// "explicit" (the settings' `diff_pairs`, else
    /// `PCB_ROUTER_DIFF_PAIRS`), "rules" (route mode: the project's rules
    /// ask for pairs), "off" (nothing asks).
    pub default: &'static str,
    pub reason: String,
}

impl KiCadBoardRouterConfig {
    pub fn ladder_budget(&self) -> f64 {
        self.ladder_budget_seconds.unwrap_or(1200.0)
    }
    /// Resolve exact net identities and requested net-class overrides
    /// before the layout or routing starts.
    pub fn with_board_settings<'a>(
        &'a self,
        source_directory: &Path,
        board_id: &str,
    ) -> Result<std::borrow::Cow<'a, Self>, String> {
        use std::borrow::Cow;

        if self.diff_pair_exclusions.is_empty() && self.net_classes.is_empty() {
            return Ok(Cow::Borrowed(self));
        }
        let board = source_directory.join(format!("{board_id}.kicad_pcb"));
        let text = fs::read_to_string(&board)
            .map_err(|error| format!("failed to read {}: {error}", board.display()))?;
        let pcb = parse(&text).map_err(crate::exit::input_error)?;
        let mut config = if self.net_classes.is_empty() {
            self.clone()
        } else {
            crate::net_classes::with_net_classes(self, &pcb).map_err(crate::exit::input_error)?
        };
        config.excluded_pair_connections = config
            .resolve_pair_exclusions(&pcb)
            .map_err(crate::exit::input_error)?;
        Ok(Cow::Owned(config))
    }

    pub(super) fn resolve_pair_exclusions(&self, pcb: &Expr) -> Result<Vec<[String; 2]>, String> {
        if self.diff_pair_exclusions.is_empty() {
            return Ok(Vec::new());
        }
        let nets = NetNames::of(pcb);
        let pad_nets = crate::kicad_nets::unambiguous_pad_net_names(pcb)?;
        let mut resolved = Vec::new();
        for [first, second] in &self.diff_pair_exclusions {
            for raw in [first, second] {
                let exact = pad_nets.get(nets.normalize(raw)).and_then(Expr::atom);
                if !nets.routable(raw) || exact != Some(raw.as_str()) {
                    return Err(format!(
                        "diff_pair_exclusions: {raw:?} is not an exact KiCad net name on a pad"
                    ));
                }
            }
            let a = nets.normalize(first);
            let b = nets.normalize(second);
            let Some((_, _, positive)) =
                crate::project_rules::diff_pair_of(a).filter(|(partner, _, _)| partner == b)
            else {
                return Err(format!(
                    "diff_pair_exclusions: {first:?} and {second:?} are not complementary net names"
                ));
            };
            let names = (if positive { [a, b] } else { [b, a] }).map(str::to_owned);
            if resolved.contains(&names) {
                return Err(format!(
                    "diff_pair_exclusions: {first:?} and {second:?} are listed twice"
                ));
            }
            resolved.push(names);
        }
        Ok(resolved)
    }

    /// Whether these two normalized connection IDs are an excluded pair.
    pub fn excludes_diff_pair(&self, first: &str, second: &str) -> bool {
        self.excluded_pair_connections
            .iter()
            .any(|[a, b]| (a == first && b == second) || (b == first && a == second))
    }

    /// Whether the length and skew rules are kept (`length_matching`):
    /// the settings' value, else `PCB_ROUTER_LENGTH_MATCHING` (`0` off),
    /// else on.
    pub fn length_matching_on(&self) -> bool {
        if let Some(on) = self.length_matching {
            return on;
        }
        match std::env::var("PCB_ROUTER_LENGTH_MATCHING") {
            Ok(value) if !value.is_empty() => value != "0",
            _ => true,
        }
    }

    /// What `length_rule_layers` asks: the settings' value, else
    /// `"designer"` (an unknown value is `"off"`).
    pub fn length_rule_layers_mode(&self) -> &'static str {
        let value = self
            .length_rule_layers
            .clone()
            .filter(|value| !value.is_empty());
        match value.as_deref() {
            None | Some("designer") => "designer",
            Some("rule") => "rule",
            _ => "off",
        }
    }

    /// Whether a net short of its minimum is routed again for room
    /// (`length_reroute`): the settings' value, else off.
    pub fn length_reroute_on(&self) -> bool {
        self.length_reroute.unwrap_or(false)
    }

    /// Whether the repairs after routing that start from KiCad's report run
    /// (`tuning.post_route_repairs`): the settings' value, else off where
    /// `PCB_KICAD_NO_POST_ROUTE_REPAIRS` is set, else on.
    pub fn post_route_repairs_on(&self) -> bool {
        self.tuning
            .post_route_repairs
            .unwrap_or_else(|| std::env::var_os("PCB_KICAD_NO_POST_ROUTE_REPAIRS").is_none())
    }

    /// Whether this route plans the recognised pairs as the default does
    /// (`pairs_first`, with the pairs named).
    pub fn pairs_first_on(&self) -> bool {
        self.pairs_first && self.pair_filter.is_some() && !self.pair_pass
    }

    /// Whether differential pairs route coupled (`diff_pairs_choice`).
    pub fn diff_pairs_on(&self) -> bool {
        self.diff_pairs_choice().on
    }

    /// Whether differential pairs route coupled, and why: the settings'
    /// `diff_pairs`, else `PCB_ROUTER_DIFF_PAIRS`, else (route mode,
    /// `diff_pairs_by_need`) on where a custom `diff_pair_gap` or
    /// `diff_pair_uncoupled` rule holds for a net KiCad pairs (the net
    /// classes' diff pair width and gap do not ask: KiCad's DRC holds them
    /// as a minimum gap only, and most projects carry KiCad's defaults),
    /// else off.
    pub fn diff_pairs_choice(&self) -> KiCadDiffPairsChoice {
        if self.pairs_first_on() {
            return KiCadDiffPairsChoice {
                on: true,
                default: "recognised",
                reason: "the recognised pairs' coupled runs are routed with the board and given up where they cost a connection".into(),
            };
        }
        if let Some(on) = self.diff_pairs {
            return KiCadDiffPairsChoice {
                on,
                default: "explicit",
                reason: format!("the settings' diff_pairs: {on}"),
            };
        }
        if let Ok(value) = std::env::var("PCB_ROUTER_DIFF_PAIRS")
            && !value.is_empty()
        {
            let on = value != "0";
            return KiCadDiffPairsChoice {
                on,
                default: "explicit",
                reason: format!("PCB_ROUTER_DIFF_PAIRS={value}"),
            };
        }
        if self.diff_pairs_by_need
            && let Some((net, asked)) = self
                .diff_pair_rules
                .iter()
                .filter(|(net, rule)| !self.excludes_diff_pair(net, &rule.partner))
                .find_map(|(net, rule)| rule.asked.as_ref().map(|asked| (net, asked)))
        {
            return KiCadDiffPairsChoice {
                on: true,
                default: "rules",
                reason: format!("{asked} for {net}"),
            };
        }
        KiCadDiffPairsChoice {
            on: false,
            default: "off",
            reason: if self.diff_pairs_by_need {
                "no custom diff_pair_gap or diff_pair_uncoupled rule holds for a net KiCad pairs"
                    .into()
            } else {
                "route mode only".into()
            },
        }
    }

    /// Whether the narrow-signal step would narrow some net to `narrow`:
    /// a net of the Default class (`narrows_class_of`), or the default
    /// rules, at its class's width wider than it. A net whose width a rule
    /// gives (`ruled_widths`) keeps it.
    pub fn narrows_some(&self, narrow: f64) -> bool {
        self.connection_rules
            .iter()
            .filter(|(name, rules)| {
                !self.ruled_widths.contains(*name) && self.narrows_class_of(name, rules)
            })
            .map(|(_, rules)| rules)
            .chain(self.default_rules.iter())
            .any(|rules| rules.trace_width_mm > narrow + 1.0e-9)
    }

    /// Whether the narrow-signal step may narrow the net `name`, routed by
    /// `rules`, for its class (since 2026-11-06): only a net of the Default
    /// class, whose width no other class of the project gives
    /// (`project_rules::width_class`) and which routes at Default's width
    /// (`default_rules`: a custom rule that changes its width keeps it).
    /// Every other class keeps the width the designer gave it: trial 7's
    /// Sisu_SSE-9 had its impedance classes RF_ANT (0.1422 mm) and
    /// RF_ANT_INT (0.1102) and its power class Power_VBATT_3V8 (0.5)
    /// written at the menu's 0.1 mm, which KiCad's DRC does not check;
    /// jetson-nano-baseboard's impedance classes (Z90_in and the others,
    /// 0.25 mm) are wider than its Default (0.125). The step exists for a
    /// wide Default (ohdsp's DSP board: 0.5 mm, its signals drawn at
    /// 0.135). Without the default rules every net may be narrowed.
    pub fn narrows_class_of(&self, name: &str, rules: &KiCadConnectionRoutingRules) -> bool {
        let Some(default) = self.default_rules.as_ref() else {
            return true;
        };
        if (rules.trace_width_mm - default.trace_width_mm).abs() > 1.0e-6 {
            return false;
        }
        self.project_rules.as_ref().is_none_or(|project| {
            crate::project_rules::width_class(project.net_classes.get(name), &project.class_values)
                == "Default"
        })
    }

    /// The narrowest track width allowed by `min_connection_mm` (0: none).
    pub fn width_floor(&self) -> f64 {
        self.min_connection_mm
            .filter(|floor| *floor > 0.0)
            .unwrap_or(0.0)
    }

    /// The narrowest track `net` may have (0: none of its own):
    /// `width_floor`, a custom `track_width` minimum of the project that
    /// matches it, its class's `min_track_width_mm`.
    pub fn net_width_floor(&self, net: &str) -> f64 {
        self.net_rules
            .as_deref()
            .and_then(|rules| rules.width_floor.get(net))
            .copied()
            .unwrap_or(0.0)
            .max(self.width_floor())
    }

    /// Raises every track width of the configuration to `width_floor`:
    /// the classes, the narrow-signal width and the neck width.
    pub fn apply_width_floor(&mut self) {
        let floor = self.width_floor();
        if floor <= 0.0 {
            return;
        }
        for rules in self
            .connection_rules
            .values_mut()
            .chain(self.default_rules.iter_mut())
        {
            rules.trace_width_mm = rules.trace_width_mm.max(floor);
        }
        self.narrow_signal_mm = self.narrow_signal_mm.map(|width| width.max(floor));
        self.neck_width_mm = self.neck_width_mm.map(|width| width.max(floor));
    }

    /// Accepts either this module's schema or an adaptive-routing config,
    /// from which only the resolved physical rules are taken.
    pub fn from_json(value: serde_json::Value) -> Result<Self, String> {
        if let Some(entry) = value
            .get("sequential")
            .and_then(|sequential| sequential.get("routing_portfolio"))
            .and_then(|portfolio| portfolio.get(0))
        {
            let number = |key: &str| entry.get(key).and_then(serde_json::Value::as_f64);
            let default_rules = match (
                number("trace_width_mm"),
                number("clearance_mm"),
                number("via_size_mm"),
                number("via_drill_mm"),
            ) {
                (
                    Some(trace_width_mm),
                    Some(clearance_mm),
                    Some(via_size_mm),
                    Some(via_drill_mm),
                ) => Some(KiCadConnectionRoutingRules {
                    trace_width_mm,
                    clearance_mm,
                    via_size_mm,
                    via_drill_mm,
                }),
                _ => None,
            };
            return Ok(Self {
                connection_rules: entry
                    .get("connection_rules")
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|error| format!("invalid connection_rules: {error}"))?
                    .unwrap_or_default(),
                default_rules,
                edge_clearance_mm: number("edge_clearance_mm").unwrap_or(0.0),
                hole_clearance_mm: default_hole_clearance(),
                hole_to_hole_clearance_mm: number("hole_to_hole_clearance_mm")
                    .unwrap_or_else(default_hole_clearance),
                ..Self::default()
            });
        }
        serde_json::from_value(value)
            .map_err(|error| format!("invalid board-router config: {error}"))
    }
}

/// The largest copper clearance of a router configuration's rules: its
/// classes', and a custom rule's between the pads of every two nets on
/// some layer (`KiCadProjectRulesReport::pad_clearance_mm`: OpenESC's 0.16
/// mm on the outer layers, a pair rule of the router that no class shows;
/// without it the placer packed pads 0.09 mm apart and KiCad found 170
/// clearance errors between them).
pub fn largest_clearance(config: &KiCadBoardRouterConfig) -> f64 {
    config
        .connection_rules
        .values()
        .chain(config.default_rules.iter())
        .map(|rules| rules.clearance_mm)
        .chain(
            config
                .project_rules
                .as_ref()
                .and_then(|report| report.pad_clearance_mm),
        )
        .fold(0.0, f64::max)
}
