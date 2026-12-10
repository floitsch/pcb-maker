// Copyright (C) 2026 Florian Loitsch.

//! The outline that holds the parts, found by placing: where a placement
//! on an outline of a given size (the input's Edge.Cuts, or a width and
//! height of the constraints) leaves parts without a place, the board is
//! placed again on larger rectangles until one holds every part
//! (`place_kicad_board_fitting`). The size reported is one a placement
//! reached, with the entry that gives that very placement, so the agent
//! does not walk there a step a round on the room's estimate. Before
//! that, a part on `"edge": "any"` without a place is tried at the other
//! edges of the outline as it is (`other_edges`).
//!
//! The rectangles keep the outline's aspect, except where held parts lie
//! at the two opposite edges of one dimension and not of the other: growing that
//! dimension would leave one of them inside the board, so the other one
//! alone grows, by the same areas.

use super::*;
use crate::placement_room::KiCadFittedOutline;

/// The growth of the outline's area from one trial to the next.
const AREA_STEP: f64 = 1.25;
/// The most placements the search runs.
const MOST_TRIALS: usize = 6;
/// A trial this empty (the fuller side's utilization) that still leaves
/// parts without a place ends the search: area is not what they lack.
const EMPTY_UTILIZATION: f64 = 0.35;
/// A held part's body this near an edge of the outline is at that edge.
const AT_EDGE_MM: f64 = 1.0;

fn round_up(value: f64) -> f64 {
    (value * 2.0 - 1.0e-9).ceil() / 2.0
}

/// The dimension that alone grows (0 the width, 1 the height), if one
/// does. A dimension is pinned where held parts lie at each of its two
/// edges and not at the opposite one (`only_at`: left, top, right, bottom;
/// a part that spans the board is at both and stays at the edge kept):
/// whichever edge moves, it moves away from a held part. Where one
/// dimension is pinned and the other is not, the other one grows, to the
/// areas the aspect's sizes have; else the outline keeps its aspect.
fn growing_dimension(only_at: [bool; 4]) -> Option<usize> {
    let pinned = [only_at[0] && only_at[2], only_at[1] && only_at[3]];
    match pinned {
        [true, false] => Some(1),
        [false, true] => Some(0),
        _ => None,
    }
}

/// The parts without a place (a part both unplaced and illegal is one).
fn missed(result: &KiCadBoardPlacerResult) -> usize {
    without_place(result).len()
}

fn broken(result: &KiCadBoardPlacerResult) -> usize {
    result
        .constraints
        .iter()
        .filter(|status| !status.requirement_satisfied())
        .count()
}

/// The parts without a place, each once.
fn without_place(result: &KiCadBoardPlacerResult) -> BTreeSet<&str> {
    result
        .unplaced
        .iter()
        .chain(&result.illegal)
        .map(String::as_str)
        .collect()
}

/// Like `place_kicad_board_with_rear_retry`, and where parts found no
/// place on an outline of a given size, the search for the rectangle that
/// holds them (`room.fitted_outline`, and `room.suggested_outline_mm` its
/// size): the place check's and the layout's placement. The placement
/// written is the one on the outline given.
pub fn place_kicad_board_fitting(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    config: &KiCadBoardPlacerConfig,
    layout_work_available: Option<f64>,
) -> Result<KiCadBoardPlacerResult, String> {
    let mut result = place_kicad_board_with_rear_retry(
        source_directory,
        board_id,
        output_directory,
        config,
        layout_work_available,
    )?;
    if missed(&result) == 0 {
        return Ok(result);
    }
    // First with a part on `"edge": "any"` at another edge, on the
    // outline as it is (`other_edges`).
    if let Some(placed) = super::other_edges::place_on_other_edges(
        source_directory,
        board_id,
        output_directory,
        config,
        layout_work_available,
        &result,
    ) {
        return Ok(placed);
    }
    if let Some(fitted) = fit(
        source_directory,
        board_id,
        output_directory,
        config,
        layout_work_available,
        &result,
    ) {
        result.room.suggested_outline_mm = fitted.placed.then_some(fitted.size_mm);
        result.room.fitted_outline = Some(fitted);
        let report_path = output_directory.join("board-placer.json");
        fs::write(
            &report_path,
            serde_json::to_string_pretty(&result).map_err(|error| error.to_string())?,
        )
        .map_err(|error| format!("failed to write {}: {error}", report_path.display()))?;
    }
    Ok(result)
}

/// The search. `None` where the outline is not one size to grow: in
/// pieces, a panel, sized by the layout's own trials (`shrink`), or a
/// layout continuing a board. An outline the tool sized grows from the
/// size it settled.
fn fit(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    config: &KiCadBoardPlacerConfig,
    layout_work_available: Option<f64>,
    failed: &KiCadBoardPlacerResult,
) -> Option<KiCadFittedOutline> {
    if failed.sub_boards.is_some() || failed.panel_copies.is_some() || !config.kept_poses.is_empty()
    {
        return None;
    }
    let mut resolved = resolve_constraints(config, source_directory).ok()?;
    // Without constraints the entry is the first: a file with it alone.
    if resolved.constraints.is_none() {
        resolved.constraints = Some(KiCadConstraintsSource::Inline(
            crate::placement_constraints::KiCadPlacementConstraints {
                version: 1,
                ..Default::default()
            },
        ));
    }
    let Some(KiCadConstraintsSource::Inline(constraints)) = &resolved.constraints else {
        return None;
    };
    if constraints
        .outline
        .as_ref()
        .is_some_and(|outline| outline.shrink || !outline.pieces.is_empty())
    {
        return None;
    }
    let prepared = prepare_board(source_directory, board_id, config, None).ok()?;
    let problem = &prepared.lowered.problem;
    let bounds = problem.bounds();
    let supplied = [bounds[2] - bounds[0], bounds[3] - bounds[1]];
    if !(supplied[0] > 0.0 && supplied[1] > 0.0) {
        return None;
    }
    let shaped =
        (crate::placement_room::polygon_area(&problem.outline) - supplied[0] * supplied[1]).abs()
            > 1.0e-3 * supplied[0] * supplied[1]
            || !problem.constraints.solid_cutouts.is_empty();

    // The held parts and the edges they lie at: the edge with held parts
    // stays where the other has none, else the left and the top one.
    let footprints = failed.footprints.len().min(problem.components.len());
    let mut at_edge: [Vec<&str>; 4] = Default::default();
    let mut held: BTreeSet<&str> = BTreeSet::new();
    for index in 0..footprints {
        let component = &problem.components[index];
        if !component.fixed || component.copper_only || component.pads.is_empty() {
            continue;
        }
        let name = prepared.lowered.references[index].as_str();
        held.insert(name);
        let (center, half) = core::groups::body_box(problem, index, problem.poses[index]);
        let sides = [
            center[0] - half[0] <= bounds[0] + AT_EDGE_MM,
            center[1] - half[1] <= bounds[1] + AT_EDGE_MM,
            center[0] + half[0] >= bounds[2] - AT_EDGE_MM,
            center[1] + half[1] >= bounds[3] - AT_EDGE_MM,
        ];
        for (side, at) in sides.iter().enumerate() {
            if *at {
                at_edge[side].push(name);
            }
        }
    }
    // Per axis: whether the far edge (right, bottom) stays.
    let far = [
        at_edge[0].is_empty() && !at_edge[2].is_empty(),
        at_edge[1].is_empty() && !at_edge[3].is_empty(),
    ];
    let kept_edges = [
        if far[0] { "right" } else { "left" }.to_string(),
        if far[1] { "bottom" } else { "top" }.to_string(),
    ];
    let corner = |size: [f64; 2]| {
        [0, 1].map(|axis| {
            let at = if far[axis] {
                bounds[axis + 2] - size[axis]
            } else {
                bounds[axis]
            };
            (at * 1.0e6).round() / 1.0e6
        })
    };
    let smallest = failed.room.smallest_outline_mm;
    let free = growing_dimension([0, 1, 2, 3].map(|side: usize| {
        at_edge[side]
            .iter()
            .any(|part| !at_edge[(side + 2) % 4].contains(part))
    }));
    let along = |size: [f64; 2]| match free {
        Some(axis) => {
            // The pinned side as it is, to KiCad's resolution.
            let mut grown = supplied.map(|side| (side * 1.0e6).round() / 1.0e6);
            grown[axis] = round_up((size[0] * size[1] / supplied[1 - axis]).max(supplied[axis]));
            grown
        }
        None => size,
    };
    let entry = |size: [f64; 2]| {
        let corner = corner(size);
        serde_json::json!({"outline": {
            "width": size[0], "height": size[1], "x": corner[0], "y": corner[1],
        }})
    };

    // No size gives a held part a place: it stays where it is held.
    let only_held = |result: &KiCadBoardPlacerResult| {
        without_place(result).iter().all(|part| held.contains(part))
    };
    let mut fitted = KiCadFittedOutline {
        size_mm: supplied.map(round_up),
        corner_mm: corner(supplied.map(round_up)),
        kept_edges,
        grown_along: free.map(|axis| ["width", "height"][axis].to_string()),
        ..Default::default()
    };
    if only_held(failed) {
        fitted.summary = format!(
            "no larger outline was tried: the parts without a place ({}) are held where the input or the constraints put them, and a larger board moves none of them",
            without_place(failed)
                .into_iter()
                .collect::<Vec<_>>()
                .join(", ")
        );
        return Some(fitted);
    }

    // The sizes: first the room's estimate of the smallest outline (the
    // size the advice named before it was found by placing: it holds the
    // parts on most boards, and nothing smaller does), then the outline's
    // area a quarter larger each time at its aspect, beyond the estimate,
    // up to the size the tool gives an outline it sizes from the parts at
    // this aspect (`settle_outline`).
    let mut sized = resolved.clone();
    let ceiling = match &mut sized.constraints {
        Some(KiCadConstraintsSource::Inline(constraints)) => {
            constraints.outline = serde_json::from_value(
                serde_json::json!({"aspect": (supplied[0] / supplied[1]).clamp(0.05, 20.0)}),
            )
            .ok();
            prepare_board(source_directory, board_id, &sized, None)
                .ok()
                .and_then(|prepared| prepared.outline_size)
                .map(|size| [size[0].max(supplied[0]), size[1].max(supplied[1])].map(round_up))
                .map(along)
        }
        _ => None,
    };
    let estimate = along([
        round_up(supplied[0].max(smallest[0])),
        round_up(supplied[1].max(smallest[1])),
    ]);
    let below_ceiling =
        |size: [f64; 2]| ceiling.is_none_or(|ceiling| size[0] * size[1] < ceiling[0] * ceiling[1]);
    let mut sizes: Vec<[f64; 2]> = Vec::new();
    if (estimate[0] > supplied[0] + 0.25 || estimate[1] > supplied[1] + 0.25)
        && below_ceiling(estimate)
    {
        sizes.push(estimate);
    }
    let step_size =
        |step: i32| along(supplied.map(|side| round_up(side * AREA_STEP.sqrt().powi(step))));
    for step in 1..=12 {
        let size = step_size(step);
        if !below_ceiling(size) {
            break;
        }
        // Beyond the estimate, by a twentieth of its area at least.
        if size[0] + 1.0e-6 < estimate[0]
            || size[1] + 1.0e-6 < estimate[1]
            || size[0] * size[1] < 1.05 * estimate[0] * estimate[1]
        {
            continue;
        }
        sizes.push(size);
    }
    match ceiling {
        Some(ceiling) if ceiling[0] > supplied[0] + 0.25 || ceiling[1] > supplied[1] + 0.25 => {
            sizes.truncate(MOST_TRIALS - 1);
            sizes.push(ceiling);
        }
        // The outline is already the size the tool would give: three steps.
        _ => {
            sizes = (1..=3).map(step_size).collect();
        }
    }

    let trial_directory = output_directory.join(".fit-outline");
    let mut why_stopped: Option<String> = None;
    for size in sizes {
        let mut trial = resolved.clone();
        if let Some(KiCadConstraintsSource::Inline(constraints)) = &mut trial.constraints {
            constraints.outline = serde_json::from_value(entry(size)["outline"].clone()).ok();
        }
        let _ = fs::remove_dir_all(&trial_directory);
        let placed = place_kicad_board_with_rear_retry(
            source_directory,
            board_id,
            &trial_directory,
            &trial,
            layout_work_available,
        );
        let (left, only_held_left, fullest) = match &placed {
            Ok(result) => {
                fitted.work_seconds += result.work_seconds;
                (
                    missed(result) + broken(result).saturating_sub(broken(failed)),
                    missed(result) > 0 && only_held(result),
                    result.room.utilization[0].max(result.room.utilization[1]),
                )
            }
            Err(_) => (usize::MAX, false, 1.0),
        };
        eprintln!(
            "placer: outline {:.1} x {:.1} mm tried: {}",
            size[0],
            size[1],
            match left {
                0 => "every part placed".to_string(),
                usize::MAX => "refused".to_string(),
                left => format!("{left} parts without a place or constraints broken"),
            }
        );
        fitted
            .tried
            .push(crate::placement_room::KiCadOutlineFitTrial {
                size_mm: size,
                unplaced: (left != usize::MAX).then_some(left),
            });
        if left == 0 {
            fitted.placed = true;
            fitted.size_mm = size;
            fitted.corner_mm = corner(size);
            fitted.entry = Some(entry(size));
            break;
        }
        if only_held_left {
            why_stopped = Some(
                "the parts left without a place there are held where the input or the constraints put them, and a larger board moves none of them".into(),
            );
            break;
        }
        if fullest < EMPTY_UTILIZATION {
            why_stopped = Some(format!(
                "the board is {:.0} % full there and parts still have no place, so the board's size is not what they lack: see the parts' own diagnoses (board-placer.json unplaced_parts)",
                100.0 * fullest
            ));
            break;
        }
    }
    let _ = fs::remove_dir_all(&trial_directory);

    let tried = fitted
        .tried
        .iter()
        .map(|trial| {
            format!(
                "{:.1} x {:.1}: {}",
                trial.size_mm[0],
                trial.size_mm[1],
                match trial.unplaced {
                    Some(0) => "every part placed".to_string(),
                    Some(left) => format!("{left} without a place"),
                    None => "refused".to_string(),
                }
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    if fitted.placed {
        // Held parts at an edge that moved away with the growth.
        let grew = [
            fitted.size_mm[0] > supplied[0] + 0.25,
            fitted.size_mm[1] > supplied[1] + 0.25,
        ];
        for axis in 0..2 {
            if grew[axis] {
                let (moved, kept) = if far[axis] {
                    (axis, axis + 2)
                } else {
                    (axis + 2, axis)
                };
                for part in &at_edge[moved] {
                    // A part spanning the board stays at the kept edge.
                    if !at_edge[kept].contains(part)
                        && !fitted.held_off_edge.iter().any(|name| name == part)
                    {
                        fitted.held_off_edge.push((*part).to_string());
                    }
                }
            }
        }
        fitted.shape_lost = shaped;
        // How the rectangles grew.
        let how = match free {
            Some(axis) => {
                let only = |side: usize| -> Vec<&str> {
                    at_edge[side]
                        .iter()
                        .copied()
                        .filter(|part| !at_edge[(side + 2) % 4].contains(part))
                        .collect()
                };
                let (near, across) = (only(1 - axis), only(3 - axis));
                format!(
                    "its {} alone growing, the {} kept as it is (held parts lie at its {} edge, {}, and at its {} edge, {}), to the area of the room's estimate first, then a quarter more area each time",
                    ["width", "height"][axis],
                    ["width", "height"][1 - axis],
                    ["left", "top"][1 - axis],
                    near.join(", "),
                    ["right", "bottom"][1 - axis],
                    across.join(", "),
                )
            }
            None => "the room's estimate first, then the outline's aspect with a quarter more area each time".to_string(),
        };
        fitted.summary = format!(
            "a placement on {:.1} x {:.1} mm gave every part a place (now {:.1} x {:.1} mm; the tool placed on larger rectangles, {}: {tried}): {} in constraints.json gives that placement; the rectangle keeps the outline's {} and {} edges where they are{}{}",
            fitted.size_mm[0],
            fitted.size_mm[1],
            supplied[0],
            supplied[1],
            how,
            format_args!(
                "\"outline\": {{\"width\": {:?}, \"height\": {:?}, \"x\": {:?}, \"y\": {:?}}}",
                fitted.size_mm[0], fitted.size_mm[1], fitted.corner_mm[0], fitted.corner_mm[1]
            ),
            fitted.kept_edges[0],
            fitted.kept_edges[1],
            if fitted.held_off_edge.is_empty() {
                String::new()
            } else {
                format!(
                    "; held at an edge that moves away, and inside the board on the new outline unless their place entries move with it: {}",
                    fitted.held_off_edge.join(", ")
                )
            },
            if shaped {
                "; the outline's shape and cutouts are not kept: the rectangle is its bounding box grown"
            } else {
                ""
            },
        );
    } else {
        fitted.summary = format!(
            "no larger outline tried gave every part a place ({tried}): {}",
            why_stopped.unwrap_or_else(|| {
                "the largest is the size the tool gives a board it sizes from the parts or beyond it, so the board's size is not what the parts lack: see the parts' own diagnoses (board-placer.json unplaced_parts)"
                    .into()
            })
        );
    }
    Some(fitted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_parts_at_two_opposite_edges_leave_the_other_dimension_to_grow() {
        let free = growing_dimension;
        // Left and right: the height grows. Top and bottom: the width.
        assert_eq!(free([true, false, true, false]), Some(1));
        assert_eq!(free([false, true, false, true]), Some(0));
        // A part at a third edge pins nothing more.
        assert_eq!(free([true, true, true, false]), Some(1));
        // Nothing held (or one part spanning the board, at no edge alone),
        // one edge, a corner, all four: the aspect.
        assert_eq!(free([false; 4]), None);
        assert_eq!(free([true, false, false, false]), None);
        assert_eq!(free([true, true, false, false]), None);
        assert_eq!(free([true; 4]), None);
    }
}
