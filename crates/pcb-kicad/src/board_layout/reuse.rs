// Copyright (C) 2026 Florian Loitsch.

//! A previous board supplies one tentative placement and a bounded route trial.

use super::setup::{LayoutContext, WorkLedger};
use super::*;
use crate::board_placer::LoweredPlacement;
use crate::board_router::{
    KiCadRouteReuse, RouteReuseIdentities, check_reused_copper, prepare_route_reuse_for_project,
    prepare_route_reuse_withholding, read_route_reuse, route_reuse_trial_budget,
};

/// The share of the layout's remaining work the route of a layout that
/// continues a previous board may take (`incremental`): it is the layout's
/// route where it is kept, not a side trial, and a refusal still leaves
/// the layout from nothing most of the budget.
const INCREMENTAL_ROUTE_SHARE: f64 = 0.2;

/// KiCad checks a continuing layout's trial may need beside its route's
/// own: the input, the input with the prior copper, the routed board and
/// the previous board.
const INCREMENTAL_CHECKS: f64 = 4.0;

pub(super) struct Warmed {
    pub pcb: Expr,
    pub problem: LoweredPlacement,
    pub first_route: report::FirstRoute,
    pub labels: crate::labels::KiCadLabelReport,
    pub routed: KiCadBoardRouterResult,
    pub prepublished_fill: Option<crate::FillPublication>,
}

pub(super) struct Trial {
    pub accepted: Option<Warmed>,
    /// A continuing layout's board that is kept although KiCad finds new
    /// errors on it (which ones): the layout from nothing is laid out as
    /// well and the better of the two returned (`Standing`).
    pub contested: Option<String>,
    pub evidence: KiCadRouteReuse,
    pub placement: KiCadRouteReusePlacement,
}

struct OfferedPlacement {
    pcb: Expr,
    problem: LoweredPlacement,
    moved: usize,
    relocated: usize,
}

pub(super) fn write_evidence(
    directory: &Path,
    routed: &mut KiCadBoardRouterResult,
    evidence: KiCadRouteReuse,
) -> Result<(), String> {
    routed.route_reuse = Some(evidence);
    let report = serde_json::to_vec_pretty(routed).map_err(|error| error.to_string())?;
    write_atomically(&directory.join("board-router.json"), &report)
}

/// Before a layout continues the board at `prior`: KiCad's schematic
/// parity of the input, one check of a copy of the project. Findings that
/// say the board's footprints, pads or nets differ from the schematic
/// block the continuation (`parity_blocks_route_reuse`): said here,
/// before anything is placed, with the fix, and the board is laid out
/// from nothing without a trial. Returns the check's work and, where the
/// input is blocked, why and the trial's report for the layout's. No work
/// and no block where the check cannot run (the trial then says why
/// itself).
pub(super) fn parity_block(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    prior: &Path,
    router_config: &KiCadBoardRouterConfig,
) -> (f64, Option<(String, KiCadRouteReuse)>) {
    if router_config.skip_native_verification {
        return (0.0, None);
    }
    let Ok(previous) = read_route_reuse(prior) else {
        return (0.0, None);
    };
    // KiCad checks a copy: the source project is the agent's.
    let copy = {
        let mut name = output_directory.as_os_str().to_owned();
        name.push(".reuse-parity");
        PathBuf::from(name)
    };
    let _ = fs::remove_dir_all(&copy);
    let parity = copy_directory_tree(source_directory, &copy).and_then(|()| {
        crate::board_router::route_reuse_parity_block(
            &copy,
            board_id,
            &copy.join("reuse-parity-drc.json"),
        )
    });
    let _ = fs::remove_dir_all(&copy);
    let Ok(parity) = parity else {
        return (0.0, None);
    };
    let work =
        super::setup::kicad_check_seconds(source_directory, board_id, router_config).unwrap_or(0.0);
    let Some(blocking) = crate::verdict::parity_reuse_blocking(&parity) else {
        return (work, None);
    };
    let reason = format!("KiCad found schematic parity issues in the current input ({blocking})");
    eprintln!(
        "layout: reuse: blocked before the run: {reason}. A board that does not match its schematic is not continued: the previous board's parts and copper are not kept and the board is laid out from nothing. Fix: {}; then run again to continue the previous board",
        crate::verdict::parity_reuse_fix(&parity)
    );
    (
        work,
        Some((
            reason.clone(),
            KiCadRouteReuse::blocked_by_parity(&previous, parity, reason),
        )),
    )
}

/// Try previous coordinates for unheld footprints with the same footprint
/// name and side. Keep new footprints and the current board outline as placed.
/// Recheck legality and every original placement request before using any
/// prior pose. The current placement is available if the candidate fails.
fn offered_placement(
    previous: &Expr,
    current: &Expr,
    original: &LoweredPlacement,
    config: &KiCadBoardPlacerConfig,
    relaxation: &placer::Relaxation,
    repair_work: u64,
) -> Result<Option<OfferedPlacement>, String> {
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
    let previous = footprints(previous);
    let current_footprints = footprints(current);
    let attached: BTreeSet<_> = original
        .attached_marks
        .iter()
        .map(|&(_, part)| part)
        .collect();
    let mut poses = original.problem.poses.clone();
    let mut moved = 0;
    for (index, reference) in original.references.iter().enumerate() {
        let component = &original.problem.components[index];
        if component.fixed || attached.contains(&index) {
            continue;
        }
        let (Some((old_id, Ok([x, y, angle]))), Some((id, _))) = (
            identities
                .previous_reference(reference)
                .and_then(|old| previous.get(old)),
            current_footprints.get(reference),
        ) else {
            continue;
        };
        let angle_matches = |a: f64| ((a - angle + 180.0).rem_euclid(360.0) - 180.0).abs() <= 1e-6;
        if old_id != id || !component.angle_options.iter().copied().any(angle_matches) {
            continue;
        }
        let pose = &mut poses[index];
        if pose.position != [*x, *y] || !angle_matches(pose.angle) {
            *pose = placer::Pose {
                position: [*x, *y],
                angle: *angle,
            };
            moved += 1;
        }
    }
    if moved == 0 {
        return Ok(None);
    }
    let illegal = placer::legal::illegal_components(&original.problem, &poses);
    let mut relocated = 0;
    if !illegal.is_empty() {
        let (mut repair, mut keep) = (Vec::new(), Vec::new());
        for (index, reference) in original.references.iter().enumerate() {
            if illegal.contains(&index)
                && !original.problem.components[index].fixed
                && !attached.contains(&index)
                && identities.is_new(reference)
                && current_footprints.contains_key(reference)
            {
                repair.push(index);
            } else {
                keep.push(index);
            }
        }
        if !repair.is_empty() && repair_work > 0 {
            let mut repaired = poses.clone();
            let failed = placer::legal::legalize_keeping_bounded(
                &original.problem,
                &mut repaired,
                &keep,
                repair_work,
            );
            if failed.is_empty() {
                relocated = repair.iter().filter(|&&i| repaired[i] != poses[i]).count();
                poses = repaired;
            }
        }
    }
    let candidate = placement::posed(current, &poses, &[])?;
    let mut lowered = lower_placement(&candidate, config)?;
    if original.references != lowered.references {
        return Err(
            "the previous poses could not be reconciled with the current footprint order".into(),
        );
    }
    // A re-lowering at new coordinates can make an off-board footprint
    // fixed by default. Check the poses against the original movable parts,
    // outline and constraints, using the positions as they will be written.
    let missed = missed_constraints(original, &lowered.problem.poses);
    if !missed.is_empty() {
        return Err(format!(
            "previous poses miss current constraints ({})",
            missed.join(", ")
        ));
    }
    let illegal = illegal_parts(original, &lowered.problem.poses);
    if !illegal.is_empty() {
        // The poses are judged with the halos and spacing the new
        // placement was made with. A previous board placed at a later
        // relaxation level (smaller halos) fails that wholesale without
        // any part being in another's way: in the trial of 2026-11-29 the
        // previous board had halos of 0.5, the new placement 1.0, and 77
        // parts "conflicted" where 6 did at the placer's tightest level.
        let mut tightest = original.problem.clone();
        super::incremental::last_level(&original.problem).apply(&mut tightest);
        let at_tightest =
            placer::legal::illegal_components(&tightest, &lowered.problem.poses).len();
        return Err(format!(
            "at their previous poses {} part(s) are closer to another part, the edge or a keep-out than the spacing and halos the new placement was made with allow ({}); {at_tightest} of them also at the placer's tightest spacing (bodies that overlap, a part off the board)",
            illegal.len(),
            shown(&illegal, 8)
        ));
    }
    relaxation.apply(&mut lowered.problem);
    for (component, initial) in lowered
        .problem
        .components
        .iter_mut()
        .zip(&original.problem.components)
    {
        component.fixed = initial.fixed;
    }
    Ok(Some(OfferedPlacement {
        pcb: candidate,
        problem: lowered,
        moved,
        relocated,
    }))
}

/// The constraints `poses` miss, each as `kind part`, by the predicate
/// every other judge of a constraint uses (`requirement_satisfied`).
fn missed_constraints(lowered: &LoweredPlacement, poses: &[placer::Pose]) -> Vec<String> {
    report::constraints_at(lowered, poses, None)
        .into_iter()
        .filter(|status| !status.requirement_satisfied())
        .map(|status| format!("{} {}", status.kind, status.part))
        .collect()
}

/// The parts that are not legal at `poses`.
fn illegal_parts(lowered: &LoweredPlacement, poses: &[placer::Pose]) -> Vec<String> {
    placer::legal::illegal_components(&lowered.problem, poses)
        .iter()
        .map(|&index| lowered.references[index].clone())
        .collect()
}

/// At most one trial consumes a fixed, small part of the remaining work.
/// Current rules and the native comparison apply before any result is published.
#[allow(
    clippy::too_many_arguments,
    reason = "a trial needs the current layout and placer state"
)]
pub(super) fn try_reuse(
    ctx: &LayoutContext,
    ledger: &mut WorkLedger,
    prior_path: &Path,
    pcb: &Expr,
    problem: &LoweredPlacement,
    placer_config: &KiCadBoardPlacerConfig,
    relaxation: &placer::Relaxation,
    attached_marks: &[String],
) -> Result<Trial, String> {
    let previous = read_route_reuse(prior_path).map_err(crate::exit::input_error)?;
    // A layout continuing the previous board (`incremental::plan`): the
    // placement already has the kept parts at their previous poses.
    let incremental = ctx
        .config
        .incremental_reuse
        .as_ref()
        .filter(|plan| plan.status == "planned");
    let mut placement = KiCadRouteReusePlacement {
        moved_to_previous: incremental.map_or(0, |plan| plan.moved_to_previous),
        relocated_new_footprints: 0,
        saved_routable_nets: None,
        reason: None,
        work_seconds: 0.0,
        incremental: ctx.config.incremental_reuse.clone(),
    };
    let offered = if incremental.is_some() {
        None
    } else {
        let pose_work = placer::work();
        let repair_work = (route_reuse_trial_budget(ledger.left(ctx.work_deadline)).min(0.5)
            * placer::work_per_second()) as u64;
        let offer = offered_placement(
            &previous.board,
            pcb,
            problem,
            placer_config,
            relaxation,
            repair_work,
        );
        placement.work_seconds =
            placer::work().saturating_sub(pose_work) as f64 / placer::work_per_second();
        ledger.work += placement.work_seconds;
        match offer {
            Ok(offer) => offer,
            Err(reason) => {
                // Every previous pose at once did not fit: the trial goes
                // on with the placement just made, and says so.
                eprintln!(
                    "layout: reuse: the previous poses are not taken together ({reason}): the parts stay where the new placement put them, and the trial keeps the copper of the nets whose pads lie as before"
                );
                placement.reason = Some(reason);
                None
            }
        }
    };
    let (mut candidate, problem) = if let Some(offer) = offered {
        placement.moved_to_previous = offer.moved;
        placement.relocated_new_footprints = offer.relocated;
        (offer.pcb, offer.problem)
    } else {
        let mut problem = lower_placement(pcb, placer_config)?;
        relaxation.apply(&mut problem.problem);
        (pcb.clone(), problem)
    };
    crate::board_router::refresh_pour_regions(&mut candidate, &ctx.router_config.add_pours)?;
    let fixed = write::fixed_parts(&problem);
    let labels = write::place_part_labels(ctx, &mut candidate, &fixed, attached_marks)?;
    let (borrowed, mut evidence) = prepare_route_reuse_for_project(
        &previous,
        &candidate,
        Some(&ctx.placed_board),
        &ctx.router_config,
    )?;
    evidence.remaining_budget_seconds = ledger.left(ctx.work_deadline).max(0.0);
    let started = std::time::Instant::now();
    // A side trial takes a small part of the work, its checks included; a
    // continuing layout's route takes its share, its checks beside it.
    let checks = if incremental.is_some() {
        INCREMENTAL_CHECKS
    } else {
        2.0
    };
    let budget = if incremental.is_some() {
        INCREMENTAL_ROUTE_SHARE * evidence.remaining_budget_seconds + checks * ctx.check_seconds
    } else {
        route_reuse_trial_budget(evidence.remaining_budget_seconds)
    };
    let mut trial = Trial {
        accepted: None,
        contested: None,
        evidence,
        placement,
    };
    let Some(mut borrowed) = borrowed else {
        eprintln!(
            "layout: reuse: no trial ({})",
            trial
                .evidence
                .reason
                .as_deref()
                .unwrap_or("no prior copper")
        );
        return Ok(trial);
    };
    eprintln!(
        "layout: reuse: prior copper offered on {} net(s) ({} segments, {} arcs, {} vias; not offered: {}); the trial may take {budget:.0} s of work",
        trial.evidence.matched_nets.len(),
        trial.evidence.segments,
        trial.evidence.arcs,
        trial.evidence.vias,
        skipped_summary(&trial.evidence),
    );
    let reject = |trial: &mut Trial, reason: String| {
        eprintln!("layout: reuse: fallback: {reason}");
        trial.evidence.status = "fallback".into();
        trial.evidence.reason = Some(reason);
    };
    if ctx.router_config.skip_native_verification {
        reject(&mut trial, "native KiCad verification is disabled".into());
        return Ok(trial);
    }
    if ctx.router_config.existing_tracks == KiCadExistingTracks::Strip {
        reject(
            &mut trial,
            "the router settings request stripping all tracks".into(),
        );
        return Ok(trial);
    }
    if budget <= (checks + 1.0) * ctx.check_seconds + 1.0 || ctx.wall_passed() {
        reject(
            &mut trial,
            "too little layout budget for routing and native checks".into(),
        );
        return Ok(trial);
    }
    // The placement the trial routes is the layout's own (the previous
    // poses were checked where they were offered, `offered_placement`; a
    // continuing layout's kept parts lie as the previous run's legality
    // left them, and the placer placed the rest): a constraint it misses
    // is the placement's to report, as on a layout without reuse, and no
    // reason to drop the copper. Parts without a legal place are.
    if incremental.is_none() {
        let illegal = illegal_parts(&problem, &problem.problem.poses);
        if !illegal.is_empty() {
            reject(
                &mut trial,
                format!(
                    "the placement the trial would route has parts without a legal place ({})",
                    illegal.join(", ")
                ),
            );
            return Ok(trial);
        }
    }
    let work_before_trial = ledger.work;
    let scratch = ctx.output_directory.join("reuse");
    let baseline = scratch.join("baseline");
    let baseline_board = baseline.join(format!("{}.kicad_pcb", ctx.board_id));
    let baseline_report = scratch.join("baseline-drc.json");
    let trial_report = scratch.join("trial-drc.json");
    let staged = scratch.join("input");
    let routed_dir = scratch.join("trial");
    let staged_board = staged.join(format!("{}.kicad_pcb", ctx.board_id));
    let routed_board = routed_dir.join(format!("{}.kicad_pcb", ctx.board_id));
    let stage_baseline = || -> Result<(), String> {
        fs::create_dir(&scratch)
            .map_err(|error| format!("create reuse trial directory: {error}"))?;
        copy_directory_tree(&ctx.placed_directory, &baseline)?;
        fs::write(&baseline_board, format!("{}\n", encode(&candidate))).map_err(|e| e.to_string())
    };
    if let Err(reason) = stage_baseline() {
        reject(&mut trial, format!("cannot stage route reuse: {reason}"));
        return Ok(trial);
    }
    ledger.work += ledger.checks.add(1);
    if let Err(reason) = trial
        .evidence
        .write_drc(&baseline, ctx.board_id, &baseline_report)
        .and_then(|()| trial.evidence.check_baseline_parity(&baseline_report))
        .and_then(|()| {
            if ctx.wall_passed() {
                Err("the layout's wall guard elapsed during the input check".into())
            } else {
                Ok(())
            }
        })
        .and_then(|()| {
            copy_directory_tree(&ctx.placed_directory, &staged)
                .and_then(|()| {
                    fs::write(&staged_board, format!("{}\n", encode(&borrowed)))
                        .map_err(|e| e.to_string())
                })
                .map_err(|reason| format!("cannot stage route reuse: {reason}"))
        })
    {
        reject(&mut trial, reason);
        trial.evidence.trial_work_seconds = ledger.work - work_before_trial;
        trial.evidence.remaining_budget_seconds = ledger.left(ctx.work_deadline).max(0.0);
        return Ok(trial);
    }
    // A continuing layout: KiCad checks the board with the prior copper
    // before anything is routed. What it finds there and not on the board
    // without that copper, the prior copper causes (a track under a part
    // that moved): the nets it names give their copper up and are routed
    // anew, every other net keeps its own.
    if incremental.is_some() {
        let seeded_report = scratch.join("seeded-drc.json");
        ledger.work += ledger.checks.add(1);
        let blamed = trial
            .evidence
            .write_drc(&staged, ctx.board_id, &seeded_report)
            .and_then(|()| {
                KiCadRouteReuse::blamed_nets(&baseline_report, &seeded_report, &staged_board)
            });
        let withheld = match blamed {
            Ok((nets, unnamed)) => {
                if unnamed > 0 {
                    eprintln!(
                        "layout: reuse: {unnamed} new finding(s) of the board with the prior copper name no net; the check of the routed board decides on them"
                    );
                }
                nets
            }
            Err(reason) => {
                reject(&mut trial, reason);
                trial.evidence.trial_work_seconds = ledger.work - work_before_trial;
                trial.evidence.remaining_budget_seconds = ledger.left(ctx.work_deadline).max(0.0);
                return Ok(trial);
            }
        };
        if !withheld.is_empty() {
            let (narrowed, mut evidence) = prepare_route_reuse_withholding(
                &previous,
                &candidate,
                Some(&ctx.placed_board),
                &ctx.router_config,
                &withheld,
            )?;
            evidence.native_checks = trial.evidence.native_checks;
            evidence.native_check_wall_seconds = trial.evidence.native_check_wall_seconds;
            evidence.baseline_schematic_parity_by_type =
                trial.evidence.baseline_schematic_parity_by_type.clone();
            eprintln!(
                "layout: reuse: KiCad finds the prior copper of {} net(s) in conflict with the current board ({}): they are routed anew, {} net(s) keep their copper",
                evidence.withheld_nets.len(),
                shown(&evidence.withheld_nets, 8),
                evidence.matched_nets.len(),
            );
            trial.evidence = evidence;
            let Some(narrowed) = narrowed else {
                reject(
                    &mut trial,
                    "KiCad finds every net's prior copper in conflict with the current board"
                        .into(),
                );
                trial.evidence.trial_work_seconds = ledger.work - work_before_trial;
                trial.evidence.remaining_budget_seconds = ledger.left(ctx.work_deadline).max(0.0);
                return Ok(trial);
            };
            borrowed = narrowed;
            if let Err(error) = fs::write(&staged_board, format!("{}\n", encode(&borrowed))) {
                reject(&mut trial, format!("cannot stage route reuse: {error}"));
                return Ok(trial);
            }
        } else {
            eprintln!(
                "layout: reuse: KiCad finds no conflict between the prior copper and the current board"
            );
        }
    }
    let mut router = ctx.router_config.clone();
    // KiCad loaded the exact staged input artwork. Preserve valid auxiliary
    // layers even when those layers are absent from its enabled layer table.
    router.route_reuse_preserve_input_layers = true;
    router.route_reuse_capture_refill = ctx.config.save_zone_fills
        && !ctx.config.stop_after_first_route
        && ledger.left(ctx.work_deadline) > budget + 2.0 * ctx.check_seconds;
    // The standalone ladder allows a 5% work tolerance. Keep its full
    // bound within the trial's share of this layout's remaining budget.
    router.ladder_budget_seconds = Some((budget - checks * ctx.check_seconds) / 1.05);
    eprintln!(
        "layout: reuse: routing what the kept copper leaves open ({:.0} s of work at most)",
        (budget - checks * ctx.check_seconds) / 1.05
    );
    let mut routed = match route_kicad_board(&staged, ctx.board_id, &routed_dir, &router) {
        Ok(routed) => routed,
        Err(reason) => {
            ledger.work += budget - checks * ctx.check_seconds;
            trial.evidence.trial_work_seconds = ledger.work - work_before_trial;
            trial.evidence.remaining_budget_seconds = ledger.left(ctx.work_deadline).max(0.0);
            reject(&mut trial, reason);
            return Ok(trial);
        }
    };
    ledger.checks.add(routed.kicad_checks_charged);
    if incremental.is_some() {
        route_on(ctx, ledger, &router, &scratch, &routed_dir, &mut routed)?;
    }
    let router_open = crate::board_router::router_open(&routed);
    // A side trial is kept only complete. A continuing layout's board is
    // kept with what it leaves open, named: the layout from nothing has
    // the same room to route in, and where both were laid out for the
    // same request it ended with more open (`docs/agents/reuse.md`).
    let review = if ctx.wall_passed() || (incremental.is_none() && router_open != 0) {
        Err("the reuse trial did not route every connection within the layout budget".into())
    } else {
        check_reused_copper(&borrowed, &routed_board)
    }
    .and_then(|()| {
        if !trial
            .evidence
            .copy_closed_drc(&routed, &routed_dir, ctx.board_id, &trial_report)
        {
            ledger.work += ledger.checks.add(1);
            trial
                .evidence
                .write_drc(&routed_dir, ctx.board_id, &trial_report)?;
        }
        if incremental.is_none() {
            return trial
                .evidence
                .compare_drc(&baseline_report, &trial_report, &routed_board);
        }
        let open = KiCadRouteReuse::unconnected_in(&trial_report)?;
        trial.evidence.unconnected = Some(open);
        if open == 0 {
            eprintln!("layout: reuse: the routed trial has no unconnected item by KiCad");
            return trial.evidence.compare_drc_allowing(
                &baseline_report,
                &trial_report,
                &routed_board,
                0,
            );
        }
        // The previous board, checked in the current project.
        let before = scratch.join("previous");
        let before_report = scratch.join("previous-drc.json");
        copy_directory_tree(&ctx.placed_directory, &before)?;
        fs::copy(
            previous.path(),
            before.join(format!("{}.kicad_pcb", ctx.board_id)),
        )
        .map_err(|error| format!("cannot stage the previous board: {error}"))?;
        ledger.work += ledger.checks.add(1);
        trial
            .evidence
            .write_drc(&before, ctx.board_id, &before_report)?;
        let previous_open = KiCadRouteReuse::unconnected_in(&before_report)?;
        trial.evidence.previous_unconnected = Some(previous_open);
        eprintln!(
            "layout: reuse: the routed trial has {open} unconnected item(s) by KiCad, the previous board {previous_open}"
        );
        let kept_worse = trial
            .evidence
            .note_added_unconnected(&before_report, &trial_report)?;
        if !kept_worse.is_empty() {
            eprintln!(
                "layout: reuse: {} net(s) that kept their copper have more unconnected items than on the previous board ({}): a pad of theirs moved or lost its contact",
                kept_worse.len(),
                shown(&kept_worse, 8)
            );
        }
        trial.evidence.compare_drc_allowing(
            &baseline_report,
            &trial_report,
            &routed_board,
            usize::MAX,
        )
    });
    trial.evidence.trial_work_seconds = ledger.work - work_before_trial + routed.work_seconds;
    trial.evidence.remaining_budget_seconds =
        (ledger.left(ctx.work_deadline) - routed.work_seconds).max(0.0);
    let reason = match review {
        Err(reason) => Some(reason),
        // A side trial is kept only without any new finding. A continuing
        // layout's board with new errors, as a layout's verdict counts
        // them, is kept for the comparison with the layout from nothing
        // (`contested`); an unfinished route's warnings (a dangling stub
        // at an open connection, a fill island) come with any route of the
        // board and are reported (`new_findings`).
        Ok(()) if incremental.is_none() && !trial.evidence.new_findings.is_empty() => {
            Some("the reuse trial adds native findings".into())
        }
        Ok(_) if !routed.cut.is_empty() || ctx.wall_passed() => {
            Some("the layout's wall guard ended the reuse trial".into())
        }
        Ok(_) => None,
    };
    if let Some(reason) = reason {
        ledger.work += routed.work_seconds;
        reject(&mut trial, reason);
        return Ok(trial);
    }
    if incremental.is_some() && !trial.evidence.new_error_findings.is_empty() {
        let errors = trial
            .evidence
            .new_error_findings
            .iter()
            .map(|(kind, count)| format!("{kind} {count}"))
            .collect::<Vec<_>>()
            .join(", ");
        eprintln!(
            "layout: reuse: the continued board adds KiCad errors ({errors}): the board is also laid out from nothing and the better of the two returned"
        );
        trial.contested = Some(format!("the continued board adds KiCad errors ({errors})"));
    }
    trial.evidence.status = "accepted".into();
    trial.evidence.reason = None;
    let rerouted_open: usize = trial
        .evidence
        .added_unconnected
        .values()
        .map(|[before, now]| now - before)
        .sum();
    eprintln!(
        "layout: reuse: accepted: {} net(s) keep their copper ({} segments, {} arcs, {} vias), {} unconnected item(s) by KiCad{}{}; {:.0} s of work in the trial",
        trial.evidence.matched_nets.len(),
        trial.evidence.segments,
        trial.evidence.arcs,
        trial.evidence.vias,
        trial.evidence.unconnected.unwrap_or(0),
        trial
            .evidence
            .previous_unconnected
            .map_or(String::new(), |before| format!(
                " ({before} on the previous board)"
            )),
        if rerouted_open == 0 {
            String::new()
        } else {
            format!(
                ", {rerouted_open} more than before on {} net(s) routed anew that stayed open ({})",
                trial.evidence.added_unconnected.len(),
                shown(
                    &trial
                        .evidence
                        .added_unconnected
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>(),
                    8
                )
            )
        },
        trial.evidence.trial_work_seconds,
    );
    if let Some(plan) = &mut trial.placement.incremental
        && plan.status == "planned"
    {
        plan.status = "accepted".into();
    }
    let scored = match crate::quality::score_kicad_board(&routed_dir, ctx.board_id) {
        Ok(scored) => scored,
        Err(reason) => {
            ledger.work += routed.work_seconds;
            reject(&mut trial, format!("cannot score reused routes: {reason}"));
            return Ok(trial);
        }
    };
    let first_route = report::FirstRoute {
        seconds: started.elapsed().as_secs_f64(),
        work_seconds: ledger.clock() + routed.work_seconds,
        open: router_open,
        vias: scored.economy.vias,
        length_mm: scored.economy.track_length_mm,
    };
    trial.placement.saved_routable_nets =
        inspect_kicad_routable_connections(&routed_dir.join(format!("{}.kicad_pcb", ctx.board_id)))
            .ok()
            .map(|nets| nets.len());
    write_evidence(&routed_dir, &mut routed, trial.evidence.clone())?;
    // The routed directory still has the original checked parent, so
    // the proof can be used without rebasing any relative dependencies.
    let prepublished_fill = routed
        .closed_reuse_drc
        .as_ref()
        .and_then(|proof| proof.refill_if_current(&routed_dir, ctx.board_id))
        .and_then(|refill| {
            report::publish_fill(
                ctx,
                ledger,
                &routed,
                ctx.work_deadline,
                &routed_dir,
                Some(&refill),
            )
        });
    let result = ctx.output_directory.join("result");
    fs::rename(&routed_dir, &result).map_err(|error| format!("publish reuse trial: {error}"))?;
    trial.accepted = Some(Warmed {
        pcb: candidate,
        problem,
        first_route,
        labels,
        routed,
        prepublished_fill,
    });
    Ok(trial)
}

/// A continuing layout's route goes on while KiCad finds connections
/// open on its board (`routed`, in `directory`): route mode's ladder on
/// that board with every track on it kept, each pass with the continuing
/// route's share of the work left, kept where it leaves less open than
/// before (`ladder::quality`). It ends at a complete board, at the first
/// pass that gains nothing or fails, or where the work left pays for no
/// pass beside the report's repairs (`additive_repair::reserve`). What a layout's final ladder is
/// to its own board (`ladder::final_steps`), on kept copper. The passes'
/// work joins `routed.work_seconds`.
fn route_on(
    ctx: &LayoutContext,
    ledger: &mut WorkLedger,
    router: &KiCadBoardRouterConfig,
    scratch: &Path,
    directory: &Path,
    routed: &mut KiCadBoardRouterResult,
) -> Result<(), String> {
    let reserve = super::additive_repair::reserve(ctx, true) + 2.0 * ctx.check_seconds;
    let next = scratch.join("trial-next");
    loop {
        let current = ladder::quality(routed, directory);
        let open = routed
            .native
            .as_ref()
            .map(|native| native.selected_net_unconnected_items);
        if open.is_none_or(|open| open == 0) || !routed.cut.is_empty() || ctx.wall_passed() {
            return Ok(());
        }
        let left = ledger.left(ctx.work_deadline) - routed.work_seconds - reserve;
        let budget = INCREMENTAL_ROUTE_SHARE * left;
        if budget < route_on_floor(ctx.check_seconds) {
            eprintln!(
                "layout: reuse: {} unconnected item(s) by KiCad and {left:.0} s of work left beside the report's repairs: no further route pass",
                open.unwrap_or(0)
            );
            return Ok(());
        }
        eprintln!(
            "layout: reuse: {} unconnected item(s) by KiCad: the route goes on on the routed board, its tracks kept ({budget:.0} s of work at most)",
            open.unwrap_or(0)
        );
        let mut config = router.clone();
        config.ladder_budget_seconds = Some(budget / 1.05);
        config.kicad_check_top = Some(KICAD_CHECK_TOP);
        config.solid_starved_thermals = Some(false);
        config.kicad_kept = Some(ladder::kept_standing(routed, current));
        config.route_reuse_capture_refill = false;
        let _ = fs::remove_dir_all(&next);
        let pass = match route_kicad_board(directory, ctx.board_id, &next, &config) {
            Ok(pass) => pass,
            Err(reason) => {
                // The board before the pass is still the trial's.
                eprintln!("layout: reuse: the pass failed ({reason}): the board before it stays");
                let _ = fs::remove_dir_all(&next);
                return Ok(());
            }
        };
        ledger.checks.add(pass.kicad_checks_charged);
        let work = routed.work_seconds + pass.work_seconds;
        let quality = ladder::quality(&pass, &next);
        let gained = (pass.native.is_some() || ctx.router_config.skip_native_verification)
            && quality < current;
        eprintln!(
            "layout: reuse: the pass left {} open ({} before), work {:.0} s: {}",
            quality.0,
            current.0,
            pass.work_seconds,
            if gained {
                "its board is kept"
            } else {
                "the board before it stays"
            }
        );
        if gained {
            fs::remove_dir_all(directory).map_err(|error| error.to_string())?;
            fs::rename(&next, directory).map_err(|error| error.to_string())?;
            *routed = pass;
        } else {
            let _ = fs::remove_dir_all(&next);
        }
        routed.work_seconds = work;
        if !gained {
            return Ok(());
        }
    }
}

/// The least work a further route pass is started with: a probe, an
/// attempt and KiCad's checks of two boards.
fn route_on_floor(check_seconds: f64) -> f64 {
    20.0 + 2.0 * check_seconds
}

/// Why prior nets were not offered, `reason count` each.
fn skipped_summary(evidence: &KiCadRouteReuse) -> String {
    if evidence.skipped_nets.is_empty() {
        return "none".into();
    }
    evidence
        .skipped_nets
        .iter()
        .map(|(reason, count)| format!("{reason} {count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The first `limit` of `names`, and how many more there are.
fn shown(names: &[String], limit: usize) -> String {
    let mut text = names
        .iter()
        .take(limit)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > limit {
        text.push_str(&format!(", {} more", names.len() - limit));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_pose_must_keep_the_current_pad_distance() {
        let board = r#"(kicad_pcb (version 20241229) (generator "pcbnew")
          (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
          (gr_rect (start 0 0) (end 30 20) (layer "Edge.Cuts"))
          (footprint "cap" (layer "F.Cu") (at 12 10)
            (property "Reference" "C1")
            (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "VCC")))
          (footprint "ic" (layer "F.Cu") (at 7 10)
            (property "Reference" "U1")
            (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "VCC")))
          (footprint "cap" (layer "F.Cu") (at 20 10)
            (property "Reference" "C2")
            (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "VCC"))))"#;
        let current = parse(board).unwrap();
        let old = |x: &str| {
            let mut pcb = parse(&board.replace("(at 12 10)", &format!("(at {x} 10)"))).unwrap();
            let Expr::List(items) = &mut pcb else {
                unreachable!()
            };
            items.retain(|item| footprint_reference(item).as_deref() != Some("C2"));
            pcb
        };
        let config = KiCadBoardPlacerConfig {
            constraints: Some(KiCadConstraintsSource::Inline(
                serde_json::from_str(
                    r#"{
                "version": 1,
                "near": [{"part":"C1","pad":"1","pin_of":"U1:1","max_mm":6}]
            }"#,
                )
                .unwrap(),
            )),
            ..Default::default()
        };
        let lowered = lower_placement(&current, &config).unwrap();
        let relaxation = placer::Relaxation {
            spacing: lowered.problem.spacing,
            grid: lowered.problem.grid,
            halo_scale: 1.0,
            small_halo_scale: 1.0,
            edge_inset: true,
            tight: false,
            edge_copper: false,
            edge_rule: 0.0,
            courtyard_spacing: false,
            pad_clearance: true,
            halos: None,
            on_marks: Vec::new(),
        };
        let proposed = |previous: &Expr| {
            offered_placement(previous, &current, &lowered, &config, &relaxation, 0)
        };
        // 6.06 mm at a limit of 6 is a miss. 6.005814 mm (the trial of
        // 2026-11-28's micron miss) is within the placer's tolerance: the
        // previous pose is taken, as the verdict calls it kept.
        assert!(matches!(proposed(&old("13.06")), Err(reason) if reason.contains("near C1")));
        assert_eq!(
            proposed(&old("13.005814"))
                .unwrap()
                .unwrap()
                .problem
                .problem
                .poses[0]
                .position,
            [13.005814, 10.0]
        );
        let off_board = parse(&encode(&old("-2")).replace("(at 7 10)", "(at -8 10)")).unwrap();
        let reason = proposed(&off_board).err().unwrap();
        assert_eq!(
            reason,
            "at their previous poses 2 part(s) are closer to another part, the edge or a keep-out than the spacing and halos the new placement was made with allow (C1, U1); 2 of them also at the placer's tightest spacing (bodies that overlap, a part off the board)"
        );
        let proposal = proposed(&old("13")).unwrap().unwrap();
        let accepted = proposal.problem;
        assert_eq!(proposal.moved, 1);
        assert_eq!(proposal.relocated, 0);
        assert_eq!(accepted.problem.poses[0].position, [13.0, 10.0]);
        assert_eq!(accepted.problem.poses[2].position, [20.0, 10.0]);
        assert_eq!(lowered.problem.poses[0].position, [12.0, 10.0]);

        let crowded = parse(&board.replace("(at 20 10)", "(at 13.5 10)")).unwrap();
        let lowered = lower_placement(&crowded, &config).unwrap();
        let proposal = offered_placement(
            &old("13"),
            &crowded,
            &lowered,
            &config,
            &relaxation,
            100_000,
        )
        .unwrap()
        .unwrap();
        let accepted = proposal.problem;
        assert_eq!(proposal.moved, 1);
        assert_eq!(proposal.relocated, 1);
        assert_eq!(accepted.problem.poses[0].position, [13.0, 10.0]);
        assert_eq!(accepted.problem.poses[1].position, [7.0, 10.0]);
        assert_ne!(accepted.problem.poses[2].position, [13.5, 10.0]);
        assert_eq!(lowered.problem.poses[2].position, [13.5, 10.0]);

        let linked = |reference_1, reference_2| {
            board
                .replace(
                    r#"(property "Reference" "C1")"#,
                    r#"(path "/11111111") (property "Reference" "FIRST_REF")"#,
                )
                .replace(
                    r#"(property "Reference" "C2")"#,
                    r#"(path "/22222222") (property "Reference" "SECOND_REF")"#,
                )
                .replace("FIRST_REF", reference_1)
                .replace("SECOND_REF", reference_2)
        };
        let current = parse(&linked("C1", "C2")).unwrap();
        let previous_text = linked("C2", "C1").replace("(at 12 10)", "(at 13 10)");
        let previous = parse(&previous_text).unwrap();
        let lowered = lower_placement(&current, &config).unwrap();
        let proposal = offered_placement(&previous, &current, &lowered, &config, &relaxation, 0)
            .unwrap()
            .unwrap();
        assert_eq!(proposal.moved, 1);
        assert_eq!(proposal.problem.references, lowered.references);
        assert_eq!(proposal.problem.problem.poses[0].position, [13.0, 10.0]);
        let conflicting = parse(&previous_text.replace("/11111111", "/aaaaaaaa")).unwrap();
        assert!(
            offered_placement(&conflicting, &current, &lowered, &config, &relaxation, 0)
                .unwrap()
                .is_none()
        );
    }
}
