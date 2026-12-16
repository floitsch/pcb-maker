// Copyright (C) 2026 Toit contributors.

//! Which parts the problem holds where the input put them, the user's
//! constraints (with the pair rows), the slots a part carries, the board
//! marks a part owns, and the warnings about fixed parts.

use super::*;
use crate::placement_constraints::{HeldOverlapGeometry, held_body_overlap, overlap_warning};
use pcb_placer as core;

fn fixed_by_config(config: &KiCadBoardPlacerConfig, reference: &str) -> bool {
    config.fixed.iter().any(|fixed| fixed == reference)
        || config
            .fixed_patterns
            .iter()
            .any(|pattern| glob_matches(pattern, reference))
        || kept_pose(config, reference)
}

/// Whether a layout continuing a previous board keeps `reference` where
/// it is (`kept_poses`): held, but by the previous run, not the request.
fn kept_pose(config: &KiCadBoardPlacerConfig, reference: &str) -> bool {
    config.kept_poses.iter().any(|kept| kept == reference)
}

/// Fixes the footprints the rules hold: those `fixed` names or a
/// `fixed_patterns` glob matches, and (unless `free` names them) the
/// locked ones, those without pins, and those on or beyond the edge, in a
/// keepout of the board (`keepouts`) or, for a connector, near the edge.
pub(super) fn fix_default_parts(
    context: &LowerContext,
    builder: &mut ProblemBuilder,
    keepouts: &[pcb_router::geometry::Aabb],
) {
    let config = context.config;
    let problem = &mut builder.problem;
    for index in 0..builder.footprints.count() {
        let reference = &builder.references[index];
        let component = &problem.components[index];
        let pose = problem.poses[index];
        let (center, half) = (component.center(pose), component.half_extent(pose.angle));
        let reach = config.tuning.edge_keep_mm;
        let in_keepout = keepouts.iter().any(|keepout| {
            center[0] + half[0] + reach > keepout.minimum[0]
                && center[0] - half[0] - reach < keepout.maximum[0]
                && center[1] + half[1] + reach > keepout.minimum[1]
                && center[1] - half[1] - reach < keepout.maximum[1]
        });
        let on_edge = !core::legal::body_inside_outline(problem, index, problem.poses[index])
            || in_keepout
            || (builder.footprints.connector[index]
                && core::legal::body_near_outline(
                    problem,
                    index,
                    problem.poses[index],
                    config.tuning.edge_keep_mm,
                ));
        let default_fixed =
            builder.locked[index] || problem.components[index].pins.is_empty() || on_edge;
        problem.components[index].fixed = fixed_by_config(config, reference)
            || (default_fixed && !config.free.contains(reference));
    }
}

/// Applies the user's constraints and the pair rows (`pair_rows`, added to
/// the user's rows); returns the pair rows and the constraints' warnings.
pub(super) fn apply_user_constraints(
    context: &LowerContext,
    builder: &mut ProblemBuilder,
) -> Result<(Vec<PairRow>, Vec<String>), String> {
    let config = context.config;
    let user_constraints = context.user_constraints;
    if let Some(constraints) = user_constraints {
        crate::placement_constraints::validate_near_pads(context.pcb, constraints)?;
    }
    let footprint_count = builder.footprints.count();
    let footprints = &builder.footprints;
    let configured_fixed: Vec<_> = builder.references[..footprint_count]
        .iter()
        .enumerate()
        .filter_map(|(index, reference)| fixed_by_config(config, reference).then_some(index))
        .collect();
    // A cold netlist can have every part parked just off the outline.
    // Check pair-row eligibility after the user's mobility rules release it.
    let warnings = match &config.constraints {
        Some(KiCadConstraintsSource::Inline(constraints)) => apply_constraints(
            &mut builder.problem,
            &builder.references,
            &footprints.pad_offsets,
            &footprints.pad_boxes,
            &footprints.keepout_boxes,
            &footprints.mouths,
            &builder.locked,
            &footprints.uuids,
            constraints,
            config.constraint_weight,
            &configured_fixed,
        )?,
        None => Vec::new(),
        Some(KiCadConstraintsSource::File(path)) => {
            return Err(format!(
                "constraints file {} was not resolved",
                path.display()
            ));
        }
    };
    // A differential pair's two series parts as a row of two
    // (`pair_rows`): only acts on otherwise free footprints.
    let pair_rows = if let Some(rows) = &config.placed_pair_rows {
        rows.clone()
    } else if config.pair_rows_on() || config.pair_rows_recognised {
        // Unset, the rows are the recognised pairs' (the pairs the router
        // couples by default), by their nets' names without the sheet's
        // slash.
        let recognised: Option<Vec<[String; 2]>> = (!config.pair_rows_on()).then(|| {
            pcb_kicad_route::pair_recognition::recognised_pairs(context.pcb)
                .into_iter()
                .map(|pair| [pair.positive, pair.negative])
                .collect()
        });
        let explicitly_held = builder.references[..footprint_count]
            .iter()
            .zip(&builder.locked)
            .enumerate()
            .map(|(index, (reference, locked))| {
                *locked
                    || configured_fixed.binary_search(&index).is_ok()
                    || user_constraints.is_some_and(|constraints| {
                        constraints
                            .module_nonoverlap
                            .iter()
                            .any(|group| group.parts.contains(reference))
                    })
            })
            .collect::<Vec<_>>();
        implicit_pair_rows(
            &builder.problem,
            &builder.references[..footprint_count],
            (&footprints.library_names, &footprints.pad_nets),
            &explicitly_held,
            user_constraints,
            &config.pair_geometry,
            config.router_rules.as_deref(),
            recognised.as_deref(),
        )
    } else {
        Vec::new()
    };
    if !pair_rows.is_empty() {
        builder.problem.constraints.relation_weight = config.constraint_weight;
        crate::placement_constraints::apply_inferred_pair_rows(
            &mut builder.problem,
            &builder.references,
            &footprints.pad_boxes,
            &pair_rows
                .iter()
                .map(|pair| pair.row.clone())
                .collect::<Vec<_>>(),
            user_constraints,
        )?;
    }
    if let Some(constraints) = user_constraints {
        crate::placement_constraints::apply_module_envelopes(
            context.pcb,
            &mut builder.problem,
            &builder.references[..footprint_count],
            &constraints.module_nonoverlap,
        )?;
    }
    Ok((pair_rows, warnings))
}

/// A footprint's own slots (`Component::slots`) move with it: a movable
/// part's slot at its input pose is no hole of the board, and the part
/// carries it (its cutout among `owned_cutouts` occupies neither side). A
/// fixed part's at its input pose stays the cutout it was, and the part
/// carries none.
pub(super) fn carry_slots(builder: &mut ProblemBuilder, owned_cutouts: &[(usize, usize)]) {
    // (As before: bodies may reach over a held part's slot, copper keeps
    // the edge margin from it.)
    let footprint_count = builder.footprints.count();
    let source_at = &builder.source_at;
    let problem = &mut builder.problem;
    let leader_of = |problem: &core::Problem, part: usize| {
        problem
            .constraints
            .followers
            .iter()
            .find(|follower| follower.part == part)
            .map_or(part, |follower| follower.leader)
    };
    // A fixed part a `place` entry put elsewhere carries its slots too.
    let carried = |problem: &core::Problem, part: usize| {
        let leader = leader_of(problem, part);
        let pose = problem.poses[leader];
        let at = source_at[leader];
        !problem.components[leader].fixed
            || (pose.position[0] - at[0]).abs() > 1.0e-6
            || (pose.position[1] - at[1]).abs() > 1.0e-6
            || (pose.angle - at[2]).abs() > 1.0e-6
    };
    for &(cutout, owner) in owned_cutouts {
        if owner < footprint_count && carried(problem, owner) {
            problem.components[cutout].side = core::Side::Neither;
        }
    }
    for index in 0..footprint_count {
        if !carried(problem, index) {
            problem.components[index].slots.clear();
        }
    }
}

/// The warnings for fixed parts with pins whose bodies overlap on a side
/// (neither hollow).
pub(super) fn fixed_overlap_warnings(
    context: &LowerContext,
    builder: &ProblemBuilder,
) -> Vec<String> {
    // Fixed parts on top of each other place and route without a word,
    // and the board comes back with opens: say so (fence issue E). Checked
    // after the constraints, which fix and free parts (move_all frees a
    // stack fresh from a netlist that the default rules had fixed).
    let problem = &builder.problem;
    let references = &builder.references;
    let footprints: Vec<_> = context.footprints().collect();
    let mut geometry = BTreeMap::new();
    let mut warnings = Vec::new();
    // (Not the parts a previous run placed, `kept_poses`: they lie as that
    // run's legality left them, which is not the request's to review.)
    let fixed: Vec<usize> = (0..builder.footprints.count())
        .filter(|index| {
            problem.components[*index].fixed
                && !problem.components[*index].pins.is_empty()
                && !kept_pose(context.config, &references[*index])
        })
        .collect();
    for (a, first) in fixed.iter().enumerate() {
        for second in &fixed[a + 1..] {
            let (ca, cb) = (&problem.components[*first], &problem.components[*second]);
            // A hollow part's body admits other parts (`hollow`:
            // framework_mobo_lefthalf's J1 around M1's pads); the
            // input check judges their pads (`held_parts_overlapping`).
            if !ca.side.collides(cb.side) || !ca.hollow.is_empty() || !cb.hollow.is_empty() {
                continue;
            }
            let (pa, pb) = (problem.poses[*first], problem.poses[*second]);
            let (center_a, half_a) = (ca.center(pa), ca.half_extent(pa.angle));
            let (center_b, half_b) = (cb.center(pb), cb.half_extent(pb.angle));
            let overlap = (0..2).all(|axis| {
                (center_a[axis] - center_b[axis]).abs() < half_a[axis] + half_b[axis] - 0.05
            });
            if overlap {
                for (index, pose) in [(*first, pa), (*second, pb)] {
                    geometry
                        .entry(index)
                        .or_insert_with(|| HeldOverlapGeometry::at_pose(footprints[index], pose));
                }
                if let Some(reason) =
                    held_body_overlap(geometry[first].as_ref(), geometry[second].as_ref())
                {
                    warnings.push(overlap_warning(
                        &references[*first],
                        &references[*second],
                        reason,
                    ));
                }
            }
        }
    }
    warnings
}

/// How far apart two poses of a held part count as the same pose.
const SAME_POSE: f64 = 1.0e-6;

/// The step of the search for how far a held part can move, mm.
const TRAVEL_STEP_MM: f64 = 0.05;

/// Refuses a short the constraints ask for: a held part that a `place`
/// entry puts elsewhere than the input has it, with a pad on a pad of
/// another held part, the two on different nets (`shorting_pads`). Both
/// parts are held, so no placement can undo it, and the board cannot be
/// built: an input error (exit 2), as every constraint no placement can
/// keep. Says which parts and pads, and, where the part keeps its angle,
/// how far it can go from its input position towards the place asked
/// before the first pads touch (in steps of `TRAVEL_STEP_MM`).
///
/// Held parts that short at the poses the input itself gives them stay a
/// warning (`fixed_overlap_warnings`, the verdict's "review held
/// placement"): designers stack alternative footprints on purpose
/// (0xcb-static's MX40 and MX40_1, ErgoSNM's two TRRS jacks), and what the
/// input has is the input's. Only what the request adds is refused.
pub(super) fn refuse_requested_shorts(
    context: &LowerContext,
    builder: &ProblemBuilder,
) -> Result<(), String> {
    use crate::placement_constraints::{pads_at, shorting_pads};
    let problem = &builder.problem;
    let references = &builder.references;
    let footprints: Vec<_> = context.footprints().collect();
    let held: Vec<usize> = (0..builder.footprints.count())
        .filter(|index| {
            problem.components[*index].fixed
                && !problem.components[*index].pins.is_empty()
                && !kept_pose(context.config, &references[*index])
        })
        .collect();
    let moved = |index: usize| {
        let (pose, at) = (problem.poses[index], builder.source_at[index]);
        (pose.position[0] - at[0]).abs() > SAME_POSE
            || (pose.position[1] - at[1]).abs() > SAME_POSE
            || (pose.angle - at[2]).abs() > SAME_POSE
    };
    if !held.iter().any(|index| moved(*index)) {
        return Ok(());
    }
    let mut pads = BTreeMap::new();
    for &index in &held {
        // A footprint whose pads cannot be read proves no short.
        if let Ok(read) = pads_at(footprints[index], problem.poses[index]) {
            pads.insert(index, read);
        }
    }
    let mut refusals = Vec::new();
    for &part in held.iter().filter(|index| moved(**index)) {
        let Some(own) = pads.get(&part) else { continue };
        for &other in &held {
            // Two moved parts: once, from the first.
            if other == part || (moved(other) && other < part) {
                continue;
            }
            let Some(theirs) = pads.get(&other) else {
                continue;
            };
            let shorts = shorting_pads(own, theirs);
            let Some([pad, net, other_pad, other_net]) = shorts.first() else {
                continue;
            };
            let pose = problem.poses[part];
            let at = builder.source_at[part];
            let asked = (pose.position[0] - at[0]).hypot(pose.position[1] - at[1]);
            let travel = free_travel(footprints[part], at, pose, &held, part, &pads);
            refusals.push(format!(
                "`place` puts {part_name} at ({x:.3}, {y:.3}), {asked:.2} mm from where the board has it, and there its pads lie on pads of {other_name} on other nets ({count} pad pair(s), {part_name}.{pad} on {net} over {other_name}.{other_pad} on {other_net}); both parts are held, so the board would short{travel}",
                part_name = references[part],
                other_name = references[other],
                x = pose.position[0],
                y = pose.position[1],
                count = shorts.len(),
                travel = match travel {
                    Some(free) => format!(
                        ": towards that place {part_name} can move {free:.2} mm before pads of two nets touch (less the copper clearance)",
                        part_name = references[part],
                    ),
                    None => String::new(),
                },
            ));
        }
    }
    if refusals.is_empty() {
        return Ok(());
    }
    Err(format!(
        "constraints: {}. Move the part less, or move or release the other part (take it out of `fixed`, or give it a `place` of its own).",
        refusals.join("; ")
    ))
}

/// How far (mm) the held part `part` can go from its input pose `at`
/// straight towards `pose` before one of its pads shorts with a pad of
/// another held part: the last multiple of `TRAVEL_STEP_MM` without a
/// short. `None` where the part turns on the way, does not move, or
/// already shorts where the input has it.
fn free_travel(
    footprint: &Expr,
    at: [f64; 3],
    pose: core::Pose,
    held: &[usize],
    part: usize,
    pads: &BTreeMap<usize, Vec<(String, crate::footprint_bodies::PadBox)>>,
) -> Option<f64> {
    use crate::placement_constraints::{pads_at, shorting_pads};
    let delta = [pose.position[0] - at[0], pose.position[1] - at[1]];
    let asked = delta[0].hypot(delta[1]);
    if (pose.angle - at[2]).abs() > SAME_POSE || asked <= SAME_POSE {
        return None;
    }
    let shorts_at = |distance: f64| -> Option<bool> {
        let own = pads_at(
            footprint,
            core::Pose {
                position: [
                    at[0] + delta[0] * distance / asked,
                    at[1] + delta[1] * distance / asked,
                ],
                angle: at[2],
            },
        )
        .ok()?;
        Some(held.iter().any(|other| {
            *other != part
                && pads
                    .get(other)
                    .is_some_and(|theirs| !shorting_pads(&own, theirs).is_empty())
        }))
    };
    if shorts_at(0.0)? {
        return None;
    }
    let steps = (asked / TRAVEL_STEP_MM).ceil() as usize;
    for step in 1..=steps {
        if shorts_at((step as f64 * TRAVEL_STEP_MM).min(asked))? {
            return Some((step - 1) as f64 * TRAVEL_STEP_MM);
        }
    }
    None
}

/// Gives the board marks on movable parts to those parts (`attach_marks`,
/// or the config's `attached_marks`): such a mark occupies neither side
/// and neither yields nor keeps a halo free. Returns the attachments
/// (place in `marks`, part) and their report lines.
pub(super) fn attach_marks_to_parts(
    context: &LowerContext,
    builder: &mut ProblemBuilder,
    marks: &[(usize, BoardMark)],
) -> (Vec<(usize, usize)>, Vec<String>) {
    // A mark on a movable part at its input position belongs to that part
    // (a connector's pin names inside its courtyard): no obstacle. Taken
    // from the input once (`attached_marks` in the config carries it to
    // the lowerings of the placed board).
    let problem = &mut builder.problem;
    let attached = match &context.config.attached_marks {
        Some(attached) => attached.clone(),
        None => attach_marks(problem, builder.footprints.count(), marks),
    };
    let mut attached_report = Vec::new();
    for &(place, part) in &attached {
        let Some((index, mark)) = marks.get(place) else {
            continue;
        };
        problem.components[*index].side = core::Side::Neither;
        problem.constraints.yielding.retain(|other| other != index);
        problem.constraints.halo_free.retain(|other| other != index);
        attached_report.push(format!("{}: {}", mark.key(), builder.references[part]));
    }
    (attached, attached_report)
}

/// The warnings for fixed parts whose bodies lie on board marks of their
/// side, one per part.
pub(super) fn fixed_on_marks_warnings(
    context: &LowerContext,
    builder: &ProblemBuilder,
    marks: &[(usize, BoardMark)],
) -> Vec<String> {
    // A fixed part on a mark of the input (a header's pin names inside its
    // courtyard, a test pad under its name): both stay as the input put
    // them; said, not refused.
    // One warning per fixed part, however many marks it lies on (the
    // OpenESC panel's two frames lay on 20 texts and graphics: twenty
    // lines ahead of the one that mattered).
    let problem = &builder.problem;
    let references = &builder.references;
    let mut on_marks: Vec<(usize, Vec<String>)> = Vec::new();
    for &(index, ref mark) in marks {
        let mark_side = problem.components[index].side;
        for (part, _) in references
            .iter()
            .enumerate()
            .take(builder.footprints.count())
        {
            let component = &problem.components[part];
            if !component.fixed
                || !component.side.collides(mark_side)
                || kept_pose(context.config, &references[part])
            {
                continue;
            }
            let pose = problem.poses[part];
            let (center, half) = (component.center(pose), component.half_extent(pose.angle));
            let body = [
                center[0] - half[0],
                center[1] - half[1],
                center[0] + half[0],
                center[1] + half[1],
            ];
            if mark
                .boxes
                .iter()
                .any(|b| b[0] < body[2] && body[0] < b[2] && b[1] < body[3] && body[1] < b[3])
            {
                let what = format!(
                    "{} ({} at {:.2}, {:.2})",
                    mark.what, mark.layer, mark.at[0], mark.at[1]
                );
                match on_marks.iter_mut().find(|(other, _)| *other == part) {
                    Some((_, marks)) => marks.push(what),
                    None => on_marks.push((part, vec![what])),
                }
            }
        }
    }
    on_marks
        .into_iter()
        .map(|(part, marks)| fixed_on_marks_warning(&references[part], &marks))
        .collect()
}

/// The warning for a fixed part on marks of the input (`marks`: each
/// "text \"+\" (F.SilkS at 62.13, 66.20)"), the first three named.
pub fn fixed_on_marks_warning(reference: &str, marks: &[String]) -> String {
    let shown = 3;
    match marks {
        [mark] => format!(
            "fixed part {reference} lies on the board's {mark}: both stay where the input put them"
        ),
        _ => format!(
            "fixed part {reference} lies on {} of the board's texts and silkscreen graphics ({}{}): all stay where the input put them",
            marks.len(),
            marks[..marks.len().min(shown)].join("; "),
            if marks.len() > shown {
                format!("; {} more", marks.len() - shown)
            } else {
                String::new()
            }
        ),
    }
}
