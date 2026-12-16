// Copyright (C) 2026 Toit contributors.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! Placement constraints: what the user (often an agent) wants besides short
//! wires.
//!
//! Hard constraints restrict where a single part may be: along a board edge
//! or inside a region. They are part of legality, so every stage (global
//! placement's clamp, annealing, legalization, refinement, router-driven
//! moves) keeps them.
//!
//! Relations tie a part to another part or to a pin: near it, or on one side
//! of it. They are soft: a penalty in millimetres of violation, weighted
//! against wirelength, and a force in global placement. The report says for
//! each constraint whether it holds and by how much it is missed.

use crate::problem::{Point, Pose, Problem};
use std::collections::BTreeSet;

mod module_envelopes;
mod near_geometry;
pub use module_envelopes::{ModuleEnvelope, ModuleEnvelopePair};
pub use near_geometry::{NearGeometry, near_geometry_at};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    /// Smaller y (KiCad's y axis points down).
    Top,
    Bottom,
}

impl Edge {
    pub fn name(self) -> &'static str {
        match self {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
        }
    }
}

/// What a relation measures against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// The body of a component.
    Body(usize),
    /// A point in a component's own frame (a pad).
    Point(usize, Point),
    /// A box in a component's own frame: the component, the part the box
    /// stands for (a member of a row the component carries), the box's
    /// centre and half size. A zero half size is a point (a member's pad).
    Area(usize, usize, Point, Point),
}

impl Anchor {
    pub fn part(&self) -> usize {
        match self {
            Anchor::Body(index) | Anchor::Point(index, _) | Anchor::Area(index, ..) => *index,
        }
    }

    pub fn reported_part(&self) -> usize {
        match self {
            Anchor::Area(_, member, ..) => *member,
            other => other.part(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Relation {
    /// The gap between `part`'s body and the anchor is at most `max`.
    Near {
        part: usize,
        anchor: Anchor,
        max: f64,
    },
    /// Two pad centres (a `Point` or zero-sized row `Area`) are at most
    /// `max` apart in Euclidean distance. With no limit, minimize the
    /// distance as a placement objective.
    PadNear {
        source: Anchor,
        anchor: Anchor,
        max: Option<f64>,
        /// A board adapter may supply the source and target pad numbers.
        pad_numbers: Option<[String; 2]>,
    },
    /// `part` lies on `side` of `anchor`'s body (`Bottom`: below it), does
    /// not overlap it, overlaps its extent along the other axis, and the gap
    /// is at most `max_gap`.
    Beside {
        part: usize,
        anchor: usize,
        side: Edge,
        max_gap: f64,
    },
    /// The gap between `part`'s body and `anchor`'s body is at least `min`
    /// (a temperature sensor away from a regulator).
    Apart {
        part: usize,
        anchor: usize,
        min: f64,
    },
    /// `Near`, to whichever of the anchors is closest (a decoupling
    /// capacitor at any supply pin of its rail).
    NearAny {
        part: usize,
        anchors: Vec<Anchor>,
        max: f64,
    },
    /// A pin of `part` and a pin of `other` (points in their parts' own
    /// frames) lie within `soft` of each other, octilinearly, and never
    /// beyond `max`: a net's length rule (KiCad's `length` constraint with
    /// a maximum), which no route of the net can meet when its pads lie
    /// further apart than the maximum (docs/placer.md, "Length maxima").
    /// Missed by the distance beyond `soft`, and `WITHIN_STEEPNESS` times the
    /// distance beyond `max` besides: no wirelength pays for a pad pair
    /// beyond the maximum. `floor` (0: none) is a net's length minimum's
    /// share the pins keep apart at least: closer than it, no meander on the
    /// route between them makes up the minimum (docs/placer.md, "Length
    /// minima"); missed by `WITHIN_FLOOR_WEIGHT` times the distance short of
    /// it. A rule with a minimum and no maximum has `soft` and `max`
    /// infinite.
    Within {
        part: usize,
        pin: Point,
        other: usize,
        other_pin: Point,
        soft: f64,
        max: f64,
        floor: f64,
    },
}

/// How much more a millimetre of a `Within` relation beyond its maximum
/// costs than a millimetre between its soft bound and its maximum.
pub const WITHIN_STEEPNESS: f64 = 20.0;

/// What a millimetre short of a `Within` relation's floor costs against a
/// millimetre of any other relation missed (a fifth was measured on the
/// firestarter: no fewer connections lost, the lengths no better;
/// docs/placer.md, "Length minima").
pub const WITHIN_FLOOR_WEIGHT: f64 = 1.0;

/// The octilinear distance of two points: the length of the shortest
/// track of 45-degree steps between them.
pub fn octilinear(a: Point, b: Point) -> f64 {
    let (dx, dy) = ((a[0] - b[0]).abs(), (a[1] - b[1]).abs());
    dx.max(dy) + (std::f64::consts::SQRT_2 - 1.0) * dx.min(dy)
}

/// The board positions of a `Within` relation's two pins at `poses`.
fn within_pins(
    problem: &Problem,
    poses: &[Pose],
    part: usize,
    pin: Point,
    other: usize,
    other_pin: Point,
) -> (Point, Point) {
    let at = |index: usize, local: Point| {
        let pose = poses[index];
        let offset = problem.components[index].offset(local, pose.angle);
        [pose.position[0] + offset[0], pose.position[1] + offset[1]]
    };
    (at(part, pin), at(other, other_pin))
}

impl Relation {
    pub fn parts(&self) -> [Option<usize>; 2] {
        match self {
            Relation::Near { part, anchor, .. } => [
                Some(*part),
                Some(match anchor {
                    Anchor::Body(index) | Anchor::Point(index, _) | Anchor::Area(index, ..) => {
                        *index
                    }
                }),
            ],
            Relation::PadNear { source, anchor, .. } => [Some(source.part()), Some(anchor.part())],
            Relation::Beside { part, anchor, .. } | Relation::Apart { part, anchor, .. } => {
                [Some(*part), Some(*anchor)]
            }
            Relation::NearAny { part, .. } => [Some(*part), None],
            Relation::Within { part, other, .. } => [Some(*part), Some(*other)],
        }
    }

    /// Whether moving `index` can change the relation: its part, or the part
    /// of any anchor.
    pub fn involves(&self, index: usize) -> bool {
        match self {
            Relation::NearAny { part, anchors, .. } => {
                *part == index || anchors.iter().any(|anchor| anchor.part() == index)
            }
            other => other.parts().contains(&Some(index)),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Constraints {
    pub module_envelopes: Vec<ModuleEnvelopePair>,
    /// The body lies within the distance of this board edge. On a
    /// constrained side the body may touch the edge itself (no edge margin:
    /// a courtyard may reach the board edge; copper clearance is the
    /// router's business).
    pub edges: Vec<(usize, Edge, f64)>,
    /// The body lies inside this box: [min x, min y, max x, max y].
    pub regions: Vec<(usize, [f64; 4])>,
    /// The parts whose `regions` the tool gave them, not the user: on a
    /// board whose outline is in pieces, the piece the fixed parts on its
    /// nets sit on (the lowering's `keep_on_pieces`). The race over
    /// skeletons treats such a region as the outline: it neither keeps a
    /// passive in the skeleton nor stops a part's body from growing
    /// (`skeleton::absent_parts`; zpn_devboard's two pieces gave every
    /// part a region, and no skeleton ran).
    pub automatic_regions: BTreeSet<usize>,
    /// The part reaches beyond this board edge with the given box of its
    /// own frame ([min x, min y, max x, max y]; an antenna, a connector's
    /// mouth): that box lies outside the board, flush with the edge, and the
    /// rest of the body inside.
    pub overhangs: Vec<(usize, Edge, [f64; 4])>,
    pub relations: Vec<Relation>,
    /// Millimetres of wirelength one millimetre of relation violation costs.
    pub relation_weight: f64,
    /// Parts carried by others (a row): placed as part of their leader's
    /// body, their poses follow the leader's.
    pub followers: Vec<Follower>,
    /// How many of the last `relations` are the tool's own preferences
    /// (decoupling capacitors at their pins) rather than the user's: they
    /// act like any other relation but are not reported as constraints.
    pub automatic: usize,
    /// Pairs (smaller index first) a `near` relation ties together: their
    /// routing halos do not keep them apart. Filled by `link_pairs`.
    pub linked: BTreeSet<(usize, usize)>,
    /// `linked` by part: each part's partners, for `linked`'s lookup (a
    /// tree search per pair of neighbours took 3 to 7 % of a placement),
    /// in ascending order (`link_pairs` walks the set in order: the
    /// partners below a part come first, ascending, then those above it),
    /// so that a lookup is a binary search (a scan of a supply pin's
    /// partners, Glasgow's U-parts with dozens of decoupling capacitors,
    /// was 1.5 to 3 % of a placement's instructions, 2026-10-28).
    /// Filled with `linked` by `link_pairs`; empty, `linked` searches the set.
    pub linked_partners: Vec<Vec<usize>>,
    /// Parts held at an edge are on the board when their copper is: a card
    /// edge's fingers fill a tab their courtyard overhangs, key notch and
    /// all. The last relaxation level.
    pub edge_copper: bool,
    /// Copper-to-edge clearance: on a side an edge constraint puts a part
    /// against, its pads (not its body) keep this far from the edge.
    pub copper_edge: f64,
    /// Bodies keep apart only as far as their copper needs: two courtyards
    /// may touch where the pads inside them keep the copper clearance
    /// (KiCad forbids overlapping courtyards, not touching ones; laptop
    /// power's designer packed 0603s edge to edge on a 96 % full side).
    /// The last relaxation level.
    pub courtyard_spacing: bool,
    /// KiCad's legality (`Config::kicad_last_level`, at the last level):
    /// courtyards may touch, and two parts'
    /// pads keep the copper clearance pad to pad (not the bodies by their
    /// copper's least inset); a body may come to the board edge where its
    /// pads keep the copper-to-edge clearance.
    pub pad_clearance: bool,
    /// The gap two parts' pads keep at KiCad's legality where it exceeds
    /// the copper clearance: their mask openings' expansion on both and
    /// the mask's least web between them (KiCad's solder_mask_bridge
    /// joins openings closer than that; WLED_Matrix: 2 x 0 + 0.23 mm
    /// against a clearance of 0.127). Zero: the clearance alone.
    pub pad_mask_gap: f64,
    /// The board's silkscreen marks (texts and graphics, not copper) whose
    /// overlap with a part the project does not rate an error
    /// (`silk_overlap`, `silk_over_copper`; KiCad's default is a warning),
    /// in ascending order: no obstacle at KiCad's legality
    /// (`pad_clearance`). KiCad accepts a part over them; the placer keeps
    /// off them at the other levels, for legible boards.
    pub passable_marks: Vec<usize>,
    /// The project does not rate a hole inside another part's courtyard an
    /// error (`pth_inside_courtyard`): at KiCad's legality a lead through
    /// the board keeps only the copper clearance from the pads of a part
    /// on the other side, as KiCad checks it (a capacitor on the back
    /// beside a key switch's pin, the molecules' C2), not off its body.
    pub leads_keep_copper: bool,
    /// Constraints the lowering keeps by construction (a side, the turns a
    /// part may take): the placer never breaks them, they are only
    /// reported (`report_kept`), so that an agent sees them kept.
    pub kept: Vec<Kept>,
    /// Where global placement starts a part instead of the common start
    /// (fixed parts' pins and the board's centre): the centre of the region
    /// a panel copy's parts are confined to. Started at one point in one
    /// copy's region, the other copies' parts were clamped against their
    /// regions' near borders, piled up there, and 57 of SmartSpin2k's found
    /// no legal place.
    pub starts: Vec<(usize, Point)>,
    /// The outline's sides on a board whose outline is a polygon the user
    /// gave (`outline_sides`): each segment of its pieces' loops with the
    /// side it faces. When set, a part held at an edge is held at the
    /// nearest segment facing that side, not at the side of the board's
    /// box (an L-shaped board's step is a top edge).
    pub sides: Vec<(Edge, [Point; 2])>,
    /// Cutouts (components with `copper_only`) the user cut into the
    /// outline: bodies keep off them too, not only copper (a window in the
    /// board; a designer's slot may hold a connector's pegs).
    pub solid_cutouts: Vec<usize>,
    /// Board rule areas that prohibit pads on all copper layers. Their
    /// polygon excludes pads without a board-edge clearance margin.
    pub pad_rule_areas: Vec<usize>,
    /// Fixed obstacles that give way (the board's own texts and
    /// silkscreen graphics), in ascending order: parts keep off them, and
    /// a part that finds no room elsewhere at a level may lie on them
    /// (`on_marks`).
    pub yielding: Vec<usize>,
    /// Parts that found no room off the yielding obstacles at their level
    /// and may lie on them, in ascending order (`place`'s
    /// `seat_on_marks`).
    pub on_marks: Vec<usize>,
    /// Fixed obstacles parts meet without their routing halos, in
    /// ascending order: the board's silkscreen texts and graphics (tracks
    /// run under them; a halo is room for tracks).
    pub halo_free: Vec<usize>,
    /// A part's near relations follow their anchors in the legaliser
    /// (`anchor_shift`): a part with a `near` (or `near` any) relation to
    /// a part legalised before it starts its search from its annealed
    /// place moved as far as that anchor moved, so that a capacitor the
    /// anneal put at its IC's pin stays at the pin when the IC moves (the
    /// trial's rp2350-dual-usb, 2026-10-26: the RP2350 moved and its
    /// capacitors stayed behind, 15 mm from any pin).
    pub follow_anchors: bool,
    /// A panel's frames and tabs (the sub-boards of a panel): the
    /// keepouts over them and the parts that may reach over those.
    pub frames: Frames,
    /// Parts whose two sides face two ways (a differential pair's series
    /// parts as a row, `pair_rows`): after the refinement each turns to
    /// face its sides' far pins where that stays legal (`facing::face`).
    pub facing: Vec<crate::facing::Facing>,
}

/// A panel's frames and tabs as the placement keeps them (`Constraints::
/// frames`): fixed obstacles over the frames and the tabs (grown by a
/// margin into the boards beside them) that no part's body takes, but
/// for the parts that may reach over them (`passes`).
#[derive(Clone, Debug, Default)]
pub struct Frames {
    /// The keepouts (fixed obstacles), ascending (also where no part
    /// passes: a panel's copy cuts them to its region).
    pub keepouts: Vec<usize>,
    /// The frames and tabs themselves, not grown ([min x, min y, max x,
    /// max y] on the board): a connector that reaches over a keepout
    /// keeps its pads and copper the edge margin off them.
    pub copper: Vec<[f64; 4]>,
    /// The parts that may reach over the keepouts, ascending by part.
    pub passes: Vec<(usize, FramePass)>,
}

/// How a part may reach over a panel's frame and tab keepouts
/// (`Frames`). Against a keepout the part keeps clear when its body
/// (without its halo) does not meet the keepout, or its body shrunk by
/// `overhang` does not, or (`connector`) its pads and copper graphics,
/// grown by the edge margin, meet none of the frames and tabs
/// themselves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FramePass {
    /// How far the designer's placement put the body into the keepouts
    /// (mm; 0: no such placement).
    pub overhang: f64,
    /// A connector: its body may reach over the frames and tabs where its
    /// copper stays on its board.
    pub connector: bool,
}

impl Frames {
    /// Where one of the two is a part that may reach over keepouts and
    /// the other a keepout: the part, the keepout and the pass.
    pub fn pass(&self, a: usize, b: usize) -> Option<(usize, usize, FramePass)> {
        if self.passes.is_empty() {
            return None;
        }
        let find = |part: usize| {
            self.passes
                .binary_search_by_key(&part, |(part, _)| *part)
                .ok()
                .map(|at| self.passes[at].1)
        };
        if let Some(pass) = find(a)
            && self.keepouts.binary_search(&b).is_ok()
        {
            return Some((a, b, pass));
        }
        if let Some(pass) = find(b)
            && self.keepouts.binary_search(&a).is_ok()
        {
            return Some((b, a, pass));
        }
        None
    }
}

/// A constraint kept by construction: `side`, the side the part (or the
/// row it is in) lies on; `angles`, the orientations it may take.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// `back`, `front`, `rotation`, `opening_outwards` or `place` (a part
    /// put at a pose, which it keeps: `position`).
    pub kind: &'static str,
    pub part: usize,
    pub side: Option<crate::problem::Side>,
    pub angles: Vec<f64>,
    /// The part's origin, where the constraint fixed it.
    pub position: Option<crate::problem::Point>,
}

/// A part whose pose is its leader's pose composed with `offset` (in the
/// leader's own frame) and `angle` (added to the leader's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follower {
    pub part: usize,
    pub leader: usize,
    pub offset: Point,
    pub angle: f64,
}

impl Constraints {
    /// Records which parts `near` relations tie together (see `linked`).
    pub fn link_pairs(&mut self) {
        self.linked.clear();
        for relation in &self.relations {
            let anchors: Vec<usize> = match relation {
                Relation::Near { anchor, .. } | Relation::PadNear { anchor, .. } => {
                    vec![anchor.part()]
                }
                Relation::NearAny { anchors, .. } => anchors.iter().map(Anchor::part).collect(),
                _ => continue,
            };
            let part = relation.parts()[0].expect("a near relation has a part");
            for anchor in anchors {
                self.linked.insert((part.min(anchor), part.max(anchor)));
            }
        }
        self.linked_partners.clear();
        if let Some(last) = self.linked.iter().map(|&(_, b)| b).max() {
            self.linked_partners = vec![Vec::new(); last + 1];
            for &(a, b) in &self.linked {
                self.linked_partners[a].push(b);
                self.linked_partners[b].push(a);
            }
            debug_assert!(
                self.linked_partners
                    .iter()
                    .all(|partners| partners.is_sorted())
            );
        }
    }

    pub fn linked(&self, a: usize, b: usize) -> bool {
        if self.linked.is_empty() {
            return false;
        }
        if self.linked_partners.is_empty() {
            return self.linked.contains(&(a.min(b), a.max(b)));
        }
        self.linked_partners
            .get(a)
            .is_some_and(|partners| partners.binary_search(&b).is_ok())
    }

    /// Whether two parts meet without their halos: tied together, or one
    /// of them an obstacle without routing room (`halo_free`).
    pub fn bare(&self, a: usize, b: usize) -> bool {
        self.linked(a, b) || self.halo_free(a) || self.halo_free(b)
    }

    /// Whether one of the two is a yielding obstacle and the other a part
    /// that may lie on it (`on_marks`).
    pub fn lies_on(&self, a: usize, b: usize) -> bool {
        !self.on_marks.is_empty()
            && ((self.on_marks.binary_search(&a).is_ok()
                && self.yielding.binary_search(&b).is_ok())
                || (self.on_marks.binary_search(&b).is_ok()
                    && self.yielding.binary_search(&a).is_ok()))
    }

    /// Whether the part is an obstacle parts meet without their halos.
    pub fn halo_free(&self, part: usize) -> bool {
        !self.halo_free.is_empty() && self.halo_free.binary_search(&part).is_ok()
    }

    pub fn is_empty(&self) -> bool {
        self.edges.is_empty()
            && self.regions.is_empty()
            && self.overhangs.is_empty()
            && self.relations.is_empty()
            && self.module_envelopes.is_empty()
    }

    pub(crate) fn has_module_pair(&self, part: usize, other: usize) -> bool {
        self.module_envelopes
            .iter()
            .any(|pair| pair.contains(part, other))
    }

    pub fn overhang(&self, index: usize) -> Option<(Edge, [f64; 4])> {
        self.overhangs
            .iter()
            .find(|(part, _, _)| *part == index)
            .map(|(_, edge, local)| (*edge, *local))
    }
}

/// How far an overhanging box may stay short of the edge (mm).
const OVERHANG_SLACK: f64 = 0.5;

/// How far the body stays from an edge it is held against, per side (left,
/// top, right, bottom) at `angle`, so that its pads keep the copper-to-edge
/// clearance: the clearance less how far the pads sit inside the body.
pub fn copper_edge_offsets(problem: &Problem, index: usize, angle: f64) -> [f64; 4] {
    copper_edge_offsets_signed(problem, index, angle).map(|offset| offset.max(0.0))
}

/// `copper_edge_offsets` without the floor at zero: negative where the
/// pads sit deeper inside the body than the clearance, so the body may
/// reach that far beyond the edge with its pads still clear of it (the
/// side a part overhangs: the fence's ESP32 module put its pad row on the
/// edge, 15 edge-clearance findings).
pub fn copper_edge_offsets_signed(problem: &Problem, index: usize, angle: f64) -> [f64; 4] {
    let clearance = problem.constraints.copper_edge;
    let component = &problem.components[index];
    if clearance <= 0.0 || component.pads.is_empty() {
        return [0.0; 4];
    }
    let pose = Pose {
        position: [0.0, 0.0],
        angle,
    };
    let (center, half) = (component.center(pose), component.half_extent(angle));
    let body = [
        center[0] - half[0],
        center[1] - half[1],
        center[0] + half[0],
        center[1] + half[1],
    ];
    let mut copper = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for (center, half) in component.pad_boxes(pose) {
        copper = [
            copper[0].min(center[0] - half[0]),
            copper[1].min(center[1] - half[1]),
            copper[2].max(center[0] + half[0]),
            copper[3].max(center[1] + half[1]),
        ];
    }
    [
        clearance - (copper[0] - body[0]),
        clearance - (copper[1] - body[1]),
        clearance - (body[2] - copper[2]),
        clearance - (body[3] - copper[3]),
    ]
}

fn side_index(edge: Edge) -> usize {
    match edge {
        Edge::Left => 0,
        Edge::Top => 1,
        Edge::Right => 2,
        Edge::Bottom => 3,
    }
}

/// Edge margin per side (left, top, right, bottom) for a part at `angle`:
/// on sides an edge constraint puts it against only what its copper needs,
/// none on the side it overhangs.
pub fn side_margins(problem: &Problem, index: usize, angle: f64) -> [f64; 4] {
    let mut margins = [problem.components[index].edge_margin(problem.edge_margin); 4];
    let constraints = &problem.constraints;
    let mut offsets = None;
    for (_, edge, _) in constraints
        .edges
        .iter()
        .filter(|(part, _, _)| *part == index)
    {
        let offsets = *offsets.get_or_insert_with(|| copper_edge_offsets(problem, index, angle));
        margins[side_index(*edge)] = offsets[side_index(*edge)];
    }
    if let Some((edge, _)) = constraints.overhang(index) {
        // The body reaches beyond this edge, as far as its pads allow: they
        // keep the copper clearance from it (negative: that far outside).
        let signed = copper_edge_offsets_signed(problem, index, angle);
        margins[side_index(edge)] = if problem.components[index].pads.is_empty() {
            0.0
        } else {
            signed[side_index(edge)]
        };
    }
    margins
}

/// The overhang box in board coordinates: [min x, min y, max x, max y].
pub fn overhang_box(problem: &Problem, index: usize, pose: Pose, local: [f64; 4]) -> [f64; 4] {
    let component = &problem.components[index];
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for corner in [
        [local[0], local[1]],
        [local[2], local[1]],
        [local[2], local[3]],
        [local[0], local[3]],
    ] {
        let at = component.offset(corner, pose.angle);
        let at = [pose.position[0] + at[0], pose.position[1] + at[1]];
        bounds[0] = bounds[0].min(at[0]);
        bounds[1] = bounds[1].min(at[1]);
        bounds[2] = bounds[2].max(at[0]);
        bounds[3] = bounds[3].max(at[1]);
    }
    bounds
}

/// The part of an overhanging body that must lie on the board: its body box
/// cut at the edge line, as [min x, min y, max x, max y]. `None` for parts
/// without overhang.
/// The box whose sides are the board edges for a body centred at `at`
/// with half extent `half`: the board's, or on a board of several pieces
/// the piece's that holds `at` (or lies nearest), or on a polygon the
/// user gave the lines of the nearest segments facing each side
/// (`side_lines`).
fn edge_frame(problem: &Problem, at: Point, half: Point) -> [f64; 4] {
    if !problem.constraints.sides.is_empty() {
        return side_lines(&problem.constraints.sides, at, half, problem.bounds()).0;
    }
    if problem.pieces.len() < 2 {
        return problem.bounds();
    }
    let distance = |frame: &[f64; 4]| {
        let dx = (frame[0] - at[0]).max(at[0] - frame[2]).max(0.0);
        let dy = (frame[1] - at[1]).max(at[1] - frame[3]).max(0.0);
        dx.hypot(dy)
    };
    *problem
        .pieces
        .iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .expect("pieces")
}

/// The side a segment of a loop faces: the axis its outward normal points
/// along most (a side at 45 degrees faces top or bottom). `positive_area`:
/// the loop's signed area (the sum of a.x b.y - b.x a.y over its segments,
/// in KiCad's coordinates, y down) is positive: it runs clockwise on
/// screen.
fn facing(a: Point, b: Point, positive_area: bool) -> Option<Edge> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    if dx.hypot(dy) < 1.0e-9 {
        return None;
    }
    // Outward normal: (dy, -dx) for a loop with positive signed area, the
    // opposite otherwise.
    let (nx, ny) = if positive_area { (dy, -dx) } else { (-dy, dx) };
    Some(if nx.abs() > ny.abs() {
        if nx < 0.0 { Edge::Left } else { Edge::Right }
    } else if ny < 0.0 {
        Edge::Top
    } else {
        Edge::Bottom
    })
}

/// The sides of an outline given as loops (one per piece, without the
/// closing point repeated): every segment with the side it faces
/// (`facing`). Cutouts are not sides.
pub fn outline_sides(loops: &[Vec<Point>]) -> Vec<(Edge, [Point; 2])> {
    let mut sides = Vec::new();
    for points in loops {
        if points.len() < 3 {
            continue;
        }
        let signed: f64 = (0..points.len())
            .map(|index| {
                let (a, b) = (points[index], points[(index + 1) % points.len()]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        for index in 0..points.len() {
            let (a, b) = (points[index], points[(index + 1) % points.len()]);
            if let Some(edge) = facing(a, b, signed > 0.0) {
                sides.push((edge, [a, b]));
            }
        }
    }
    sides
}

fn point_segment_distance(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// Distance between a box (`low`, `high` corners) and a segment: zero
/// when they meet.
fn box_segment_distance(low: Point, high: Point, a: Point, b: Point) -> f64 {
    // Clip the segment to the box (Liang-Barsky): any part inside meets.
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    let mut inside = true;
    for (p, q) in [
        (-dx, a[0] - low[0]),
        (dx, high[0] - a[0]),
        (-dy, a[1] - low[1]),
        (dy, high[1] - a[1]),
    ] {
        if p.abs() < 1.0e-15 {
            if q < 0.0 {
                inside = false;
                break;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    if inside && t0 <= t1 {
        return 0.0;
    }
    let to_box = |p: Point| {
        let ex = (low[0] - p[0]).max(p[0] - high[0]).max(0.0);
        let ey = (low[1] - p[1]).max(p[1] - high[1]).max(0.0);
        ex.hypot(ey)
    };
    let corners = [low, [high[0], low[1]], high, [low[0], high[1]]];
    corners
        .iter()
        .map(|corner| point_segment_distance(*corner, a, b))
        .fold(to_box(a).min(to_box(b)), f64::min)
}

/// On a polygon outline (`Constraints::sides`): for a body centred at
/// `at` with half extent `half`, per side (left, top, right, bottom) the
/// line of the nearest segment facing that side, and how far the body's
/// extent along that segment misses the segment's (0 when it lies
/// alongside it). The line is the segment's innermost coordinate over the
/// stretch alongside the body (a slanted side: where the body's corner
/// meets it), or its nearer end's beyond it. A side no segment faces keeps
/// the box's (`fallback`), missed by nothing.
pub fn side_lines(
    sides: &[(Edge, [Point; 2])],
    at: Point,
    half: Point,
    fallback: [f64; 4],
) -> ([f64; 4], [f64; 4]) {
    let low = [at[0] - half[0], at[1] - half[1]];
    let high = [at[0] + half[0], at[1] + half[1]];
    let mut lines = fallback;
    let mut misses = [0.0; 4];
    let mut best = [f64::INFINITY; 4];
    for (edge, [a, b]) in sides {
        let slot = side_index(*edge);
        let distance = box_segment_distance(low, high, *a, *b);
        if distance >= best[slot] {
            continue;
        }
        best[slot] = distance;
        // Along: x for the top and bottom, y for the sides.
        let along = match edge {
            Edge::Top | Edge::Bottom => 0,
            Edge::Left | Edge::Right => 1,
        };
        let across = 1 - along;
        let (start, end) = if a[along] <= b[along] {
            (*a, *b)
        } else {
            (*b, *a)
        };
        let at_along = |value: f64| {
            let span = end[along] - start[along];
            if span <= 0.0 {
                start[across].max(end[across])
            } else {
                let t = ((value - start[along]) / span).clamp(0.0, 1.0);
                start[across] + t * (end[across] - start[across])
            }
        };
        let (from, to) = (low[along].max(start[along]), high[along].min(end[along]));
        let (values, miss) = if from <= to {
            ([at_along(from), at_along(to)], 0.0)
        } else if high[along] < start[along] {
            ([start[across]; 2], start[along] - high[along])
        } else {
            ([end[across]; 2], low[along] - end[along])
        };
        // Inward: the board lies below a top side, left of a right side.
        lines[slot] = match edge {
            Edge::Top | Edge::Left => values[0].max(values[1]),
            Edge::Bottom | Edge::Right => values[0].min(values[1]),
        };
        misses[slot] = miss;
    }
    // Where sides facing a way lie alongside the body, its edge that way
    // is the outline's outer boundary over its stretch, not a nearer wall
    // with board beyond it (the wall of a notch cut in from another
    // side): at each place along the stretch the outermost side, and of
    // those the innermost (a body wider than a plug's notch stands
    // against the notch).
    for slot in 0..4 {
        let (along, across) = if slot % 2 == 1 { (0, 1) } else { (1, 0) };
        // Outward is towards smaller coordinates for the left and the top.
        let outward = if slot < 2 { -1.0 } else { 1.0 };
        let alongside: Vec<[Point; 2]> = sides
            .iter()
            .filter(|(edge, _)| side_index(*edge) == slot)
            .map(|(_, [a, b])| {
                if a[along] <= b[along] {
                    [*a, *b]
                } else {
                    [*b, *a]
                }
            })
            .filter(|[start, end]| start[along] < high[along] && end[along] > low[along])
            .collect();
        if alongside.is_empty() {
            continue;
        }
        let mut cuts = vec![low[along], high[along]];
        for [start, end] in &alongside {
            cuts.push(start[along].clamp(low[along], high[along]));
            cuts.push(end[along].clamp(low[along], high[along]));
        }
        cuts.sort_by(f64::total_cmp);
        let mut line: Option<f64> = None;
        for pair in cuts.windows(2) {
            if pair[1] - pair[0] < 1.0e-9 {
                continue;
            }
            let outer = alongside
                .iter()
                .filter(|[start, end]| {
                    start[along] <= pair[0] + 1.0e-9 && end[along] >= pair[1] - 1.0e-9
                })
                .flat_map(|[start, end]| {
                    let span = end[along] - start[along];
                    [pair[0], pair[1]].map(|value| {
                        start[across]
                            + (value - start[along]) / span * (end[across] - start[across])
                    })
                })
                .map(|value| value * outward)
                .fold(f64::NEG_INFINITY, f64::max);
            if outer.is_finite() {
                line = Some(line.map_or(outer, |line: f64| line.min(outer)));
            }
        }
        if let Some(line) = line {
            lines[slot] = line * outward;
            misses[slot] = 0.0;
        }
    }
    (lines, misses)
}

/// How far a body (centre, half extent) lies from the nearest segment of
/// a polygon outline facing `edge` (`side_lines`): the gap between the
/// body's side and that segment's line, plus how far the body's extent
/// misses the segment's. `None` when no segment faces that side.
pub fn side_distance(
    sides: &[(Edge, [Point; 2])],
    edge: Edge,
    at: Point,
    half: Point,
) -> Option<f64> {
    if !sides.iter().any(|(facing, _)| *facing == edge) {
        return None;
    }
    let (lines, misses) = side_lines(sides, at, half, [0.0; 4]);
    let slot = side_index(edge);
    let gap = match edge {
        Edge::Left => at[0] - half[0] - lines[0],
        Edge::Top => at[1] - half[1] - lines[1],
        Edge::Right => lines[2] - at[0] - half[0],
        Edge::Bottom => lines[3] - at[1] - half[1],
    };
    Some(gap.max(0.0) + misses[slot])
}

pub fn inner_box(problem: &Problem, index: usize, pose: Pose) -> Option<[f64; 4]> {
    let (edge, _) = problem.constraints.overhang(index)?;
    let (center, half) = body(problem, index, pose);
    let mut inner = [
        center[0] - half[0],
        center[1] - half[1],
        center[0] + half[0],
        center[1] + half[1],
    ];
    let bounds = edge_frame(problem, center, half);
    match edge {
        Edge::Left => inner[0] = inner[0].max(bounds[0]),
        Edge::Top => inner[1] = inner[1].max(bounds[1]),
        Edge::Right => inner[2] = inner[2].min(bounds[2]),
        Edge::Bottom => inner[3] = inner[3].min(bounds[3]),
    }
    Some(inner)
}

/// How far the overhang box misses its place just beyond the edge.
fn overhang_violation(problem: &Problem, index: usize, pose: Pose) -> f64 {
    let Some((edge, local)) = problem.constraints.overhang(index) else {
        return 0.0;
    };
    let outside = overhang_box(problem, index, pose, local);
    let (center, half) = body(problem, index, pose);
    let bounds = edge_frame(problem, center, half);
    // Distance of the box's inner side from the edge line: positive when
    // the box reaches onto the board.
    let reach = match edge {
        Edge::Left => outside[2] - bounds[0],
        Edge::Top => outside[3] - bounds[1],
        Edge::Right => bounds[2] - outside[0],
        Edge::Bottom => bounds[3] - outside[1],
    };
    reach.max(0.0)
        + (-reach - OVERHANG_SLACK).max(0.0)
        + pad_edge_deficit(problem, index, pose, edge)
}

/// How far (mm) the part's pads fall short of the copper clearance from
/// the edge it overhangs: a body may reach beyond the edge, its copper may
/// not come closer than the rule (the fence's ESP32 module had its pad row
/// on the edge: 15 edge-clearance findings).
fn pad_edge_deficit(problem: &Problem, index: usize, pose: Pose, edge: Edge) -> f64 {
    let clearance = problem.constraints.copper_edge;
    if clearance <= 0.0 {
        return 0.0;
    }
    let component = &problem.components[index];
    let (center, half) = body(problem, index, pose);
    let bounds = edge_frame(problem, center, half);
    let mut distance = f64::INFINITY;
    for (center, half) in component.pad_boxes(pose) {
        let near = match edge {
            Edge::Left => center[0] - half[0] - bounds[0],
            Edge::Top => center[1] - half[1] - bounds[1],
            Edge::Right => bounds[2] - (center[0] + half[0]),
            Edge::Bottom => bounds[3] - (center[1] + half[1]),
        };
        distance = distance.min(near);
    }
    if distance.is_finite() {
        (clearance - distance).max(0.0)
    } else {
        0.0
    }
}

/// Body box of a component at a pose: centre and half extents.
fn body(problem: &Problem, index: usize, pose: Pose) -> (Point, Point) {
    let component = &problem.components[index];
    (component.center(pose), component.half_extent(pose.angle))
}

/// Gap between two boxes (0 when they touch or overlap).
fn box_gap(a: (Point, Point), b: (Point, Point)) -> f64 {
    let (dx, dy) = box_gap_axes(a, b);
    dx.hypot(dy)
}

/// `NearAny`'s raw violation: the least over the anchors' boxes of
/// `(box_gap(own, anchor) - max).max(0.0)` (`f64::MAX` for none) where it
/// exceeds `RELATION_TOLERANCE`, else at most the tolerance; the anchors'
/// boxes are taken only as far as needed.
fn nearest_violation(
    own: (Point, Point),
    anchors: impl Iterator<Item = (Point, Point)>,
    max: f64,
) -> f64 {
    let mut least = f64::INFINITY;
    for other in anchors {
        if least <= RELATION_TOLERANCE {
            break;
        }
        let (dx, dy) = box_gap_axes(own, other);
        if !dx.is_nan() && !dy.is_nan() && (dx.max(dy) - max).max(0.0) >= least {
            continue;
        }
        least = least.min((dx.hypot(dy) - max).max(0.0));
    }
    least.min(f64::MAX)
}

/// `box_gap` along each axis: its `hypot`'s arguments.
fn box_gap_axes(a: (Point, Point), b: (Point, Point)) -> (f64, f64) {
    let dx = ((a.0[0] - b.0[0]).abs() - a.1[0] - b.1[0]).max(0.0);
    let dy = ((a.0[1] - b.0[1]).abs() - a.1[1] - b.1[1]).max(0.0);
    (dx, dy)
}

fn anchor_point(problem: &Problem, poses: &[Pose], anchor: Anchor) -> (Point, Point) {
    match anchor {
        Anchor::Body(index) => body(problem, index, poses[index]),
        Anchor::Area(index, _, local, half) => {
            let component = &problem.components[index];
            let offset = component.offset(local, poses[index].angle);
            let (sin, cos) = crate::problem::sin_cos_degrees(-poses[index].angle);
            (
                [
                    poses[index].position[0] + offset[0],
                    poses[index].position[1] + offset[1],
                ],
                [
                    cos.abs() * half[0] + sin.abs() * half[1],
                    sin.abs() * half[0] + cos.abs() * half[1],
                ],
            )
        }
        Anchor::Point(index, local) => {
            let component = &problem.components[index];
            let offset = component.offset(local, poses[index].angle);
            (
                [
                    poses[index].position[0] + offset[0],
                    poses[index].position[1] + offset[1],
                ],
                [0.0, 0.0],
            )
        }
    }
}

pub fn pad_near_distance(problem: &Problem, poses: &[Pose], source: Anchor, anchor: Anchor) -> f64 {
    box_gap(
        anchor_point(problem, poses, source),
        anchor_point(problem, poses, anchor),
    )
}

/// The band or box a body must stay in, from the edge and region
/// constraints on `index`, as limits for its body box: [min x, min y, max x,
/// max y] of the body's extent.
fn limits(problem: &Problem, index: usize, at: Point, half: Point) -> Option<[f64; 4]> {
    let constraints = &problem.constraints;
    let mut limits = [
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::INFINITY,
    ];
    let mut any = false;
    let bounds = edge_frame(problem, at, half);
    for (part, edge, _) in &constraints.edges {
        if *part != index {
            continue;
        }
        any = true;
        // The body stays on the board; how far inside is `clamp_center`'s
        // business.
        match edge {
            Edge::Left => limits[0] = limits[0].max(bounds[0]),
            Edge::Top => limits[1] = limits[1].max(bounds[1]),
            Edge::Right => limits[2] = limits[2].min(bounds[2]),
            Edge::Bottom => limits[3] = limits[3].min(bounds[3]),
        }
    }
    for (part, region) in &constraints.regions {
        if *part != index {
            continue;
        }
        any = true;
        for axis in 0..2 {
            limits[axis] = limits[axis].max(region[axis]);
            limits[axis + 2] = limits[axis + 2].min(region[axis + 2]);
        }
    }
    any.then_some(limits)
}

/// Whether the hard constraints on `index` hold at `pose`.
pub fn hard_ok(problem: &Problem, index: usize, pose: Pose) -> bool {
    hard_violation(problem, index, pose) <= 1.0e-6
}

/// How far (mm) the hard constraints on `index` are missed at `pose`.
pub fn hard_violation(problem: &Problem, index: usize, pose: Pose) -> f64 {
    let constraints = &problem.constraints;
    if constraints.edges.is_empty()
        && constraints.regions.is_empty()
        && constraints.overhangs.is_empty()
    {
        return 0.0;
    }
    let (center, half) = body(problem, index, pose);
    let low = [center[0] - half[0], center[1] - half[1]];
    let high = [center[0] + half[0], center[1] + half[1]];
    let mut violation: f64 = overhang_violation(problem, index, pose);
    // The board's box and the pads' offsets only for a part an edge holds.
    let held = constraints.edges.iter().any(|(part, _, _)| *part == index);
    let (bounds, offsets) = if held {
        (
            edge_frame(problem, center, half),
            copper_edge_offsets(problem, index, pose.angle),
        )
    } else {
        ([0.0; 4], [0.0; 4])
    };
    // On a polygon outline, a body beside the nearest segment facing its
    // side, not beyond its ends.
    let misses = if held && !constraints.sides.is_empty() {
        side_lines(&constraints.sides, center, half, problem.bounds()).1
    } else {
        [0.0; 4]
    };
    for (part, edge, reach) in &constraints.edges {
        if *part != index {
            continue;
        }
        let distance = match edge {
            Edge::Left => low[0] - bounds[0],
            Edge::Top => low[1] - bounds[1],
            Edge::Right => bounds[2] - high[0],
            Edge::Bottom => bounds[3] - high[1],
        };
        // Beyond the edge is the outline check's business; the reach counts
        // from where the copper keeps its clearance.
        violation = violation
            .max(distance - reach - offsets[side_index(*edge)])
            .max(misses[side_index(*edge)]);
    }
    for (part, region) in &constraints.regions {
        if *part != index {
            continue;
        }
        for axis in 0..2 {
            violation = violation
                .max(region[axis] - low[axis])
                .max(high[axis] - region[axis + 2]);
        }
    }
    violation.max(0.0)
}

/// Clamps a body centre so that the body satisfies the hard constraints
/// (used by global placement). `half` is the body's half extent (without
/// halo), `angle` the part's orientation.
pub fn clamp_center(problem: &Problem, index: usize, center: &mut Point, half: Point, angle: f64) {
    if let Some((edge, local)) = problem.constraints.overhang(index) {
        // The overhang box sits just beyond the edge line.
        let component = &problem.components[index];
        let position = component.position_for_center(*center, angle);
        let outside = overhang_box(problem, index, Pose { position, angle }, local);
        let bounds = edge_frame(problem, *center, half);
        match edge {
            Edge::Left => center[0] += bounds[0] - outside[2],
            Edge::Top => center[1] += bounds[1] - outside[3],
            Edge::Right => center[0] += bounds[2] - outside[0],
            Edge::Bottom => center[1] += bounds[3] - outside[1],
        }
        // Pads too close to that edge: further out, as far as the slack
        // allows (the box may stay that far short of the edge).
        let position = component.position_for_center(*center, angle);
        let deficit =
            pad_edge_deficit(problem, index, Pose { position, angle }, edge).min(OVERHANG_SLACK);
        match edge {
            Edge::Left => center[0] -= deficit,
            Edge::Top => center[1] -= deficit,
            Edge::Right => center[0] += deficit,
            Edge::Bottom => center[1] += deficit,
        }
    }
    let Some(limits) = limits(problem, index, *center, half) else {
        return;
    };
    for axis in 0..2 {
        let low = limits[axis] + half[axis];
        let high = limits[axis + 2] - half[axis];
        if low <= high {
            center[axis] = center[axis].clamp(low, high);
        } else if low.is_finite() && high.is_finite() {
            center[axis] = (low + high) / 2.0;
        } else if low.is_finite() {
            center[axis] = low;
        } else if high.is_finite() {
            center[axis] = high;
        }
    }
    // An edge with a reach: keep the near side within reach of the edge
    // (counted from where the copper keeps its clearance).
    let bounds = edge_frame(problem, *center, half);
    let offsets = copper_edge_offsets(problem, index, angle);
    for (part, edge, reach) in &problem.constraints.edges {
        if *part != index {
            continue;
        }
        let reach = reach + offsets[side_index(*edge)];
        match edge {
            Edge::Left => center[0] = center[0].min(bounds[0] + reach + half[0]),
            Edge::Top => center[1] = center[1].min(bounds[1] + reach + half[1]),
            Edge::Right => center[0] = center[0].max(bounds[2] - reach - half[0]),
            Edge::Bottom => center[1] = center[1].max(bounds[3] - reach - half[1]),
        }
    }
}

/// The one tolerance of every distance limit a relation states (`near`'s
/// `max_mm`, `apart`'s minimum, a `relative` gap), mm: half a step of the
/// 0.1 mm grid the placer's last levels snap origins to
/// (`relaxation_levels`' `fine`), which is how far snapping a pose to that
/// grid moves it along an axis. A limit missed by no more than this is
/// kept: the search (`relation_violation`), the reports (`report`,
/// `near_limit_kept`) and through them the verdict and the eligibility of
/// a previous board's poses all decide by `limit_kept`, so no stage calls
/// missed what the search itself took as kept and did not try to improve.
pub const RELATION_TOLERANCE: f64 = 0.05;

/// Whether a limit missed by `violation` mm (0 where it holds exactly)
/// counts as kept: the one predicate, see `RELATION_TOLERANCE`.
pub fn limit_kept(violation: f64) -> bool {
    violation <= RELATION_TOLERANCE
}

/// How far (mm) a relation is missed: 0 where `limit_kept`.
pub fn relation_violation(problem: &Problem, poses: &[Pose], relation: &Relation) -> f64 {
    let violation = raw_relation_violation(problem, poses, relation);
    if limit_kept(violation) {
        0.0
    } else {
        violation
    }
}

/// The gap measured by an authored `near` row with a body source.
pub fn body_near_distance(problem: &Problem, poses: &[Pose], part: usize, anchor: Anchor) -> f64 {
    box_gap(
        body(problem, part, poses[part]),
        anchor_point(problem, poses, anchor),
    )
}

pub(crate) fn raw_relation_violation(
    problem: &Problem,
    poses: &[Pose],
    relation: &Relation,
) -> f64 {
    match relation {
        Relation::Apart { part, anchor, min } => {
            let gap = box_gap(
                body(problem, *part, poses[*part]),
                body(problem, *anchor, poses[*anchor]),
            );
            (min - gap).max(0.0)
        }
        Relation::NearAny { part, anchors, max } => {
            let own = body(problem, *part, poses[*part]);
            // The least over the anchors of `(box_gap - max).max(0.0)`, with
            // two shortcuts that keep the value `relation_violation` makes
            // of it: once an anchor lies within the tolerance the violation
            // is none whatever the others give, and an anchor whose gap
            // along one axis alone already reaches the least so far cannot
            // lower it (`hypot` is at least the larger of its arguments).
            // The hypot of every anchor took 12 % of glasgow's placement
            // (its decoupling capacitors, each near any of 23 supply pins).
            nearest_violation(
                own,
                anchors
                    .iter()
                    .map(|anchor| anchor_point(problem, poses, *anchor)),
                *max,
            )
        }
        Relation::Near { part, anchor, max } => {
            let gap = body_near_distance(problem, poses, *part, *anchor);
            (gap - max).max(0.0)
        }
        Relation::PadNear {
            source,
            anchor,
            max,
            ..
        } => (pad_near_distance(problem, poses, *source, *anchor) - max.unwrap_or(0.0)).max(0.0),
        Relation::Beside {
            part,
            anchor,
            side,
            max_gap,
        } => {
            let (a, ah) = body(problem, *part, poses[*part]);
            let (b, bh) = body(problem, *anchor, poses[*anchor]);
            // `gap` along the relation's axis, positive when the part is on
            // the wanted side; `across`: how far the centre is outside the
            // anchor's extent along the other axis.
            let (gap, across) = match side {
                Edge::Bottom => ((a[1] - ah[1]) - (b[1] + bh[1]), (a[0] - b[0]).abs() - bh[0]),
                Edge::Top => ((b[1] - bh[1]) - (a[1] + ah[1]), (a[0] - b[0]).abs() - bh[0]),
                Edge::Right => ((a[0] - ah[0]) - (b[0] + bh[0]), (a[1] - b[1]).abs() - bh[1]),
                Edge::Left => ((b[0] - bh[0]) - (a[0] + ah[0]), (a[1] - b[1]).abs() - bh[1]),
            };
            (-gap).max(0.0) + (gap - max_gap).max(0.0) + across.max(0.0)
        }
        Relation::Within {
            part,
            pin,
            other,
            other_pin,
            soft,
            max,
            floor,
        } => {
            let (a, b) = within_pins(problem, poses, *part, *pin, *other, *other_pin);
            let distance = octilinear(a, b);
            let beyond = (distance - soft).max(0.0) + WITHIN_STEEPNESS * (distance - max).max(0.0);
            if *floor > 0.0 {
                beyond + WITHIN_FLOOR_WEIGHT * (floor - distance).max(0.0)
            } else {
                beyond
            }
        }
    }
}

/// The work (see `crate::work`) of evaluating the relations that involve
/// `index`: each anchor a relation measures from costs a turn and a
/// distance, about four units (glasgow's decoupling capacitors, each near
/// any of 23 supply pins, cost the annealer three times the work it
/// counted).
pub fn relation_work(problem: &Problem, index: usize) -> u64 {
    problem
        .constraints
        .relations
        .iter()
        .filter(|relation| relation.involves(index))
        .map(|relation| match relation {
            Relation::NearAny { anchors, .. } => 1 + 4 * anchors.len() as u64,
            Relation::PadNear { .. } => 9,
            _ => 5,
        })
        .sum()
}

/// Per part, the relations that involve it, in order, and their work
/// (`relation_work`), for a problem whose relations stay as they are:
/// `relation_penalty` of one part without scanning every relation and
/// every anchor of it for the part (a decoupling capacitor's 23 anchors on
/// Glasgow; the scans were most of the refinement's relation penalty,
/// 21 % of Glasgow's placement CPU, 2026-10-28).
pub struct PartRelations {
    involved: Vec<Vec<usize>>,
    work: Vec<u64>,
}

impl PartRelations {
    pub fn new(problem: &Problem) -> Self {
        let relations = &problem.constraints.relations;
        let involved: Vec<Vec<usize>> = (0..problem.components.len())
            .map(|index| {
                relations
                    .iter()
                    .enumerate()
                    .filter(|(_, relation)| relation.involves(index))
                    .map(|(number, _)| number)
                    .collect()
            })
            .collect();
        let work = (0..problem.components.len())
            .map(|index| relation_work(problem, index))
            .collect();
        PartRelations { involved, work }
    }

    /// `relation_penalty(problem, poses, Some(index))`: the same
    /// relations' violations summed in the same order.
    pub fn penalty(&self, problem: &Problem, poses: &[Pose], index: usize) -> f64 {
        let constraints = &problem.constraints;
        if constraints.relations.is_empty() {
            return 0.0;
        }
        self.involved[index]
            .iter()
            .map(|number| relation_violation(problem, poses, &constraints.relations[*number]))
            .sum::<f64>()
            * constraints.relation_weight
    }

    /// `relation_work(problem, index)`.
    pub fn work(&self, index: usize) -> u64 {
        self.work[index]
    }
}

/// Weighted violation of the relations that involve `index` (all of them
/// for `None`).
pub fn relation_penalty(problem: &Problem, poses: &[Pose], index: Option<usize>) -> f64 {
    let constraints = &problem.constraints;
    if constraints.relations.is_empty() {
        return 0.0;
    }
    constraints
        .relations
        .iter()
        .filter(|relation| index.is_none_or(|index| relation.involves(index)))
        .map(|relation| relation_violation(problem, poses, relation))
        .sum::<f64>()
        * constraints.relation_weight
}

/// The part `index`'s first near relation measures from (a `NearAny`: the
/// anchor nearest to it in `poses`), other than itself: the part it
/// follows in the legaliser (`Constraints::follow_anchors`). Counts its
/// work as `anchor_shift`.
pub fn anchor_leader(problem: &Problem, poses: &[Pose], index: usize) -> Option<usize> {
    let constraints = &problem.constraints;
    let mut work = constraints.relations.len() as u64;
    let mut leader = None;
    for relation in &constraints.relations {
        let anchor = match relation {
            Relation::Near { part, anchor, .. } if *part == index => *anchor,
            Relation::PadNear { source, anchor, .. } if source.part() == index => *anchor,
            Relation::NearAny { part, anchors, .. } if *part == index => {
                work += 4 * anchors.len() as u64;
                let own = body(problem, index, poses[index]);
                let Some(nearest) = anchors.iter().min_by(|a, b| {
                    box_gap(own, anchor_point(problem, poses, **a))
                        .total_cmp(&box_gap(own, anchor_point(problem, poses, **b)))
                }) else {
                    continue;
                };
                *nearest
            }
            _ => continue,
        };
        if anchor.part() != index {
            leader = Some(anchor.part());
            break;
        }
    }
    crate::add_work(work);
    leader
}

/// How far the anchors of `index`'s near relations moved from `from` to
/// `to`, averaged over the relations whose anchor part `moved` says has
/// moved (a `NearAny`: the anchor nearest to the part in `from`), or
/// `None` when no such relation exists (`Constraints::follow_anchors`).
/// Counts its work: a unit per relation looked at, four per anchor
/// measured.
pub fn anchor_shift(
    problem: &Problem,
    from: &[Pose],
    to: &[Pose],
    index: usize,
    moved: impl Fn(usize) -> bool,
) -> Option<Point> {
    let constraints = &problem.constraints;
    if !constraints.follow_anchors || constraints.relations.is_empty() {
        return None;
    }
    let mut work = constraints.relations.len() as u64;
    let mut sum = [0.0, 0.0];
    let mut count = 0usize;
    for relation in &constraints.relations {
        let anchor = match relation {
            Relation::Near { part, anchor, .. } if *part == index => *anchor,
            Relation::PadNear { source, anchor, .. } if source.part() == index => *anchor,
            Relation::NearAny { part, anchors, .. } if *part == index => {
                work += 4 * anchors.len() as u64;
                let own = body(problem, index, from[index]);
                let Some(nearest) = anchors.iter().min_by(|a, b| {
                    box_gap(own, anchor_point(problem, from, **a))
                        .total_cmp(&box_gap(own, anchor_point(problem, from, **b)))
                }) else {
                    continue;
                };
                *nearest
            }
            _ => continue,
        };
        if anchor.part() == index || !moved(anchor.part()) {
            continue;
        }
        work += 4;
        let (before, _) = anchor_point(problem, from, anchor);
        let (after, _) = anchor_point(problem, to, anchor);
        sum[0] += after[0] - before[0];
        sum[1] += after[1] - before[1];
        count += 1;
    }
    crate::add_work(work);
    (count > 0).then(|| [sum[0] / count as f64, sum[1] / count as f64])
}

/// Adds the relation forces (gradient of the penalty with respect to body
/// centres) for global placement. `body_of` maps component index to body
/// index (`usize::MAX` for fixed components).
pub fn add_relation_gradient(
    problem: &Problem,
    poses: &[Pose],
    body_of: &[usize],
    gradient: &mut [Point],
    weight: f64,
) {
    let mut push = |component: usize, force: Point| {
        let body = body_of[component];
        if body != usize::MAX {
            gradient[body][0] += weight * force[0];
            gradient[body][1] += weight * force[1];
        }
    };
    for relation in &problem.constraints.relations {
        if relation_violation(problem, poses, relation) <= 0.0 {
            continue;
        }
        match relation {
            Relation::Apart { part, anchor, .. } => {
                // Apart: the two push each other away.
                let (a, _) = body(problem, *part, poses[*part]);
                let (b, _) = body(problem, *anchor, poses[*anchor]);
                let delta = [a[0] - b[0], a[1] - b[1]];
                let length = delta[0].hypot(delta[1]);
                let unit = if length > 1.0e-9 {
                    [delta[0] / length, delta[1] / length]
                } else {
                    [1.0, 0.0]
                };
                push(*part, [-unit[0], -unit[1]]);
                push(*anchor, unit);
            }
            Relation::NearAny { part, anchors, .. } => {
                let own = body(problem, *part, poses[*part]);
                let nearest = anchors.iter().min_by(|a, b| {
                    box_gap(own, anchor_point(problem, poses, **a))
                        .total_cmp(&box_gap(own, anchor_point(problem, poses, **b)))
                });
                if let Some(anchor) = nearest {
                    let (b, _) = anchor_point(problem, poses, *anchor);
                    let delta = [own.0[0] - b[0], own.0[1] - b[1]];
                    let length = delta[0].hypot(delta[1]).max(1.0e-9);
                    push(*part, [delta[0] / length, delta[1] / length]);
                }
            }
            Relation::Near { part, anchor, .. } => {
                let (a, _) = body(problem, *part, poses[*part]);
                let (b, _) = anchor_point(problem, poses, *anchor);
                let delta = [a[0] - b[0], a[1] - b[1]];
                let length = delta[0].hypot(delta[1]).max(1.0e-9);
                let unit = [delta[0] / length, delta[1] / length];
                push(*part, unit);
                let other = match anchor {
                    Anchor::Body(index) | Anchor::Point(index, _) | Anchor::Area(index, ..) => {
                        *index
                    }
                };
                push(other, [-unit[0], -unit[1]]);
            }
            Relation::PadNear { source, anchor, .. } => {
                let (a, _) = anchor_point(problem, poses, *source);
                let (b, _) = anchor_point(problem, poses, *anchor);
                let delta = [a[0] - b[0], a[1] - b[1]];
                let length = delta[0].hypot(delta[1]).max(1.0e-9);
                let unit = [delta[0] / length, delta[1] / length];
                push(source.part(), unit);
                push(anchor.part(), [-unit[0], -unit[1]]);
            }
            Relation::Beside {
                part,
                anchor,
                side,
                max_gap,
            } => {
                let (a, ah) = body(problem, *part, poses[*part]);
                let (b, bh) = body(problem, *anchor, poses[*anchor]);
                // Axis along the relation and the sign that moves the part
                // towards its side.
                let (axis, sign) = match side {
                    Edge::Bottom => (1, 1.0),
                    Edge::Top => (1, -1.0),
                    Edge::Right => (0, 1.0),
                    Edge::Left => (0, -1.0),
                };
                let gap = sign * (a[axis] - b[axis]) - ah[axis] - bh[axis];
                let mut force = [0.0; 2];
                if gap < 0.0 {
                    // Wrong side or overlapping: the part moves out.
                    force[axis] = -sign;
                } else if gap > *max_gap {
                    force[axis] = sign;
                }
                let other = 1 - axis;
                if (a[other] - b[other]).abs() > bh[other] {
                    force[other] = (a[other] - b[other]).signum();
                }
                push(*part, force);
                push(*anchor, [-force[0], -force[1]]);
            }
            Relation::Within {
                part,
                pin,
                other,
                other_pin,
                max,
                floor,
                ..
            } => {
                let (a, b) = within_pins(problem, poses, *part, *pin, *other, *other_pin);
                let delta = [a[0] - b[0], a[1] - b[1]];
                let length = delta[0].hypot(delta[1]).max(1.0e-9);
                let distance = octilinear(a, b);
                // Closer than the floor no force: the global placement
                // forms the board's structure, which a part pushed off its
                // neighbours there reshuffles (the firestarter: J2 pushed
                // off the module turned the whole board, its wirelength
                // +51 %); the anneal, the legaliser and the refinement
                // price the floor. Beyond the maximum the steeper slope.
                if distance < *floor {
                    continue;
                }
                let slope = if distance > *max {
                    1.0 + WITHIN_STEEPNESS
                } else {
                    1.0
                };
                let unit = [slope * delta[0] / length, slope * delta[1] / length];
                push(*part, unit);
                push(*other, [-unit[0], -unit[1]]);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Status {
    pub kind: &'static str,
    pub part: usize,
    pub other: Option<usize>,
    pub satisfied: bool,
    /// Millimetres by which the constraint is missed.
    pub violation: f64,
    /// A pad proximity relation's centre-to-centre distance in millimetres.
    pub distance: Option<f64>,
    /// Unrounded evidence for an explicit pad proximity relation.
    pub pad_near: Option<PadNearStatus>,
}

#[derive(Clone, Debug)]
pub struct PadNearStatus {
    pub distance: f64,
    pub max: Option<f64>,
    pub overage: Option<f64>,
    pub satisfied: Option<bool>,
    pub pad_numbers: Option<[String; 2]>,
    /// Whether the source can be refined independently. Seating and
    /// clearance are checked separately by the refinement.
    pub refinable: bool,
}

/// Whether a measured `distance` keeps the `limit` of a `near` request:
/// `limit_kept` of its excess, computed as `raw_relation_violation`
/// computes it, so a report's row and the search agree to the last bit.
pub fn near_limit_kept(distance: f64, limit: f64) -> bool {
    limit_kept((distance - limit).max(0.0))
}

/// Count missed explicit pad limits, then sum their unrounded overages.
/// A measured proximity objective does not contribute to this key.
pub fn pad_near_requirements_key(statuses: &[Status]) -> (usize, f64) {
    statuses
        .iter()
        .filter_map(|status| status.pad_near.as_ref())
        .filter(|near| near.satisfied == Some(false))
        .fold((0, 0.0), |(count, excess), near| {
            (count + 1, excess + near.overage.unwrap_or(0.0))
        })
}

/// Would changing the whole placement keep every explicit pad limit that
/// already holds, and move no missed pair farther from its limit?
pub fn keeps_pad_near_requirements(problem: &Problem, before: &[Pose], after: &[Pose]) -> bool {
    let constraints = &problem.constraints;
    let authored = constraints
        .relations
        .len()
        .saturating_sub(constraints.automatic);
    constraints.relations[..authored].iter().all(|relation| {
        let Relation::PadNear {
            source,
            anchor,
            max: Some(limit),
            ..
        } = relation
        else {
            return true;
        };
        let distance = |poses: &[Pose]| pad_near_distance(problem, poses, *source, *anchor);
        let after = distance(after);
        near_limit_kept(after, *limit) || after <= distance(before)
    })
}

pub(crate) fn pad_near_refinable(problem: &Problem, source: Anchor, anchor: Anchor) -> bool {
    let index = source.part();
    index != anchor.part()
        && !problem.components[index].fixed
        && !problem
            .constraints
            .edges
            .iter()
            .any(|(part, _, _)| *part == index)
        && !problem
            .constraints
            .followers
            .iter()
            .any(|follower| follower.part == index || follower.leader == index)
}

/// Every constraint with whether it holds at `poses`.
pub fn report(problem: &Problem, poses: &[Pose]) -> Vec<Status> {
    let constraints = &problem.constraints;
    let mut statuses = Vec::new();
    for (part, _, _) in &constraints.edges {
        let violation = hard_violation(problem, *part, poses[*part]);
        statuses.push(Status {
            kind: "edge",
            part: *part,
            other: None,
            satisfied: violation <= 1.0e-6,
            violation,
            distance: None,
            pad_near: None,
        });
    }
    for (part, _, _) in &constraints.overhangs {
        let violation = hard_violation(problem, *part, poses[*part]);
        statuses.push(Status {
            kind: "overhang",
            part: *part,
            other: None,
            satisfied: violation <= 1.0e-6,
            violation,
            distance: None,
            pad_near: None,
        });
    }
    for (part, _) in &constraints.regions {
        let violation = hard_violation(problem, *part, poses[*part]);
        statuses.push(Status {
            kind: "region",
            part: *part,
            other: None,
            satisfied: violation <= 1.0e-6,
            violation,
            distance: None,
            pad_near: None,
        });
    }
    let own = constraints.relations.len() - constraints.automatic.min(constraints.relations.len());
    for relation in &constraints.relations[..own] {
        let objective = matches!(relation, Relation::PadNear { max: None, .. });
        let violation = if objective {
            0.0
        } else {
            relation_violation(problem, poses, relation)
        };
        let [part, other] = relation.parts();
        // A row member's place names the member, not the row's first part.
        let (part, other, pad_near) = match relation {
            Relation::Near { anchor, .. } => (part, Some(anchor.reported_part()), None),
            Relation::PadNear {
                source,
                anchor,
                max,
                pad_numbers,
            } => {
                let distance = pad_near_distance(problem, poses, *source, *anchor);
                (
                    Some(source.reported_part()),
                    Some(anchor.reported_part()),
                    Some(PadNearStatus {
                        distance,
                        max: *max,
                        overage: max.map(|limit| (distance - limit).max(0.0)),
                        satisfied: max.map(|limit| near_limit_kept(distance, limit)),
                        pad_numbers: pad_numbers.clone(),
                        refinable: pad_near_refinable(problem, *source, *anchor),
                    }),
                )
            }
            _ => (part, other, None),
        };
        statuses.push(Status {
            kind: match relation {
                Relation::PadNear { max: None, .. } => "pad_near_objective",
                Relation::Near { .. } | Relation::PadNear { .. } | Relation::NearAny { .. } => {
                    "near"
                }
                Relation::Beside { .. } => "relative",
                Relation::Apart { .. } => "apart",
                Relation::Within { .. } => "length",
            },
            part: part.unwrap_or(0),
            other,
            satisfied: violation <= 1.0e-6,
            violation,
            distance: pad_near.as_ref().map(|pair| pair.distance),
            pad_near,
        });
    }
    statuses
}

/// The constraints kept by construction (`Constraints::kept`), with
/// whether `poses` keep them: a part on its side (a row's member on its
/// row's), at one of its allowed angles. Not part of `report`: the
/// placement's ranking never sees them.
pub fn report_kept(problem: &Problem, poses: &[Pose]) -> Vec<Status> {
    problem
        .constraints
        .kept
        .iter()
        .map(|kept| {
            let leader = problem
                .constraints
                .followers
                .iter()
                .find(|follower| follower.part == kept.part)
                .map_or(kept.part, |follower| follower.leader);
            let side = kept
                .side
                .is_none_or(|side| problem.components[leader].side == side);
            let angle = poses[kept.part].angle.rem_euclid(360.0);
            let turned = kept.angles.is_empty()
                || kept.angles.iter().any(|allowed| {
                    let difference = (allowed.rem_euclid(360.0) - angle).abs();
                    difference < 1.0e-6 || (difference - 360.0).abs() < 1.0e-6
                });
            let moved = kept.position.map_or(0.0, |position| {
                let at = poses[kept.part].position;
                ((at[0] - position[0]).powi(2) + (at[1] - position[1]).powi(2)).sqrt()
            });
            Status {
                kind: kept.kind,
                part: kept.part,
                other: None,
                satisfied: side && turned && moved <= 1.0e-3,
                violation: if moved > 1.0e-3 { moved } else { 0.0 },
                distance: None,
                pad_near: None,
            }
        })
        .collect()
}

/// Snaps a component origin to the placement grid. Parts against a
/// constrained edge get a grid phase that puts the constrained side exactly
/// on the edge (flush), and keep grid steps along it.
pub fn snap_position(problem: &Problem, index: usize, position: Point, angle: f64) -> Point {
    let grid = problem.grid;
    if grid <= 0.0 {
        return position;
    }
    let phase = grid_phase(
        problem,
        index,
        problem.components[index].center(Pose { position, angle }),
        angle,
    );
    let snap = |value: f64, phase: f64| ((value - phase) / grid).round() * grid + phase;
    [snap(position[0], phase[0]), snap(position[1], phase[1])]
}

/// `center` moved across each edge that holds `index` to where the part
/// lies flush with it (its copper at the clearance the edge asks for):
/// the coordinate `grid_phase` aligns the grid to.
pub fn flush_center(problem: &Problem, index: usize, center: Point, angle: f64) -> Point {
    let component = &problem.components[index];
    let half = component.half_extent(angle);
    let bounds = edge_frame(problem, center, half);
    let offsets = copper_edge_offsets(problem, index, angle);
    let mut flush = center;
    for (part, edge, _) in &problem.constraints.edges {
        if *part != index {
            continue;
        }
        let offset = offsets[side_index(*edge)];
        match edge {
            Edge::Left => flush[0] = bounds[0] + half[0] + offset,
            Edge::Right => flush[0] = bounds[2] - half[0] - offset,
            Edge::Top => flush[1] = bounds[1] + half[1] + offset,
            Edge::Bottom => flush[1] = bounds[3] - half[1] - offset,
        }
    }
    flush
}

fn grid_phase(problem: &Problem, index: usize, at: Point, angle: f64) -> Point {
    let mut phase = [0.0, 0.0];
    let constraints = &problem.constraints;
    if constraints.edges.is_empty() && constraints.overhangs.is_empty() {
        return phase;
    }
    // Most parts have neither: the board's box and the pads' offsets are
    // work the snap of every anneal move paid for nothing.
    let held = constraints.edges.iter().any(|(part, _, _)| *part == index);
    let overhang = constraints.overhang(index);
    if !held && overhang.is_none() {
        return phase;
    }
    let grid = problem.grid;
    let component = &problem.components[index];
    let half = component.half_extent(angle);
    let bounds = edge_frame(problem, at, half);
    let offsets = if held {
        copper_edge_offsets(problem, index, angle)
    } else {
        [0.0; 4]
    };
    for (part, edge, _) in &constraints.edges {
        if *part != index {
            continue;
        }
        let offset = offsets[side_index(*edge)];
        let (axis, coordinate) = match edge {
            Edge::Left => (0, bounds[0] + half[0] + offset),
            Edge::Right => (0, bounds[2] - half[0] - offset),
            Edge::Top => (1, bounds[1] + half[1] + offset),
            Edge::Bottom => (1, bounds[3] - half[1] - offset),
        };
        let mut center = [0.0, 0.0];
        center[axis] = coordinate;
        phase[axis] = component.position_for_center(center, angle)[axis].rem_euclid(grid);
    }
    if let Some((edge, local)) = overhang {
        let outside = overhang_box(
            problem,
            index,
            Pose {
                position: [0.0, 0.0],
                angle,
            },
            local,
        );
        let (axis, origin) = match edge {
            Edge::Left => (0, bounds[0] - outside[2]),
            Edge::Top => (1, bounds[1] - outside[3]),
            Edge::Right => (0, bounds[2] - outside[0]),
            Edge::Bottom => (1, bounds[3] - outside[1]),
        };
        phase[axis] = origin.rem_euclid(grid);
    }
    phase
}

/// Where a relation wants its part's body centre: the anchor point (near),
/// just off the anchor's body on the relation's side (relative), or far
/// enough from the anchor the way the part lies already (apart).
pub fn relation_target(problem: &Problem, poses: &[Pose], relation: &Relation) -> Point {
    let index = relation.parts()[0].expect("a relation always has a part");
    relation_target_at(problem, poses, relation, poses[index].angle)
}

/// Target body centre with the moving part turned to `angle`.
pub fn relation_target_at(
    problem: &Problem,
    poses: &[Pose],
    relation: &Relation,
    angle: f64,
) -> Point {
    match relation {
        Relation::Apart { part, anchor, min } => {
            let (a, ah) = body(problem, *part, poses[*part]);
            let (b, bh) = body(problem, *anchor, poses[*anchor]);
            let delta = [a[0] - b[0], a[1] - b[1]];
            let length = delta[0].hypot(delta[1]);
            let unit = if length > 1.0e-9 {
                [delta[0] / length, delta[1] / length]
            } else {
                [1.0, 0.0]
            };
            let distance = ah[0].hypot(ah[1]) + bh[0].hypot(bh[1]) + min;
            [b[0] + unit[0] * distance, b[1] + unit[1] * distance]
        }
        Relation::Near { anchor, .. } => anchor_point(problem, poses, *anchor).0,
        Relation::PadNear { source, anchor, .. } => {
            let component = &problem.components[source.part()];
            let local = match source {
                Anchor::Point(_, local) | Anchor::Area(_, _, local, _) => *local,
                Anchor::Body(_) => component.body_center,
            };
            let [x, y] = anchor_point(problem, poses, *anchor).0;
            let [dx, dy] = component.offset(
                [
                    component.body_center[0] - local[0],
                    component.body_center[1] - local[1],
                ],
                angle,
            );
            [x + dx, y + dy]
        }
        Relation::NearAny { part, anchors, .. } => {
            let own = body(problem, *part, poses[*part]);
            anchors
                .iter()
                .map(|anchor| anchor_point(problem, poses, *anchor).0)
                .min_by(|a, b| {
                    let gap = |point: &Point| (own.0[0] - point[0]).hypot(own.0[1] - point[1]);
                    gap(a).total_cmp(&gap(b))
                })
                .unwrap_or(own.0)
        }
        Relation::Beside {
            part,
            anchor,
            side,
            max_gap,
        } => {
            let (_, ah) = body(problem, *part, poses[*part]);
            let (b, bh) = body(problem, *anchor, poses[*anchor]);
            let gap = max_gap / 2.0;
            match side {
                Edge::Bottom => [b[0], b[1] + bh[1] + gap + ah[1]],
                Edge::Top => [b[0], b[1] - bh[1] - gap - ah[1]],
                Edge::Right => [b[0] + bh[0] + gap + ah[0], b[1]],
                Edge::Left => [b[0] - bh[0] - gap - ah[0], b[1]],
            }
        }
        Relation::Within {
            part,
            pin,
            other,
            other_pin,
            soft,
            floor,
            ..
        } => {
            // The body moved along the line between the pins until its pin
            // lies `soft` from the other's, or `floor` where it lies closer
            // (pins at one spot: along x).
            let (a, b) = within_pins(problem, poses, *part, *pin, *other, *other_pin);
            let (center, _) = body(problem, *part, poses[*part]);
            let distance = octilinear(a, b);
            if distance < *floor && distance <= 1.0e-9 {
                return [center[0] - floor, center[1]];
            }
            let share = if distance > *soft {
                1.0 - soft / distance
            } else if distance < *floor {
                1.0 - floor / distance
            } else {
                0.0
            };
            [
                center[0] + share * (b[0] - a[0]),
                center[1] + share * (b[1] - a[1]),
            ]
        }
    }
}

#[cfg(test)]
mod nearest_tests {
    use super::*;

    /// A small deterministic generator (xorshift).
    fn numbers(seed: u64) -> impl FnMut() -> f64 {
        let mut state = seed;
        move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    #[test]
    fn linked_partners_answer_as_the_set() {
        let mut next = numbers(11);
        let mut constraints = Constraints::default();
        let parts = 60;
        let pick = |next: &mut dyn FnMut() -> f64| (next() * parts as f64) as usize;
        for _ in 0..80 {
            let part = pick(&mut next);
            if next() < 0.5 {
                let anchor = Anchor::Body(pick(&mut next));
                constraints.relations.push(Relation::Near {
                    part,
                    anchor,
                    max: 1.0,
                });
            } else {
                let anchors = (0..1 + (next() * 30.0) as usize)
                    .map(|_| Anchor::Point(pick(&mut next), [0.0, 0.0]))
                    .collect();
                constraints.relations.push(Relation::NearAny {
                    part,
                    anchors,
                    max: 1.0,
                });
            }
        }
        constraints.link_pairs();
        assert!(!constraints.linked_partners.is_empty());
        for a in 0..parts + 2 {
            for b in 0..parts + 2 {
                assert_eq!(
                    constraints.linked(a, b),
                    constraints.linked.contains(&(a.min(b), a.max(b))),
                    "{a} {b}"
                );
            }
        }
    }

    #[test]
    fn hypot_is_at_least_the_larger_argument() {
        let mut next = numbers(7);
        for _ in 0..1_000_000 {
            let scale = 10f64.powi((next() * 8.0) as i32 - 4);
            let (x, y) = (next() * scale, next() * scale * next());
            assert!(x.hypot(y) >= x.max(y), "{x} {y}");
        }
    }

    #[test]
    fn a_limit_is_kept_by_one_predicate_at_one_tolerance() {
        // The trial of 2026-11-28: limits its own template wrote, parts
        // snapped to the grid, "missed" by microns in the verdict.
        assert!(near_limit_kept(1.504778, 1.5));
        assert!(near_limit_kept(1.6025, 1.6));
        assert!(near_limit_kept(1.5, 1.5) && near_limit_kept(0.3, 1.5));
        assert!(!near_limit_kept(1.56, 1.5));
        // The search and the report cannot disagree: both are `limit_kept`
        // of the same excess.
        let mut next = numbers(3);
        for _ in 0..100_000 {
            let limit = next() * 10.0;
            let distance = limit + (next() - 0.5) * 0.2;
            let excess = (distance - limit).max(0.0);
            let search_keeps = excess <= RELATION_TOLERANCE;
            assert_eq!(near_limit_kept(distance, limit), search_keeps);
            assert_eq!(limit_kept(excess), search_keeps);
        }
    }

    #[test]
    fn the_nearest_anchor_gives_the_violation_of_every_anchor() {
        let as_read = |value: f64| {
            if value <= RELATION_TOLERANCE {
                0.0
            } else {
                value
            }
        };
        let mut next = numbers(11);
        for case in 0..100_000 {
            let mut point = |spread: f64| [next() * spread, next() * spread];
            let own = (point(40.0), point(3.0));
            let count = case % 30;
            let anchors: Vec<(Point, Point)> =
                (0..count).map(|_| (point(40.0), point(2.0))).collect();
            let max = [0.0, 0.5, 2.0, 5.0][case % 4];
            let every = anchors
                .iter()
                .map(|anchor| (box_gap(own, *anchor) - max).max(0.0))
                .fold(f64::INFINITY, f64::min)
                .min(f64::MAX);
            let nearest = nearest_violation(own, anchors.iter().copied(), max);
            assert_eq!(
                as_read(nearest).to_bits(),
                as_read(every).to_bits(),
                "case {case}: {nearest} against {every}"
            );
        }
    }
}
