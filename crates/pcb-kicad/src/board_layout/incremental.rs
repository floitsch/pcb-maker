// Copyright (C) 2026 Florian Loitsch.

//! A layout that continues a previous board (`--reuse-routes`): which
//! parts keep the pose that board has them at, and which are placed anew.
//!
//! The request is a finished board plus a change (a part moved, a rule
//! added). Three kinds of parts are placed anew, and every other part
//! with a counterpart on the previous board keeps its pose:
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
//! The parts the request holds (`fixed`, `place`, locked ones) stay the
//! request's. The kept parts are handed to the placer as held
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
    /// The parts placed anew, each with why.
    pub replaced: Vec<KiCadReplacedPart>,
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

/// What `decide` makes of the parts: per part of the lowered board, the
/// previous pose it keeps (`kept`), and the parts placed anew with why.
pub(super) struct Decision {
    pub kept: BTreeMap<usize, placer::Pose>,
    pub replaced: Vec<KiCadReplacedPart>,
    pub held_by_request: usize,
}

/// Decides which parts of `lowered` (the current board as the placer
/// lowers it, with the request's constraints) keep the pose `previous`
/// has them at. `current` is the board `lowered` came from.
pub(super) fn decide(
    previous: &Expr,
    current: &Expr,
    lowered: &crate::board_placer::LoweredPlacement,
) -> Decision {
    // Per reference: the footprint's library name and layer, and its pose;
    // a reference two footprints share names neither.
    let footprints = |board: &Expr| {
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
    };
    let identities = RouteReuseIdentities::of(previous, current);
    let old = footprints(previous);
    let new = footprints(current);
    let problem = &lowered.problem;
    let count = lowered.references.len().min(problem.components.len());
    let with_marks: BTreeSet<usize> = lowered
        .attached_marks
        .iter()
        .map(|&(_, part)| part)
        .collect();
    let mut poses = problem.poses.clone();
    let mut kept = BTreeMap::new();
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
        if status.requirement_satisfied() {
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
    let displaced: Vec<usize> = kept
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
    for index in displaced {
        kept.remove(&index);
        let by = changed_holds.iter().copied().find(|&hold| {
            !placer::legal::is_legal(
                &tightest,
                &poses,
                index,
                poses[index],
                std::iter::once(hold),
            )
        });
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
            })
            .collect(),
        held_by_request,
    }
}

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
    let skipped = |reason: String, decision: Option<&Decision>| KiCadIncrementalReuse {
        status: "skipped".into(),
        reason: Some(reason),
        kept_poses: 0,
        moved_to_previous: 0,
        held_by_request: decision.map_or(0, |decision| decision.held_by_request),
        replaced: Vec::new(),
        work_seconds: 0.0,
        decision: None,
        compared: None,
    };
    let previous = read_route_reuse(prior)
        .map_err(crate::exit::input_error)?
        .board;
    let board_settings = router_config.with_board_settings(source_directory, board_id)?;
    let placer_config = layout_placer_config(config, board_settings.as_ref(), source_directory)?;
    let prepared =
        crate::board_placer::prepare_board(source_directory, board_id, &placer_config, None)?;
    let source_board = source_directory.join(format!("{board_id}.kicad_pcb"));
    let text = fs::read_to_string(&source_board)
        .map_err(|error| format!("failed to read {}: {error}", source_board.display()))?;
    let mut board = crate::canonical_order::parse_board(&text)?;
    // (The board as the placer lowers it: a part the request's `back` or
    // `front` flips is on another side than before, and keeps no pose.)
    let decision = decide(&previous, &prepared.pcb, &prepared.lowered);
    if decision.kept.is_empty() {
        return Ok(Err(skipped(
            "no part of the current board can keep its pose on the previous board".into(),
            Some(&decision),
        )));
    }
    // The kept parts at their previous poses, in a copy of the project.
    let mut moved_to_previous = 0;
    {
        let mut footprints = footprint_items(&mut board)?;
        if footprints.len() > prepared.lowered.references.len() {
            return Ok(Err(skipped(
                "the board's footprints could not be matched to the placer's parts".into(),
                Some(&decision),
            )));
        }
        for (&index, &pose) in &decision.kept {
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
                moved_to_previous += 1;
            }
        }
    }
    let name = output_directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "layout".into());
    let input = output_directory.with_file_name(format!("{name}.reuse-input"));
    if input.exists() {
        fs::remove_dir_all(&input)
            .map_err(|error| format!("failed to clear {}: {error}", input.display()))?;
    }
    copy_directory_tree(source_directory, &input)?;
    if moved_to_previous > 0 {
        fs::write(
            input.join(format!("{board_id}.kicad_pcb")),
            format!("{}\n", encode(&board)),
        )
        .map_err(|error| format!("failed to write the reuse input board: {error}"))?;
    }
    // The copper that stays, which the pads of the parts placed anew
    // keep off: judged with the board's pads where the request has them
    // and without the parts placed anew.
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
    config.placer.kept_poses = decision
        .kept
        .keys()
        .map(|index| prepared.lowered.references[*index].clone())
        .collect();
    config.incremental_reuse = Some(KiCadIncrementalReuse {
        status: "planned".into(),
        reason: None,
        kept_poses: decision.kept.len(),
        moved_to_previous,
        held_by_request: decision.held_by_request,
        replaced: decision.replaced,
        work_seconds: 0.0,
        decision: None,
        compared: None,
    });
    Ok(Ok(Plan { input, config }))
}

/// The log line of a decision: what is kept and what is placed anew, the
/// first parts with why.
pub(super) fn decision_line(report: &KiCadIncrementalReuse) -> String {
    let shown: Vec<String> = report
        .replaced
        .iter()
        .take(8)
        .map(|part| format!("{} ({})", part.part, part.why))
        .collect();
    format!(
        "layout: reuse: {} part(s) keep their previous poses ({} of them moved back to them), {} held by the request, {} placed anew{}{}",
        report.kept_poses,
        report.moved_to_previous,
        report.held_by_request,
        report.replaced.len(),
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
            }],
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
