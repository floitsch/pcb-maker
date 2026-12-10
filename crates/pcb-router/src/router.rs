// Copyright (C) 2026 Toit contributors.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! Whole-board negotiated-congestion routing (PathFinder style).
//!
//! Every net is routed on a shared lattice. Nets may overlap each other's
//! clearance zones at a price. The price of contested nodes rises from
//! iteration to iteration (present and historical congestion), and only
//! nets that are still in conflict are ripped up and rerouted, until no
//! conflicts remain. Pads, keepouts and the outline are never negotiable.

use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::board::{Board, LayerMask, NetId, NetRoute, RuleClass, Segment, Via};
use crate::grid::{DIRECTIONS, Grid, SAFETY, StaticMaps};
use crate::rules::ClassRules;
mod batching;
mod bends;
mod build;
mod cleanup;
mod coarse;
mod compact;
mod config;
/// Read-only tile views of the negotiation, for the congestion model.
pub mod congestion;
mod corridors;
mod dive;
mod driver;
mod escapes;
mod fanout;
mod fill;
mod finish;
mod fixed;
mod give_up;
mod guards;
pub(crate) mod hash;
mod heap;
mod manual_spokes;
mod negotiate;
mod occupancy;
mod open;
mod order;
mod output;
mod pad_exits;
mod pin_field;
mod planner;
mod pour_analysis;
mod pour_dump;
mod pour_refresh;
mod pour_report;
mod prepare;
mod profile;
mod reclaim;
mod resolve;
mod result;
mod route_net;
mod search;
mod sever;
mod spokes;
mod stamping;
mod stitch;
mod straighten;
mod subset;
mod trouble;
mod update;
mod vias;
mod wall;
mod window_census;
pub use window_census::{
    CensusAccess, CensusConnection, CensusElement, CensusEscape, CensusLimits, CensusModel,
    CensusNet, CensusRequest,
};

pub use build::{
    BuildCounts, SharedBuild, StaticMapsHold, held_maps_bytes, hold_static_maps, static_maps_key,
};
pub use coarse::{ParkedRouter, RipUpSaved};
pub use config::Config;
pub use corridors::corridor_escapes_override;
pub use give_up::{GiveUpRule, NO_PATH, NO_ROOM, ReleasedNet};
pub use pad_exits::{ClosedPad, ExitBlocker, ExitProbe, ProbeCounts, label_part, work_nanos};
pub use pour_report::{PourLayerReport, StarvedThermal};
pub use profile::{ProcessAccounting, build_totals, process_accounting};
pub use result::{
    CONFLICT_PARTNERS, DeadPad, DeadPadAccess, Diagnostics, HotSpot, NetStatus, OpenReason,
    OpenTerminal, RepairEntry, RoutingResult,
};
pub use subset::{SubsetNet, SubsetStanding};
pub use trouble::TROUBLE_REPAIR_DEFAULT;
pub use wall::{SAFETY_CAP_MARGIN, WALL_CUTS, note_wall_cut, safety_cap, wall_cuts, wall_guard};

use hash::*;
use heap::*;
use occupancy::Occupancy;
use profile::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Node {
    layer: u8,
    cell: u32,
}

const NO_TERMINAL: u16 = u16::MAX;
/// How far an escape stub may come short of a clearance: floating point
/// noise, far below the verifier's tolerance and KiCad's DRC epsilon.
const STUB_FIT: f64 = 1.0e-6;

/// Search expansions per second of a router's phases (their wall clock
/// without the pour analyses, which count by their own model) on the
/// reference: the 5950X nearly idle, one search thread (`RAYON_NUM_THREADS`
/// 1), route mode. Calibrated 2026-10-15 on x1150 (docs/router.md,
/// "Determinism and the wall clock"): the median of Castor 3.34M, jetson
/// 3.23M, k30-SBC 3.27M, Sisu 3.07M, urchin 2.78M and spell_tome 2.27M a
/// second. It was 2.0e6 (an idle eight-core machine's negotiation,
/// ATAT1800: 52M in 29 s), stale by four speed rounds. The rate a process
/// turns its time budgets into work at is `expansions_per_second`: this
/// one unless the process set its own (pcb-kicad's `work_rate`: the
/// start-up calibration scales it to the machine, `PCB_WORK_RATE` pins it).
pub const REFERENCE_EXPANSIONS_PER_SECOND: f64 = 3.15e6;

/// Search expansions of every router of this process so far, added as
/// each search ends (and the clean-up passes' counted steps): only a
/// running run's status reads it (`live_work_seconds`), no router does.
static LIVE_EXPANSIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Notes `expansions` of search work done (`LIVE_EXPANSIONS`).
pub(crate) fn note_live_expansions(expansions: u64) {
    LIVE_EXPANSIONS.fetch_add(expansions, std::sync::atomic::Ordering::Relaxed);
}

/// The search work of every router of this process so far, in seconds of
/// an idle machine; routers side by side add up, and a probe that is
/// thrown away counts. For a status that moves while a route runs
/// (pcb-kicad-file's `run_status`): the budgets are counted by each
/// router's own clock, not by this.
pub fn live_work_seconds() -> f64 {
    LIVE_EXPANSIONS.load(std::sync::atomic::Ordering::Relaxed) as f64 / expansions_per_second()
}

/// The rate `set_expansions_per_second` set (its bits; 0 when unset).
static EXPANSION_RATE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Search expansions a second of work stands for in this process: it turns
/// every time budget into work and the work back into seconds. The
/// reference's rate (`REFERENCE_EXPANSIONS_PER_SECOND`) unless the process
/// set its own; set once before any work, so that a run's results depend
/// on it only as a fixed input (docs/router.md, "Determinism and the wall
/// clock").
pub fn expansions_per_second() -> f64 {
    match EXPANSION_RATE.load(std::sync::atomic::Ordering::Relaxed) {
        0 => REFERENCE_EXPANSIONS_PER_SECOND,
        bits => f64::from_bits(bits),
    }
}

/// A negotiation's limit of `seconds` of work as search expansions
/// (`Config::negotiation_expansions`), at least one: 0 means no limit
/// there, so a bound of nothing (the ladder's `bounded_negotiation` with
/// nothing left) stops the negotiation after its first iteration by this
/// limit, not by the work deadline that happens to be reached too.
pub fn negotiation_expansions(seconds: f64) -> u64 {
    ((seconds.max(0.0) * expansions_per_second()) as u64).max(1)
}

/// Sets the rate of `expansions_per_second` for the rest of the process
/// (pcb-kicad's `work_rate`, before a run starts). Panics on a rate that
/// is not a positive finite number.
pub fn set_expansions_per_second(rate: f64) {
    assert!(
        rate.is_finite() && rate > 0.0,
        "a work rate must be positive: {rate}"
    );
    EXPANSION_RATE.store(rate.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// How many seconds of this machine a second of the reference's modelled
/// work takes (the reference's rate over this process's: 1 at the
/// reference's rate): the pour analyses' nanoseconds and KiCad's checks
/// are modelled on the reference and scale by it.
pub fn reference_time_scale() -> f64 {
    REFERENCE_EXPANSIONS_PER_SECOND / expansions_per_second()
}
/// How much longer than its work the clock may run before it stops a
/// route-mode negotiation anyway, on a machine as fast as its work rate
/// says (`guard`). A safety stop for a run that is stuck, not a budget:
/// what it cuts depends on the machine's load, so it has to stay out of a
/// run that is merely slow. 8 leaves a machine that turns four times
/// slower after its start (other jobs on every core) twice the wall clock
/// its work then takes. Until 2026-12-03 it was 4, and the designer tier
/// of that night was cut on three boards.
pub const GUARD: f64 = 8.0;

/// `Router::update`'s error for a board of other nets or rule classes (a
/// layout's move that changes the differential pairs' plan: the links are
/// nets of the route).
pub const UPDATE_NEEDS_SAME_NETS: &str = "incremental update needs the same nets and rules";

static WALL_STRETCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times longer than its work rate says this machine takes a
/// second of work (pcb-kicad's `KiCadWorkRate::wall_stretch`: a pinned
/// rate over the measured one, at least 1): the wall-clock guards stretch
/// by it, so that a pinned rate faster than the machine does not turn
/// them into budgets. 1 until set.
pub fn wall_stretch() -> f64 {
    match WALL_STRETCH.load(std::sync::atomic::Ordering::Relaxed) {
        0 => 1.0,
        bits => f64::from_bits(bits),
    }
}

/// Sets `wall_stretch` for the rest of the process (at least 1).
pub fn set_wall_stretch(stretch: f64) {
    let stretch = if stretch.is_finite() {
        stretch.max(1.0)
    } else {
        1.0
    };
    WALL_STRETCH.store(stretch.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// `GUARD` stretched by `wall_stretch`: how much longer than its work the
/// wall clock may run before a guard stops it.
pub fn guard() -> f64 {
    GUARD * wall_stretch()
}
/// The wall clock a phase budget always has before its guard (`spent`)
/// may stop it: `GUARD` times a budget under about half a second is less
/// than one pour analysis takes on a big board (a second of wall), so the
/// guard cut such a phase before any work was done ("budget guard: 0 s of
/// wall clock for a budget of 0 s of work", Batch_1 in route mode).
pub const BUDGET_GUARD_FLOOR: f64 = 20.0;

/// Whether a phase budget of `budget` work seconds is over by the wall
/// clock after `elapsed` seconds: `GUARD` times the budget, but never
/// before `BUDGET_GUARD_FLOOR`.
pub(crate) fn budget_guard_fires(elapsed: f64, budget: f64) -> bool {
    elapsed > (budget * guard()).max(BUDGET_GUARD_FLOOR)
}
/// The pour analysis's work (`analyze_pours`, one thread), in nanoseconds
/// of an idle machine: per lattice node inside the net's pour (the fill
/// mask and its labelling), per stamp of the net (its own copper, masked
/// out), and for its fill probe (`fill::FillProbe`, the spoke tests) per
/// item it indexes or looks at, per query (a point tested against its
/// index: the bucket lookups and the polygon test of `inside`, whatever
/// the items) and per polygon vertex its shape tests go through (a board
/// cutout of 134 vertices in every query near it: Batch_1's panel). The
/// budgets of the phases after negotiation count it beside the search
/// (`budget_work`). Calibrated at one thread in route mode on twelve
/// boards (docs/router.md, "Determinism and the wall clock"; 2026-10-15,
/// x1013: Batch_1, WLED_Matrix, USB_Keypad, Qfwfq, 1337-v4.0 and the A13
/// module hatched, Castor, Sisu, reCamera, k30-SBC, USB_Cable_Tester and
/// spell_tome solid): per board 0.89-1.12 of the analyses' wall time but
/// spell_tome's 1.1 s (1.41). Items alone (42 ns, x816) gave hatched
/// boards 0.34-1.82: their probes ask many more points (hatch holes,
/// rings), each costing far more than its items.
pub const POUR_NODE_NANOS: u64 = 23;
pub const POUR_STAMP_NANOS: u64 = 6;
pub const PROBE_ITEM_NANOS: u64 = 9;
pub const PROBE_QUERY_NANOS: u64 = 850;
pub const PROBE_VERTEX_NANOS: u64 = 9;
/// A router's build (`Router::new`: the static maps of every rule class,
/// the nets' terminals and pour masks, the search records), in
/// nanoseconds of an idle machine (`BuildCounts::work_nanos`): per lattice
/// node of every map (a node of a layer, for every class: the maps'
/// allocation, the outline fill, the tile counts, the search records),
/// per node tested (against the outline and the obstacles in the static
/// maps, inside the nets' pads and pour boxes), per shape edge those
/// tests measure and per edge a node near an obstacle measures its eight
/// steps against (a segment against a segment). Route mode's ladder
/// charges it with each attempt (docs/router.md, "All the work
/// charged"). Fitted 2026-10-21 on 83 distinct builds of the expansion
/// tier's boards and the named boards (route mode at 4 s, one thread,
/// the fastest of each build's repeats, scaled by the machine's measured
/// share at load 20 to 30): the sum 1.0 of the measured, per board 0.6
/// to 1.6 (10 % to 90 %); repeats of one build in one process differ by
/// 1.34 times (median) and up to 2 under that load.
pub const BUILD_MAP_NANOS: f64 = 22.0;
pub const BUILD_TEST_NANOS: f64 = 11.0;
pub const BUILD_EDGE_NANOS: f64 = 2.75;
pub const BUILD_STEP_NANOS: f64 = 22.0;
/// A build whose static maps another router built (`BuildCounts::
/// shared_map_nodes`): per node of its maps, its own maps alone (the
/// occupancy, the tile counts, the search records; and the static maps'
/// key). Fitted 2026-10-21 on the shared builds of eleven probed boards
/// of the expansion tier (route mode at 4 s, one thread, the fastest of
/// each board's repeats scaled by the machine's measured share): 11.7 ns
/// a node over their sum, 7.0 to 20.6 per board (docs/router.md, "The
/// probes' overhead").
pub const BUILD_SHARED_MAP_NANOS: f64 = 12.0;
/// A branch end that lands on one of the net's copper pours.
const PLANE_TERMINAL: u16 = u16::MAX - 1;
/// A branch end that ends in the open, needing no host: the outer end of
/// a fixed escape stub. It can host junctions like any inner node.
const FREE_END: u16 = u16::MAX - 2;
const PARENT_SOURCE: u8 = 255;
/// Side of a coarse tile, in lattice nodes (a power of two).
const TILE: usize = 16;

#[derive(Clone, Debug, PartialEq)]
struct Branch {
    nodes: Vec<Node>,
    start_terminal: u16,
    end_terminal: u16,
}

/// A probe's standing (`Router::probe_standing`), compared in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProbeStanding {
    pub open_terminals: usize,
    pub unfinished: usize,
    pub conflicted: usize,
}

/// What the pour model makes of one thermal spoke of a pad
/// (`analyze_pours_full`): no fill where the spoke would land, fill it
/// cannot reach for other nets' copper beside it, a piece without copper
/// of the net (an island to KiCad), or a piece that holds such copper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpokeOutcome {
    NoFill,
    Blocked,
    Island(u32),
    Good(u32),
    /// A spoke meeting a spoke of another pad of the net (that terminal).
    Pad(u32),
}

/// A pad's spokes on one layer as the pour model sees them, in the order
/// +x, -x, +y, -y (round pads: the diagonals +x+y, +x-y, -x+y, -x-y).
#[derive(Clone, Debug)]
pub struct SpokeRecord {
    pub terminal: usize,
    /// The pad (index into the board's obstacles) and the point its spokes
    /// leave from: the terminal's, or a pad merged into it
    /// (`Board::merged_pads`).
    pub pad: usize,
    pub anchor: crate::geometry::Point,
    /// Other pads' spokes that cross the ring half a gap around the pad,
    /// which KiCad's DRC counts as this pad's.
    pub crossings: usize,
    pub layer: usize,
    pub round: bool,
    pub outcomes: [SpokeOutcome; 4],
    /// The pad's own tracks that KiCad's DRC counts as spokes (a run
    /// leaving the pad and ending in fill), counted when the spokes alone
    /// are short of two (`kicad_spokes`).
    pub tracks: usize,
    /// Where several zones of the net fill the layer:
    /// how many spokes the worst of them is short (KiCad's DRC checks the
    /// pad against each zone apart, with what lies in that zone's part),
    /// and that zone (an index into the board's planes).
    pub seam_short: usize,
    pub seam_zone: Option<usize>,
    /// Whether KiCad draws the pad's spokes at all (they are no narrower
    /// than the zone's minimum width).
    pub drawn: bool,
    /// The spokes KiCad's DRC wants (`Config::min_spokes`: the board
    /// setup's minimum, 0 where the project ignores starved thermals).
    pub required: usize,
}

#[derive(Clone, Debug, Default)]
struct NetState {
    /// Branches made from a routed board's own tracks
    /// (`adopt_existing_copper`), by index: the track's exact ends.
    adopted: HashMap<usize, (crate::geometry::Point, crate::geometry::Point, f64)>,
    terminal_nodes: Vec<Vec<Node>>,
    branches: Vec<Branch>,
    connected: Vec<bool>,
    /// (map index, node) pairs this net currently contributes to.
    stamped: Stamped,
    /// Largest anchor-to-pad-node distance per terminal, in millimetres.
    terminal_reach: Vec<f32>,
    routable: bool,
    complete: bool,
    /// Even with every other net ignored no complete tree exists.
    blocked: bool,
    /// Per layer: the nodes covered by this net's pours (empty without).
    plane: Vec<Vec<bool>>,
    /// Terminals that touch a pour and therefore need no tracks. A terminal
    /// the signals cut off from the main piece leaves this (see
    /// `refresh_pour`) and keeps needing a branch from then on.
    on_plane: Vec<bool>,
    /// Terminal nodes outside their (too narrow) pad, with the lattice
    /// nodes sampled along the straight stub from the pad centre.
    escapes: HashMap<Node, Escape>,
    /// Short tracks from a pad merged into its terminal's larger pad (an
    /// exposed pad's thermal via) into fill over that pad, which KiCad's
    /// DRC counts as the via's spokes (`add_inner_spokes`): layer, start
    /// (the via's centre), end and width. Inside the larger pad's copper
    /// they keep every clearance it keeps.
    inner_spokes: Vec<(usize, crate::geometry::Point, crate::geometry::Point, f64)>,
    /// How often negotiation had to reroute this net; stubborn nets get
    /// wider corridors and finally none.
    reroutes: usize,
    /// Search expansions spent routing it (`route_net`), for the
    /// trouble-maker probe's work per net (`probe_subset`).
    expansions: u64,
    /// Consecutive iterations in conflict. A net stuck this long is ripped
    /// up whole now and then: the branches it kept may be what boxes the
    /// other net in.
    stuck: usize,
    /// Connections of this net that found no path on the whole board in
    /// this negotiation. Only what never changes during it (pads, rule
    /// areas, the board's shape) stops an ordinary search, so after two the
    /// net's searches keep to their corridors: link spent a third of its
    /// search on such hopeless board-wide searches each iteration.
    hopeless_searches: u8,
    /// Per terminal: no path reaches it from the net's tree on the whole
    /// board in this negotiation (a board-wide search failed with it open).
    /// Its searches leave it out, so that one pad walled in by pads does
    /// not stop the rest of the net. Empty: none.
    unreachable: Vec<bool>,
    /// Where the net's last hard route (`route_net` with `hard`) found no
    /// path: the widest search it ran then (`corridor`, `window`,
    /// `board`); empty when it found every path it looked for. A record
    /// for `OpenReason::NoPathHard`, not an input.
    hard_failure: &'static str,
    /// Per layer: the rule class describing the pour there.
    plane_class: Vec<usize>,
    /// When set, only these pour nodes (the main piece) are valid targets.
    plane_target: Vec<Vec<bool>>,
    /// Leading branches that are the plane skeleton; never ripped up.
    fixed: usize,
    /// Node ranges (x0, y0, x1, y1) around the net's narrow pads where it
    /// routes at the neck width.
    neck_zones: Vec<(usize, usize, usize, usize)>,
    /// What preparing the net took, counted (`BuildCounts`): nodes tested
    /// and the shape edges measured (its terminals' nodes).
    prepare_counts: [u64; 2],
    /// The same of its connected pours' masks, whether computed here or
    /// found (`POUR_MASKS`: the canonical price, `SharedBuild::masks`).
    mask_counts: [u64; 2],
    /// Whether its masks were found rather than computed here (the work
    /// this process did, `Router::physical_build_work`).
    masks_found: bool,
    /// Given up by the negotiation (`give_up_round`): not routable, not
    /// routed again; the nets it stood in for route without it.
    released: bool,
    /// An optional net's rounds so far (`GiveUpRecord`).
    give_up: give_up::GiveUpRecord,
}

/// An escape stub behind its node: the lattice nodes it covers, its width
/// and its polyline from the pad centre to the node.
type Escape = (Vec<u32>, f64, Vec<crate::geometry::Point>);

#[derive(Clone)]
struct Stamps {
    /// The radii of `trace_to_trace` and `trace_to_via` (centreline to
    /// the querying class's centreline and via centre), for the exact
    /// footprints of escape stubs off the lattice's lines
    /// (`stub_footprint`).
    trace_radius: f64,
    via_radius: f64,
    /// Like `trace_to_*`, grown by the error of snapping an off-lattice
    /// stub sample to its nearest node: the stubs' footprints without
    /// `Config::exact_escape_stubs`.
    stub_to_trace: Vec<(i32, i32)>,
    stub_to_via: Vec<(i32, i32)>,
    trace_to_trace: Vec<(i32, i32)>,
    trace_to_via: Vec<(i32, i32)>,
    via_to_trace: Vec<(i32, i32)>,
    via_to_via: Vec<(i32, i32)>,
    /// Cells a diagonal trace step from a node covers beyond the discs at
    /// its ends: the nodes on the step's perpendicular bisector closer to
    /// its middle than the clearance (relative to the step's start, for
    /// the step direction (+1, +1); mirrored for the others). No node of
    /// the lattice lies closer to an axis step than to its ends.
    diagonal_to_trace: Vec<(i32, i32)>,
    diagonal_to_via: Vec<(i32, i32)>,
    /// The reverse: the start cells (relative to a node, a via, a stub
    /// cell) of the diagonal steps of the querying class that pass it too
    /// closely, per orientation (see `Router::diagonal_map`).
    diagonal_block: [Vec<(i32, i32)>; 2],
    diagonal_block_via: [Vec<(i32, i32)>; 2],
    stub_diagonal_block: [Vec<(i32, i32)>; 2],
    /// What the node footprints add to the same footprint stamped at the
    /// node before (see `Fresh`).
    fresh: Fresh,
    /// The radius each footprint was computed for, for a lattice whose
    /// lines are not a pitch apart (`Shape`).
    radii: Radii,
}

/// `Stamps`' radii in whole nanometres, one a footprint.
#[derive(Clone, Copy, Debug, Default)]
struct Radii {
    stub_to_trace: i64,
    stub_to_via: i64,
    trace_to_trace: i64,
    trace_to_via: i64,
    via_to_trace: i64,
    via_to_via: i64,
    diagonal_to_trace: i64,
    diagonal_to_via: i64,
    diagonal_block: i64,
    diagonal_block_via: i64,
    stub_diagonal_block: i64,
}

/// The offsets of a footprint that the same footprint, stamped one step
/// earlier, does not already cover: `o` with `o + step` not in it, in the
/// footprint's order. A routed path is mostly straight runs on one layer,
/// so a node of a run marks only its footprint's leading edge; the rest
/// of its cells were marked by the node before (`Router::stamp`).
#[derive(Clone, Default)]
struct Fresh {
    /// Per step from the node before, at `(dx + 1) * 3 + (dy + 1)`.
    trace_to_trace: [Vec<(i32, i32)>; 9],
    trace_to_via: [Vec<(i32, i32)>; 9],
    diagonal_block: [[Vec<(i32, i32)>; 9]; 2],
    /// The largest coordinate of any offset of the footprints: a node at
    /// least this far from the lattice's edges needs no bounds test.
    reach: i64,
}

impl Fresh {
    fn of(stamps: &Stamps) -> Self {
        fn ahead(offsets: &[(i32, i32)], (sx, sy): (i32, i32)) -> Vec<(i32, i32)> {
            let all: HashSet<(i32, i32)> = offsets.iter().copied().collect();
            offsets
                .iter()
                .copied()
                .filter(|(dx, dy)| !all.contains(&(dx + sx, dy + sy)))
                .collect()
        }
        fn steps(offsets: &[(i32, i32)]) -> [Vec<(i32, i32)>; 9] {
            std::array::from_fn(|index| {
                ahead(offsets, (index as i32 / 3 - 1, index as i32 % 3 - 1))
            })
        }
        let lists = [
            &stamps.stub_to_trace,
            &stamps.stub_to_via,
            &stamps.trace_to_trace,
            &stamps.trace_to_via,
            &stamps.via_to_trace,
            &stamps.via_to_via,
            &stamps.diagonal_to_trace,
            &stamps.diagonal_to_via,
            &stamps.diagonal_block[0],
            &stamps.diagonal_block[1],
            &stamps.diagonal_block_via[0],
            &stamps.diagonal_block_via[1],
            &stamps.stub_diagonal_block[0],
            &stamps.stub_diagonal_block[1],
        ];
        let reach = lists
            .iter()
            .flat_map(|list| list.iter())
            .map(|(dx, dy)| dx.abs().max(dy.abs()) as i64)
            .max()
            .unwrap_or(0);
        Self {
            trace_to_trace: steps(&stamps.trace_to_trace),
            trace_to_via: steps(&stamps.trace_to_via),
            diagonal_block: [
                steps(&stamps.diagonal_block[0]),
                steps(&stamps.diagonal_block[1]),
            ],
            reach,
        }
    }
}

/// Asks the cache for the line holding `value` (a hint; nothing on other
/// architectures).
#[inline(always)]
fn prefetch<T>(value: &T) {
    // SAFETY: a prefetch reads nothing and faults on no address; SSE is
    // part of every x86_64 target.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(
            value as *const T as *const i8,
        )
    };
    #[cfg(not(target_arch = "x86_64"))]
    let _ = value;
}

/// `prefetch` of `values[index]` without a bounds check: a prefetch of an
/// address past the slice (an index below 0 wraps past it) faults on
/// nothing and reads nothing.
#[inline(always)]
fn prefetch_index<T>(values: &[T], index: usize) {
    // SAFETY: as `prefetch`; the pointer is never dereferenced.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(
            values.as_ptr().wrapping_add(index) as *const i8,
        )
    };
    #[cfg(not(target_arch = "x86_64"))]
    let _ = (values, index);
}

/// A net's stamps (`NetState::stamped`): (map index, cell) pairs in
/// order. Each pair is the key `map << 32 | cell`, kept as the difference
/// from the key before it (the first's from 0), zigzag-folded and written
/// in seven-bit groups (LEB128: one to ten bytes, the high bit set on all
/// but the last). A list is read only in order (`iter`), and consecutive
/// stamps lie on one map a row or a column apart, or on the next of a
/// node's maps: 1.5 bytes a stamp on Castor and Sisu instead of the
/// packed word's 4 (memory round 3, 2026-10-26; until then a 32-bit word a
/// stamp where the maps and cells fit, else two: the lists were the
/// largest part of a router beside its lattice maps, katia 124 MB a
/// router, Castor's four probes 165 MB of their 729).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stamped {
    bytes: Vec<u8>,
    /// How many stamps.
    len: usize,
    /// The last stamp's key.
    last: u64,
}

impl Stamped {
    /// An empty list with room for about `capacity` stamps (the maps and
    /// cells of the lattice need no layout of their own any more).
    fn with_capacity(capacity: usize, _maps: usize, _cells: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(capacity * 2),
            len: 0,
            last: 0,
        }
    }

    #[inline(always)]
    fn push(&mut self, map: u32, cell: u32) {
        let key = ((map as u64) << 32) | cell as u64;
        let delta = key.wrapping_sub(self.last) as i64;
        self.last = key;
        let mut value = ((delta << 1) ^ (delta >> 63)) as u64;
        while value >= 0x80 {
            self.bytes.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.bytes.push(value as u8);
        self.len += 1;
    }

    fn len(&self) -> usize {
        self.len
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Gives back the room a full restamp left beyond the list (a list
    /// grows by doubling; a net keeps its list until it is stamped again).
    fn trim(&mut self) {
        if self.bytes.capacity() > self.bytes.len() + self.bytes.len() / 8 + 64 {
            self.bytes.shrink_to_fit();
        }
    }

    /// The bytes the list holds (its capacity).
    fn held_bytes(&self) -> usize {
        self.bytes.capacity()
    }

    /// The (map, cell) pairs in order.
    #[inline(always)]
    fn iter(&self) -> StampIter<'_> {
        StampIter {
            bytes: &self.bytes,
            position: 0,
            last: 0,
        }
    }

    fn contains(&self, pair: (u32, u32)) -> bool {
        self.iter().any(|stamp| stamp == pair)
    }

    /// The (map, cell) pairs in order, each with the pair `AHEAD` entries
    /// on (None within the last `AHEAD`), for a pass that prefetches what
    /// it will read: the list decoded once, through a ring of the pairs
    /// ahead (until 2026-10-27 a second iterator decoded it again `AHEAD`
    /// entries on: the restamp's passes decoded every list twice; the
    /// third router round, docs/profiling.md, "Router rounds", item 3).
    #[inline(always)]
    fn iter_ahead<const AHEAD: usize>(&self) -> StampsAhead<'_, AHEAD> {
        let mut iter = self.iter();
        let mut ring = [(0, 0); AHEAD];
        let mut left = 0;
        for slot in &mut ring {
            match iter.next() {
                Some(pair) => {
                    *slot = pair;
                    left += 1;
                }
                None => break,
            }
        }
        StampsAhead {
            iter,
            ring,
            index: 0,
            left,
        }
    }
}

/// `Stamped::iter_ahead`.
struct StampsAhead<'a, const AHEAD: usize> {
    iter: StampIter<'a>,
    /// The next `left` pairs, from `index` on (cyclically).
    ring: [(u32, u32); AHEAD],
    index: usize,
    left: usize,
}

impl<const AHEAD: usize> Iterator for StampsAhead<'_, AHEAD> {
    type Item = ((u32, u32), Option<(u32, u32)>);

    #[inline(always)]
    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        let pair = self.ring[self.index];
        let ahead = self.iter.next();
        match ahead {
            Some(next) => self.ring[self.index] = next,
            None => self.left -= 1,
        }
        self.index = (self.index + 1) % AHEAD;
        Some((pair, ahead))
    }
}

/// The stamps of a `Stamped` in order.
#[derive(Clone)]
struct StampIter<'a> {
    bytes: &'a [u8],
    position: usize,
    last: u64,
}

impl Iterator for StampIter<'_> {
    type Item = (u32, u32);

    #[inline(always)]
    fn next(&mut self) -> Option<(u32, u32)> {
        let mut value = 0u64;
        let mut shift = 0;
        loop {
            let byte = *self.bytes.get(self.position)?;
            self.position += 1;
            value |= ((byte & 0x7f) as u64) << shift;
            if byte < 0x80 {
                break;
            }
            shift += 7;
        }
        let delta = ((value >> 1) as i64) ^ -((value & 1) as i64);
        self.last = self.last.wrapping_add(delta as u64);
        Some(((self.last >> 32) as u32, self.last as u32))
    }
}

/// What a footprint's offsets stand for, for a lattice whose lines are not
/// a pitch apart (`Grid::warp`): there the cells are measured instead.
#[derive(Clone, Copy, Debug)]
enum Shape {
    /// The nodes closer than the radius (nm) to the node: `disc`.
    Disc(i64),
    /// The nodes a diagonal step from the node by the mirroring passes
    /// closer than the radius between its ends: `diagonal_extra`.
    Segment(i64),
    /// The starts of the diagonal steps of an orientation that pass the
    /// node closer than the radius between their ends: `diagonal_block`.
    Starts(usize, i64),
}

/// The radius of a footprint in whole nanometres, as `disc` rounds it.
fn radius_nm(radius: f64) -> i64 {
    (radius * 1.0e6).round() as i64
}

/// Marks the offsets around `cell`, mirrored by (`sx`, `sy`), in `map`'s
/// bitset of `marks` (`words` a map) and lists the newly marked cells of
/// `map` in `stamped`. With `exact` (the lattice and what the offsets
/// stand for), a cell whose surroundings within `reach` and a step are
/// not a piece of the regular lattice (`Grid::uniform_around`) has its
/// footprint measured on the lattice's lines instead: there the offsets,
/// and a leading edge (`Fresh`) the node before would have covered, do
/// not hold.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn mark_footprint(
    marks: &mut [u64],
    words: usize,
    stamped: &mut Stamped,
    map: usize,
    cell: u32,
    offsets: &[(i32, i32)],
    (sx, sy): (i64, i64),
    (nx, ny): (i64, i64),
    reach: i64,
    exact: Option<(&Grid, Shape)>,
) {
    let marks = &mut marks[map * words..(map + 1) * words];
    let x = cell as i64 % nx;
    let y = cell as i64 / nx;
    if let Some((grid, shape)) = exact
        && grid.warp.is_some()
        && !grid.uniform_around(x as usize, y as usize, reach.saturating_add(1))
    {
        let mut mark = |target: usize| {
            let bit = 1u64 << (target % 64);
            let word = &mut marks[target / 64];
            if *word & bit == 0 {
                *word |= bit;
                stamped.push(map as u32, target as u32);
            }
        };
        let at = (x as usize, y as usize);
        match shape {
            Shape::Disc(radius) => grid.disc_cells(at.0, at.1, radius, mark),
            Shape::Segment(radius) => grid.segment_cells(at, (sx, sy), radius, mark),
            Shape::Starts(orientation, radius) => {
                grid.diagonal_start_cells(at, orientation, radius, &mut mark)
            }
        }
        return;
    }
    if x >= reach
        && y >= reach
        && x + reach < nx
        && y + reach < ny
        && sx.abs() == 1
        && sy.abs() == 1
    {
        let (row, column) = (sy * nx, sx);
        for (dx, dy) in offsets {
            let target = (cell as i64 + *dy as i64 * row + *dx as i64 * column) as usize;
            let bit = 1u64 << (target % 64);
            let word = &mut marks[target / 64];
            if *word & bit == 0 {
                *word |= bit;
                stamped.push(map as u32, target as u32);
            }
        }
        return;
    }
    for (dx, dy) in offsets {
        let tx = x + *dx as i64 * sx;
        let ty = y + *dy as i64 * sy;
        if tx < 0 || ty < 0 || tx >= nx || ty >= ny {
            continue;
        }
        let target = (ty * nx + tx) as usize;
        if marks[target / 64] & (1 << (target % 64)) == 0 {
            marks[target / 64] |= 1 << (target % 64);
            stamped.push(map as u32, target as u32);
        }
    }
}

/// KiCad connects a track to a pad when the track ends inside the pad's
/// copper. Require a little depth so rounding cannot move it outside.
fn well_inside(shape: &crate::geometry::Shape, point: crate::geometry::Point) -> bool {
    const DEPTH: f64 = 0.02;
    shape.contains(point)
        && [(DEPTH, 0.0), (-DEPTH, 0.0), (0.0, DEPTH), (0.0, -DEPTH)]
            .iter()
            .all(|(dx, dy)| shape.contains([point[0] + dx, point[1] + dy]))
}

/// Whether a track of `width` ending at `point` joins the kept copper
/// `shape` (`Board::terminal_copper`): its end overlaps the copper by at
/// least the depth `well_inside` asks of a pad.
fn joins_copper(shape: &crate::geometry::Shape, point: crate::geometry::Point, width: f64) -> bool {
    const DEPTH: f64 = 0.02;
    shape.distance_to_point(point) <= (width / 2.0 - DEPTH).max(0.0)
}

/// The nodes where a branch ends on another (a junction): `materialize`
/// ends a segment there, so a straight run of the lattice is cut into
/// segments at them.
fn junction_nodes(branches: &[Branch]) -> HashSet<Node> {
    branches
        .iter()
        .filter(|branch| !branch.nodes.is_empty())
        .flat_map(|branch| {
            let start = (branch.start_terminal == NO_TERMINAL).then(|| branch.nodes[0]);
            let end = (branch.end_terminal == NO_TERMINAL).then(|| *branch.nodes.last().unwrap());
            start.into_iter().chain(end)
        })
        .collect()
}

/// Maps every node that can host a junction to the kept branch owning it.
/// A branch's own junction end belongs to its host, not to itself.
/// A net's own stamps on a few occupancy maps, as bitsets: what the pour
/// analysis asks of every node ("is the one stamp here this net's?"),
/// without hashing the net's whole stamp list each time (a ground net
/// stamps millions of cells).
struct OwnStamps {
    /// The bitset of each map given, by map index (`NO_SLOT`: not given):
    /// a table, not a hash map, as the pour analysis asks once per node.
    slot: Vec<usize>,
    bits: Vec<Vec<u64>>,
}

const NO_SLOT: usize = usize::MAX;

impl OwnStamps {
    fn new(stamped: &Stamped, maps: &[usize], cells: usize) -> Self {
        let mut slot = vec![NO_SLOT; maps.iter().max().map_or(0, |map| map + 1)];
        let mut count = 0;
        for map in maps {
            if slot[*map] == NO_SLOT {
                slot[*map] = count;
                count += 1;
            }
        }
        let mut bits = vec![vec![0u64; cells.div_ceil(64)]; count];
        for (map, cell) in stamped.iter() {
            if let Some(&index) = slot.get(map as usize)
                && index != NO_SLOT
            {
                bits[index][cell as usize / 64] |= 1 << (cell % 64);
            }
        }
        Self { slot, bits }
    }

    /// The bitset of `map` (one of the maps given): `contains` of a cell is
    /// its bit.
    #[inline]
    fn bits_of(&self, map: usize) -> &[u64] {
        let index = self.slot[map];
        assert!(
            index != NO_SLOT,
            "map {map} is not one of the net's own stamp maps"
        );
        &self.bits[index]
    }

    /// Whether the net stamped `cell` of `map` (one of the maps given).
    #[inline]
    fn contains(&self, map: usize, cell: usize) -> bool {
        let index = self.slot[map];
        assert!(
            index != NO_SLOT,
            "map {map} is not one of the net's own stamp maps"
        );
        self.bits[index][cell / 64] & (1 << (cell % 64)) != 0
    }
}

fn junction_hosts(branches: &[Branch], keep: &[bool]) -> HashMap<Node, usize> {
    let mut hosts = HashMap::new();
    for (index, branch) in branches.iter().enumerate() {
        if !keep[index] {
            continue;
        }
        let first = (branch.start_terminal == NO_TERMINAL) as usize;
        let last = branch
            .nodes
            .len()
            .saturating_sub((branch.end_terminal == NO_TERMINAL) as usize);
        // A one-node branch between two junctions hosts nothing (the Hub
        // board: "slice index starts at 1 but ends at 0").
        if first >= last {
            continue;
        }
        for node in &branch.nodes[first..last] {
            hosts.entry(*node).or_insert(index);
        }
    }
    hosts
}

/// Experiment hook: `PCB_ROUTER_SEED` perturbs the net order and seeds the
/// history with noise, so the same board can be routed many different ways.
fn experiment_seed() -> Option<u64> {
    std::env::var("PCB_ROUTER_SEED").ok()?.parse().ok()
}

impl Scratch {
    /// The next search generation; when the 16-bit counter wraps, the
    /// marks it guards are cleared.
    fn next_generation(&mut self) -> u16 {
        if self.generation == u16::MAX {
            for node in &mut self.nodes {
                node.seen = 0;
            }
            self.own_via_near.fill(0);
            self.generation = 0;
        }
        self.generation += 1;
        self.generation
    }

    /// Clears the routed net's own-stamp mask (`Router::mask_own`).
    fn unmask_own(&mut self) {
        for bit in self.own_set.drain(..) {
            self.own_mark[bit / 64] &= !(1 << (bit % 64));
        }
        self.own_active = false;
    }
}

/// splitmix64 mapped to [0, 1).
fn unit_noise(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

fn find(parent: &mut [usize], mut element: usize) -> usize {
    while parent[element] != element {
        parent[element] = parent[parent[element]];
        element = parent[element];
    }
    element
}

/// Cells whose centre lies closer than `radius` to a node, in exact
/// nanometres: a node at exactly the radius (two tracks at exactly their
/// clearance, as a 0.4 mm pad pitch with 0.2 mm tracks and clearance
/// demands) is not covered, as KiCad accepts it.
fn disc(radius: f64, pitch: f64) -> Vec<(i32, i32)> {
    let reach = (radius / pitch).ceil() as i32 + 1;
    let pitch_nm = (pitch * 1.0e6).round() as i64;
    let radius_nm = (radius * 1.0e6).round() as i64;
    let mut offsets = Vec::new();
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let d2 = (dx as i64 * dx as i64 + dy as i64 * dy as i64) * pitch_nm * pitch_nm;
            if d2 < radius_nm * radius_nm {
                offsets.push((dx, dy));
            }
        }
    }
    offsets
}

/// Cells on the perpendicular bisector of the diagonal step from (0, 0) to
/// (1, 1) that are closer than `radius` to its middle: the only nodes a
/// diagonal step passes closer than its ends do (they lie at odd multiples
/// of half the diagonal from the middle).
fn diagonal_extra(radius: f64, pitch: f64) -> Vec<(i32, i32)> {
    let half = pitch * std::f64::consts::SQRT_2 / 2.0;
    let reach = (radius / half).ceil() as i32 + 1;
    let pitch_nm = (pitch * 1.0e6).round() as i64;
    let radius_nm = (radius * 1.0e6).round() as i64;
    let mut offsets = Vec::new();
    for k in -reach..=reach {
        // The cell (i, j) with i + j = 1 and i - j = 2k + 1.
        let (i, j) = (k + 1, -k);
        // Distance to the middle (0.5, 0.5): |i - j| * pitch / sqrt 2.
        let d2 = (2 * k as i64 + 1).pow(2) * pitch_nm * pitch_nm / 2;
        if d2 < radius_nm * radius_nm {
            offsets.push((i, j));
        }
    }
    offsets
}

/// Which nodes of a box lie inside any of a net's neck zones, a bit a node:
/// the search asks `zone_class`'s question at every step near the zones,
/// and a net with a zone at each of its narrow pads (Glasgow's ground: two
/// hundred) had each step scan them all (2 % of a dense board's
/// instructions; the fifth router round, docs/profiling.md, "Router rounds", item 5). Built for the
/// searched net at the start of each search, into the thread's scratch.
#[derive(Default)]
struct ZoneMask {
    /// The box's corner and size in nodes.
    x0: usize,
    y0: usize,
    width: usize,
    /// Row-major over the box.
    bits: Vec<u64>,
}

impl ZoneMask {
    /// The mask of `zones` over their bounding box `(x0, y0, x1, y1)`
    /// (every zone inside it).
    fn build(
        &mut self,
        zones: &[(usize, usize, usize, usize)],
        bounds: (usize, usize, usize, usize),
    ) {
        let (x0, y0, x1, y1) = bounds;
        self.x0 = x0;
        self.y0 = y0;
        self.width = x1 - x0 + 1;
        let words = (self.width * (y1 - y0 + 1)).div_ceil(64);
        self.bits.clear();
        self.bits.resize(words, 0);
        for &(zx0, zy0, zx1, zy1) in zones {
            for y in zy0..=zy1 {
                let row = (y - y0) * self.width;
                let (first, last) = (row + zx0 - x0, row + zx1 - x0);
                let (first_word, last_word) = (first / 64, last / 64);
                let low = u64::MAX << (first % 64);
                let high = u64::MAX >> (63 - last % 64);
                if first_word == last_word {
                    self.bits[first_word] |= low & high;
                } else {
                    self.bits[first_word] |= low;
                    for word in &mut self.bits[first_word + 1..last_word] {
                        *word = u64::MAX;
                    }
                    self.bits[last_word] |= high;
                }
            }
        }
    }

    /// Whether the node `(x, y)` of the box lies in a zone.
    #[inline(always)]
    fn contains(&self, x: usize, y: usize) -> bool {
        let bit = (y - self.y0) * self.width + (x - self.x0);
        self.bits[bit / 64] & (1 << (bit % 64)) != 0
    }

    fn bytes(&self) -> usize {
        self.bits.capacity() * 8
    }
}

/// `Router::class_at` for a node given by its coordinates: the neck class
/// inside one of the net's neck zones, else the net's class.
#[inline]
fn zone_class(
    class: usize,
    neck: usize,
    zones: &[(usize, usize, usize, usize)],
    x: usize,
    y: usize,
) -> usize {
    if zones
        .iter()
        .any(|&(x0, y0, x1, y1)| x >= x0 && x <= x1 && y >= y0 && y <= y1)
    {
        neck
    } else {
        class
    }
}

/// The start cells, relative to a node, of the diagonal steps that pass it
/// closer than `radius`: the node is on their bisector. Per orientation
/// (0: the step (+1, +1), 1: the step (+1, -1)).
fn diagonal_block(radius: f64, pitch: f64) -> [Vec<(i32, i32)>; 2] {
    let extra = diagonal_extra(radius, pitch);
    [
        extra.iter().map(|(i, j)| (-i, -j)).collect(),
        extra.iter().map(|(i, j)| (-i, *j)).collect(),
    ]
}

/// What a search step reads of a node on one layer for one rule class
/// (see `Router::hot`). Eight bytes (twelve until 2026-10-22): the static
/// map names a net in 16 bits (`StaticMaps::trace`), and the guard and
/// the pour cover, which few nodes have and few combinations of nets
/// make, are an index into `Router::hot_pours`.
#[derive(Clone, Copy, Default)]
struct Hot {
    history: f32,
    /// `StaticMaps::trace`: `FREE16`, `BLOCKED16` or an `owner16`.
    trace: u16,
    /// 0 where neither `guard` nor `covered` holds a net and no pin-row
    /// gap lies (`Router::pin_row`); else the index of the triple (guard,
    /// cover, gap) in `Router::hot_pours`, or `HOT_POURS_MAPS` where the
    /// table is full and the per-layer maps are to be read.
    pour: u16,
}

/// `Hot::pour` where the pair is read from `Router::guard` and
/// `Router::covered` (a table of more pairs than 16 bits index).
const HOT_POURS_MAPS: u16 = u16::MAX;

/// `Router::hot_of` of a class without records.
const NO_HOT: usize = usize::MAX;

/// `Router::via_cover` where the per-layer maps must be read.
const VIA_COVER_MIXED: u32 = u32::MAX;

/// A* state of one lattice node and layer, kept together: a search step
/// reads and writes them all, one cache line instead of five.
#[derive(Clone, Copy, Default)]
struct SearchNode {
    cost: f32,
    /// Where the node is in the search (with `seen` of the search's
    /// generation; else nowhere): its key's slot in the open list
    /// (`SearchHeap`, which keeps it), `SLOT_CLOSED` once expanded, or
    /// `SLOT_UNQUEUED` for a target not reached yet. The slot lets a better
    /// key for a queued node move its entry instead of queueing another
    /// (since 2026-10-27: 39 to 41 % of the pops were such stale entries;
    /// the third router round, docs/profiling.md, "Router rounds", item 3); it took the closed mark
    /// and the target mark's bytes, so a node stays 12 bytes.
    slot: u32,
    /// The search generation that last reached the node: 16 bits (a
    /// thread's scratch is the biggest part of a large board's footprint),
    /// cleared when the counter wraps.
    seen: u16,
    parent: u8,
    /// Bits 0 to 6: steps along the path from the last node arrived at
    /// through a via or from a source (0 there; at most 127), set with
    /// `parent`: the hop test (`hops_from_a_via`) walks back only where a
    /// via can lie within its reach (since 2026-10-25, docs/profiling.md, "Router rounds", item 1;
    /// a count that stops at 127 is still a lower bound: beyond it the
    /// walk answers). Bit 7 (`TARGET_MARK`): the node is a target of the
    /// search (with `seen`).
    since_via: u8,
}

/// `SearchNode::slot` of an expanded node.
const SLOT_CLOSED: u32 = u32::MAX;
/// `SearchNode::slot` of a target the search has not reached yet.
const SLOT_UNQUEUED: u32 = u32::MAX - 1;
/// `SearchNode::since_via`'s bit marking a target.
const TARGET_MARK: u8 = 0x80;
/// `SearchNode::since_via`'s step count.
const SINCE_VIA_STEPS: u8 = 0x7f;

impl SearchNode {
    /// Whether the search of `generation` expanded the node.
    #[inline(always)]
    fn closed(&self, generation: u16) -> bool {
        self.seen == generation && self.slot == SLOT_CLOSED
    }

    /// Whether the node is a target of the search of `generation`.
    #[inline(always)]
    fn is_target(&self, generation: u16) -> bool {
        self.target_bit(generation) != 0
    }

    /// `TARGET_MARK` where the node is a target of the search of
    /// `generation`, else 0 (to keep while its other fields change).
    #[inline(always)]
    fn target_bit(&self, generation: u16) -> u8 {
        if self.seen == generation {
            self.since_via & TARGET_MARK
        } else {
            0
        }
    }
}

// The slot took the closed and target marks' bytes: a node stays 12 bytes
// (a thread's scratch is the biggest part of a large board's footprint;
// the `memory:` line, which sizes the ladder's routers, counts 12).
const _: () = assert!(std::mem::size_of::<SearchNode>() == 12);

/// Per-thread search state: A* arrays, generation marks and counters.
#[derive(Default)]
pub struct Scratch {
    nodes: Vec<SearchNode>,
    /// The routed net's tree, which lives across the searches of one net:
    /// its nodes, with the terminal of each (`NO_TERMINAL` for a track).
    tree: StateMap,
    own_via_near: Vec<u16>,
    /// The search's open list, kept for its capacity.
    heap: SearchHeap,
    /// Bits per (class or neck class, map kind, cell): set for the routed
    /// net's own stamps while its search is to ignore them (see `mask_own`;
    /// a bit per entry, cleared again from `own_set`, so a thread's mask
    /// costs megabytes, not a word per cell and map).
    own_mark: Vec<u64>,
    own_set: Vec<usize>,
    /// Per (layer, tile) of the routed net's class: how many of the tile's
    /// claimed cells are the net's own (masked like `own_mark`).
    own_claimed: Vec<u32>,
    /// Whether `own_mark` holds the routed net's stamps.
    own_active: bool,
    generation: u16,
    corridor: Option<Vec<bool>>,
    /// The searched net's neck zones as a mask (`ZoneMask`), rebuilt by
    /// each search of a net with zones.
    neck_mask: ZoneMask,
    /// The tile planner's arrays (`plan_corridor`), started afresh by each
    /// plan.
    planner: planner::PlannerArrays,
    expansions: u64,
    searches: u64,
    /// Searches (and their expansions) that ran without a corridor.
    open_searches: u64,
    open_expansions: u64,
    /// Searches that found no path at all.
    failed_searches: u64,
    /// The pour analyses' work in nanoseconds of an idle machine
    /// (`pour_analysis_nanos`, `POUR_NODE_NANOS`), counted from `&self`
    /// (the analysis does not mutate the router).
    pour_units: std::sync::atomic::AtomicU64,
    /// Wall nanoseconds of those analyses (for the profile only).
    pour_nanos: std::sync::atomic::AtomicU64,
    /// Items the fill probes (`fill::FillProbe`: the pour analysis's
    /// spoke tests) put in their index and looked at.
    probe_ops: std::sync::atomic::AtomicU64,
    /// The fill probes' queries (a brush centre tested against the index)
    /// and the polygon vertices their shape tests went through.
    probe_queries: std::sync::atomic::AtomicU64,
    probe_vertices: std::sync::atomic::AtomicU64,
}

impl Scratch {
    fn counters(&self) -> [u64; 5] {
        [
            self.searches,
            self.expansions,
            self.open_searches,
            self.open_expansions,
            self.failed_searches,
        ]
    }

    /// What its arrays hold now (the memory profile).
    fn held_bytes(&self) -> usize {
        self.nodes.capacity() * std::mem::size_of::<SearchNode>()
            + self.own_via_near.capacity() * 2
            + self.heap.bytes()
            + self.own_mark.capacity() * 8
            + self.own_set.capacity() * 8
            + self.own_claimed.capacity() * 4
            + self.corridor.as_ref().map_or(0, Vec::capacity)
            + self.neck_mask.bytes()
            + self.planner.bytes()
    }

    fn fits(&self, states: usize, cells: usize) -> bool {
        self.nodes.len() == states && self.own_via_near.len() == cells
    }

    /// What the per-node arrays of a lattice of `states` take once a
    /// search allocated them (`ensure`): a router allocates its scratch on
    /// its first search, and one that never searches (the pour measure of
    /// a finished board) none.
    fn bytes_for(states: usize, cells: usize) -> usize {
        states * std::mem::size_of::<SearchNode>() + cells * 2
    }

    /// Moves the search state (the arrays and the generation their marks
    /// belong to) out, for a parallel batch to lend (`ScratchPool`); the
    /// counters stay.
    fn take_arrays(&mut self) -> Scratch {
        let counters = self.clone();
        std::mem::replace(self, counters)
    }

    /// Takes the search state of `arrays` (see `take_arrays`), keeping
    /// this scratch's counters.
    fn restore_arrays(&mut self, arrays: Scratch) {
        let counters = std::mem::replace(self, arrays);
        let Scratch {
            nodes,
            tree,
            own_via_near,
            heap,
            own_mark,
            own_set,
            own_claimed,
            own_active,
            generation,
            corridor,
            ..
        } = std::mem::take(self);
        *self = Scratch {
            nodes,
            tree,
            own_via_near,
            heap,
            own_mark,
            own_set,
            own_claimed,
            own_active,
            generation,
            corridor,
            ..counters.clone()
        };
    }

    /// Takes the arrays for a lattice of `states` (a copy has none): the
    /// process's idle arrays of that lattice (`IDLE_ARRAYS`) when there
    /// are, else new ones. The mask of the routed net's own stamps
    /// (`mask_own`, set before the search takes its arrays), the counters
    /// and the rest stay.
    fn ensure(&mut self, states: usize, cells: usize) {
        if !self.fits(states, cells) {
            let arrays = SearchArrays::take(states, cells).unwrap_or_else(|| SearchArrays {
                nodes: vec![SearchNode::default(); states],
                own_via_near: vec![0; cells],
                heap: SearchHeap::default(),
                generation: 0,
            });
            ARRAYS_IN_USE.fetch_add(arrays.bytes(), std::sync::atomic::Ordering::Relaxed);
            self.nodes = arrays.nodes;
            self.own_via_near = arrays.own_via_near;
            self.heap = arrays.heap;
            self.generation = arrays.generation;
        }
    }

    /// Gives the arrays of the lattice (`ensure`) back to the process's
    /// idle ones, after a net's search (`Router::route_net`): a router
    /// holds them only while it searches. Until 2026-10-26 every router
    /// kept its own and a spare per search thread of its parallel batches
    /// for as long as it lived: the four probes of video held eight, 878
    /// of their 3292 MB, while at most the search threads' worth were in
    /// use at once.
    fn release(&mut self) {
        if !self.nodes.is_empty() {
            let arrays = SearchArrays {
                nodes: std::mem::take(&mut self.nodes),
                own_via_near: std::mem::take(&mut self.own_via_near),
                heap: std::mem::take(&mut self.heap),
                generation: self.generation,
            };
            // (Its heap may have grown in the search.)
            ARRAYS_IN_USE.fetch_sub(
                arrays
                    .bytes()
                    .min(ARRAYS_IN_USE.load(std::sync::atomic::Ordering::Relaxed)),
                std::sync::atomic::Ordering::Relaxed,
            );
            SearchArrays::give(arrays);
        }
    }
}

/// A search's per-node arrays with the generation their marks belong to
/// (`Scratch::ensure`, `Scratch::release`). Any search may take any
/// arrays of its lattice: a search reads only marks of its own
/// generation, and the generation travels with the marks (a parallel
/// batch's jobs took any of the batch's scratches before).
struct SearchArrays {
    nodes: Vec<SearchNode>,
    own_via_near: Vec<u16>,
    heap: SearchHeap,
    generation: u16,
}

/// The process's idle search arrays, of every lattice a live router has
/// (`LatticeUser`), at most as many of a lattice as searches of it ran at
/// once.
static IDLE_ARRAYS: std::sync::Mutex<Vec<SearchArrays>> = std::sync::Mutex::new(Vec::new());

/// The bytes of the search arrays taken (`Scratch::ensure`) and not given
/// back yet (the memory profile).
static ARRAYS_IN_USE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many live routers use each lattice (states, cells): the idle arrays
/// of a lattice go when its last router does.
static LATTICE_USERS: std::sync::Mutex<Vec<((usize, usize), usize)>> =
    std::sync::Mutex::new(Vec::new());

impl SearchArrays {
    fn take(states: usize, cells: usize) -> Option<Self> {
        let mut idle = IDLE_ARRAYS
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let index = idle.iter().rposition(|arrays| {
            arrays.nodes.len() == states && arrays.own_via_near.len() == cells
        })?;
        Some(idle.swap_remove(index))
    }

    fn give(arrays: Self) {
        let key = (arrays.nodes.len(), arrays.own_via_near.len());
        let used = LATTICE_USERS
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .iter()
            .any(|(lattice, users)| *lattice == key && *users > 0);
        // Arrays of a lattice no live router has (a scratch outliving its
        // router) are freed.
        if used {
            IDLE_ARRAYS
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(arrays);
        }
    }

    fn bytes(&self) -> usize {
        self.nodes.capacity() * std::mem::size_of::<SearchNode>()
            + self.own_via_near.capacity() * 2
            + self.heap.bytes()
    }

    /// The bytes the idle arrays and those in use hold (the memory
    /// profile; the heaps in use as they were taken).
    pub(crate) fn all_bytes() -> usize {
        IDLE_ARRAYS
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .iter()
            .map(Self::bytes)
            .sum::<usize>()
            + ARRAYS_IN_USE.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// Frees the process's idle search arrays (`IDLE_ARRAYS`), of every
/// lattice, and returns the bytes they held. The next search of a lattice
/// allocates its arrays again (`Scratch::ensure`): a search reads only
/// marks of its own generation, so fresh arrays search as the idle ones
/// would. For the points where the searches that ran side by side are
/// over and fewer run next (the placement race's probes before the ripped
/// count and the kept route): the idle arrays stayed with the lattice as
/// long as any router of it lived, as many sets as searches ever ran at
/// once (three probes on two threads: five).
pub fn release_idle_search_arrays() -> usize {
    let idle = std::mem::take(
        &mut *IDLE_ARRAYS
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()),
    );
    let bytes = idle.iter().map(SearchArrays::bytes).sum();
    // Freed outside the lock.
    drop(idle);
    bytes
}

/// A router's claim on its lattice's idle search arrays (`IDLE_ARRAYS`):
/// counted while the router lives, its copies too.
struct LatticeUser((usize, usize));

impl LatticeUser {
    fn new(lattice: (usize, usize)) -> Self {
        let mut users = LATTICE_USERS
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        match users.iter_mut().find(|(key, _)| *key == lattice) {
            Some((_, count)) => *count += 1,
            None => users.push((lattice, 1)),
        }
        Self(lattice)
    }
}

impl Clone for LatticeUser {
    fn clone(&self) -> Self {
        Self::new(self.0)
    }
}

impl Drop for LatticeUser {
    fn drop(&mut self) {
        let last = {
            let mut users = LATTICE_USERS
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let Some(index) = users.iter().position(|(key, _)| *key == self.0) else {
                return;
            };
            users[index].1 -= 1;
            let last = users[index].1 == 0;
            if last {
                users.swap_remove(index);
            }
            last
        };
        if last {
            // Freed outside the lock.
            let gone: Vec<SearchArrays> = {
                let mut idle = IDLE_ARRAYS
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner());
                let (gone, kept) = std::mem::take(&mut *idle)
                    .into_iter()
                    .partition(|arrays| (arrays.nodes.len(), arrays.own_via_near.len()) == self.0);
                *idle = kept;
                gone
            };
            drop(gone);
        }
    }
}

impl Clone for Scratch {
    /// A copy keeps the counters only: the arrays are the transient state
    /// of one search or one net and are allocated again on first use
    /// (`ensure`). Every copy of a router (a snapshot to go back to, the
    /// layout's trial moves) carried a search scratch of the board's size.
    fn clone(&self) -> Self {
        Self {
            expansions: self.expansions,
            searches: self.searches,
            open_searches: self.open_searches,
            open_expansions: self.open_expansions,
            failed_searches: self.failed_searches,
            pour_units: std::sync::atomic::AtomicU64::new(
                self.pour_units.load(std::sync::atomic::Ordering::Relaxed),
            ),
            pour_nanos: std::sync::atomic::AtomicU64::new(
                self.pour_nanos.load(std::sync::atomic::Ordering::Relaxed),
            ),
            probe_ops: std::sync::atomic::AtomicU64::new(
                self.probe_ops.load(std::sync::atomic::Ordering::Relaxed),
            ),
            probe_queries: std::sync::atomic::AtomicU64::new(
                self.probe_queries
                    .load(std::sync::atomic::Ordering::Relaxed),
            ),
            probe_vertices: std::sync::atomic::AtomicU64::new(
                self.probe_vertices
                    .load(std::sync::atomic::Ordering::Relaxed),
            ),
            ..Self::default()
        }
    }
}

/// Per rule class: whether some search runs with it (a net's class or the
/// neck class of one). The other classes are pour brushes, read only by
/// the pour model (their static trace, fill and edge maps, their trace and
/// diagonal occupancy).
fn searched_classes(board: &Board, neck_of: &[Option<usize>]) -> Vec<bool> {
    let mut searched = vec![false; board.classes.len()];
    for net in &board.nets {
        searched[net.class] = true;
        if let Some(neck) = neck_of[net.class] {
            searched[neck] = true;
        }
    }
    searched
}

/// The search scratches the jobs of a parallel batch take and give back
/// (`Router::lend_scratches`): the router's own and its spares, one a
/// thread at most. Until 2026-10-22 every pool thread kept a scratch of
/// its own in a thread local, beside the router's and after the router
/// was gone (one thread: two scratches of the board's size, katia 143 MB
/// each, jiran-ble-lite at 0.05 mm 343).
struct ScratchPool(std::sync::Mutex<Vec<Scratch>>);

impl ScratchPool {
    /// Runs `body` with a scratch of the pool (a new one when every
    /// scratch is in use; `route_net` allocates its arrays).
    fn with<T>(&self, body: impl FnOnce(&mut Scratch) -> T) -> T {
        let mut scratch = self
            .0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .pop()
            .unwrap_or_default();
        let value = body(&mut scratch);
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push(scratch);
        value
    }
}

/// A router's spare search scratches, kept between its parallel batches
/// (`ScratchPool`). A copy of the router has none.
#[derive(Default)]
struct SpareScratches(Vec<Scratch>);

impl Clone for SpareScratches {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// Called with the iteration and a snapshot after each negotiation
/// iteration (`Router::set_frame_hook`).
pub type FrameHook = Arc<dyn Fn(usize, &RoutingResult) + Send + Sync>;

/// A pad's spoke corridors (`Router::spoke_corridors`): the layer, the net,
/// the cells of each of its four corridors (the spoke's own strip first)
/// and how many cells of each that strip is.
type SpokeCorridors = (usize, NetId, [Vec<usize>; 4], [usize; 4]);

/// A lattice window: the first and last column and row (inclusive).
type CellWindow = (usize, usize, usize, usize);

/// A pad the spoke model checks (`Router::kicad_spokes`): its terminal,
/// the pad, its anchor, the layers it is checked on and those of them on
/// which it lies inside its terminal's pad.
type SpokePad = (
    usize,
    usize,
    crate::geometry::Point,
    std::collections::BTreeSet<usize>,
    std::collections::BTreeSet<usize>,
);

/// The via spans of a board that allows them (`Board::via_spans`;
/// docs/router.md, "Blind, buried and micro vias"): a via
/// between two layers takes the shortest allowed span holding both, and is
/// copper only there. Each class has a via map per layer as well
/// (`Router::via_layer_map`, after the diagonal maps): where that layer's
/// copper keeps a via of the class out. The class's via map stays the
/// union of every layer's (what a through via meets).
#[derive(Clone, Debug)]
pub(crate) struct SpanModel {
    layers: usize,
    /// Every layer (a through via's).
    all: LayerMask,
    /// Per pair of layers (`a * layers + b`): the layers the via joining
    /// them pierces (all of them for a through via).
    pair_mask: Vec<LayerMask>,
    /// Per net: whether its vias take spans. A net with a pour keeps
    /// through vias: the pour model joins its vias to its planes on every
    /// layer.
    nets: Vec<bool>,
    /// The first per-layer via map.
    base: usize,
}

impl SpanModel {
    pub(crate) fn new(board: &Board, base: usize) -> Option<Self> {
        let layers = board.layer_count;
        if board.via_spans.is_empty() || layers < 3 {
            return None;
        }
        let all = board.all_layers();
        let mut pair_mask = vec![all; layers * layers];
        for a in 0..layers {
            for b in 0..layers {
                if let Some(span) = board.via_span(a, b) {
                    pair_mask[a * layers + b] = span.mask();
                }
            }
        }
        let mut nets = vec![true; board.nets.len()];
        for plane in &board.planes {
            if let Some(flag) = nets.get_mut(plane.net as usize) {
                *flag = false;
            }
        }
        Some(Self {
            layers,
            all,
            pair_mask,
            nets,
            base,
        })
    }

    /// The layers a via of `net` joining `a` and `b` pierces.
    #[inline(always)]
    pub(crate) fn mask(&self, net: NetId, a: usize, b: usize) -> LayerMask {
        if self.nets.get(net as usize).copied().unwrap_or(false) {
            self.pair_mask[a * self.layers + b]
        } else {
            self.all
        }
    }

    /// Every layer.
    #[inline(always)]
    pub(crate) fn all(&self) -> LayerMask {
        self.all
    }

    #[inline(always)]
    pub(crate) fn takes_spans(&self, net: NetId) -> bool {
        self.nets.get(net as usize).copied().unwrap_or(false)
    }

    /// The span a via of `net` joining the layers of `mask` (the layers its
    /// chain at one cell visits) takes, as its layers: the shortest
    /// allowed span holding the lowest and the highest.
    pub(crate) fn chain_mask(&self, net: NetId, visited: LayerMask) -> LayerMask {
        let low = visited.trailing_zeros() as usize;
        let high = (LayerMask::BITS - 1 - visited.leading_zeros()) as usize;
        self.mask(net, low, high)
    }
}

/// The layers the via chain at `nodes[index]`'s cell visits: the nodes
/// before and after it at that cell (a via joins the first and the last).
fn chain_layers(nodes: &[Node], index: usize) -> LayerMask {
    let cell = nodes[index].cell;
    let mut visited: LayerMask = 0;
    for node in nodes[..=index].iter().rev() {
        if node.cell != cell {
            break;
        }
        visited |= 1 << node.layer;
    }
    for node in &nodes[index..] {
        if node.cell != cell {
            break;
        }
        visited |= 1 << node.layer;
    }
    visited
}

#[derive(Clone)]
pub struct Router {
    board: Board,
    config: Config,
    grid: Grid,
    /// Shared by the copies of a router (they change only with the board,
    /// in `update`, which replaces them).
    statics: Arc<Vec<StaticMaps>>,
    /// Whether another router (or a hold) built `statics`
    /// (`shared_statics`): the work this process did for them is not this
    /// router's (`physical_build_work`); its charge is the same either way
    /// (`build_work`, `shared_build`).
    statics_shared: bool,
    /// The static maps' key when they are shared (`statics_key`): the
    /// pour masks held for them are this router's too.
    statics_key: Option<u128>,
    /// `prepare::pour_masks_key` of `statics_key` and the board, once
    /// asked (`Router::pour_masks_key`).
    pour_masks_key: std::sync::OnceLock<u128>,
    /// The board's planes by outline (`Board::planes_by_outline`), made
    /// when first asked.
    plane_outlines: std::sync::OnceLock<Arc<crate::board::PlanesByOutline>>,
    /// Dynamic occupancy, `[class * (layers + 1) + layer]`; index `layers`
    /// is the via map. A value counts the nets forbidding that class there
    /// (a byte a count, `Occupancy`). After the class maps follow the diagonal maps (see `diagonal_map`):
    /// the cells from which a diagonal step of that class would pass a
    /// node too closely.
    occupancy: Occupancy,
    /// The via spans, where the board allows them (`SpanModel`).
    spans: Option<Arc<SpanModel>>,
    /// Bits per (map, cell): set while one net is stamped, so that a cell
    /// two offsets reach counts once; cleared again from the stamped list.
    stamp_mark: Vec<u64>,
    history: Vec<Vec<f32>>,
    /// `stamps[net class][variant * classes + querying class]`, the
    /// variant the layer's (`Router::stamps_on`; one variant without
    /// layer-qualified rules).
    stamps: Vec<Vec<Stamps>>,
    nets: Vec<NetState>,
    direction_cost: Vec<[f32; 8]>,
    /// Cleanup routes by pure geometry: no history, no preferred axes.
    cleanup: bool,
    /// Coarse tiles of `TILE` x `TILE` nodes, per occupancy map: how many
    /// nodes are currently claimed, and (per class and layer) how many are
    /// routable at all.
    tiles_x: usize,
    tiles_y: usize,
    tile_claimed: Vec<Vec<u32>>,
    tile_routable: Vec<Vec<u32>>,
    /// Per layer (last entry: vias): where conflicts kept happening, so the
    /// corridor planner learns to send some nets another way.
    tile_history: Vec<Vec<f32>>,
    /// Per layer and node: the pour net (as `owner16`) whose pad needs the
    /// surrounding copper for its thermal spokes; other nets pay to pass
    /// (16 bits since 2026-10-23, as the search records hold it).
    guard: Vec<Vec<u16>>,
    /// Per node: bit 0 when any layer's `covered`, bit 1 when any layer's
    /// `guard` holds a net there, bit 2 in the pin field (`pin_field`). A
    /// via step skips the maps of the bits not set.
    via_marks: Vec<u8>,
    /// Per node with bit 0 of `via_marks`: the one pour net covering it
    /// (`owner`, low 16 bits) and the layers it covers (bits 16 to 30),
    /// or `VIA_COVER_MIXED` where several nets cover it or the board has
    /// more than 15 layers (a via step then reads `covered` per layer).
    /// A via step reads one word for what were up to a cache line a layer.
    /// Empty when no layer has a `covered` map.
    via_cover: Vec<u32>,
    /// Per node with bit 2 of `via_marks`: the pin field (`pin_field.rs`),
    /// what a via standing there takes from the contested pads around it.
    /// Bits 0 to 7 the sum of the shares in 32nds of a pad, then twice a
    /// net (an `owner16`) and its share: the two nets with the largest
    /// shares, whose own vias do not pay for them. Empty until an
    /// iteration ends with a contested pad.
    pin_field: Vec<u64>,
    /// The nodes of `pin_field` that are not 0.
    pin_field_cells: Vec<u32>,
    /// `pin_field::PIN_FIELD_COST` (a field for the tests, which route
    /// without the price).
    pin_field_cost: f32,
    /// Per layer and node: the pour (as `owner16`) covering the node, if
    /// any.
    covered: Vec<Vec<u16>>,
    /// Per set of records (`hot_of`) and layer (index `set * layers +
    /// layer`), per node: what a search step reads of the static map, the
    /// thermal guard, the pour cover and the history, in one record. A big
    /// board's search is bound by memory (PolyKybd's 9.4M-state lattice
    /// ran at 0.65M expansions a second against 3M on a small one); one
    /// cache line per neighbour instead of four. Kept in step with
    /// `history`. Only the static map's value depends on the class: the
    /// classes of one static trace map share a set, and a neck class (no
    /// net of its own) has none: a search step into a neck zone reads its
    /// net class's record and the neck's static map (until 2026-10-23 a
    /// set per searched class: katia 730 MB, 365 now).
    hot: Vec<Vec<Hot>>,
    /// Per rule class: its set of `hot` records, `NO_HOT` for a class no
    /// net has.
    hot_of: Vec<usize>,
    /// The (guard, cover, pin-row gap) triples `Hot::pour` indexes:
    /// guard and cover as `owner`s in 16 bits, the gap as an index into
    /// `pin_row_nets`; entry 0 is (0, 0, 0).
    hot_pours: Vec<(u16, u16, u16)>,
    /// Per layer: the nodes in a pin-row gap (`Board::pin_row_gaps`) and
    /// the gap's index into `pin_row_nets`, sorted by cell (empty with
    /// `pin_row_cost` 0).
    pin_row: Vec<Vec<(u32, u16)>>,
    /// Per pin-row gap: its two pads' nets as `owner`s (0 for none);
    /// entry 0 is no gap.
    pin_row_nets: Vec<(u32, u32)>,
    /// Per entry of `pin_row_nets`: the search's cost of a step into one
    /// of its nodes by another net (`pin_row_cost`; 0 for a gap
    /// `PinRowGap::cleanup_only`).
    pin_row_costs: Vec<f32>,
    /// `pin_row_costs` in the clean-up's searches (`cleanup_rows`): every
    /// gap's `pin_row_cost`.
    pin_row_cleanup_costs: Vec<f32>,
    /// The search and the clean-up's comparison charge
    /// `pin_row_cleanup_costs`: set by the clean-up (`clean_up`, not the
    /// via reduction's) and the bend round, not by the negotiation, the
    /// repairs or the spoke repairs.
    cleanup_rows: bool,
    /// Per layer and tile: share of the tile under some pour.
    tile_covered: Vec<Vec<f32>>,
    /// Per layer: cost factor for cutting a pour there. Relative to the
    /// least covered layer, so a board poured on every layer has no penalty.
    layer_cut: Vec<f32>,
    /// Per layer and node: what a cut there severs of the pour covering
    /// it, 0 to 255 (`refresh_sever`; empty for a layer without pours or
    /// with `pour_integrity` 0).
    sever: Vec<Vec<u8>>,
    /// `SEVER_COST * pour_integrity / 255`: the factor a level adds.
    sever_scale: f32,
    /// `copper_changes` when `sever` was last computed.
    sever_at: Option<u64>,
    /// The search expansions when `sever` was last computed.
    sever_expansions: u64,
    /// Counts every stamp and unstamp of a net: copper changed.
    copper_changes: u64,
    /// What computing the pour masks of the pours not connected (pour
    /// nets as tracks) for `covered` counted (`BuildCounts`).
    cover_mask_counts: [u64; 2],
    /// Per layer: an exclusive plane there (other nets' tracks may not run
    /// on its covered nodes).
    exclusive: Vec<bool>,
    /// Per rule class: the class with the neck width instead of the track
    /// width (an added class), if the track is wider.
    neck_of: Vec<Option<usize>>,
    /// The rules beyond the net classes, resolved against the board's
    /// split classes (`Config::net_rules`); `None` without them.
    class_rules: Option<Arc<ClassRules>>,
    /// Per rule class: whether a search runs with it (see
    /// `searched_classes`). The others (pour brushes) have no `hot`
    /// records and no via owners or free-layer words in their static maps.
    searched: Vec<bool>,
    /// Per layer: step cost multiplier while a plane skeleton is routed
    /// (empty otherwise).
    layer_bias: Vec<f32>,
    /// Per net: its preferred copper layers (`Config::layer_preferences`;
    /// 0: none, and empty without any).
    preferred_layers: Vec<LayerMask>,

    scratch: Scratch,
    /// The scratches beyond `scratch` that parallel batches used.
    spare_scratches: SpareScratches,
    profile: Profile,
    /// While the via reduction runs (its negotiations are its own phase).
    in_via_reduction: bool,
    /// Which of its searches a hard route makes while the trouble
    /// repair routes its victims again (`TroubleSettings::local`);
    /// `HardScope::Full` elsewhere.
    hard_scope: HardScope,
    /// While a layout's trial (`reroute` without the polish) finishes:
    /// the trouble-makers' repair waits for the board kept.
    in_trial: bool,
    /// Whether the negotiation running is a probe's (`probe`).
    in_probe: bool,
    /// The rest of the iteration a probe's work limit cut (`probe`), for
    /// `resume` to finish first.
    cut_iteration: Option<negotiate::CutIteration>,
    /// `RoutingResult::manual_spokes_work`.
    manual_spokes_work: f64,
    /// `RoutingResult::build_work`: this router's build, modelled
    /// (`BuildCounts::work_seconds`).
    build_work: f64,
    /// `RoutingResult::first_iteration_expansions` (0 before it).
    first_iteration_expansions: u64,
    search_seconds: f64,
    /// Wall time of the last full negotiation.
    negotiation_seconds: f64,
    /// The price of sharing where the last negotiation stopped.
    present_reached: f32,
    /// Negotiation gave up early: a quarter of the nets found no path at
    /// all. The polish is skipped then; the ladder's next rung is what
    /// matters.
    hopeless: bool,
    /// Why the last negotiation (not the via reduction's) ended
    /// (`RoutingResult::negotiation_stop`); empty before one.
    negotiation_stop: &'static str,
    stamp_seconds: f64,
    iterations: usize,
    /// Nets in conflict after the last negotiation iteration.
    last_conflicted: Vec<NetId>,
    /// The nets the last `finish`'s hard repair took up
    /// (`Diagnostics::repair`), and those its budget left out
    /// (`resolve_remaining`'s last call).
    repair_entries: Vec<RepairEntry>,
    repair_skipped: Vec<(NetId, &'static str)>,
    /// The nets `resolve_remaining`'s last call routed hard and left
    /// incomplete, with where their search gave up
    /// (`NetState::hard_failure`).
    repair_failed: Vec<(NetId, &'static str)>,
    /// Per net and terminal, why the last `finish` left it open where it
    /// is open (`OpenReason`, `open.rs`); empty before a finish.
    open_reasons: Vec<Vec<OpenReason>>,
    /// The nets the negotiation gave up (`give_up_round`), in the order
    /// they went (`Diagnostics::released`).
    released: Vec<ReleasedNet>,
    /// The link probe while it runs (`give_up.rs`, `LinkProbe`).
    link_probe: Option<Box<give_up::LinkProbe>>,
    /// The work of a link probe whose route started again (`restart_without`):
    /// what it cost to learn which links stand.
    link_probe_seconds: f64,
    /// Called after every negotiation iteration with the routing as it
    /// stands (animations, diagnostics).
    frame_hook: Option<FrameHook>,
    /// Per obstacle with a polygon of many corners, its parts as the fill
    /// probe measures them (`probe_shape`): built on a probe's first
    /// question, shared by the router's copies, new with a new board.
    probe_shapes: Arc<std::sync::OnceLock<FastMap<usize, Vec<fill::ProbePart>>>>,
    /// This router's entry in the memory profile (`mem_profile`).
    mem_token: crate::mem_profile::Token,
    /// This router's claim on its lattice's idle search arrays.
    _lattice_user: LatticeUser,
}

pub fn route(board: &Board, config: &Config) -> RoutingResult {
    Router::new(board, config).run()
}

#[cfg(test)]
mod corridor_tests;
#[cfg(test)]
mod open_tests;
#[cfg(test)]
mod rule_tests;
#[cfg(test)]
mod span_tests;
#[cfg(test)]
mod tests;

/// The searches of a hard route (`Router::hard_scope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HardScope {
    /// The corridors, then the window and the board.
    Full,
    /// The corridors only.
    Corridors,
    /// The window only, not the corridors (searched already).
    Window,
}
