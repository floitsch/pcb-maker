// Copyright (C) 2026 Toit contributors.

//! Before the placement: the board read, its constraints resolved, its
//! project's rules taken, the outline, keepout and side constraints
//! applied and the board lowered (`prepare_board`).

use super::outline_anchors::{OutlineSourcePoses, place_outline_anchors};
use super::*;

/// A board read, its constraints resolved and its project's rules taken,
/// and lowered as the placer places it (`prepare_board`).
pub struct PreparedBoard {
    pub pcb: Expr,
    pub config: KiCadBoardPlacerConfig,
    pub lowered: LoweredPlacement,
    pub outline_size: Option<[f64; 2]>,
    pub edges_chosen: BTreeMap<String, String>,
}

/// Moves every footprint of `pcb` to the pose of its footprint in `from`:
/// the one with its uuid, else the one with its reference (the n-th of
/// a repeated reference to the n-th). Footprints `from` lacks stay.
pub(super) fn take_poses(pcb: &mut Expr, from: &Expr) -> Result<usize, String> {
    let mut by_uuid: BTreeMap<String, Vec<[f64; 3]>> = BTreeMap::new();
    let mut by_reference: BTreeMap<String, Vec<[f64; 3]>> = BTreeMap::new();
    for footprint in from
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let at = form_at(footprint)?;
        if let Some(uuid) = crate::kicad_nets::footprint_uuid(footprint) {
            by_uuid.entry(uuid).or_default().push(at);
        }
        by_reference
            .entry(footprint_reference(footprint).unwrap_or_default())
            .or_default()
            .push(at);
    }
    let Expr::List(items) = pcb else {
        return Err("PCB root is not a list".into());
    };
    // A uuid the copies of a panel share goes to its n-th footprint.
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_uuid: BTreeMap<String, usize> = BTreeMap::new();
    let mut moved = 0;
    for footprint in items
        .iter_mut()
        .filter(|item| item.head() == Some("footprint"))
    {
        let reference = footprint_reference(footprint).unwrap_or_default();
        let nth = seen.entry(reference.clone()).or_default();
        let at = crate::kicad_nets::footprint_uuid(footprint)
            .and_then(|uuid| {
                let nth = seen_uuid.entry(uuid.clone()).or_default();
                *nth += 1;
                by_uuid
                    .get(&uuid)
                    .and_then(|ats| ats.get(*nth - 1).copied())
            })
            .or_else(|| {
                by_reference
                    .get(&reference)
                    .and_then(|ats| ats.get(*nth).copied())
            });
        *nth += 1;
        if let Some(at) = at {
            write_footprint_pose(
                footprint,
                core::Pose {
                    position: [at[0], at[1]],
                    angle: at[2],
                },
            )?;
            moved += 1;
        }
    }
    Ok(moved)
}

/// Reads `<board_id>.kicad_pcb` from `source_directory`, resolves the
/// constraints and the project's rules into `config`, applies the outline,
/// keepout and side constraints, and lowers the board: everything
/// `place_kicad_board` does before it places (also the legality census,
/// `pcb_kicad_lab::legality_kicad_board`, which takes the poses of
/// `poses_from`).
pub fn prepare_board(
    source_directory: &Path,
    board_id: &str,
    config: &KiCadBoardPlacerConfig,
    poses_from: Option<&Expr>,
) -> Result<PreparedBoard, String> {
    prepare_board_with_front_retry(source_directory, board_id, config, poses_from, None)
}

pub(super) fn prepare_board_with_front_retry(
    source_directory: &Path,
    board_id: &str,
    config: &KiCadBoardPlacerConfig,
    poses_from: Option<&Expr>,
    exclude_from_automatic_back: Option<&str>,
) -> Result<PreparedBoard, String> {
    let source_board = source_directory.join(format!("{board_id}.kicad_pcb"));
    // Errors up to the lowering are the input's (`input_error`).
    let source = fs::read_to_string(&source_board).map_err(|error| {
        crate::exit::input_error(format!(
            "failed to read {}: {error}",
            source_board.display()
        ))
    })?;
    let mut pcb = crate::canonical_order::parse_board(&source).map_err(crate::exit::input_error)?;
    if let Some(from) = poses_from {
        take_poses(&mut pcb, from)?;
    }
    let mut config =
        resolve_constraints(config, source_directory).map_err(crate::exit::input_error)?;
    // Parts added by the import (`add`) stay where the entry puts them.
    if let Some(KiCadConstraintsSource::Inline(constraints)) = &mut config.constraints {
        crate::placement_constraints::expand_additions(constraints, &pcb)
            .map_err(crate::exit::input_error)?;
    }
    take_project_rules(&mut config, source_directory, board_id, &source_board);
    let edges_chosen = choose_any_edges(source_directory, board_id, &mut config)
        .map_err(crate::exit::input_error)?;
    // An outline the tool sizes: from the parts' area first, then raised
    // to what the parts need beside area (`settle_outline`).
    let unsettled = sized_by_tool(&config).then(|| pcb.clone());
    // The compact size is for the tool's own outline alone.
    if unsettled.is_some()
        && let Some(KiCadConstraintsSource::Inline(constraints)) = &mut config.constraints
        && let Some(outline) = &mut constraints.outline
    {
        outline.compact_factor = config.compact_outline;
    }
    let AppliedBoardConstraints {
        mut outline_size,
        mut keepout_warnings,
        mut outline_sources,
        part_area,
    } = apply_board_constraints(&mut pcb, &config)?;
    let mut lowered = if let (Some(unsettled), Some(area_size)) = (unsettled, outline_size) {
        // The room is asked with the sides chosen at the area's size
        // (`side_assign`): a board the tool lays out on two sides is sized
        // for two. The front retry's exclusion stays out of the size, so
        // the retry places on the same outline.
        //
        // On the compact size the board is sized likewise, and placed
        // with every part on the front first (`one_side`): the layout
        // itself says whether one side does, and the caller goes on with
        // the sides chosen where it does not (`compact_both_sides`).
        let one_side = config.compact_outline.is_some()
            && !config.compact_both_sides
            && config.allow_back.is_empty();
        let mut sized = pcb.clone();
        let at_area = lower_with_sides(&mut sized, &config, None)?;
        let settled = settle_outline(&at_area, area_size, part_area);
        let raised = settled.size_mm != area_size;
        if let Some(KiCadConstraintsSource::Inline(constraints)) = &mut config.constraints
            && let Some(outline) = &mut constraints.outline
        {
            outline.settled = Some(settled);
        }
        if raised {
            // The sides are chosen again at the size the board gets.
            pcb = unsettled;
            let applied = apply_board_constraints(&mut pcb, &config)?;
            outline_size = applied.outline_size;
            keepout_warnings = applied.keepout_warnings;
            outline_sources = applied.outline_sources;
            if one_side {
                let mut chosen = pcb.clone();
                let with_sides = lower_with_sides(&mut chosen, &config, None)?;
                if with_sides.back_side_assignments.is_empty() {
                    pcb = chosen;
                    with_sides
                } else {
                    lower_on_front(&pcb, &config, &with_sides)?
                }
            } else {
                lower_with_sides(&mut pcb, &config, exclude_from_automatic_back)?
            }
        } else if one_side && !at_area.back_side_assignments.is_empty() {
            lower_on_front(&pcb, &config, &at_area)?
        } else if exclude_from_automatic_back.is_some() {
            lower_with_sides(&mut pcb, &config, exclude_from_automatic_back)?
        } else {
            pcb = sized;
            at_area
        }
    } else {
        lower_with_sides(&mut pcb, &config, exclude_from_automatic_back)?
    };
    // The outline and pad poses had to be established before lowering.
    // Keep the original origins for the placement report.
    for (index, source_at) in outline_sources {
        lowered.source_at[index] = source_at;
    }
    lowered.constraint_warnings.extend(keepout_warnings);
    Ok(PreparedBoard {
        pcb,
        config,
        lowered,
        outline_size,
        edges_chosen,
    })
}

/// Lowers the board, lets the tool choose the sides of the parts no one
/// gave a side when the front cannot hold them (`side_assign`), and lowers
/// it again with them. Whatever sizes an outline from the lowered board's
/// room asks it after this, so that the size is the two-sided one.
fn lower_with_sides(
    pcb: &mut Expr,
    config: &KiCadBoardPlacerConfig,
    exclude_from_automatic_back: Option<&str>,
) -> Result<LoweredPlacement, String> {
    let mut lowered = lower_placement(pcb, config).map_err(crate::exit::input_error)?;
    let choice = super::side_assign::assign_sides(
        pcb,
        &lowered,
        &config.allow_back,
        exclude_from_automatic_back,
    )?;
    if !choice.moved.is_empty() {
        lowered = lower_placement(pcb, config).map_err(crate::exit::input_error)?;
        eprintln!(
            "placer: selected the back side for {} SMD footprints (board-placer.json back_side_assignments)",
            choice.moved.len(),
        );
    }
    lowered.sides = super::side_assign::sides_report(&lowered, &choice);
    lowered.back_side_assignments = choice.moved;
    Ok(lowered)
}

/// Lowers the board with every part on the side it has, where the choice
/// of sides (`chosen`) would have put parts on the back: the compact
/// size's first placement (`side_assign::kept_on_front`).
fn lower_on_front(
    pcb: &Expr,
    config: &KiCadBoardPlacerConfig,
    chosen: &LoweredPlacement,
) -> Result<LoweredPlacement, String> {
    let mut lowered = lower_placement(pcb, config).map_err(crate::exit::input_error)?;
    let would_move = chosen.back_side_assignments.len();
    eprintln!(
        "placer: every part stays on the front on the compact size (one side first; the choice of sides would put {would_move} SMD footprints on the back)"
    );
    lowered.sides = super::side_assign::kept_on_front(&lowered, would_move);
    Ok(lowered)
}

/// Fills the settings `config` leaves open from the board's project: the
/// clearances of its rules, the pairs' geometry for the pair rows, and
/// the severities of the courtyard, hole and silk checks.
fn take_project_rules(
    config: &mut KiCadBoardPlacerConfig,
    source_directory: &Path,
    board_id: &str,
    source_board: &Path,
) {
    if config.copper_clearance_mm.is_none()
        || config.copper_edge_clearance_mm.is_none()
        || config.hole_clearance_mm.is_none()
        || (config.tuning.mask_openings && config.solder_mask_to_copper_mm.is_none())
    {
        let rules = project_rules::resolve_project_rules(
            &source_directory.join(format!("{board_id}.kicad_pro")),
            source_board,
        )
        .ok();
        if config.copper_clearance_mm.is_none() {
            config.copper_clearance_mm = rules.as_ref().map(largest_clearance);
        }
        if config.copper_edge_clearance_mm.is_none() {
            config.copper_edge_clearance_mm = rules.as_ref().map(|rules| rules.edge_clearance_mm);
        }
        if config.hole_clearance_mm.is_none() {
            config.hole_clearance_mm = rules.as_ref().map(|rules| rules.hole_clearance_mm);
        }
        if config.solder_mask_to_copper_mm.is_none() {
            config.solder_mask_to_copper_mm = rules
                .as_ref()
                .and_then(|rules| rules.solder_mask_to_copper_mm);
        }
    }
    // The pairs' widths and gaps, for the pair rows' pitch (the layout's
    // and the place check's configuration has them).
    if (config.pair_rows_on() || config.pair_rows_recognised) && config.pair_geometry.is_empty() {
        config.pair_geometry = project_rules::resolve_project_rules(
            &source_directory.join(format!("{board_id}.kicad_pro")),
            source_board,
        )
        .map(|rules| pair_geometry(&rules))
        .unwrap_or_default();
    }
    if config.tight_bodies.is_none() {
        config.tight_bodies = Some(courtyards_may_overlap(
            &source_directory.join(format!("{board_id}.kicad_pro")),
        ));
    }
    if config.holes_in_courtyards_error.is_none() {
        config.holes_in_courtyards_error = Some(holes_in_courtyards_error(
            &source_directory.join(format!("{board_id}.kicad_pro")),
        ));
    }
    if config.silk_over_parts_error.is_none() {
        config.silk_over_parts_error = Some(silk_over_parts_error(
            &source_directory.join(format!("{board_id}.kicad_pro")),
        ));
    }
}

/// Whether the constraints leave the outline's size to the tool and the
/// placer has not settled it yet.
fn sized_by_tool(config: &KiCadBoardPlacerConfig) -> bool {
    matches!(&config.constraints, Some(KiCadConstraintsSource::Inline(constraints))
        if constraints
            .outline
            .as_ref()
            .is_some_and(|outline| outline.sized_by_tool() && outline.settled.is_none()))
}

/// The size of an outline the tool sizes, from the board lowered at the
/// size the parts' area gives (`area_size`): that size, each side raised
/// to the smallest outline the room's estimate says holds the parts
/// (`placement_room::room`: the held parts' area beside the movable ones
/// at the target utilization, large parts side by side, the largest part,
/// every row and every edge's parts in single file). A function of the
/// board and its constraints: no placement, no route, no seed.
fn settle_outline(
    lowered: &LoweredPlacement,
    area_size: [f64; 2],
    part_area: f64,
) -> crate::placement_constraints::KiCadSettledOutline {
    let room = crate::placement_room::room(&lowered.problem, &lowered.references, false);
    let smallest = room.smallest_outline_mm;
    // Within a quarter millimetre the area's size stands.
    let side = |axis: usize| {
        if smallest[axis] > area_size[axis] + 0.25 {
            smallest[axis]
        } else {
            area_size[axis]
        }
    };
    let size = [side(0), side(1)];
    let why = if size == area_size {
        Vec::new()
    } else if room.limits.is_empty() {
        vec![format!(
            "the parts need {:.1} x {:.1} mm at {:.0} % utilization beside the held parts, or side by side",
            smallest[0],
            smallest[1],
            100.0 * room.target_utilization
        )]
    } else {
        room.limits.clone()
    };
    crate::placement_constraints::KiCadSettledOutline {
        size_mm: size,
        area_size_mm: area_size,
        part_area_mm2: part_area,
        why,
    }
}

struct AppliedBoardConstraints {
    outline_size: Option<[f64; 2]>,
    /// The footprints' body area with spacing (0 without an outline entry).
    part_area: f64,
    keepout_warnings: Vec<String>,
    outline_sources: OutlineSourcePoses,
}

/// Applies outline, keepout and side constraints to the board.
fn apply_board_constraints(
    pcb: &mut Expr,
    config: &KiCadBoardPlacerConfig,
) -> Result<AppliedBoardConstraints, String> {
    let mut outline_size = None;
    let mut part_area = 0.0;
    if let Some(KiCadConstraintsSource::Inline(constraints)) = &config.constraints
        && let Some(outline) = &constraints.outline
    {
        for footprint in pcb
            .children()
            .iter()
            .filter(|item| item.head() == Some("footprint"))
        {
            let (_, size, _) = local_body(footprint).map_err(crate::exit::input_error)?;
            part_area +=
                (size[0] + config.tuning.spacing_mm) * (size[1] + config.tuning.spacing_mm);
        }
        outline_size =
            Some(apply_outline(pcb, outline, part_area).map_err(crate::exit::input_error)?);
    }
    let mut keepout_warnings = Vec::new();
    let mut outline_sources = BTreeMap::new();
    if let Some(KiCadConstraintsSource::Inline(constraints)) = &config.constraints {
        outline_sources =
            place_outline_anchors(pcb, constraints).map_err(crate::exit::input_error)?;
        let held = if constraints.keepout.is_empty() {
            HeldParts::default()
        } else {
            held_parts(pcb, config).map_err(crate::exit::input_error)?
        };
        keepout_warnings =
            apply_keepouts(pcb, &constraints.keepout, &held).map_err(crate::exit::input_error)?;
        apply_sides(pcb, constraints).map_err(crate::exit::input_error)?;
    }
    Ok(AppliedBoardConstraints {
        outline_size,
        keepout_warnings,
        outline_sources,
        part_area,
    })
}
