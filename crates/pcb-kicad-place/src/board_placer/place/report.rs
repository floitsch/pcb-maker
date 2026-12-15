// Copyright (C) 2026 Toit contributors.

//! board-placer.json: the placement said, with the room, the parts
//! without a legal place and the hints for them.

use super::diagnostics::{diagnosis, part_label};
use super::*;

pub(super) struct SideRecovery {
    pub back_side_fit: Option<String>,
    pub automatic_rear_retry: Option<KiCadAutoRearRetry>,
}

/// The placement's report: the picked placement, its relaxation, room
/// and hints, the parts without a place, the constraints and the race's
/// work.
pub(super) fn placement_report(
    context: &PlaceContext,
    pcb: &Expr,
    lowered: &LoweredPlacement,
    pieces: BoardPieces,
    picked: Picked,
    written: WrittenPoses,
    side_recovery: SideRecovery,
) -> KiCadBoardPlacerResult {
    let config = &context.config;
    let Picked {
        placement,
        seed_kept,
        work_seconds,
        seeds_placed,
        work,
        skeleton_race,
        panel_copies,
        pad_objective_composition,
        alternatives,
        alternative_seed_metrics,
        alternative_exits,
    } = picked;
    let WrittenPoses {
        footprints,
        uuids,
        dropped_pours,
    } = written;
    let names = |indices: &[usize]| -> Vec<String> {
        indices
            .iter()
            .map(|index| lowered.references[*index].clone())
            .collect()
    };
    // How full each side is, in the room's numbers (`placement_room::room`:
    // the movable parts' bodies with spacing over the usable area, the
    // outline less its edge band, its cutouts and the fixed parts' bodies),
    // and what to change when parts did not fit. Until 2026-11-04 the hint
    // and `utilization` counted every component (fixed parts, the board's
    // marks, rule areas, a panel's kept-clear frames, each with spacing)
    // over the outline's gross area: trial 4's ULK panel was "99 % full"
    // beside room.utilization 0.135.
    let problem = &lowered.problem;
    let room = crate::placement_room::room(
        problem,
        &lowered.references,
        !placement.unplaced.is_empty() || !placement.illegal.is_empty(),
    );
    let utilization = room.utilization;
    let sized_outline = sized_outline(&context.config, pcb, &room);
    let repeated_references = repeated_references(&lowered.references, uuids.len());
    let mut unplaced_parts = unplaced_parts(
        problem,
        &lowered.references,
        &uuids,
        &repeated_references,
        &placement,
        &pieces.module_regions,
    );
    if let (Some(part), Some(action)) = (unplaced_parts.first_mut(), side_recovery.back_side_fit) {
        part.local_diagnosis.next_action = Some(action);
    }
    let rear_placement_recovery = if pieces.is_whole() {
        super::alternate_side::rear_recovery(pcb, lowered, &room, &placement, &config.allow_back)
    } else {
        None
    };
    let rear_routing_candidates = if pieces.is_whole() {
        super::alternate_side::rear_routing_candidates(pcb, lowered, &room, &placement, config)
    } else {
        None
    };
    let hints = placement_hints(&placement, &room, &unplaced_parts);
    let mut constraint_warnings = lowered.constraint_warnings.clone();
    let held = crate::placement_constraints::HeldParts(
        footprints.iter().map(|footprint| footprint.fixed).collect(),
    );
    crate::placement_constraints::refine_held_overlap_warnings(
        pcb,
        &held,
        &mut constraint_warnings,
    );
    constraint_warnings.extend(super::stale_pours::warning(&dropped_pours));
    KiCadBoardPlacerResult {
        dropped_pours,
        signal_anchor_seed: None,
        pad_objective_composition,
        sparse_legalization: placement.sparse_legalization.map(Into::into),
        alternatives,
        alternative_seed_metrics,
        alternative_exits,
        tight_bodies: placement.relaxation.tight,
        spacing_mm: placement.relaxation.spacing,
        grid_mm: placement.relaxation.grid,
        halo_scale: placement.relaxation.halo_scale,
        small_halo_scale: placement.relaxation.small_halo_scale,
        edge_inset: placement.relaxation.edge_inset,
        edge_copper: placement.relaxation.edge_copper,
        edge_rule_mm: placement.relaxation.edge_rule,
        courtyard_spacing: placement.relaxation.courtyard_spacing,
        pad_clearance: placement.relaxation.pad_clearance,
        parts_on_marks: placement
            .relaxation
            .on_marks
            .iter()
            .map(|index| lowered.references[*index].clone())
            .collect(),
        on_marks: placement.relaxation.on_marks.clone(),
        attached_marks: lowered.attached_report.clone(),
        array_rooms: lowered.array_rooms.clone(),
        length_rules: super::lower::length_rule_report(lowered, &placement.poses),
        attached_mark_pairs: lowered.attached_marks.clone(),
        placed_pair_rows: lowered
            .pair_rows
            .iter()
            .map(|row| row.plan.clone())
            .collect(),
        halos: placement.relaxation.halos.clone(),
        utilization,
        hints,
        room,
        overfull: placement.overfull,
        board_id: context.board_id.into(),
        components: lowered.problem.components.len(),
        movable: placed_count(&lowered.problem),
        nets: lowered.problem.net_weights.len(),
        global_iterations: placement.global_iterations,
        global_overflow: placement.global_overflow,
        wirelength_source_mm: placement.wirelength_initial,
        wirelength_global_mm: placement.wirelength_global,
        wirelength_legal_mm: placement.wirelength_legal,
        wirelength_final_mm: placement.wirelength_final,
        unplaced: names(&placement.unplaced),
        illegal: names(&placement.illegal),
        unplaced_parts,
        decoupling: decoupling_seats(lowered, &placement.poses),
        constraints: crate::placement_constraints::constraint_report_at(
            lowered,
            &placement.poses,
            crate::placement_constraints::near_geometry_spacing(&placement.relaxation).filter(
                |_| {
                    panel_copies.is_none()
                        && placement.unplaced.is_empty()
                        && placement.illegal.is_empty()
                },
            ),
        )
        .into_iter()
        .chain(pair_row_statuses(
            &lowered.pair_rows,
            &lowered.problem,
            &placement.poses,
            &lowered.references,
        ))
        .collect(),
        constraint_warnings,
        placement_courtyard: lowered.placement_courtyard.clone(),
        back_side_assignments: lowered.back_side_assignments.clone(),
        sides: lowered.sides.clone(),
        rear_placement_recovery,
        rear_routing_candidates,
        automatic_rear_retry: side_recovery.automatic_rear_retry,
        outline_from_input: context.outline_size.is_none(),
        outline_mm: context.outline_size,
        sized_outline,
        edges_chosen: context.edges_chosen.clone(),
        seconds: context.started.elapsed().as_secs_f64(),
        work_seconds,
        pool_work_seconds: work.pool as f64 / core::work_per_second(),
        seeds_work_seconds: work.seeds as f64 / core::work_per_second(),
        pad_objective_search_work_seconds: (work.composition > 0)
            .then(|| work.composition as f64 / core::work_per_second()),
        seeds: seeds_placed,
        seeds_run: work.run as usize,
        seed_kept,
        footprints,
        bus_groups: config.tuning.bus_groups.as_ref().map(|bus_groups| {
            KiCadBusGroupsReport::of(
                &lowered.problem,
                &bus_groups.settings(),
                &placement.poses,
                &lowered.references,
            )
        }),
        panel_copies,
        sub_boards: pieces.report,
        modules: pieces.modules,
        pad_exits: placement
            .exits
            .as_ref()
            .map(|outcome| exits::exits_report(outcome, &lowered.references, pcb)),
        skeleton_race,
    }
}

/// Writes the report as `board-placer.json` into the output directory.
/// The report of an outline the tool sized (`KiCadSizedOutline`), from
/// what the preparation settled and the room at that size.
fn sized_outline(
    config: &KiCadBoardPlacerConfig,
    pcb: &Expr,
    room: &crate::placement_room::KiCadRoom,
) -> Option<KiCadSizedOutline> {
    let Some(KiCadConstraintsSource::Inline(constraints)) = &config.constraints else {
        return None;
    };
    let outline = constraints.outline.as_ref()?;
    let settled = outline.settled.as_ref()?;
    let size = settled.size_mm;
    let designers = crate::placement_constraints::default_area_factor(pcb);
    let layers = if designers < 2.0 {
        "more than two copper layers"
    } else {
        "two copper layers"
    };
    let (factor, what) = match outline.compact_factor {
        Some(compact) => (
            compact,
            format!(
                "the compact size, tried first; the median of designers' boards on {layers} is {designers}"
            ),
        ),
        None => (
            designers,
            format!("the median of designers' boards on {layers}"),
        ),
    };
    let mut summary = format!(
        "outline {:.1} x {:.1} mm, sized from the parts: {factor} times their {:.0} mm2 with spacing ({what}) gives {:.1} x {:.1} mm",
        size[0], size[1], settled.part_area_mm2, settled.area_size_mm[0], settled.area_size_mm[1],
    );
    if !settled.why.is_empty() {
        summary.push_str(&format!("; raised because {}", settled.why.join("; ")));
    }
    summary.push_str(&format!(
        "; the front is {:.0} % full, the back {:.0} % (parts with spacing over the usable area; placing gets hard above {:.0} %); the room's estimate of the smallest outline is {:.1} x {:.1} mm: nearer to it the parts have less room between them for tracks, below it they find no place; {}; \"outline\": {{\"width\": {}, \"height\": {}}} in constraints.json pins it for later runs, and is where to give another size",
        100.0 * room.utilization[0],
        100.0 * room.utilization[1],
        100.0 * room.target_utilization,
        room.smallest_outline_mm[0],
        room.smallest_outline_mm[1],
        if outline.compact_factor.is_some() {
            "a place check and a layout of this project try this size first at every seed, with every part on the front and then with parts the tool chooses on the back, and go on at the designers' size where parts find no place on it or the layout does not end complete (sized_outline.compact_attempt then says what it left)"
        } else {
            "a place check and a layout of this project get this size at every seed"
        },
        size[0],
        size[1],
    ));
    Some(KiCadSizedOutline {
        size_mm: size,
        area_size_mm: settled.area_size_mm,
        parts_mm2: (settled.part_area_mm2 * 10.0).round() / 10.0,
        area_factor: (size[0] * size[1] / settled.part_area_mm2.max(1.0e-9) * 100.0).round()
            / 100.0,
        utilization: room.utilization,
        compact: outline.compact_factor.is_some(),
        compact_attempt: None,
        raised_for: settled.why.clone(),
        smallest_outline_mm: room.smallest_outline_mm,
        pin: serde_json::json!({"outline": {"width": size[0], "height": size[1]}}),
        summary,
    })
}

pub(super) fn write_report(
    context: &PlaceContext,
    result: &KiCadBoardPlacerResult,
) -> Result<(), String> {
    let report_path = context.output_directory.join("board-placer.json");
    fs::write(
        &report_path,
        serde_json::to_string_pretty(result).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("failed to write {}: {error}", report_path.display()))
}

/// The references that more than one of the board's first `footprints`
/// parts (its footprints) carries.
pub(super) fn repeated_references(references: &[String], footprints: usize) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut repeated = BTreeSet::new();
    for reference in &references[..footprints.min(references.len())] {
        if !seen.insert(reference.as_str()) {
            repeated.insert(reference.clone());
        }
    }
    repeated
}

/// What to change when parts found no legal place (none when all did):
/// the sides fuller than the room's target, the constraints that hold a
/// part without a place, a proven area shortage, or the placement search's
/// observed conflicts; sorted, each once.
pub(super) fn placement_hints(
    placement: &core::Placement,
    room: &crate::placement_room::KiCadRoom,
    unplaced_parts: &[KiCadUnplacedPart],
) -> Vec<String> {
    let mut hints = Vec::new();
    if !placement.unplaced.is_empty() || !placement.illegal.is_empty() {
        for (side, (share, usable)) in ["front", "back"]
            .iter()
            .zip(room.utilization.iter().zip(room.usable_mm2))
        {
            if *share > crate::placement_room::TARGET_UTILIZATION {
                hints.push(room_hint(side, *share, usable));
            }
        }
        // Fixed parts are only illegal where a part that found no place
        // lies on them; the moving parts are the ones to talk about, each
        // with the constraints that hold it (a repeated reference with
        // its uuid).
        let mut module_parts = Vec::new();
        let mut piece_parts = Vec::new();
        for part in unplaced_parts {
            if part
                .local_diagnosis
                .region
                .as_ref()
                .is_some_and(|region| !region.fixed_region_cover.is_empty())
            {
                continue;
            }
            match part
                .local_diagnosis
                .region
                .as_ref()
                .map(|region| region.origin)
            {
                Some(KiCadPlacementRegionOrigin::BreakawayModule) => {
                    module_parts.push(part.label.as_str())
                }
                Some(KiCadPlacementRegionOrigin::BoardPiece) => {
                    piece_parts.push(part.label.as_str())
                }
                _ => {}
            }
            let authored: Vec<_> = part
                .held_by
                .iter()
                .filter(|hold| !hold.starts_with("automatic "))
                .map(String::as_str)
                .collect();
            if !authored.is_empty() && part.local_diagnosis.next_action.is_none() {
                hints.push(format!(
                    "{} is held by {}: loosen it (a larger max_mm or region)",
                    part.label,
                    authored.join(", ")
                ));
            }
        }
        if !module_parts.is_empty() {
            hints.push(format!(
                "Automatic breakaway module regions hold {} without a legal pose. See board-placer.json modules and unplaced_parts. Give a part an explicit region in its intended module to override its assignment. Test placer.keep_in_modules: false in a separate layout if the mechanical design permits placement across the breakaway sections.",
                part_group(&module_parts),
            ));
        }
        if !piece_parts.is_empty() {
            hints.push(format!(
                "Automatic board-piece regions hold {} without a legal pose. Check the assigned pieces in board-placer.json. Use the original placement as --reference or give the part a region inside its intended piece.",
                part_group(&piece_parts),
            ));
        }
        if placement.overfull {
            hints.push(
                "even the tightest bodies exceed the area available under the current side assignments"
                    .into(),
            );
        }
        if hints.is_empty() {
            hints.push(
                "the placement search found no legal pose for these parts. Check their local_diagnosis entries in board-placer.json for the footprints and constraints blocking the tried positions"
                    .into(),
            );
        }
        hints.sort();
        hints.dedup();
    }
    hints
}

fn part_group(parts: &[&str]) -> String {
    let shown = parts.iter().take(8).copied().collect::<Vec<_>>().join(", ");
    let more = if parts.len() > 8 {
        format!(", and {} more", parts.len() - 8)
    } else {
        String::new()
    };
    let noun = if parts.len() == 1 { "part" } else { "parts" };
    format!("{} {noun} ({shown}{more})", parts.len())
}

/// The placement hint for a side fuller than the room's target
/// (`placement_room::TARGET_UTILIZATION`), in the room's terms: `share`
/// is `room.utilization` of the side, `usable` its `room.usable_mm2`.
pub fn room_hint(side: &str, share: f64, usable: f64) -> String {
    if usable <= 0.0 {
        return format!(
            "the {side} side has no usable area left (room.usable_mm2 0: the edge band, the cutouts and the fixed parts' bodies cover the outline)"
        );
    }
    format!(
        "the {side} side is {:.0} % full (room.utilization {share:.3}: the movable parts' bodies with spacing over its {usable:.0} mm2 usable, the outline less its edge band, its cutouts and the fixed parts)",
        share * 100.0
    )
}

/// The movable parts without a legal place, each once (unplaced first),
/// with their uuids and the constraints that hold them.
pub(super) fn unplaced_parts(
    problem: &core::Problem,
    references: &[String],
    uuids: &[Option<String>],
    repeated: &BTreeSet<String>,
    placement: &core::Placement,
    module_regions: &BTreeSet<usize>,
) -> Vec<KiCadUnplacedPart> {
    let constraints = &problem.constraints;
    let mut seen = BTreeSet::new();
    let mut parts = Vec::new();
    if placement.unplaced.is_empty() && placement.illegal.is_empty() {
        return parts;
    }
    // The pair bound considers both the original body and its tight
    // alternative. The retained poses use the geometry at their level.
    let pair = core::legal::region_pair_conflict(problem);
    let mut relaxed = problem.clone();
    placement.relaxation.apply(&mut relaxed);
    for (index, status) in placement
        .unplaced
        .iter()
        .map(|index| (*index, "unplaced"))
        .chain(placement.illegal.iter().map(|index| (*index, "illegal")))
    {
        // Fixed parts and the board's marks are illegal only where a part
        // that found no place lies on them.
        if problem.components[index].fixed || index >= uuids.len() || !seen.insert(index) {
            continue;
        }
        let mut held_by = Vec::new();
        let region_origin = if module_regions.contains(&index) {
            KiCadPlacementRegionOrigin::BreakawayModule
        } else if constraints.automatic_regions.contains(&index) {
            KiCadPlacementRegionOrigin::BoardPiece
        } else {
            KiCadPlacementRegionOrigin::Authored
        };
        let region_label = match region_origin {
            KiCadPlacementRegionOrigin::Authored => "region",
            KiCadPlacementRegionOrigin::BreakawayModule => "automatic breakaway module region",
            KiCadPlacementRegionOrigin::BoardPiece => "automatic board-piece region",
        };
        for (part, edge, max) in &constraints.edges {
            if *part == index {
                held_by.push(format!("edge {} within {max:.2} mm", edge.name()));
            }
        }
        for (part, region) in &constraints.regions {
            if *part == index {
                held_by.push(format!(
                    "{region_label} x {:.2}..{:.2}, y {:.2}..{:.2}",
                    region[0], region[2], region[1], region[3]
                ));
            }
        }
        for (part, edge, _) in &constraints.overhangs {
            if *part == index {
                held_by.push(format!("overhang {}", edge.name()));
            }
        }
        let pose = placement.poses[index];
        let reference = &references[index];
        let label = part_label(reference, uuids[index].as_deref(), repeated);
        let mut local_diagnosis = diagnosis(
            &relaxed,
            &placement.poses,
            index,
            references,
            uuids,
            repeated,
            pair.as_ref(),
        );
        if let Some(region) = &mut local_diagnosis.region {
            region.origin = region_origin;
        }
        let reason = (status == "illegal").then(|| {
            local_diagnosis.conflicts.first().map_or_else(
                || "the outline or a hard constraint".into(),
                |hit| format!("{} with {}", hit.kind, hit.other),
            )
        });
        parts.push(KiCadUnplacedPart {
            reference: reference.clone(),
            label,
            uuid: uuids[index].clone(),
            status,
            at: [pose.position[0], pose.position[1], pose.angle],
            held_by,
            reason,
            local_diagnosis,
        });
    }
    parts
}

/// The parts the placer placed: the free ones and a row's other parts,
/// which move with its first (fixed in the problem only because their
/// leader carries them; trial 5's right_io counted its six row followers
/// as "kept where they are", 17 where 11 were fixed).
pub(crate) fn placed_count(problem: &core::Problem) -> usize {
    let free = problem
        .components
        .iter()
        .filter(|component| !component.fixed)
        .count();
    let carried = problem
        .constraints
        .followers
        .iter()
        .filter(|follower| {
            problem
                .components
                .get(follower.leader)
                .is_some_and(|leader| !leader.fixed)
        })
        .count();
    free + carried
}
