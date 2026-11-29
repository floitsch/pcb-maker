// Copyright (C) 2026 Toit contributors.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! Escape demand (`Problem::escape`, on by default, docs/placer.md "Escape
//! demand"): where a part's tracks leave its body, and whether the channel
//! between two parts can carry them.
//!
//! A pad's net leaves the body through the side on the cheapest way to the
//! net's nearest pad on another part (under the body costs twice), so a
//! part's demand on a side is the number of its nets leaving there,
//! recomputed from the parts' current positions. Two parts on one board
//! side whose bodies face each other across a gap form a channel: the
//! tracks leaving the facing stretches of both (except those going to the
//! other part, which cross the gap) must run along it, and it holds the
//! gap over the track pitch times the routable layers. Demand over that
//! capacity is the channel's overflow, attributed to both parts. A side
//! facing the board edge or a part without demand towards it costs
//! nothing.
//!
//! The global placement inflates each part's charge on a side by that
//! side's demand (`inflation`), the rotation choice prefers the angle that
//! points the dense sides at free space when the wirelength is close
//! (`orient::escape_blocking`), and the legaliser and the refinement add
//! the overflow a move causes to its cost (`EscapeState`). The refinement
//! corrects the estimate by a measured version: the global route's
//! overflow attribution per part (`Escape::measured`), evaluated again
//! every `measure_every` kept moves.

use crate::buckets::Grid;
use crate::problem::{Point, Pose, Problem};
use std::sync::Arc;

/// One measurement of the placement's global route: per component the
/// overflow attributed to it, and the placement work it counts.
pub type MeasuredSession = Box<dyn FnMut(&[Pose]) -> Option<(Vec<f64>, u64)> + Send>;
/// Opens a measuring session (each keeps its own incremental route).
pub type MeasuredFactory = dyn Fn() -> MeasuredSession + Send + Sync;

/// The lowering's escape fact and its settings.
#[derive(Clone)]
pub struct Escape {
    /// Track pitch (width plus clearance), mm.
    pub pitch: f64,
    /// Layers a channel's tracks may use.
    pub layers: f64,
    /// Per net: its escapes count (not carried by a pour, two pins or
    /// more).
    pub counted: Vec<bool>,
    /// Millimetres of wirelength one track of channel overflow costs in
    /// the legaliser and the refinement.
    pub weight: f64,
    /// Factor on the global placement's charge inflation (a side's demand
    /// times the pitch over the layers).
    pub inflate: f64,
    /// The rotation choice: angles within this share of the shortest
    /// wirelength are ranked by how free their dense sides face.
    pub turn_tolerance: f64,
    /// The measured version (the global route's attribution), if any.
    pub measured: Option<Arc<MeasuredFactory>>,
    /// Kept refinement moves between two measurements.
    pub measure_every: usize,
    /// Per part and pin: the side (own frame, -x, +x, -y, +y) a walled
    /// pad leaves through (`walled_pins`), `None` for the others. Empty
    /// (or a part's list empty): no walled pads.
    pub walled: Vec<Vec<Option<usize>>>,
}

impl std::fmt::Debug for Escape {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Escape")
            .field("pitch", &self.pitch)
            .field("layers", &self.layers)
            .field("weight", &self.weight)
            .field("inflate", &self.inflate)
            .field("turn_tolerance", &self.turn_tolerance)
            .field("measured", &self.measured.is_some())
            .field("measure_every", &self.measure_every)
            .finish()
    }
}

impl Escape {
    /// Track room per track of demand, mm.
    pub fn track_room(&self) -> f64 {
        self.pitch / self.layers.max(1.0)
    }
}

/// Channels wider than this are no channels (other parts lie between).
pub const CHANNEL_REACH: f64 = 5.0;

/// Sides of an axis-aligned body: towards -x, +x, -y, +y.
pub const SIDES: usize = 4;

/// Where one of a part's nets leaves its body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exit {
    pub side: usize,
    /// The exit's coordinate along its side (y for the x sides, x for the
    /// y sides).
    pub along: f64,
    /// The part the net's nearest other pad belongs to.
    pub target: usize,
    /// The pad is walled (`walled_pins`): this side is its only way out.
    pub walled: bool,
}

/// Which of a part's pins are walled, and the side (own frame) each
/// leaves through: a pad in a row (a pad of the part beside it closer
/// than `between`, a track and its two clearances: no track passes) with
/// no via site inward (less than `via_room`, a via and its two
/// clearances, between its inner end and the part's next pad that way: a
/// QFN's ring 0.2 mm off its thermal pad). Such a pad has one way out on
/// its layer, straight outward, and what stands there closes it
/// (docs/experiments/escape-room.md). By the pads' boxes
/// (`Component::pads`; a pad through the board, in `far_side`, is never
/// walled); a pin belongs to the pad box that holds it.
pub fn walled_pins(
    component: &crate::problem::Component,
    between: f64,
    via_room: f64,
) -> Vec<Option<usize>> {
    let pads = &component.pads;
    if pads.len() < 3 {
        return Vec::new();
    }
    let middle = {
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for pad in pads {
            bounds = [
                bounds[0].min(pad[0]),
                bounds[1].min(pad[1]),
                bounds[2].max(pad[2]),
                bounds[3].max(pad[3]),
            ];
        }
        [(bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0]
    };
    // Per pad box: its side out, if walled.
    let side_of = |index: usize| -> Option<usize> {
        let pad = pads[index];
        // A pad through the board leaves on the other side too.
        if component
            .far_side
            .iter()
            .any(|far| far[0] < pad[2] && far[2] > pad[0] && far[1] < pad[3] && far[3] > pad[1])
        {
            return None;
        }
        let size = [pad[2] - pad[0], pad[3] - pad[1]];
        // The long axis points out of the row; a square pad has none.
        let axis = if size[0] > size[1] + 1.0e-6 {
            0
        } else if size[1] > size[0] + 1.0e-6 {
            1
        } else {
            return None;
        };
        let across = 1 - axis;
        let centre = (pad[axis] + pad[axis + 2]) / 2.0;
        let outward = centre >= middle[axis];
        let mut beside = false;
        let mut inward = f64::INFINITY;
        for (other_index, other) in pads.iter().enumerate() {
            if other_index == index {
                continue;
            }
            let gap = (other[across] - pad[across + 2]).max(pad[across] - other[across + 2]);
            let overlap = other[axis] < pad[axis + 2] && other[axis + 2] > pad[axis];
            if overlap && gap >= 0.0 && gap < between {
                beside = true;
            }
            if gap < 0.0 {
                // In the pad's lane: how far inward of its inner end.
                let room = if outward {
                    pad[axis] - other[axis + 2]
                } else {
                    other[axis] - pad[axis + 2]
                };
                if room >= 0.0 {
                    inward = inward.min(room);
                }
            }
        }
        (beside && inward < via_room).then_some(2 * axis + outward as usize)
    };
    let sides: Vec<Option<usize>> = (0..pads.len()).map(side_of).collect();
    if sides.iter().all(Option::is_none) {
        return Vec::new();
    }
    component
        .pins
        .iter()
        .map(|pin| {
            pads.iter()
                .position(|pad| {
                    pin.offset[0] >= pad[0]
                        && pin.offset[0] <= pad[2]
                        && pin.offset[1] >= pad[1]
                        && pin.offset[1] <= pad[3]
                })
                .and_then(|pad| sides[pad])
        })
        .collect()
}

/// The board side (-x, +x, -y, +y) the own-frame side `side` of a part
/// points to at `pose`; `None` off the quarter turns.
fn turned_side(component: &crate::problem::Component, pose: Pose, side: usize) -> Option<usize> {
    let mut step = [0.0, 0.0];
    step[side / 2] = if side % 2 == 1 { 1.0 } else { -1.0 };
    let origin = component.pin_position(
        &crate::problem::Pin {
            offset: [0.0, 0.0],
            net: 0,
        },
        pose,
    );
    let there = component.pin_position(
        &crate::problem::Pin {
            offset: step,
            net: 0,
        },
        pose,
    );
    let turned = [there[0] - origin[0], there[1] - origin[1]];
    let axis = if turned[0].abs() > 1.0 - 1.0e-6 {
        0
    } else if turned[1].abs() > 1.0 - 1.0e-6 {
        1
    } else {
        return None;
    };
    Some(2 * axis + (turned[axis] > 0.0) as usize)
}

/// A net's pins as (component, pin).
pub type NetPins = Vec<(usize, usize)>;

/// Per net, its pins.
pub fn members(problem: &Problem) -> Vec<NetPins> {
    let mut members = vec![Vec::new(); problem.net_weights.len()];
    for (index, component) in problem.components.iter().enumerate() {
        for (pin, description) in component.pins.iter().enumerate() {
            members[description.net].push((index, pin));
        }
    }
    members
}

/// The body's axis-aligned box at `pose`: centre and half extent.
pub fn body_box(problem: &Problem, index: usize, pose: Pose) -> (Point, Point) {
    let component = &problem.components[index];
    (component.center(pose), component.half_extent(pose.angle))
}

/// The exits of part `index` at `poses[index]`, the other parts where
/// `poses` has them: one per net and side.
pub fn exits(
    problem: &Problem,
    escape: &Escape,
    members: &[Vec<(usize, usize)>],
    poses: &[Pose],
    index: usize,
    out: &mut Vec<Exit>,
) {
    exits_with(problem, escape, members, poses, index, out, None);
}

/// Per pin of a part, the pads of its net on other parts (`Targets::of`):
/// their positions and parts, in the net's order. None for a pin whose
/// net does not count.
type PinTargets = Vec<Option<Vec<(Point, usize)>>>;

/// The other parts' pads of one part's nets at the poses of now, for its
/// candidates' exits while only it moves (`EscapeState::prepare`).
struct Targets {
    part: usize,
    pins: PinTargets,
}

impl Targets {
    fn of(
        problem: &Problem,
        escape: &Escape,
        members: &[Vec<(usize, usize)>],
        poses: &[Pose],
        index: usize,
    ) -> Self {
        let pins = problem.components[index]
            .pins
            .iter()
            .map(|pin| {
                escape
                    .counted
                    .get(pin.net)
                    .copied()
                    .unwrap_or(false)
                    .then(|| {
                        members[pin.net]
                            .iter()
                            .filter(|(other, _)| *other != index)
                            .map(|(other, other_pin)| {
                                let part = &problem.components[*other];
                                (
                                    part.pin_position(&part.pins[*other_pin], poses[*other]),
                                    *other,
                                )
                            })
                            .collect()
                    })
            })
            .collect();
        Targets { part: index, pins }
    }
}

/// `exits`, the other parts' pads taken from `targets` where given (the
/// same positions in the same order: the same exits) instead of turned
/// again.
fn exits_with(
    problem: &Problem,
    escape: &Escape,
    members: &[Vec<(usize, usize)>],
    poses: &[Pose],
    index: usize,
    out: &mut Vec<Exit>,
    targets: Option<&PinTargets>,
) {
    out.clear();
    let component = &problem.components[index];
    let pose = poses[index];
    let (center, half) = body_box(problem, index, pose);
    let low = [center[0] - half[0], center[1] - half[1]];
    let high = [center[0] + half[0], center[1] + half[1]];
    let mut nets: Vec<(usize, usize)> = Vec::new();
    let mut work = 0u64;
    for (pin_index, pin) in component.pins.iter().enumerate() {
        if !escape.counted.get(pin.net).copied().unwrap_or(false) {
            continue;
        }
        let at = component.pin_position(pin, pose);
        let mut nearest: Option<(f64, Point, usize)> = None;
        work += members[pin.net].len() as u64;
        let mut consider = |there: Point, other: usize| {
            let distance = (there[0] - at[0]).powi(2) + (there[1] - at[1]).powi(2);
            if nearest.is_none_or(|(best, _, _)| distance < best) {
                nearest = Some((distance, there, other));
            }
        };
        match targets.and_then(|targets| targets[pin_index].as_ref()) {
            Some(pads) => {
                for &(there, other) in pads {
                    consider(there, other);
                }
            }
            None => {
                for (other, other_pin) in &members[pin.net] {
                    if *other == index {
                        continue;
                    }
                    let part = &problem.components[*other];
                    consider(
                        part.pin_position(&part.pins[*other_pin], poses[*other]),
                        *other,
                    );
                }
            }
        }
        let Some((_, target, owner)) = nearest else {
            continue;
        };
        // A walled pad leaves through its own side, wherever its net goes.
        let walled = escape
            .walled
            .get(index)
            .and_then(|pins| pins.get(pin_index).copied().flatten())
            .and_then(|side| turned_side(component, pose, side));
        let mut best = (f64::INFINITY, 0usize, 0.0f64);
        for side in 0..SIDES {
            if walled.is_some_and(|only| only != side) {
                continue;
            }
            let (exit, inside) = match side {
                0 => ([low[0], at[1].clamp(low[1], high[1])], at[0] - low[0]),
                1 => ([high[0], at[1].clamp(low[1], high[1])], high[0] - at[0]),
                2 => ([at[0].clamp(low[0], high[0]), low[1]], at[1] - low[1]),
                _ => ([at[0].clamp(low[0], high[0]), high[1]], high[1] - at[1]),
            };
            let cost = 2.0 * inside.max(0.0)
                + ((target[0] - exit[0]).powi(2) + (target[1] - exit[1]).powi(2)).sqrt();
            if cost < best.0 - 1.0e-9 {
                let along = if side < 2 { exit[1] } else { exit[0] };
                best = (cost, side, along);
            }
        }
        if nets.contains(&(pin.net, best.1)) {
            continue;
        }
        nets.push((pin.net, best.1));
        out.push(Exit {
            side: best.1,
            along: best.2,
            target: owner,
            walled: walled.is_some(),
        });
    }
    crate::add_work(crate::PIN_WORK * (work + component.pins.len() as u64));
}

/// The demand per side (-x, +x, -y, +y) of a part's exits.
pub fn demand(exits: &[Exit]) -> [usize; SIDES] {
    let mut demand = [0; SIDES];
    for exit in exits {
        demand[exit.side] += 1;
    }
    demand
}

/// The channel between parts `a` and `b` (their poses and exits): its
/// tracks over capacity, 0 where the bodies do not face each other across
/// a gap, either side has no demand towards the other, or the gap is
/// wider than `CHANNEL_REACH`.
#[allow(clippy::too_many_arguments)]
pub fn channel(
    problem: &Problem,
    escape: &Escape,
    a: usize,
    pose_a: Pose,
    exits_a: &[Exit],
    b: usize,
    pose_b: Pose,
    exits_b: &[Exit],
) -> f64 {
    let (first, second) = (&problem.components[a], &problem.components[b]);
    if !first.side.collides(second.side) || !faces(exits_a, exits_b) {
        return 0.0;
    }
    channel_of_boxes(
        escape,
        a,
        body_box(problem, a, pose_a),
        exits_a,
        has_pads(problem, a),
        b,
        body_box(problem, b, pose_b),
        exits_b,
        has_pads(problem, b),
    )
}

/// Whether two parts' exits can form a channel: both have exits, or one
/// has walled ones (which count whatever faces them).
fn faces(exits_a: &[Exit], exits_b: &[Exit]) -> bool {
    match (exits_a.is_empty(), exits_b.is_empty()) {
        (false, false) => true,
        (true, true) => false,
        (true, false) => exits_b.iter().any(|exit| exit.walled),
        (false, true) => exits_a.iter().any(|exit| exit.walled),
    }
}

/// Whether the part has copper of its own on the board (pads): what closes
/// a walled pad's way out. A mark or a rule area has none.
fn has_pads(problem: &Problem, index: usize) -> bool {
    let component = &problem.components[index];
    !component.copper_only && !component.pads.is_empty()
}

/// `channel` of two parts on colliding sides that `faces` lets through,
/// from their body boxes (`body_box`) at their poses; `pads_a` and
/// `pads_b`: `has_pads`.
#[allow(clippy::too_many_arguments)]
fn channel_of_boxes(
    escape: &Escape,
    a: usize,
    (center_a, half_a): (Point, Point),
    exits_a: &[Exit],
    pads_a: bool,
    b: usize,
    (center_b, half_b): (Point, Point),
    exits_b: &[Exit],
    pads_b: bool,
) -> f64 {
    let gap = |axis: usize| (center_b[axis] - center_a[axis]).abs() - half_a[axis] - half_b[axis];
    let (gap_x, gap_y) = (gap(0), gap(1));
    // The axis the gap is across, and the other one the channel runs
    // along.
    let (across, along) = if gap_x >= 0.0 && gap_y < 0.0 {
        (0, 1)
    } else if gap_y >= 0.0 && gap_x < 0.0 {
        (1, 0)
    } else {
        return 0.0;
    };
    let width = if across == 0 { gap_x } else { gap_y };
    if width > CHANNEL_REACH {
        return 0.0;
    }
    let stretch = [
        (center_a[along] - half_a[along]).max(center_b[along] - half_b[along]) - escape.pitch / 2.0,
        (center_a[along] + half_a[along]).min(center_b[along] + half_b[along]) + escape.pitch / 2.0,
    ];
    let b_beyond = center_b[across] > center_a[across];
    let side_a = 2 * across + b_beyond as usize;
    let side_b = 2 * across + (!b_beyond) as usize;
    let count = |exits: &[Exit], side: usize, other: usize| {
        exits
            .iter()
            .filter(|exit| {
                exit.side == side
                    && exit.target != other
                    && exit.along >= stretch[0]
                    && exit.along <= stretch[1]
            })
            .count()
    };
    let demand_a = count(exits_a, side_a, b);
    let demand_b = count(exits_b, side_b, a);
    crate::add_work((exits_a.len() + exits_b.len()) as u64);
    let capacity = width.max(0.0) / escape.track_room();
    if demand_a == 0 || demand_b == 0 {
        // A side facing a part without demand towards it costs nothing,
        // except for its walled pads where that part has pads: they have
        // no other way out, and the gap must hold their tracks.
        let walled = |exits: &[Exit], side: usize, other: usize| {
            exits
                .iter()
                .filter(|exit| {
                    exit.walled
                        && exit.side == side
                        && exit.target != other
                        && exit.along >= stretch[0]
                        && exit.along <= stretch[1]
                })
                .count()
        };
        let closed = if demand_b == 0 && pads_b && demand_a > 0 {
            walled(exits_a, side_a, b)
        } else if demand_a == 0 && pads_a && demand_b > 0 {
            walled(exits_b, side_b, a)
        } else {
            0
        };
        return (closed as f64 - capacity).max(0.0);
    }
    (demand_a as f64 + demand_b as f64 - capacity).max(0.0)
}

/// The global placement's inflation of a part's charge per side (-x, +x,
/// -y, +y), mm: its demand there times the track room.
pub fn inflation(escape: &Escape, exits: &[Exit]) -> [f64; SIDES] {
    demand(exits).map(|count| escape.inflate * count as f64 * escape.track_room())
}

/// The escape term of the legaliser and the refinement: the parts' exits
/// kept up to date as they move, the placed parts by area, and the
/// measured correction per part.
pub struct EscapeState<'a> {
    problem: &'a Problem,
    escape: &'a Escape,
    members: Vec<Vec<(usize, usize)>>,
    /// Per part, its exits where it was last refreshed.
    exits: Vec<Vec<Exit>>,
    grid: Grid,
    /// Where each part is in the grid (`None`: not in it).
    in_grid: Vec<Option<Pose>>,
    /// Each part's body box (`body_box`) at its pose in the grid: a
    /// candidate's channels with its neighbours take theirs from here
    /// instead of turning their bodies again (and its own once a
    /// candidate, not once a neighbour).
    boxes: Vec<(Point, Point)>,
    near: Vec<usize>,
    scratch: Vec<Exit>,
    /// The part whose candidates are scored now and its nets' other pads
    /// (`prepare`), dropped at any change of the other parts' poses.
    targets: Option<Targets>,
    /// Whether every exit from `targets` is checked against the direct
    /// one (debug builds and `PCB_PLACER_CHECK_OVERLAP`).
    check_targets: bool,
    /// Per part, the measured correction of its term (1 until measured).
    scale: Vec<f64>,
    session: Option<MeasuredSession>,
    kept: usize,
    /// Measurements taken.
    pub measurements: usize,
    /// Whether any part has a walled pad (`Escape::walled`).
    any_walled: bool,
}

impl<'a> EscapeState<'a> {
    /// The state of `poses`, with the parts `present` says in the grid
    /// (the legaliser's placed parts; all in the refinement).
    pub fn new(
        problem: &'a Problem,
        escape: &'a Escape,
        poses: &[Pose],
        present: impl Fn(usize) -> bool,
    ) -> Self {
        let count = problem.components.len();
        let members = members(problem);
        let mut exits_of = vec![Vec::new(); count];
        for (index, exits_out) in exits_of.iter_mut().enumerate() {
            exits(problem, escape, &members, poses, index, exits_out);
        }
        let mut state = EscapeState {
            problem,
            escape,
            members,
            exits: exits_of,
            // Its answers kept while no part goes in or out: a part's
            // candidates and the swaps query the same cells again
            // (`Grid::with_answers`).
            grid: Grid::new(problem.bounds(), 2.5, count).with_answers(),
            in_grid: vec![None; count],
            boxes: vec![([0.0; 2], [0.0; 2]); count],
            near: Vec::new(),
            scratch: Vec::new(),
            targets: None,
            check_targets: crate::checking(),
            scale: vec![1.0; count],
            session: None,
            kept: 0,
            measurements: 0,
            any_walled: escape
                .walled
                .iter()
                .any(|pins| pins.iter().any(Option::is_some)),
        };
        for (index, pose) in poses.iter().enumerate().take(count) {
            if present(index) {
                state.insert(index, *pose);
            }
        }
        state
    }

    /// Opens the measured version (the refinement): one measurement now,
    /// another every `measure_every` kept moves.
    pub fn measure_from_now(&mut self, poses: &[Pose]) {
        if let Some(factory) = &self.escape.measured {
            self.session = Some(factory());
            self.measure(poses);
        }
    }

    fn measure(&mut self, poses: &[Pose]) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let Some((attribution, work)) = session(poses) else {
            return;
        };
        crate::add_work(work);
        self.measurements += 1;
        let positive: Vec<f64> = attribution.iter().copied().filter(|a| *a > 0.0).collect();
        if positive.is_empty() || attribution.len() != self.scale.len() {
            return;
        }
        let mean = positive.iter().sum::<f64>() / positive.len() as f64;
        for (scale, measured) in self.scale.iter_mut().zip(&attribution) {
            *scale = 2.0 * measured / (measured + mean);
        }
    }

    /// Kept moves seen (`kept`).
    pub fn kept_moves(&self) -> usize {
        self.kept
    }

    /// Takes the other parts' pads of part `index`'s nets at `poses` for
    /// its candidates (`cost` and `cost_without` of `index` while no other
    /// part moves; the refinement's spots for one part). Dropped by
    /// `unprepare`, and by any change of the state.
    pub fn prepare(&mut self, poses: &[Pose], index: usize) {
        self.targets = Some(Targets::of(
            self.problem,
            self.escape,
            &self.members,
            poses,
            index,
        ));
    }

    /// Drops what `prepare` took.
    pub fn unprepare(&mut self) {
        self.targets = None;
    }

    pub fn insert(&mut self, index: usize, pose: Pose) {
        self.targets = None;
        if let Some(old) = self.in_grid[index].take() {
            let (center, half) = body_box(self.problem, index, old);
            self.grid.remove(index, center, half);
        }
        let (center, half) = body_box(self.problem, index, pose);
        self.grid.insert(index, center, half);
        self.in_grid[index] = Some(pose);
        self.boxes[index] = (center, half);
    }

    /// The grid and every part's exits at `poses` (parts moved by others
    /// since: the relation repair between two refinements).
    pub fn resync(&mut self, poses: &[Pose]) {
        self.targets = None;
        for index in 0..self.in_grid.len() {
            if let Some(pose) = self.in_grid[index]
                && pose != poses[index]
            {
                self.insert(index, poses[index]);
            }
            self.refresh(poses, index);
        }
    }

    /// The part's exits again, at `poses`.
    pub fn refresh(&mut self, poses: &[Pose], index: usize) {
        let mut out = std::mem::take(&mut self.exits[index]);
        exits(
            self.problem,
            self.escape,
            &self.members,
            poses,
            index,
            &mut out,
        );
        self.exits[index] = out;
    }

    /// The overflow of the channels part `index` forms at `poses[index]`
    /// with the parts in the grid (their exits as last refreshed, its own
    /// computed at `poses`), each scaled by the two parts' measured
    /// corrections, times the weight: millimetres of wirelength.
    pub fn cost(&mut self, poses: &[Pose], index: usize) -> f64 {
        self.cost_without(poses, index, index)
    }

    /// `cost` leaving out the channel with part `without` (a swap's
    /// partner, whose place in the grid is the other's).
    pub fn cost_without(&mut self, poses: &[Pose], index: usize, without: usize) -> f64 {
        let pose = poses[index];
        let mut own = std::mem::take(&mut self.scratch);
        let targets = self
            .targets
            .as_ref()
            .filter(|targets| targets.part == index)
            .map(|targets| &targets.pins);
        exits_with(
            self.problem,
            self.escape,
            &self.members,
            poses,
            index,
            &mut own,
            targets,
        );
        if self.check_targets && targets.is_some() {
            let mut direct = Vec::new();
            let work = crate::work();
            exits(
                self.problem,
                self.escape,
                &self.members,
                poses,
                index,
                &mut direct,
            );
            // The check's own work is not the placement's.
            crate::add_work_back(crate::work() - work);
            assert_eq!(own, direct, "exits of part {index} from the prepared pads");
        }
        let mut total = 0.0;
        // A part without exits of its own (a decoupling capacitor between
        // two pours) still closes a walled pad's way out.
        if !own.is_empty() || (self.any_walled && has_pads(self.problem, index)) {
            let (center, half) = body_box(self.problem, index, pose);
            let reach = CHANNEL_REACH + 0.1;
            let cells = self
                .grid
                .query(center, [half[0] + reach, half[1] + reach], &mut self.near);
            crate::add_work((cells + self.near.len()) as u64);
            let sides = |part: usize| self.problem.components[part].side;
            for &other in &self.near {
                if other == index || other == without {
                    continue;
                }
                if self.in_grid[other].is_none() {
                    continue;
                }
                // `channel` of the two, the boxes from the query and the
                // grid.
                let exits = &self.exits[other];
                if !sides(index).collides(sides(other)) || !faces(&own, exits) {
                    continue;
                }
                let overflow = channel_of_boxes(
                    self.escape,
                    index,
                    (center, half),
                    &own,
                    has_pads(self.problem, index),
                    other,
                    self.boxes[other],
                    exits,
                    has_pads(self.problem, other),
                );
                if overflow > 0.0 {
                    total += overflow * (self.scale[index] + self.scale[other]) / 2.0;
                }
            }
        }
        self.scratch = own;
        self.escape.weight * total
    }

    /// After a kept move of `moved`: the grid and the exits of the moved
    /// parts and of the parts sharing a small net with them; every
    /// `measure_every` kept moves the measured correction again.
    pub fn kept(&mut self, poses: &[Pose], moved: &[usize]) {
        self.targets = None;
        let mut touched: Vec<usize> = moved.to_vec();
        for &index in moved {
            if self.in_grid[index].is_some() {
                self.insert(index, poses[index]);
            }
            for pin in &self.problem.components[index].pins {
                let members = &self.members[pin.net];
                if members.len() <= 24 && self.escape.counted.get(pin.net) == Some(&true) {
                    touched.extend(members.iter().map(|(part, _)| *part));
                }
            }
        }
        touched.sort_unstable();
        touched.dedup();
        for index in touched {
            self.refresh(poses, index);
        }
        self.kept += 1;
        if self.session.is_some()
            && self.escape.measure_every > 0
            && self.kept.is_multiple_of(self.escape.measure_every)
        {
            self.measure(poses);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problem::{Component, Pin, Side};

    fn part(name: &str, size: Point, pins: Vec<Pin>) -> Component {
        Component {
            name: name.into(),
            body_center: [0.0, 0.0],
            body_size: size,
            round: false,
            halo: 0.0,
            pins,
            side: Side::Front,
            fixed: false,
            angle_options: vec![0.0, 90.0, 180.0, 270.0],
            far_side: Vec::new(),
            far_copper: Vec::new(),
            far_open: Default::default(),
            far_courtyard: Vec::new(),
            hollow: Vec::new(),
            tight: None,
            edge_inset: 0.0,
            courtyards: Vec::new(),
            holes_inside: false,
            pads: Vec::new(),
            copper_only: false,
            cutout_outline: Vec::new(),
            tight_hollow: Vec::new(),
            hole_rings: Vec::new(),
            copper_graphics: Vec::new(),
            unassigned_copper_graphics: Vec::new(),
            courtless: Vec::new(),
            slots: Vec::new(),
        }
    }

    fn pose(x: f64, y: f64) -> Pose {
        Pose {
            position: [x, y],
            angle: 0.0,
        }
    }

    fn problem(components: Vec<Component>, nets: usize, poses: Vec<Pose>) -> Problem {
        Problem {
            outline: vec![[-50.0, -50.0], [50.0, -50.0], [50.0, 50.0], [-50.0, 50.0]],
            components,
            net_weights: vec![1.0; nets],
            poses,
            spacing: 0.2,
            grid: 0.1,
            edge_margin: 0.5,
            min_spacing: 0.2,
            constraints: Default::default(),
            far_side_pads_only: false,
            pieces: Vec::new(),
            escape: None,
            crossings: None,
        }
    }

    fn escape(nets: usize) -> Escape {
        Escape {
            pitch: 0.5,
            layers: 2.0,
            counted: vec![true; nets],
            weight: 1.0,
            inflate: 1.0,
            turn_tolerance: 0.05,
            measured: None,
            measure_every: 0,
            walled: Vec::new(),
        }
    }

    /// A 4 x 4 mm part with a ring of four pads a side (0.25 x 0.8 mm at
    /// 0.5 mm) and a pad in the middle `inside` mm off the ring, one pin
    /// a ring pad (nets 0..16) and one on the middle pad (net 16).
    fn ring(inside: f64) -> Component {
        let mut pins = Vec::new();
        let mut pads = Vec::new();
        for side in 0..4 {
            for step in 0..4 {
                let along = -0.75 + 0.5 * step as f64;
                let (centre, half) = match side {
                    0 => ([-1.6, along], [0.4, 0.125]),
                    1 => ([1.6, along], [0.4, 0.125]),
                    2 => ([along, -1.6], [0.125, 0.4]),
                    _ => ([along, 1.6], [0.125, 0.4]),
                };
                pads.push([
                    centre[0] - half[0],
                    centre[1] - half[1],
                    centre[0] + half[0],
                    centre[1] + half[1],
                ]);
                pins.push(Pin {
                    offset: centre,
                    net: pins.len(),
                });
            }
        }
        let middle = 1.2 - inside;
        pads.push([-middle, -middle, middle, middle]);
        pins.push(Pin {
            offset: [0.0, 0.0],
            net: 16,
        });
        let mut part = part("U1", [4.0, 4.0], pins);
        part.pads = pads;
        part
    }

    #[test]
    fn a_ring_without_a_via_site_inward_is_walled() {
        // No track between two ring pads (0.25 mm apart, 0.45 needed); a
        // via needs 0.9 mm inward.
        let walled = walled_pins(&ring(0.2), 0.45, 0.9);
        assert_eq!(walled.len(), 17);
        for (pin, side) in walled.iter().enumerate().take(16) {
            assert_eq!(*side, Some(pin / 4), "pin {pin}");
        }
        assert_eq!(walled[16], None);
        // With 1 mm inside the ring every pad has a via site: none walled.
        assert!(walled_pins(&ring(1.0), 0.45, 0.9).is_empty());
        // A track passes between the pads at finer rules: no row.
        assert!(walled_pins(&ring(0.2), 0.2, 0.9).is_empty());
        // Pads through the board are not walled.
        let mut through = ring(0.2);
        through.far_side = through.pads.clone();
        assert!(walled_pins(&through, 0.45, 0.9).is_empty());
        // A two-pad part has no row.
        let mut passive = part("C1", [1.0, 0.5], Vec::new());
        passive.pads = vec![[-0.5, -0.25, -0.1, 0.25], [0.1, -0.25, 0.5, 0.25]];
        assert!(walled_pins(&passive, 0.45, 0.9).is_empty());
    }

    /// The ring part with a small part right of it at `gap`, the ring's
    /// nets going to parts far above and below (not through the gap by
    /// the plain rule: the right pads' nets end left of the part).
    fn ring_and_neighbour(gap: f64, pads: bool, walled: bool) -> (Problem, Escape) {
        let ring = ring(0.2);
        let mut components = vec![ring];
        let mut poses = vec![pose(0.0, 0.0)];
        // The neighbour: no counted net of its own (a capacitor between
        // two pours), 1 x 2 mm, facing the ring's right row.
        let mut neighbour = part("C1", [1.0, 2.0], Vec::new());
        if pads {
            neighbour.pads = vec![[-0.5, -1.0, 0.5, -0.2], [-0.5, 0.2, 0.5, 1.0]];
        }
        components.push(neighbour);
        poses.push(pose(2.0 + gap + 0.5, 0.0));
        for net in 0..17 {
            components.push(part(
                &format!("R{net}"),
                [1.0, 0.5],
                vec![Pin {
                    offset: [0.0, 0.0],
                    net,
                }],
            ));
            poses.push(pose(-30.0, -8.0 + net as f64));
        }
        let problem = problem(components, 17, poses);
        let mut escape = escape(17);
        if walled {
            escape.walled = problem
                .components
                .iter()
                .map(|component| walled_pins(component, 0.45, 0.9))
                .collect();
        }
        (problem, escape)
    }

    fn overflow(problem: &Problem, escape: &Escape) -> f64 {
        let members = members(problem);
        let mut first = Vec::new();
        let mut second = Vec::new();
        exits(problem, escape, &members, &problem.poses, 0, &mut first);
        exits(problem, escape, &members, &problem.poses, 1, &mut second);
        channel(
            problem,
            escape,
            0,
            problem.poses[0],
            &first,
            1,
            problem.poses[1],
            &second,
        )
    }

    #[test]
    fn a_walled_row_needs_its_gap_whatever_faces_it() {
        // The four pads of the right row leave right (their only way)
        // though their nets end far left. A part with pads right at the
        // row closes them: 4 tracks at 0.25 mm each over the gap.
        let (problem, escape) = ring_and_neighbour(0.0, true, true);
        assert!((overflow(&problem, &escape) - 4.0).abs() < 1.0e-9);
        let (problem, escape) = ring_and_neighbour(0.5, true, true);
        assert!((overflow(&problem, &escape) - 2.0).abs() < 1.0e-9);
        let (problem, escape) = ring_and_neighbour(1.0, true, true);
        assert_eq!(overflow(&problem, &escape), 0.0);
        // A mark (no pads) closes nothing; without walled pads the side
        // facing a part without demand costs nothing, as before.
        let (problem, escape) = ring_and_neighbour(0.0, false, true);
        assert_eq!(overflow(&problem, &escape), 0.0);
        let (problem, escape) = ring_and_neighbour(0.0, true, false);
        assert_eq!(overflow(&problem, &escape), 0.0);
        // The refinement's cost sees it from either part.
        let (problem, escape) = ring_and_neighbour(0.0, true, true);
        let mut state = EscapeState::new(&problem, &escape, &problem.poses, |_| true);
        assert!((state.cost(&problem.poses, 1) - 4.0).abs() < 1.0e-9);
        assert!(state.cost(&problem.poses, 0) >= 4.0 - 1.0e-9);
    }

    /// Two chips 10 mm square, side by side with `gap` between their
    /// facing sides; each has `count` pads on that side whose nets go to
    /// far parts beyond the chips, above them (y = 30): the tracks must
    /// leave through the facing sides... unless the cheaper way is up.
    /// Here the far parts sit straight beyond the channel's far end below
    /// the facing sides, so the nets leave through the facing sides.
    fn facing_chips(gap: f64, count: usize) -> (Problem, Escape) {
        let mut components = Vec::new();
        let mut poses = Vec::new();
        let mut nets = 0;
        let mut left = Vec::new();
        let mut right = Vec::new();
        for pad in 0..count {
            let y = -4.0 + 8.0 * pad as f64 / count.max(2) as f64;
            left.push(Pin {
                offset: [4.9, y],
                net: nets,
            });
            nets += 1;
            right.push(Pin {
                offset: [-4.9, y],
                net: nets,
            });
            nets += 1;
        }
        components.push(part("U1", [10.0, 10.0], left));
        poses.push(pose(0.0, 0.0));
        components.push(part("U2", [10.0, 10.0], right));
        poses.push(pose(10.0 + gap, 0.0));
        // The other ends: small parts in the channel's line, beyond the
        // chips (x between them, y far below).
        for net in 0..nets {
            components.push(part(
                &format!("R{net}"),
                [1.0, 0.5],
                vec![Pin {
                    offset: [0.0, 0.0],
                    net,
                }],
            ));
            poses.push(pose(5.0 + gap / 2.0, -40.0 + net as f64));
        }
        (problem(components, nets, poses), escape(nets))
    }

    #[test]
    fn a_pad_leaves_through_the_side_towards_its_net() {
        let (problem, escape) = facing_chips(2.0, 4);
        let members = members(&problem);
        let mut out = Vec::new();
        exits(&problem, &escape, &members, &problem.poses, 0, &mut out);
        // The pads sit 0.1 mm inside U1's +x side, the nets' other ends
        // in the gap's line far below: they leave through +x (cheaper
        // than 4.9 mm under the body to the bottom).
        assert_eq!(out.len(), 4);
        assert!(out.iter().all(|exit| exit.side == 1), "{out:?}");
        assert_eq!(demand(&out), [0, 4, 0, 0]);
        exits(&problem, &escape, &members, &problem.poses, 1, &mut out);
        assert_eq!(demand(&out), [4, 0, 0, 0]);
    }

    #[test]
    fn a_pad_far_from_its_target_side_turns_to_the_cheaper_side() {
        // One pad in the middle of U1's -x half, its net's other end far
        // to the +x side: under the body to +x costs twice the inside
        // way, out through -x and around costs the detour.
        let components = vec![
            part(
                "U1",
                [10.0, 2.0],
                vec![Pin {
                    offset: [-4.0, 0.0],
                    net: 0,
                }],
            ),
            part(
                "R1",
                [1.0, 1.0],
                vec![Pin {
                    offset: [0.0, 0.0],
                    net: 0,
                }],
            ),
        ];
        let problem = problem(components, 1, vec![pose(0.0, 0.0), pose(-20.0, 0.0)]);
        let escape = escape(1);
        let members = members(&problem);
        let mut out = Vec::new();
        exits(&problem, &escape, &members, &problem.poses, 0, &mut out);
        assert_eq!(out[0].side, 0);
        assert_eq!(out[0].target, 1);
        assert!((out[0].along - 0.0).abs() < 1.0e-9);
    }

    #[test]
    fn a_poured_net_needs_no_escape() {
        let (problem, mut escape) = facing_chips(2.0, 4);
        escape.counted[0] = false;
        let members = members(&problem);
        let mut out = Vec::new();
        exits(&problem, &escape, &members, &problem.poses, 0, &mut out);
        assert_eq!(demand(&out), [0, 3, 0, 0]);
    }

    #[test]
    fn a_channel_overflows_when_demand_exceeds_the_gap_over_the_pitch() {
        // 4 + 4 tracks; a 1 mm gap at a 0.5 mm pitch on two layers holds
        // 4: 4 over. At 2 mm it holds 8: none over. At 0.5 mm, 2: 6 over.
        for (gap, over) in [(1.0, 4.0), (2.0, 0.0), (0.5, 6.0), (3.0, 0.0)] {
            let (problem, escape) = facing_chips(gap, 4);
            let members = members(&problem);
            let (mut a, mut b) = (Vec::new(), Vec::new());
            exits(&problem, &escape, &members, &problem.poses, 0, &mut a);
            exits(&problem, &escape, &members, &problem.poses, 1, &mut b);
            let overflow = channel(
                &problem,
                &escape,
                0,
                problem.poses[0],
                &a,
                1,
                problem.poses[1],
                &b,
            );
            assert!(
                (overflow - over).abs() < 1.0e-9,
                "gap {gap}: {overflow} != {over}"
            );
            // Symmetric.
            let reverse = channel(
                &problem,
                &escape,
                1,
                problem.poses[1],
                &b,
                0,
                problem.poses[0],
                &a,
            );
            assert!((overflow - reverse).abs() < 1.0e-9);
        }
    }

    #[test]
    fn a_dense_side_facing_a_part_without_demand_or_across_sides_costs_nothing() {
        let (problem, escape) = facing_chips(0.5, 4);
        let members = members(&problem);
        let mut a = Vec::new();
        exits(&problem, &escape, &members, &problem.poses, 0, &mut a);
        // U2 without exits towards U1.
        let none: Vec<Exit> = Vec::new();
        assert_eq!(
            channel(
                &problem,
                &escape,
                0,
                problem.poses[0],
                &a,
                1,
                problem.poses[1],
                &none
            ),
            0.0
        );
        // Exits of U2 towards the other side only.
        let away = vec![Exit {
            side: 1,
            along: 0.0,
            target: 5,
            walled: false,
        }];
        assert_eq!(
            channel(
                &problem,
                &escape,
                0,
                problem.poses[0],
                &a,
                1,
                problem.poses[1],
                &away
            ),
            0.0
        );
        // Nets between the two parts cross the gap: no channel demand.
        let between = vec![Exit {
            side: 0,
            along: 0.0,
            target: 0,
            walled: false,
        }];
        assert_eq!(
            channel(
                &problem,
                &escape,
                0,
                problem.poses[0],
                &a,
                1,
                problem.poses[1],
                &between
            ),
            0.0
        );
        // A part on the other side of the board.
        let mut other_side = problem.clone();
        other_side.components[1].side = Side::Back;
        let mut b = Vec::new();
        exits(&problem, &escape, &members, &problem.poses, 1, &mut b);
        assert_eq!(
            channel(
                &other_side,
                &escape,
                0,
                problem.poses[0],
                &a,
                1,
                problem.poses[1],
                &b
            ),
            0.0
        );
    }

    #[test]
    fn only_the_exits_on_the_facing_stretch_count() {
        // U2 shifted up by 6 mm: only U1's exits above y = 1 - pitch/2
        // face it (pads at -4, -2, 0, 2: one), and U2's below its own
        // y = -5 + 6 = 1 (pads at 2, 4, 6, 8 in board terms: none face).
        let (mut problem, escape) = facing_chips(0.5, 4);
        problem.poses[1].position[1] = 6.0;
        let members = members(&problem);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        exits(&problem, &escape, &members, &problem.poses, 0, &mut a);
        exits(&problem, &escape, &members, &problem.poses, 1, &mut b);
        // U2's pads at board y 2, 4, 6, 8 on its -x side; the stretch is
        // y in [1 - 0.25, 5 + 0.25]: U2 has 2 there (2, 4), U1 one (2).
        // 3 tracks, capacity 0.5 / 0.25 = 2: 1 over.
        let overflow = channel(
            &problem,
            &escape,
            0,
            problem.poses[0],
            &a,
            1,
            problem.poses[1],
            &b,
        );
        assert!((overflow - 1.0).abs() < 1.0e-9, "{overflow}");
    }

    #[test]
    fn the_state_charges_a_move_into_a_full_channel() {
        let (problem, escape) = facing_chips(3.0, 4);
        let mut poses = problem.poses.clone();
        let mut state = EscapeState::new(&problem, &escape, &poses, |_| true);
        assert_eq!(state.cost(&poses, 1), 0.0);
        poses[1].position[0] = 10.5;
        // 8 tracks in 0.5 mm: 6 over.
        assert!((state.cost(&poses, 1) - 6.0).abs() < 1.0e-9);
        let inflation = inflation(&escape, &state.exits[0]);
        assert_eq!(inflation, [0.0, 1.0, 0.0, 0.0]);
    }
}
