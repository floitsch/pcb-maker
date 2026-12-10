// Copyright (C) 2026 Florian Loitsch.

//! A layout that continues a previous board (`--reuse-routes`): which
//! parts keep the pose that board has them at, and which are placed anew.
//!
//! The request is a finished board plus a change (a part moved, a rule
//! added), and the previous board is the state it starts from: its outline
//! is the outline where the constraints give none (`take_previous_outline`),
//! a part on `"edge": "any"` stays at the edge it lies at
//! (`keep_previous_edges`). Three kinds of parts do not keep their pose,
//! and every other part with a counterpart on the previous board does:
//!
//! - a part whose constraints the previous pose does not keep (by the
//!   placer's one predicate, `pcb_placer::constraints::limit_kept`);
//! - a part the request's own holds displace: its previous pose collides
//!   with a held part that is not where the previous board has it, by the
//!   placer's legality at its last relaxation level (the tightest bodies
//!   and spacing any placement of the board may end at), or lies off the
//!   outline or outside its region there;
//! - a part without a previous pose to take: new, renamed ambiguously,
//!   another footprint or side, an angle the constraints no longer allow,
//!   or a part that carries board marks placed for another pose.
//!
//! Of those, a part that only lost its place (a held part now lies there,
//! its footprint changed) moves to the nearest pose that is legal among
//! the parts that stay (`settle`); the others are placed anew.
//!
//! The parts the request holds (`fixed`, `place`, locked ones) stay the
//! request's. The kept and the settled parts are handed to the placer as held
//! (`KiCadBoardPlacerConfig::kept_poses`) in a copy of the project that
//! has them at their previous poses, so the placer places only the rest,
//! around them, with every rule it has. `reuse::try_reuse` then keeps the
//! previous copper of the nets whose pads did not move.

use super::*;
use crate::board_router::{RouteReuseIdentities, read_route_reuse};

/// What a layout continuing a previous board decided about its parts, in
/// `board-layout.json`'s `route_reuse_placement.incremental` and the
/// verdict's `route_reuse`.
#[derive(Clone, Debug, Serialize)]
pub struct KiCadIncrementalReuse {
    /// `planned` (while the layout runs), `accepted` (the returned board
    /// continues the previous one), `fallback` (the returned board was
    /// laid out from nothing; `reason` says why the continued one was not
    /// kept or was contested) or `skipped` (no part could keep its
    /// previous pose; `reason`).
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Which board the layout returned and why, in a sentence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    /// Where the board was laid out both ways (the continued board had
    /// new KiCad errors): how each stands, as `decide_between` ranks them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compared: Option<KiCadReuseComparison>,
    /// Parts kept at the previous board's poses.
    pub kept_poses: usize,
    /// Of those, the parts the input board had elsewhere.
    pub moved_to_previous: usize,
    /// Parts the request holds itself (`fixed`, `place`, locked).
    pub held_by_request: usize,
    /// The parts that did not keep their pose, each with why: moved to
    /// the nearest free place (`moved_mm`) or placed anew.
    pub replaced: Vec<KiCadReplacedPart>,
    /// Where the outline comes from when it is the previous board's (the
    /// constraints give none), with its size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<String>,
    /// The parts on `"edge": "any"` that stay at the edge the previous
    /// board has them at, with that edge.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub edges: BTreeMap<String, String>,
    /// On the returned continued board: every part that is not where the
    /// previous board has it, the farthest first, with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<KiCadMovedPart>,
    /// The work of the attempt (placement, checks and routes), charged to
    /// the layout's budget also where it fell back.
    pub work_seconds: f64,
}

/// How a laid out board stands in KiCad's check: whether it is complete
/// (no unconnected item, no error, parity and ERC clean), its unconnected
/// items and its DRC errors. Boards rank by these in this order, as a
/// layout's verdict does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct KiCadLayoutStanding {
    pub complete: bool,
    pub unconnected: usize,
    pub errors: usize,
}

impl KiCadLayoutStanding {
    pub(super) fn of(result: &KiCadBoardLayoutResult) -> Option<Self> {
        result.routed.native.as_ref().map(|native| Self {
            complete: native.complete,
            unconnected: native.selected_net_unconnected_items,
            errors: native.drc_design_violations,
        })
    }

    fn rank(&self) -> (bool, usize, usize) {
        (!self.complete, self.unconnected, self.errors)
    }

    fn text(&self) -> String {
        format!(
            "{}{} unconnected item(s), {} error(s) by KiCad",
            if self.complete { "complete, " } else { "" },
            self.unconnected,
            self.errors
        )
    }
}

/// The two boards of a request laid out both ways (`None`: KiCad did not
/// check that board, or its layout failed).
#[derive(Clone, Debug, Serialize)]
pub struct KiCadReuseComparison {
    pub continued: Option<KiCadLayoutStanding>,
    pub from_nothing: Option<KiCadLayoutStanding>,
}

/// Whether the continued board is returned rather than the one laid out
/// from nothing, and why in a sentence: the better by `KiCadLayoutStanding`'s
/// order (complete first, then fewer unconnected items, then fewer
/// errors), the continued board where they stand alike (it is the one the
/// request asked for), and the checked one where KiCad checked only one.
pub(super) fn decide_between(
    continued: Option<KiCadLayoutStanding>,
    from_nothing: Option<KiCadLayoutStanding>,
) -> (bool, String) {
    match (continued, from_nothing) {
        (Some(continued), Some(from_nothing)) => {
            let taken = continued.rank() <= from_nothing.rank();
            let by = if continued.rank() == from_nothing.rank() {
                "they stand alike, and the continued board keeps the previous one's parts and copper"
            } else if continued.complete != from_nothing.complete {
                "only it is complete"
            } else if continued.unconnected != from_nothing.unconnected {
                "it has fewer unconnected items"
            } else {
                "it has fewer errors"
            };
            (
                taken,
                format!(
                    "the {} is returned: {by} (continued: {}; from nothing: {})",
                    if taken {
                        "continued board"
                    } else {
                        "board laid out from nothing"
                    },
                    continued.text(),
                    from_nothing.text()
                ),
            )
        }
        (Some(continued), None) => (
            true,
            format!(
                "the continued board is returned: the layout from nothing gave no board KiCad checked (continued: {})",
                continued.text()
            ),
        ),
        (None, _) => (
            false,
            "the board laid out from nothing is returned: KiCad did not check the continued board"
                .into(),
        ),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct KiCadReplacedPart {
    pub part: String,
    pub why: String,
    /// How far the part was moved to the nearest pose that is legal among
    /// the parts that stay; without it the placer placed the part anew.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_mm: Option<f64>,
}

/// A part of the continued board that is not where the previous board
/// has it.
#[derive(Clone, Debug, Serialize)]
pub struct KiCadMovedPart {
    pub part: String,
    pub distance_mm: f64,
    /// Its angle changed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub turned: bool,
    pub why: String,
}

/// A planned attempt: the project to lay out and its settings.
pub(super) struct Plan {
    /// A copy of the source project whose board has the kept parts at
    /// their previous poses (beside the output directory; removed by
    /// `Plan::remove`).
    pub input: PathBuf,
    pub config: KiCadBoardLayoutConfig,
}

impl Plan {
    pub(super) fn remove(&self) {
        let _ = fs::remove_dir_all(&self.input);
    }
}

/// Two poses that are the same on the board (KiCad's nanometres).
fn same_pose(a: placer::Pose, b: placer::Pose) -> bool {
    (a.position[0] - b.position[0]).abs() <= 1.0e-6
        && (a.position[1] - b.position[1]).abs() <= 1.0e-6
        && ((a.angle - b.angle + 180.0).rem_euclid(360.0) - 180.0).abs() <= 1.0e-6
}

/// The relaxation of the last level a placement of `problem` may end at
/// (`pcb_placer`'s `relaxation_levels`): no halos, the least spacing, the
/// fine grid, tight bodies inset to the rules' edge clearance, courtyards
/// that may touch. A pose illegal here is illegal at every level.
pub(super) fn last_level(problem: &placer::Problem) -> placer::Relaxation {
    placer::Relaxation {
        spacing: problem.min_spacing,
        grid: problem.grid.min(0.1),
        halo_scale: 0.0,
        small_halo_scale: 0.0,
        edge_inset: true,
        tight: true,
        edge_copper: !problem.constraints.edges.is_empty(),
        edge_rule: (problem.constraints.copper_edge + 0.05).min(problem.edge_margin),
        courtyard_spacing: true,
        pad_clearance: false,
        halos: None,
        on_marks: Vec::new(),
    }
}

/// Per reference: the footprint's library name and layer, and its pose;
/// a reference two footprints share names neither.
type FootprintIdentity = (String, String);
fn footprints_by_reference(
    board: &Expr,
) -> BTreeMap<String, (FootprintIdentity, Result<[f64; 3], String>)> {
    let mut by_reference = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for footprint in board
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let Some(reference) = footprint_reference(footprint) else {
            continue;
        };
        let identity = (
            footprint
                .children()
                .get(1)
                .and_then(Expr::atom)
                .unwrap_or("")
                .to_string(),
            form_atom(footprint, "layer", 1).unwrap_or("").to_string(),
        );
        if by_reference
            .insert(reference.clone(), (identity, form_at(footprint)))
            .is_some()
        {
            ambiguous.insert(reference);
        }
    }
    by_reference.retain(|reference, _| !ambiguous.contains(reference));
    by_reference
}

/// What `decide` makes of the parts: per part of the lowered board, the
/// previous pose it keeps (`kept`), and the parts placed anew with why.
pub(super) struct Decision {
    pub kept: BTreeMap<usize, placer::Pose>,
    pub replaced: Vec<KiCadReplacedPart>,
    pub held_by_request: usize,
    /// The parts that only lost their place (a held part lies there now,
    /// the pose left the board, the footprint changed on the same side),
    /// with the previous pose: `settle` moves them as little as resolves it.
    pub displaced: BTreeMap<usize, placer::Pose>,
}

/// Decides which parts of `lowered` (the current board as the placer
/// lowers it, with the request's constraints) keep the pose `previous`
/// has them at. `current` is the board `lowered` came from.
pub(super) fn decide(
    previous: &Expr,
    current: &Expr,
    lowered: &crate::board_placer::LoweredPlacement,
) -> Decision {
    let identities = RouteReuseIdentities::of(previous, current);
    let old = footprints_by_reference(previous);
    let new = footprints_by_reference(current);
    let problem = &lowered.problem;
    let count = lowered.references.len().min(problem.components.len());
    let with_marks: BTreeSet<usize> = lowered
        .attached_marks
        .iter()
        .map(|&(_, part)| part)
        .collect();
    let mut poses = problem.poses.clone();
    let mut kept = BTreeMap::new();
    let mut displaced = BTreeMap::new();
    let mut replaced: BTreeMap<usize, String> = BTreeMap::new();
    // The held parts that are not where the previous board has them: what
    // the request moved (or added).
    let mut changed_holds = Vec::new();
    let mut held_by_request = 0;
    for (index, reference) in lowered.references.iter().enumerate().take(count) {
        let component = &problem.components[index];
        let Some((identity, _)) = new.get(reference) else {
            // Not a footprint the board names once (a mark, a rule area,
            // a repeated reference): neither kept nor ours to place.
            continue;
        };
        let before = identities
            .previous_reference(reference)
            .and_then(|old_reference| old.get(old_reference))
            .and_then(|(old_identity, at)| Some((old_identity, at.as_ref().ok()?)));
        let previous_pose = before.map(|(_, at)| placer::Pose {
            position: [at[0], at[1]],
            angle: at[2],
        });
        if component.fixed {
            if !component.pins.is_empty() {
                held_by_request += 1;
            }
            if previous_pose.is_none_or(|pose| !same_pose(pose, problem.poses[index])) {
                changed_holds.push(index);
            }
            continue;
        }
        let Some(((old_identity, _), pose)) = before.zip(previous_pose) else {
            replaced.insert(index, "not on the previous board".into());
            continue;
        };
        if old_identity != identity {
            replaced.insert(
                index,
                "another footprint or side than on the previous board".into(),
            );
            if old_identity.1 == identity.1 && !with_marks.contains(&index) {
                displaced.insert(index, pose);
            }
            continue;
        }
        let angle_allowed = component
            .angle_options
            .iter()
            .any(|angle| ((angle - pose.angle + 180.0).rem_euclid(360.0) - 180.0).abs() <= 1.0e-6);
        if !angle_allowed {
            replaced.insert(
                index,
                format!("its previous angle {} is not allowed now", pose.angle),
            );
            continue;
        }
        if with_marks.contains(&index) && !same_pose(pose, problem.poses[index]) {
            replaced.insert(
                index,
                "it carries board marks the input placed for another pose".into(),
            );
            continue;
        }
        poses[index] = pose;
        kept.insert(index, pose);
    }
    // Previous poses that miss a constraint of the request.
    for status in report::constraints_at(lowered, &poses, None) {
        // (an advisory entry's miss does not cost a previous pose)
        if !status.binding_miss() {
            continue;
        }
        let Some(index) = (0..count).find(|index| lowered.references[*index] == status.part) else {
            continue;
        };
        if kept.remove(&index).is_some() {
            replaced.insert(
                index,
                match (&status.other, status.distance_mm) {
                    (Some(other), Some(distance)) => format!(
                        "its previous pose misses `{}` to {other} ({distance:.3} mm)",
                        status.kind
                    ),
                    (Some(other), None) => format!(
                        "its previous pose misses `{}` to {other} by {:.3} mm",
                        status.kind, status.violation_mm
                    ),
                    _ => format!("its previous pose misses `{}`", status.kind),
                },
            );
        }
    }
    // Previous poses the request's holds displace, or that left the board.
    let mut tightest = problem.clone();
    last_level(problem).apply(&mut tightest);
    let off: Vec<usize> = kept
        .keys()
        .copied()
        .filter(|&index| {
            !placer::legal::is_legal(
                &tightest,
                &poses,
                index,
                poses[index],
                changed_holds.iter().copied(),
            )
        })
        .collect();
    for index in off {
        kept.remove(&index);
        // Off the board or outside its region whoever its neighbours are;
        // else the held part it now meets.
        let fits =
            placer::legal::is_legal(&tightest, &poses, index, poses[index], std::iter::empty());
        let by = changed_holds.iter().copied().find(|&hold| {
            fits && placer::legal::conflict_kind(&tightest, &poses, index, poses[index], hold)
                .is_some()
        });
        displaced.insert(index, poses[index]);
        replaced.insert(
            index,
            match by {
                Some(hold) => format!("{} is now where it was", lowered.references[hold]),
                None => "its previous pose is off the board or outside its region now".into(),
            },
        );
    }
    // A row moves as one part: its members go together.
    loop {
        let split: Vec<(usize, usize)> = problem
            .constraints
            .followers
            .iter()
            .filter_map(|follower| {
                let (part, leader) = (follower.part, follower.leader);
                match (kept.contains_key(&part), kept.contains_key(&leader)) {
                    (true, false) if !problem.components[leader].fixed => Some((part, leader)),
                    (false, true) if !problem.components[part].fixed => Some((leader, part)),
                    _ => None,
                }
            })
            .collect();
        if split.is_empty() {
            break;
        }
        for (still_kept, other) in split {
            if kept.remove(&still_kept).is_some() {
                displaced.remove(&still_kept);
                replaced.insert(
                    still_kept,
                    format!(
                        "it moves with {}, which is placed anew",
                        lowered.references[other]
                    ),
                );
            }
        }
    }
    Decision {
        kept,
        replaced: replaced
            .into_iter()
            .map(|(index, why)| KiCadReplacedPart {
                part: lowered.references[index].clone(),
                why,
                moved_mm: None,
            })
            .collect(),
        held_by_request,
        // A row's member moves with its row, by the placer.
        displaced: displaced
            .into_iter()
            .filter(|(index, _)| {
                !problem
                    .constraints
                    .followers
                    .iter()
                    .any(|follower| follower.part == *index || follower.leader == *index)
            })
            .collect(),
    }
}

/// The board's own outline: its top-level graphics on Edge.Cuts.
fn is_edge_cut(item: &Expr) -> bool {
    item.head().is_some_and(|head| head.starts_with("gr_"))
        && form_atom(item, "layer", 1) == Some("Edge.Cuts")
}

/// What the previous board gave the outline (`take_previous_outline`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PreviousOutline {
    /// Its Edge.Cuts graphics: the request gives no outline.
    Drawn,
    /// Its corner: the request gives the size the previous board has.
    Placed,
}

impl PreviousOutline {
    fn why(self) -> &'static str {
        match self {
            Self::Drawn => "the constraints give none",
            Self::Placed => "the constraints give its size, so it stays where it is",
        }
    }
}

/// The box of the previous board's outline, mm.
fn outline_box(previous: &Expr) -> Option<[f64; 4]> {
    let loops = crate::outline::board_loops(previous).ok()?;
    let bounds = loops.outline.iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |bounds, point| {
            [
                bounds[0].min(point[0]),
                bounds[1].min(point[1]),
                bounds[2].max(point[0]),
                bounds[3].max(point[1]),
            ]
        },
    );
    bounds
        .iter()
        .all(|value| value.is_finite())
        .then_some(bounds)
}

/// The previous board's outline is the outline where the request does
/// not change it:
///
/// - the request gives none: an `outline` entry that leaves the size to
///   the parts (an import's starter has `"outline": {}`), or no entry and
///   a board without an outline. `board` then gets the previous board's
///   Edge.Cuts graphics in place of its own and the constraints lose the
///   entry (so nothing sizes the outline again);
/// - the request gives a size without a corner, and it is the size of the
///   previous board's outline: the entry gets the previous outline's
///   corner. (Without it the outline is drawn from the corner of the
///   input board's outline, an import's, and lies elsewhere under the
///   previous parts and copper: 3.56 mm to the left on cynthion-hardware,
///   where the kept connectors then broke the edge clearance.)
///
/// Returns which it did.
pub(super) fn take_previous_outline(
    previous: &Expr,
    board: &mut Expr,
    constraints: &mut Option<KiCadConstraintsSource>,
) -> Option<PreviousOutline> {
    let own = board.children().iter().any(is_edge_cut);
    if let Some(KiCadConstraintsSource::Inline(constraints)) = constraints
        && let Some(outline) = &mut constraints.outline
        && let (Some(width), Some(height), None, None) =
            (outline.width, outline.height, outline.x, outline.y)
        && outline.polygon.is_none()
        && outline.pieces.is_empty()
    {
        let bounds = outline_box(previous)?;
        if (bounds[2] - bounds[0] - width).abs() > 1.0e-3
            || (bounds[3] - bounds[1] - height).abs() > 1.0e-3
        {
            return None;
        }
        outline.x = Some(bounds[0]);
        outline.y = Some(bounds[1]);
        return Some(PreviousOutline::Placed);
    }
    let given = match constraints {
        Some(KiCadConstraintsSource::Inline(constraints)) => match &constraints.outline {
            Some(outline) => {
                !(outline.automatic()
                    && outline.area_factor.is_none()
                    && outline.aspect.is_none()
                    && !outline.shrink
                    && outline.cutouts.is_empty())
            }
            None => own,
        },
        // (Not read yet: the layout resolves a file before it plans.)
        Some(_) => true,
        None => own,
    };
    let cuts: Vec<Expr> = previous
        .children()
        .iter()
        .filter(|item| is_edge_cut(item))
        .cloned()
        .collect();
    if given || cuts.is_empty() {
        return None;
    }
    let Expr::List(items) = board else {
        return None;
    };
    let at = items.iter().position(is_edge_cut).unwrap_or(items.len());
    items.retain(|item| !is_edge_cut(item));
    let at = at.min(items.len());
    items.splice(at..at, cuts);
    if let Some(KiCadConstraintsSource::Inline(constraints)) = constraints {
        constraints.outline = None;
    }
    Some(PreviousOutline::Drawn)
}

/// The layout from nothing of a request with `--reuse-routes` (the
/// previous board was not continued) keeps the previous board's outline
/// as the continuation does (`take_previous_outline`): a copy of the
/// project with it, beside the output directory, and the settings to lay
/// it out with. `None` where the previous board gives the outline nothing
/// (the request has its own) or the copy cannot be made: the source
/// project is laid out as it is.
pub(super) fn from_nothing(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    config: &KiCadBoardLayoutConfig,
    router_config: &KiCadBoardRouterConfig,
    prior: &Path,
) -> Option<Plan> {
    let previous = read_route_reuse(prior).ok()?.board;
    let board_settings = router_config
        .with_board_settings(source_directory, board_id)
        .ok()?;
    let mut placer_config =
        layout_placer_config(config, board_settings.as_ref(), source_directory).ok()?;
    let source_board = source_directory.join(format!("{board_id}.kicad_pcb"));
    let mut board =
        crate::canonical_order::parse_board(&fs::read_to_string(source_board).ok()?).ok()?;
    let kept = take_previous_outline(&previous, &mut board, &mut placer_config.constraints)?;
    let bounds = outline_box(&previous)?;
    let name = output_directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "layout".into());
    let input = output_directory.with_file_name(format!("{name}.reuse-outline"));
    let _ = fs::remove_dir_all(&input);
    let staged = copy_directory_tree(source_directory, &input).and_then(|()| {
        fs::write(
            input.join(format!("{board_id}.kicad_pcb")),
            format!("{}\n", encode(&board)),
        )
        .map_err(|error| error.to_string())
    });
    if staged.is_err() {
        let _ = fs::remove_dir_all(&input);
        return None;
    }
    eprintln!(
        "layout: reuse: the layout from nothing keeps the previous board's outline, {:.1} x {:.1} mm ({})",
        bounds[2] - bounds[0],
        bounds[3] - bounds[1],
        kept.why()
    );
    let mut config = config.clone();
    config.placer.constraints = placer_config.constraints;
    Some(Plan { input, config })
}

/// `placer_config` without its entries on `"edge": "any"` (`None`: it has
/// none).
pub(super) fn without_any_edges(
    placer_config: &KiCadBoardPlacerConfig,
) -> Option<KiCadBoardPlacerConfig> {
    let Some(KiCadConstraintsSource::Inline(constraints)) = &placer_config.constraints else {
        return None;
    };
    if !constraints.edge.iter().any(|entry| entry.edge == "any") {
        return None;
    }
    let mut free = placer_config.clone();
    if let Some(KiCadConstraintsSource::Inline(constraints)) = &mut free.constraints {
        constraints.edge.retain(|entry| entry.edge != "any");
    }
    Some(free)
}

/// A part on `"edge": "any"` that the previous board has (same footprint
/// and side) stays at the edge it lies nearest to there: the entry gets
/// that edge, so the placer's own choice (a placement without the entry,
/// thrown away) cannot send a connector to another edge. `board` and
/// `lowered` are the current board with the outline the layout will have,
/// lowered without the entries on any edge (`without_any_edges`). Returns
/// the edges given, by part.
pub(super) fn keep_previous_edges(
    previous: &Expr,
    board: &Expr,
    lowered: &crate::board_placer::LoweredPlacement,
    placer_config: &mut KiCadBoardPlacerConfig,
) -> BTreeMap<String, String> {
    let mut chosen = BTreeMap::new();
    let problem = &lowered.problem;
    if problem.outline.len() < 3 {
        return chosen;
    }
    let identities = RouteReuseIdentities::of(previous, board);
    let old = footprints_by_reference(previous);
    let new = footprints_by_reference(board);
    let Some(KiCadConstraintsSource::Inline(constraints)) = &mut placer_config.constraints else {
        return chosen;
    };
    for entry in constraints
        .edge
        .iter_mut()
        .filter(|entry| entry.edge == "any" && entry.uuid.is_none())
    {
        let Some(index) = lowered
            .references
            .iter()
            .position(|reference| *reference == entry.part)
        else {
            continue;
        };
        let (Some((identity, _)), Some((old_identity, Ok(at)))) = (
            new.get(&entry.part),
            identities
                .previous_reference(&entry.part)
                .and_then(|reference| old.get(reference)),
        ) else {
            continue;
        };
        if identity != old_identity {
            continue;
        }
        let component = &problem.components[index];
        let pose = placer::Pose {
            position: [at[0], at[1]],
            angle: at[2],
        };
        let edge = crate::board_placer::nearest_edge(
            component.center(pose),
            component.half_extent(pose.angle),
            problem.bounds(),
            &problem.constraints.sides,
            0.0,
        );
        entry.edge = edge.to_string();
        chosen.insert(entry.part.clone(), edge.to_string());
    }
    chosen
}

/// How far `settle` looks for a part's nearest legal pose, mm (a part with
/// a longer body: twice its longer side). The search is a walk over the
/// placer's grid, every spot judged against every part and kept track; a
/// part that finds nothing this near has lost its neighbourhood, not its
/// place.
const SETTLE_REACH_MM: f64 = 10.0;

/// The pose nearest to `start` at which part `index` is legal among
/// `others` (`problem` at the level `decide` judges collisions at): at
/// `start` itself where that is legal, else on the placer's grid around
/// it within `SETTLE_REACH_MM`, at the start's angle where the part may
/// still take it and at any angle it may take else (turned about its
/// body's centre).
fn nearest_legal(
    problem: &placer::Problem,
    poses: &[placer::Pose],
    index: usize,
    start: placer::Pose,
    others: &[usize],
) -> Option<placer::Pose> {
    let component = &problem.components[index];
    let legal = |pose: placer::Pose| {
        placer::legal::is_legal(problem, poses, index, pose, others.iter().copied())
    };
    let same =
        |angle: f64| ((angle - start.angle + 180.0).rem_euclid(360.0) - 180.0).abs() <= 1.0e-6;
    let angles: Vec<f64> = if component.angle_options.iter().copied().any(same) {
        vec![start.angle]
    } else {
        component.angle_options.clone()
    };
    let center = component.center(start);
    let step = problem.grid.max(0.01);
    let bounds = problem.bounds();
    // No farther than `SETTLE_REACH_MM` or twice the body's longer side:
    // beyond that the part is placed anew, by the placer and its rules.
    let reach = (bounds[2] - bounds[0])
        .hypot(bounds[3] - bounds[1])
        .min(SETTLE_REACH_MM.max(2.0 * component.body_size[0].max(component.body_size[1])));
    let rings = (reach / step).ceil() as i64;
    let mut best: Option<(f64, placer::Pose)> = None;
    for angle in angles {
        let origin = component.position_for_center(center, angle);
        let at = |dx: i64, dy: i64| placer::Pose {
            position: [origin[0] + dx as f64 * step, origin[1] + dy as f64 * step],
            angle,
        };
        if legal(at(0, 0)) {
            return Some(at(0, 0));
        }
        // Rings of growing Chebyshev distance; a ring's nearest spot is
        // its distance away, so the search ends once that passes the best.
        for ring in 1..=rings {
            if best.is_some_and(|(distance, _)| distance < ring as f64 * step) {
                break;
            }
            let mut spots: Vec<(i64, i64)> = Vec::with_capacity(8 * ring as usize);
            for along in -ring..=ring {
                spots.extend([(along, -ring), (along, ring)]);
                if along.abs() < ring {
                    spots.extend([(-ring, along), (ring, along)]);
                }
            }
            spots.sort_by_key(|(dx, dy)| (dx * dx + dy * dy, *dy, *dx));
            for (dx, dy) in spots {
                let distance = (dx as f64).hypot(dy as f64) * step;
                if best.is_some_and(|(least, _)| least <= distance) {
                    break;
                }
                if legal(at(dx, dy)) {
                    best = Some((distance, at(dx, dy)));
                    break;
                }
            }
        }
    }
    best.map(|(_, pose)| pose)
}

/// Moves the parts that only lost their place (`Decision::displaced`) to
/// the nearest pose that is legal among the parts that stay: the kept
/// ones, the request's holds, the copper that stays (`lowered` has it as
/// keep-outs for pads) and the parts settled before, the largest first.
/// A part that finds no pose, or whose nearest pose misses a constraint,
/// is left to the placer. Returns the poses, by part.
pub(super) fn settle(
    lowered: &crate::board_placer::LoweredPlacement,
    decision: &Decision,
) -> BTreeMap<usize, placer::Pose> {
    let mut problem = lowered.problem.clone();
    last_level(&lowered.problem).apply(&mut problem);
    let count = lowered.references.len().min(problem.components.len());
    let mut poses = problem.poses.clone();
    for (&index, &pose) in &decision.kept {
        poses[index] = pose;
    }
    // Every part but the ones without a pose yet.
    let placed_anew: BTreeSet<usize> = (0..count)
        .filter(|index| {
            decision
                .replaced
                .iter()
                .any(|part| part.part == lowered.references[*index])
        })
        .collect();
    let mut others: Vec<usize> = (0..problem.components.len())
        .filter(|index| !placed_anew.contains(index))
        .collect();
    let mut order: Vec<usize> = decision
        .displaced
        .keys()
        .copied()
        .filter(|index| placed_anew.contains(index) && !problem.components[*index].fixed)
        .collect();
    order.sort_by(|a, b| {
        let area = |index: &usize| {
            let size = problem.components[*index].body_size;
            size[0] * size[1]
        };
        area(b).total_cmp(&area(a)).then(a.cmp(b))
    });
    let mut settled = BTreeMap::new();
    for index in order {
        if let Some(pose) =
            nearest_legal(&problem, &poses, index, decision.displaced[&index], &others)
        {
            poses[index] = pose;
            others.push(index);
            settled.insert(index, pose);
        }
    }
    // A settled pose that misses a constraint of the request is the
    // placer's to find.
    if !settled.is_empty() {
        for status in report::constraints_at(lowered, &poses, None) {
            if !status.binding_miss() {
                continue;
            }
            if let Some(index) = (0..count).find(|index| lowered.references[*index] == status.part)
            {
                settled.remove(&index);
            }
        }
    }
    settled
}

/// The parts of `board` (the returned continued board) that are not where
/// `previous` has them, the farthest first, each with why: the plan's
/// reason for a part that did not keep its pose, the request for a part
/// it holds.
pub(super) fn moved_parts(
    previous: &Expr,
    board: &Expr,
    report: &KiCadIncrementalReuse,
) -> Vec<KiCadMovedPart> {
    let identities = RouteReuseIdentities::of(previous, board);
    let old = footprints_by_reference(previous);
    let mut moved: Vec<KiCadMovedPart> = footprints_by_reference(board)
        .into_iter()
        .filter_map(|(reference, (_, at))| {
            let at = at.ok()?;
            let (_, before) = old.get(identities.previous_reference(&reference)?)?;
            let before = before.as_ref().ok()?;
            let distance_mm = (at[0] - before[0]).hypot(at[1] - before[1]);
            let turned = ((at[2] - before[2] + 180.0).rem_euclid(360.0) - 180.0).abs() > 1.0e-6;
            (distance_mm > 1.0e-6 || turned).then(|| KiCadMovedPart {
                why: report
                    .replaced
                    .iter()
                    .find(|part| part.part == reference)
                    .map_or_else(
                        || "the request holds it there".to_string(),
                        |part| part.why.clone(),
                    ),
                part: reference,
                distance_mm,
                turned,
            })
        })
        .collect();
    moved.sort_by(|a, b| {
        b.distance_mm
            .total_cmp(&a.distance_mm)
            .then_with(|| a.part.cmp(&b.part))
    });
    moved
}

/// The verdict's line on what a continued board changed against the
/// previous one (`None`: every part is where it was): how many parts are
/// elsewhere, the farthest first with distance and why.
pub fn moved_line(report: &KiCadIncrementalReuse) -> Option<String> {
    if report.status != "accepted" || report.moved.is_empty() {
        return None;
    }
    let parts: Vec<String> = report
        .moved
        .iter()
        .map(|part| {
            format!(
                "{} {:.1} mm{} ({})",
                part.part,
                part.distance_mm,
                if part.turned { ", turned" } else { "" },
                part.why
            )
        })
        .collect();
    Some(format!(
        "{MOVED_LINE} {} part(s), every other part is where the previous board has it: {}",
        report.moved.len(),
        parts.join("; ")
    ))
}

/// How `moved_line` starts. (`next_lines` gives it no rank of its own: it
/// is printed among the first lines, where the verdict's own are.)
const MOVED_LINE: &str = "--reuse-routes moved";

/// The previous board's copper as the placer keeps the pads of the parts
/// placed anew off it (`KiCadBoardPlacerConfig::kept_copper`): on the
/// outer layers, every track, arc and via that stays once the pads are
/// `pads` (the current board's without the parts placed anew:
/// `prior_copper_that_stays` takes away what hung on a pad that moved,
/// as the route reuse will), grown by `clearance`. A track is a rectangle
/// around its centre line, an arc two such along its chords, a via an
/// octagon on both sides; inner layers hold no pad of a surface part and
/// are left out (a through-hole part placed anew is not kept off inner
/// tracks). `zones` names, per net, the layers it has a pour on.
pub(super) fn kept_copper(
    previous: &Expr,
    pads: &[crate::board_router::RouteReusePad],
    zones: &BTreeMap<String, BTreeSet<String>>,
    clearance: f64,
) -> Vec<crate::board_placer::KiCadKeptCopper> {
    // The previous board's pads that are not among `pads`: gone.
    let same = |a: &[f64; 4], b: &[f64; 4]| (0..4).all(|i| (a[i] - b[i]).abs() <= 1.0e-6);
    let gone: Vec<crate::board_router::RouteReusePad> = previous
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
        .flat_map(|footprint| {
            pcb_kicad_file::footprint_bodies::named_pad_boxes(footprint).unwrap_or_default()
        })
        .filter(|(_, (bounds, _, _, net))| {
            !pads
                .iter()
                .any(|pad| pad.net == *net && same(&pad.bounds, bounds))
        })
        .map(
            |(_, (bounds, layers, shape, net))| crate::board_router::RouteReusePad {
                bounds,
                layers,
                shape,
                net,
            },
        )
        .collect();
    use crate::board_placer::{KiCadKeptCopper, KiCadKeptCopperSide};
    let codes = pcb_kicad_file::kicad_nets::net_codes(previous);
    let xy = |item: &Expr, key: &str| -> Option<[f64; 2]> {
        let form = item.child(key)?;
        let coordinate = |index: usize| -> Option<f64> {
            form.children()
                .get(index)?
                .atom()?
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
        };
        Some([coordinate(1)?, coordinate(2)?])
    };
    let number = |item: &Expr, key: &str| -> Option<f64> {
        form_atom(item, key, 1)?
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
    };
    let around = |a: [f64; 2], b: [f64; 2], half: f64| -> Vec<[f64; 2]> {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        let (ux, uy) = if length > 0.0 {
            (dx / length, dy / length)
        } else {
            (1.0, 0.0)
        };
        let (nx, ny) = (-uy, ux);
        vec![
            [a[0] - (ux + nx) * half, a[1] - (uy + ny) * half],
            [b[0] + (ux - nx) * half, b[1] + (uy - ny) * half],
            [b[0] + (ux + nx) * half, b[1] + (uy + ny) * half],
            [a[0] - (ux - nx) * half, a[1] - (uy - ny) * half],
        ]
    };
    let mut by_net: BTreeMap<&str, Vec<&Expr>> = BTreeMap::new();
    for item in previous.children() {
        if matches!(item.head(), Some("segment" | "arc" | "via"))
            && let Some(net) = pcb_kicad_file::kicad_nets::item_net(item, &codes)
            && !net.is_empty()
        {
            by_net.entry(net).or_default().push(item);
        }
    }
    let none = BTreeSet::new();
    let staying = by_net.iter().flat_map(|(net, items)| {
        crate::board_router::prior_copper_that_stays(
            items,
            pads,
            net,
            zones.get(*net).unwrap_or(&none),
            &gone,
        )
    });
    let mut copper = Vec::new();
    for item in staying {
        let kind = item.head();
        if kind == Some("via") {
            let (Some(at), Some(size)) = (xy(item, "at"), number(item, "size")) else {
                continue;
            };
            // An octagon around the via's copper and clearance.
            let radius = (size / 2.0 + clearance) / (std::f64::consts::PI / 8.0).cos();
            copper.push(KiCadKeptCopper {
                outline: (0..8)
                    .map(|corner| {
                        let angle = std::f64::consts::PI / 8.0
                            + f64::from(corner) * std::f64::consts::PI / 4.0;
                        [at[0] + radius * angle.cos(), at[1] + radius * angle.sin()]
                    })
                    .collect(),
                side: KiCadKeptCopperSide::Both,
            });
            continue;
        }
        let side = match form_atom(item, "layer", 1) {
            Some("F.Cu") => KiCadKeptCopperSide::Front,
            Some("B.Cu") => KiCadKeptCopperSide::Back,
            _ => continue,
        };
        let (Some(start), Some(end), Some(width)) =
            (xy(item, "start"), xy(item, "end"), number(item, "width"))
        else {
            continue;
        };
        let half = width / 2.0 + clearance;
        let chords = match xy(item, "mid").filter(|_| kind == Some("arc")) {
            Some(mid) => vec![(start, mid), (mid, end)],
            None => vec![(start, end)],
        };
        for (a, b) in chords {
            copper.push(KiCadKeptCopper {
                outline: around(a, b, half),
                side,
            });
        }
    }
    copper
}

/// Plans the attempt for a layout of `source_directory`'s board with the
/// previous board at `prior`: `Ok(Ok(plan))` with the project to lay out,
/// `Ok(Err(report))` where no part keeps its pose (`skipped`, with why),
/// `Err` for an input the layout itself will refuse.
pub(super) fn plan(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    config: &KiCadBoardLayoutConfig,
    router_config: &KiCadBoardRouterConfig,
    prior: &Path,
) -> Result<Result<Plan, KiCadIncrementalReuse>, String> {
    let name = output_directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "layout".into());
    let input = output_directory.with_file_name(format!("{name}.reuse-input"));
    let planned = plan_in(
        source_directory,
        board_id,
        &input,
        config,
        router_config,
        prior,
    );
    if !matches!(planned, Ok(Ok(_))) {
        let _ = fs::remove_dir_all(&input);
    }
    planned
}

/// `plan`, with the copy of the project it makes at `input`.
fn plan_in(
    source_directory: &Path,
    board_id: &str,
    input: &Path,
    config: &KiCadBoardLayoutConfig,
    router_config: &KiCadBoardRouterConfig,
    prior: &Path,
) -> Result<Result<Plan, KiCadIncrementalReuse>, String> {
    let skipped = |reason: String, decision: Option<&Decision>| KiCadIncrementalReuse {
        status: "skipped".into(),
        reason: Some(reason),
        kept_poses: 0,
        moved_to_previous: 0,
        held_by_request: decision.map_or(0, |decision| decision.held_by_request),
        replaced: Vec::new(),
        outline: None,
        edges: BTreeMap::new(),
        moved: Vec::new(),
        work_seconds: 0.0,
        decision: None,
        compared: None,
    };
    let previous = read_route_reuse(prior)
        .map_err(crate::exit::input_error)?
        .board;
    let board_settings = router_config.with_board_settings(source_directory, board_id)?;
    let mut placer_config =
        layout_placer_config(config, board_settings.as_ref(), source_directory)?;
    let source_board = source_directory.join(format!("{board_id}.kicad_pcb"));
    let text = fs::read_to_string(&source_board)
        .map_err(|error| format!("failed to read {}: {error}", source_board.display()))?;
    let mut board = crate::canonical_order::parse_board(&text)?;
    // The previous board is the state the request starts from: its outline
    // where the request gives none, its edges for the parts on any edge.
    let outline_taken =
        take_previous_outline(&previous, &mut board, &mut placer_config.constraints);
    // The copy of the project the attempt lays out.
    if input.exists() {
        fs::remove_dir_all(input)
            .map_err(|error| format!("failed to clear {}: {error}", input.display()))?;
    }
    copy_directory_tree(source_directory, input)?;
    let input_board = input.join(format!("{board_id}.kicad_pcb"));
    let write = |board: &Expr| {
        fs::write(&input_board, format!("{}\n", encode(board)))
            .map_err(|error| format!("failed to write the reuse input board: {error}"))
    };
    let mut rewritten = outline_taken == Some(PreviousOutline::Drawn);
    if rewritten {
        write(&board)?;
    }
    let edges = match without_any_edges(&placer_config) {
        Some(free) => {
            let free = crate::board_placer::prepare_board(input, board_id, &free, None)?;
            keep_previous_edges(&previous, &free.pcb, &free.lowered, &mut placer_config)
        }
        None => BTreeMap::new(),
    };
    let prepared = crate::board_placer::prepare_board(input, board_id, &placer_config, None)?;
    let outline = outline_taken.map(|kept| {
        let bounds = prepared.lowered.problem.bounds();
        format!(
            "the previous board's, {:.1} x {:.1} mm ({})",
            bounds[2] - bounds[0],
            bounds[3] - bounds[1],
            kept.why()
        )
    });
    // (The board as the placer lowers it: a part the request's `back` or
    // `front` flips is on another side than before, and keeps no pose.)
    let mut decision = decide(&previous, &prepared.pcb, &prepared.lowered);
    if decision.kept.is_empty() {
        return Ok(Err(skipped(
            "no part of the current board can keep its pose on the previous board".into(),
            Some(&decision),
        )));
    }
    if prepared.lowered.references.len() < footprint_items(&mut board)?.len() {
        return Ok(Err(skipped(
            "the board's footprints could not be matched to the placer's parts".into(),
            Some(&decision),
        )));
    }
    // The copper that stays, which the pads of the parts that move keep
    // off: judged with the board's pads where the request has them and
    // without those parts.
    let replaced: BTreeSet<&str> = decision
        .replaced
        .iter()
        .map(|part| part.part.as_str())
        .collect();
    let mut config = config.clone();
    if !replaced.is_empty() {
        let mut posed = prepared.pcb.clone();
        {
            let mut footprints = footprint_items(&mut posed)?;
            for (index, footprint) in footprints.iter_mut().enumerate() {
                let Some(component) = prepared.lowered.problem.components.get(index) else {
                    break;
                };
                let pose = prepared.lowered.problem.poses[index];
                let at = form_at(footprint)?;
                let current = placer::Pose {
                    position: [at[0], at[1]],
                    angle: at[2],
                };
                if component.fixed && !same_pose(current, pose) {
                    write_footprint_pose(footprint, pose)?;
                }
            }
        }
        let pads: Vec<crate::board_router::RouteReusePad> = posed
            .children()
            .iter()
            .filter(|item| {
                item.head() == Some("footprint")
                    && !footprint_reference(item)
                        .is_some_and(|name| replaced.contains(name.as_str()))
            })
            .flat_map(|footprint| {
                pcb_kicad_file::footprint_bodies::named_pad_boxes(footprint).unwrap_or_default()
            })
            .map(
                |(_, (bounds, layers, shape, net))| crate::board_router::RouteReusePad {
                    bounds,
                    layers,
                    shape,
                    net,
                },
            )
            .collect();
        let codes = pcb_kicad_file::kicad_nets::net_codes(&posed);
        let mut zones: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for zone in posed
            .children()
            .iter()
            .filter(|item| item.head() == Some("zone"))
        {
            let Some(net) = pcb_kicad_file::kicad_nets::item_net(zone, &codes)
                .or_else(|| form_atom(zone, "net_name", 1))
                .filter(|net| !net.is_empty())
            else {
                continue;
            };
            let layers = zone
                .child("layers")
                .map(|layers| {
                    layers
                        .children()
                        .iter()
                        .skip(1)
                        .filter_map(Expr::atom)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .or_else(|| form_atom(zone, "layer", 1).map(|layer| vec![layer.to_string()]))
                .unwrap_or_default();
            zones.entry(net.to_string()).or_default().extend(layers);
        }
        for pour in &board_settings.as_ref().add_pours {
            zones
                .entry(pour.net.clone())
                .or_default()
                .extend(pour.layers.iter().cloned());
        }
        let clearance = placer_config.copper_clearance_mm.unwrap_or(0.2);
        config.placer.kept_copper = kept_copper(&previous, &pads, &zones, clearance);
    }
    drop(replaced);
    // The parts that only lost their place move the least that resolves
    // it, among the parts and the copper that stay; the placer then holds
    // them as it holds the kept ones.
    let mut settled = BTreeMap::new();
    if !decision.displaced.is_empty() {
        let mut with_copper = placer_config.clone();
        with_copper.kept_copper = config.placer.kept_copper.clone();
        // (The kept copper's keep-outs come after the board's parts.)
        if let Ok(lowered) = lower_placement(&prepared.pcb, &with_copper)
            && lowered.references.starts_with(&prepared.lowered.references)
        {
            settled = settle(&lowered, &decision);
        }
    }
    for (index, pose) in &settled {
        let reference = &prepared.lowered.references[*index];
        let from = decision.displaced[index];
        let distance =
            (pose.position[0] - from.position[0]).hypot(pose.position[1] - from.position[1]);
        if let Some(part) = decision
            .replaced
            .iter_mut()
            .find(|part| part.part == *reference)
        {
            part.moved_mm = Some(distance);
        }
    }
    // The kept parts at their previous poses and the settled ones at
    // theirs, in the copy of the project.
    let mut moved_to_previous = 0;
    {
        let mut footprints = footprint_items(&mut board)?;
        for (&index, &pose) in decision.kept.iter().chain(&settled) {
            let Some(footprint) = footprints.get_mut(index) else {
                continue;
            };
            if footprint_reference(footprint).as_deref()
                != Some(prepared.lowered.references[index].as_str())
            {
                return Ok(Err(skipped(
                    "the board's footprints could not be matched to the placer's parts".into(),
                    Some(&decision),
                )));
            }
            let at = form_at(footprint)?;
            let current = placer::Pose {
                position: [at[0], at[1]],
                angle: at[2],
            };
            if !same_pose(current, pose) {
                write_footprint_pose(footprint, pose)?;
                moved_to_previous += usize::from(decision.kept.contains_key(&index));
                rewritten = true;
            }
        }
    }
    if rewritten {
        write(&board)?;
    }
    if outline_taken.is_some() || !edges.is_empty() {
        config.placer.constraints = placer_config.constraints.clone();
    }
    config.placer.kept_poses = decision
        .kept
        .keys()
        .chain(settled.keys())
        .map(|index| prepared.lowered.references[*index].clone())
        .collect();
    config.incremental_reuse = Some(KiCadIncrementalReuse {
        status: "planned".into(),
        reason: None,
        kept_poses: decision.kept.len(),
        moved_to_previous,
        held_by_request: decision.held_by_request,
        replaced: decision.replaced,
        outline,
        edges,
        moved: Vec::new(),
        work_seconds: 0.0,
        decision: None,
        compared: None,
    });
    Ok(Ok(Plan {
        input: input.to_path_buf(),
        config,
    }))
}

/// The log line of a decision: what is kept, what moves to the nearest
/// free place and what is placed anew, the first parts with why; before
/// it, what the previous board gave the request (outline, edges).
pub(super) fn decision_line(report: &KiCadIncrementalReuse) -> String {
    let shown: Vec<String> = report
        .replaced
        .iter()
        .take(8)
        .map(|part| match part.moved_mm {
            Some(distance) => format!("{} ({}; moved {distance:.2} mm)", part.part, part.why),
            None => format!("{} ({})", part.part, part.why),
        })
        .collect();
    let settled = report
        .replaced
        .iter()
        .filter(|part| part.moved_mm.is_some())
        .count();
    let mut start = String::new();
    if let Some(outline) = &report.outline {
        start.push_str(&format!("layout: reuse: the outline is {outline}\n"));
    }
    if !report.edges.is_empty() {
        start.push_str(&format!(
            "layout: reuse: parts on any edge stay at the previous board's: {}\n",
            report
                .edges
                .iter()
                .map(|(part, edge)| format!("{part} {edge}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    format!(
        "{start}layout: reuse: {} part(s) keep their previous poses ({} of them moved back to them), {} held by the request, {}{} placed anew{}{}",
        report.kept_poses,
        report.moved_to_previous,
        report.held_by_request,
        if settled > 0 {
            format!("{settled} moved to the nearest free place, ")
        } else {
            String::new()
        },
        report.replaced.len() - settled,
        if shown.is_empty() {
            String::new()
        } else {
            format!(": {}", shown.join("; "))
        },
        if report.replaced.len() > shown.len() {
            format!("; {} more", report.replaced.len() - shown.len())
        } else {
            String::new()
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = r#"(kicad_pcb (version 20241229) (generator "pcbnew")
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
      (gr_rect (start 0 0) (end 30 20) (layer "Edge.Cuts"))
      (footprint "ic" (layer "F.Cu") (at 7 10)
        (property "Reference" "U1")
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "VCC")))
      (footprint "cap" (layer "F.Cu") (at 12 10)
        (property "Reference" "C1")
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "VCC")))
      (footprint "cap" (layer "F.Cu") (at 20 10)
        (property "Reference" "C2")
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "VCC")))
      (footprint "cap" (layer "F.Cu") (at 12 15)
        (property "Reference" "C3")
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "VCC")))
      (footprint "cap" (layer "F.Cu") (at 7 15)
        (property "Reference" "C4")
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "VCC")))
      (footprint "switch" (layer "F.Cu") (at 25 15)
        (property "Reference" "SW1")
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "BTN"))))"#;

    fn config(brief: &str) -> KiCadBoardPlacerConfig {
        KiCadBoardPlacerConfig {
            constraints: Some(KiCadConstraintsSource::Inline(
                serde_json::from_str(brief).unwrap(),
            )),
            ..Default::default()
        }
    }

    fn decided(previous: &str, current: &str, brief: &str) -> (Vec<String>, Vec<(String, String)>) {
        let previous = parse(previous).unwrap();
        let current = parse(current).unwrap();
        let lowered = lower_placement(&current, &config(brief)).unwrap();
        let decision = decide(&previous, &current, &lowered);
        (
            decision
                .kept
                .keys()
                .map(|index| lowered.references[*index].clone())
                .collect(),
            decision
                .replaced
                .into_iter()
                .map(|part| (part.part, part.why))
                .collect(),
        )
    }

    /// The change request of the trial of 2026-11-28 in small: a finished
    /// board, one part moved by `place`, rules added.
    #[test]
    fn a_change_request_replaces_only_what_it_moves_displaces_or_newly_constrains() {
        let brief = r#"{"version": 1,
            "place": [{"part": "SW1", "x": 20, "y": 10, "origin": "absolute"}],
            "near": [{"part": "C1", "pad": "1", "pin_of": "U1:1", "max_mm": 6},
                     {"part": "C3", "pad": "1", "pin_of": "U1:1", "max_mm": 5},
                     {"part": "C4", "pad": "1", "pin_of": "U1:1", "max_mm": 4.98}]}"#;
        let (kept, replaced) = decided(BOARD, BOARD, brief);
        // C4 misses its limit by 0.02 mm: within the placer's tolerance, kept.
        assert_eq!(kept, ["U1", "C1", "C4"]);
        assert_eq!(replaced.len(), 2, "{replaced:?}");
        // C2 lies where the request puts SW1; C3 is 7.07 mm from U1.1.
        assert_eq!(replaced[0].0, "C2");
        assert!(
            replaced[0].1.contains("SW1 is now where it was"),
            "{replaced:?}"
        );
        assert_eq!(replaced[1].0, "C3");
        assert!(
            replaced[1].1.contains("misses `near` to U1"),
            "{replaced:?}"
        );
    }

    #[test]
    fn a_soft_miss_releases_its_part_and_no_other() {
        // One rule the previous poses miss must not cost the other poses
        // (the trial: `near C8` refused the reuse of the whole board).
        let brief = r#"{"version": 1,
            "near": [{"part": "C3", "pad": "1", "pin_of": "U1:1", "max_mm": 2}]}"#;
        let (kept, replaced) = decided(BOARD, BOARD, brief);
        assert_eq!(kept, ["U1", "C1", "C2", "C4", "SW1"]);
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0].0, "C3");
    }

    #[test]
    fn previous_poses_are_taken_where_the_input_has_the_parts_elsewhere() {
        // The input board (a fresh import) has C1 elsewhere and a part the
        // previous board lacks; a footprint changed keeps nothing.
        let current = BOARD
            .replace("(at 12 10)", "(at 3 3)")
            .replace(
                r#"(footprint "cap" (layer "F.Cu") (at 7 15)"#,
                r#"(footprint "cap_0603" (layer "F.Cu") (at 7 15)"#,
            )
            .replace(
                r#"(footprint "switch""#,
                r#"(footprint "cap" (layer "F.Cu") (at 25 5)
        (property "Reference" "C9")
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "VCC")))
      (footprint "switch""#,
            );
        let previous = parse(BOARD).unwrap();
        let current = parse(&current).unwrap();
        let lowered = lower_placement(&current, &config(r#"{"version": 1}"#)).unwrap();
        let decision = decide(&previous, &current, &lowered);
        let index = |name: &str| lowered.references.iter().position(|r| r == name).unwrap();
        assert_eq!(decision.kept[&index("C1")].position, [12.0, 10.0]);
        assert_eq!(lowered.problem.poses[index("C1")].position, [3.0, 3.0]);
        let why: BTreeMap<_, _> = decision
            .replaced
            .iter()
            .map(|part| (part.part.as_str(), part.why.as_str()))
            .collect();
        assert_eq!(why["C9"], "not on the previous board");
        assert_eq!(
            why["C4"],
            "another footprint or side than on the previous board"
        );
        assert_eq!(why.len(), 2);
    }

    /// The trial of 2026-11-30, finding 1: the import project (its own
    /// draft outline, `"outline": {}`) continued a board of another size.
    #[test]
    fn the_previous_outline_is_the_outline_where_the_request_gives_none() {
        let previous = parse(BOARD).unwrap();
        let import = BOARD.replace("(end 30 20)", "(end 60 50)");
        let taken = |board: &str, brief: &str| {
            let mut board = parse(board).unwrap();
            let mut constraints = config(brief).constraints;
            let taken = take_previous_outline(&previous, &mut board, &mut constraints);
            let Some(KiCadConstraintsSource::Inline(constraints)) = constraints else {
                panic!("inline constraints");
            };
            (
                taken == Some(PreviousOutline::Drawn),
                encode(&board),
                constraints.outline.is_some(),
            )
        };
        // Sized from the parts: the previous board's, and nothing sizes it.
        let (took, board, entry) = taken(&import, r#"{"version": 1, "outline": {}}"#);
        assert!(took && !entry);
        assert!(board.contains("(end 30 20)") && !board.contains("(end 60 50)"));
        // A size, a factor or `shrink` is the request's.
        for brief in [
            r#"{"version": 1, "outline": {"width": 40, "height": 30}}"#,
            r#"{"version": 1, "outline": {"width": 30, "height": 20, "x": 5, "y": 5}}"#,
            r#"{"version": 1, "outline": {"area_factor": 3}}"#,
            r#"{"version": 1, "outline": {"shrink": true}}"#,
        ] {
            let (took, board, entry) = taken(&import, brief);
            assert!(!took && entry, "{brief}");
            assert!(board.contains("(end 60 50)"));
        }
        // No entry: the board's own outline, or the previous one where it
        // has none.
        let (took, board, _) = taken(&import, r#"{"version": 1}"#);
        assert!(!took && board.contains("(end 60 50)"));
        let bare = BOARD.replace(
            r#"(gr_rect (start 0 0) (end 30 20) (layer "Edge.Cuts"))"#,
            "",
        );
        let (took, board, _) = taken(&bare, r#"{"version": 1}"#);
        assert!(took && board.contains("(end 30 20)"));
    }

    /// Trial 2026-12-03, finding 4: the size the previous board has, given
    /// again, drew the outline from the import's corner, 3.56 mm beside
    /// the previous one under the kept parts.
    #[test]
    fn a_size_the_previous_board_has_keeps_the_previous_corner() {
        let previous =
            parse(&BOARD.replace("(start 0 0) (end 30 20)", "(start 4 6) (end 34 26)")).unwrap();
        let mut board = parse(&BOARD.replace("(end 30 20)", "(end 60 50)")).unwrap();
        let before = encode(&board);
        let mut constraints =
            config(r#"{"version": 1, "outline": {"width": 30, "height": 20}}"#).constraints;
        assert_eq!(
            take_previous_outline(&previous, &mut board, &mut constraints),
            Some(PreviousOutline::Placed)
        );
        let Some(KiCadConstraintsSource::Inline(constraints)) = constraints else {
            panic!("inline constraints");
        };
        let outline = constraints.outline.unwrap();
        assert_eq!((outline.x, outline.y), (Some(4.0), Some(6.0)));
        assert_eq!((outline.width, outline.height), (Some(30.0), Some(20.0)));
        assert_eq!(encode(&board), before);
    }

    /// Finding 2: J1 on `"edge": "any"` went from the bottom edge to the
    /// top (`its previous angle 0 is not allowed now`), 78.8 mm.
    #[test]
    fn a_part_on_any_edge_stays_at_the_edge_the_previous_board_has_it_at() {
        // The previous board has SW1 at the bottom edge; the input (an
        // import) has it near the top left.
        let previous = parse(&BOARD.replace("(at 25 15)", "(at 25 18.5)")).unwrap();
        let current = parse(&BOARD.replace("(at 25 15)", "(at 3 3)")).unwrap();
        let mut placer = config(
            r#"{"version": 1, "edge": [{"part": "SW1", "edge": "any"},
                                        {"part": "C9", "edge": "any"}]}"#,
        );
        let free = without_any_edges(&placer).unwrap();
        let lowered = lower_placement(&current, &free).unwrap();
        let edges = keep_previous_edges(&previous, &current, &lowered, &mut placer);
        // (C9 is on neither board: its entry stays the placer's to choose.)
        assert_eq!(edges, BTreeMap::from([("SW1".into(), "bottom".into())]));
        let Some(KiCadConstraintsSource::Inline(constraints)) = &placer.constraints else {
            panic!("inline constraints");
        };
        assert_eq!(constraints.edge[0].edge, "bottom");
        assert_eq!(constraints.edge[1].edge, "any");
        assert!(without_any_edges(&config(r#"{"version": 1}"#)).is_none());
    }

    /// The change request as the cookbook writes it, with the import's
    /// project: the plan's project has the previous board's outline and
    /// poses, and the constraints the layout runs with size no outline
    /// and choose no edge.
    #[test]
    fn a_plan_starts_from_the_previous_board_whatever_project_the_request_gives() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "pcb-maker-reuse-plan-{}-{nonce}",
            std::process::id()
        ));
        let source = root.join("import");
        fs::create_dir_all(&source).unwrap();
        // The previous board: SW1 at the bottom edge. The import: its own
        // outline, the parts where a netlist put them.
        let previous = root.join("previous.kicad_pcb");
        fs::write(&previous, BOARD.replace("(at 25 15)", "(at 25 18.5)")).unwrap();
        fs::write(
            source.join("board.kicad_pcb"),
            BOARD
                .replace("(end 30 20)", "(end 60 50)")
                .replace("(at 25 15)", "(at 40 6)")
                .replace("(at 12 10)", "(at 33 33)"),
        )
        .unwrap();
        let config = KiCadBoardLayoutConfig {
            placer: config(
                r#"{"version": 1, "move_all": true, "outline": {},
                    "edge": [{"part": "SW1", "edge": "any"}],
                    "place": [{"part": "C2", "x": 21, "y": 10, "origin": "absolute"}]}"#,
            ),
            reuse_routes: Some(previous.clone()),
            ..KiCadBoardLayoutConfig::default()
        };
        let router = KiCadBoardRouterConfig {
            default_rules: Some(crate::KiCadConnectionRoutingRules {
                trace_width_mm: 0.2,
                clearance_mm: 0.2,
                via_size_mm: 0.6,
                via_drill_mm: 0.3,
            }),
            ..KiCadBoardRouterConfig::default()
        };
        let planned = plan(
            &source,
            "board",
            &root.join("out"),
            &config,
            &router,
            &previous,
        );
        let board = fs::read_to_string(root.join("out.reuse-input/board.kicad_pcb"));
        fs::remove_dir_all(&root).ok();
        let plan = planned.unwrap().expect("a plan");
        let report = plan.config.incremental_reuse.as_ref().unwrap();
        assert_eq!(
            report.outline.as_deref(),
            Some("the previous board's, 30.0 x 20.0 mm (the constraints give none)")
        );
        assert_eq!(
            report.edges,
            BTreeMap::from([("SW1".into(), "bottom".into())])
        );
        assert_eq!(
            (
                report.kept_poses,
                report.moved_to_previous,
                report.held_by_request
            ),
            (5, 2, 1)
        );
        assert!(report.replaced.is_empty(), "{:?}", report.replaced);
        let board = board.unwrap();
        assert!(board.contains("(end 30 20)") && !board.contains("(end 60 50)"));
        let poses = footprints_by_reference(&parse(&board).unwrap());
        assert_eq!(poses["SW1"].1, Ok([25.0, 18.5, 0.0]));
        assert_eq!(poses["C1"].1, Ok([12.0, 10.0, 0.0]));
        let Some(KiCadConstraintsSource::Inline(constraints)) = &plan.config.placer.constraints
        else {
            panic!("inline constraints");
        };
        assert!(constraints.outline.is_none());
        assert_eq!(constraints.edge[0].edge, "bottom");
        assert_eq!(
            plan.config.placer.kept_poses,
            ["C1", "C3", "C4", "SW1", "U1"]
        );
    }

    /// Finding 1's line: 13 parts off the import's outline were each
    /// `(J2 is now where it was)`, up to 60 mm from J2.
    #[test]
    fn a_pose_off_the_board_is_not_blamed_on_a_held_part() {
        // (The input has the parts on its board: the placer holds a part
        // that lies off the board where it is.)
        let current = BOARD
            .replace("(end 30 20)", "(end 19 20)")
            .replace("(at 20 10)", "(at 12 5)")
            .replace("(at 25 15)", "(at 16 16)");
        let brief = r#"{"version": 1,
            "place": [{"part": "SW1", "x": 3, "y": 3, "origin": "absolute"}]}"#;
        let (kept, replaced) = decided(BOARD, &current, brief);
        assert_eq!(kept, ["U1", "C1", "C3", "C4"]);
        assert_eq!(
            replaced,
            [(
                "C2".to_string(),
                "its previous pose is off the board or outside its region now".to_string()
            )]
        );
    }

    /// Finding 2: mounting hole H3 moved 67 mm because J2, moved 4 mm,
    /// came to lie on it; a resistor with another footprint moved 6.8 mm.
    #[test]
    fn a_part_that_lost_its_place_moves_the_least_that_resolves_it() {
        let brief = r#"{"version": 1,
            "place": [{"part": "SW1", "x": 20, "y": 10, "origin": "absolute"}]}"#;
        let current = BOARD.replace(
            r#"(footprint "cap" (layer "F.Cu") (at 7 15)"#,
            r#"(footprint "cap_0603" (layer "F.Cu") (at 7 15)"#,
        );
        let previous = parse(BOARD).unwrap();
        let current = parse(&current).unwrap();
        let lowered = lower_placement(&current, &config(brief)).unwrap();
        let decision = decide(&previous, &current, &lowered);
        let index = |name: &str| lowered.references.iter().position(|r| r == name).unwrap();
        let (c2, c4) = (index("C2"), index("C4"));
        assert_eq!(
            decision.displaced.keys().copied().collect::<Vec<_>>(),
            [c2, c4]
        );
        let settled = settle(&lowered, &decision);
        // C4 (another footprint, the same pads) is legal where it was.
        assert_eq!(settled[&c4].position, [7.0, 15.0]);
        // C2 goes beside SW1, no farther than their bodies need, and is
        // legal there among all the others.
        let moved = (settled[&c2].position[0] - 20.0).hypot(settled[&c2].position[1] - 10.0);
        assert!(moved > 0.5 && moved < 2.5, "{:?}", settled[&c2]);
        let mut tightest = lowered.problem.clone();
        last_level(&lowered.problem).apply(&mut tightest);
        let mut poses = tightest.poses.clone();
        poses[c2] = settled[&c2];
        assert!(placer::legal::is_legal(
            &tightest,
            &poses,
            c2,
            poses[c2],
            (0..poses.len()).filter(|other| *other != c2),
        ));
        // No pose a grid step nearer to where it was is legal.
        let step = tightest.grid;
        let nearer = (-30..=30)
            .flat_map(|dx| (-30..=30).map(move |dy| (dx as f64 * step, dy as f64 * step)))
            .filter(|(dx, dy)| dx.hypot(*dy) < moved - 1.0e-9)
            .any(|(dx, dy)| {
                let pose = placer::Pose {
                    position: [20.0 + dx, 10.0 + dy],
                    angle: 0.0,
                };
                placer::legal::is_legal(
                    &tightest,
                    &poses,
                    c2,
                    pose,
                    (0..poses.len()).filter(|other| *other != c2),
                )
            });
        assert!(!nearer);
    }

    #[test]
    fn the_parts_that_moved_are_named_the_farthest_first_with_why() {
        let previous = parse(BOARD).unwrap();
        let board = parse(&BOARD.replace("(at 25 15)", "(at 20 10)").replace(
            "(at 20 10)\n        (property \"Reference\" \"C2\")",
            "(at 21.5 10 90)\n        (property \"Reference\" \"C2\")",
        ))
        .unwrap();
        let mut report = KiCadIncrementalReuse {
            status: "accepted".into(),
            reason: None,
            kept_poses: 4,
            moved_to_previous: 0,
            held_by_request: 1,
            replaced: vec![KiCadReplacedPart {
                part: "C2".into(),
                why: "SW1 is now where it was".into(),
                moved_mm: Some(1.5),
            }],
            outline: None,
            edges: BTreeMap::new(),
            moved: Vec::new(),
            work_seconds: 0.0,
            decision: None,
            compared: None,
        };
        assert_eq!(moved_line(&report), None);
        report.moved = moved_parts(&previous, &board, &report);
        assert_eq!(
            moved_line(&report).unwrap(),
            "--reuse-routes moved 2 part(s), every other part is where the previous board has it: SW1 7.1 mm (the request holds it there); C2 1.5 mm, turned (SW1 is now where it was)"
        );
        // A board laid out from nothing has no such line.
        report.status = "fallback".into();
        assert_eq!(moved_line(&report), None);
    }

    #[test]
    fn kept_copper_keeps_the_pads_of_parts_placed_anew_off_other_nets_tracks() {
        // A track of another net and a via where the cap would otherwise
        // be legal; the cap's own net's track is no obstacle.
        let board = BOARD.replace(
            r#"(footprint "switch""#,
            r#"(segment (start 10 4) (end 22 4) (width 0.2) (layer "F.Cu") (net "BTN"))
      (segment (start 10 6) (end 16 6) (width 0.2) (layer "F.Cu") (net "VCC"))
      (segment (start 10 8) (end 16 8) (width 0.2) (layer "In1.Cu") (net "BTN"))
      (via (at 22 4) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net "BTN"))
      (footprint "switch""#,
        );
        let previous = parse(&board).unwrap();
        // The board's pads without the part placed anew (C2): the BTN
        // copper ends in no pad here, so a pour of BTN anchors it.
        let pads = |board: &Expr| -> Vec<crate::board_router::RouteReusePad> {
            board
                .children()
                .iter()
                .filter(|item| {
                    item.head() == Some("footprint")
                        && footprint_reference(item).as_deref() != Some("C2")
                })
                .flat_map(|footprint| {
                    pcb_kicad_file::footprint_bodies::named_pad_boxes(footprint).unwrap()
                })
                .map(
                    |(_, (bounds, layers, shape, net))| crate::board_router::RouteReusePad {
                        bounds,
                        layers,
                        shape,
                        net,
                    },
                )
                .collect()
        };
        let all = BTreeSet::from(["F.Cu".to_string(), "In1.Cu".to_string()]);
        let zones = BTreeMap::from([("BTN".to_string(), all)]);
        let copper = kept_copper(&previous, &pads(&previous), &zones, 0.2);
        // The BTN track on the front and the via stay and are outer
        // copper; the inner track is left out; the VCC track hangs (it
        // ends in no pad): it would go, and is no obstacle.
        assert_eq!(copper.len(), 2);
        assert_eq!(copper[0].outline.len(), 4);
        assert_eq!(copper[1].outline.len(), 8);
        let mut placer = config(r#"{"version": 1}"#);
        placer.kept_copper = copper;
        let lowered = lower_placement(&previous, &placer).unwrap();
        let cap = lowered.references.iter().position(|r| r == "C2").unwrap();
        let at = |x: f64, y: f64| placer::Pose {
            position: [x, y],
            angle: 0.0,
        };
        let legal = |pose| {
            placer::legal::is_legal(
                &lowered.problem,
                &lowered.problem.poses,
                cap,
                pose,
                0..lowered.problem.components.len(),
            )
        };
        // On the other net's track (0.3 mm of copper and clearance each
        // way, the pad 0.5 mm): not legal up to 0.8 mm from its line.
        assert!(!legal(at(13.0, 4.0)));
        assert!(!legal(at(13.0, 4.7)));
        assert!(legal(at(13.0, 5.0)));
        // On the track that goes, and over the inner track: legal.
        assert!(legal(at(13.0, 6.0)));
        assert!(legal(at(13.0, 8.0)));
        // On the via: not legal.
        assert!(!legal(at(22.0, 4.0)));
    }

    #[test]
    fn the_decision_is_said_in_one_line() {
        let report = KiCadIncrementalReuse {
            status: "planned".into(),
            reason: None,
            kept_poses: 75,
            moved_to_previous: 0,
            held_by_request: 21,
            replaced: vec![KiCadReplacedPart {
                part: "Y1".into(),
                why: "its previous pose misses `near` to U3 (4.100 mm)".into(),
                moved_mm: None,
            }],
            outline: None,
            edges: BTreeMap::new(),
            moved: Vec::new(),
            work_seconds: 0.0,
            decision: None,
            compared: None,
        };
        assert_eq!(
            decision_line(&report),
            "layout: reuse: 75 part(s) keep their previous poses (0 of them moved back to them), 21 held by the request, 1 placed anew: Y1 (its previous pose misses `near` to U3 (4.100 mm))"
        );
    }

    #[test]
    fn the_decision_says_what_the_previous_board_gave_and_what_moved_the_least() {
        let report = KiCadIncrementalReuse {
            status: "planned".into(),
            reason: None,
            kept_poses: 117,
            moved_to_previous: 117,
            held_by_request: 1,
            replaced: vec![
                KiCadReplacedPart {
                    part: "H3".into(),
                    why: "J2 is now where it was".into(),
                    moved_mm: Some(1.3),
                },
                KiCadReplacedPart {
                    part: "U9".into(),
                    why: "not on the previous board".into(),
                    moved_mm: None,
                },
            ],
            outline: Some(
                "the previous board's, 84.5 x 56.5 mm (the constraints give none)".into(),
            ),
            edges: BTreeMap::from([("J1".into(), "bottom".into()), ("J5".into(), "left".into())]),
            moved: Vec::new(),
            work_seconds: 0.0,
            decision: None,
            compared: None,
        };
        assert_eq!(
            decision_line(&report),
            "layout: reuse: the outline is the previous board's, 84.5 x 56.5 mm (the constraints give none)\n\
             layout: reuse: parts on any edge stay at the previous board's: J1 bottom, J5 left\n\
             layout: reuse: 117 part(s) keep their previous poses (117 of them moved back to them), 1 held by the request, 1 moved to the nearest free place, 1 placed anew: H3 (J2 is now where it was; moved 1.30 mm); U9 (not on the previous board)"
        );
    }

    #[test]
    fn the_better_board_is_returned_and_the_continued_one_on_a_tie() {
        let standing = |complete, unconnected, errors| {
            Some(KiCadLayoutStanding {
                complete,
                unconnected,
                errors,
            })
        };
        let taken = |continued, from_nothing| decide_between(continued, from_nothing).0;
        // A complete board beats any incomplete one.
        assert!(!taken(standing(false, 0, 2), standing(true, 0, 0)));
        assert!(taken(standing(true, 0, 0), standing(false, 0, 1)));
        // Then KiCad's unconnected items, before the errors: the trial of
        // 2026-11-29 (2 against 9) and a continued board with errors.
        assert!(taken(standing(false, 2, 0), standing(false, 9, 0)));
        assert!(taken(standing(false, 0, 2), standing(false, 3, 0)));
        assert!(!taken(standing(false, 4, 0), standing(false, 3, 5)));
        // Then the errors.
        assert!(!taken(standing(false, 3, 2), standing(false, 3, 0)));
        assert!(taken(standing(false, 3, 1), standing(false, 3, 2)));
        // Alike: the continued board.
        assert!(taken(standing(false, 3, 2), standing(false, 3, 2)));
        // A board KiCad did not check is not returned over a checked one.
        assert!(taken(standing(false, 7, 0), None));
        assert!(!taken(None, standing(false, 7, 0)));
        assert!(!taken(None, None));
        let (_, why) = decide_between(standing(false, 0, 2), standing(false, 3, 0));
        assert_eq!(
            why,
            "the continued board is returned: it has fewer unconnected items (continued: 0 unconnected item(s), 2 error(s) by KiCad; from nothing: 3 unconnected item(s), 0 error(s) by KiCad)"
        );
    }
}
