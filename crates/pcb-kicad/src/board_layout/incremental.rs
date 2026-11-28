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
    /// continues the previous one), `fallback` (the layout was redone
    /// from nothing; `reason` says why) or `skipped` (no part could keep
    /// its previous pose; `reason`).
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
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
fn last_level(problem: &placer::Problem) -> placer::Relaxation {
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
    let mut config = config.clone();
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
        };
        assert_eq!(
            decision_line(&report),
            "layout: reuse: 75 part(s) keep their previous poses (0 of them moved back to them), 21 held by the request, 1 placed anew: Y1 (its previous pose misses `near` to U3 (4.100 mm))"
        );
    }
}
