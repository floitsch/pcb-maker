// Copyright (C) 2026 Toit contributors.

//! The layout's placement phase: the outline sized, the board placed, its
//! pins swapped, the pours and classes added and the placed board lowered
//! for the moves' legality.

use super::setup::{LayoutContext, WorkLedger};
use super::*;

/// What the placement phase hands on: the placer's result, the placer
/// configuration the later steps keep to (the outline sized, the edges and
/// marks the placement chose) and the outline sizes tried.
pub(super) struct Placed {
    pub placement: KiCadBoardPlacerResult,
    pub placer_config: KiCadBoardPlacerConfig,
    pub outline_sizing: Vec<KiCadOutlineTrial>,
}

/// The placed board's copper facts the routes and the ladder read: its
/// layers, whether it has pours and whether the routes connect them.
pub(super) struct Copper {
    pub layers: LayerTable,
    pub has_pours: bool,
    pub connect: bool,
}

/// The placed board as the routes start from it: the board (with its
/// pours), the placement problem lowered from it with the placement's
/// relaxation applied, that relaxation, and the copper facts.
pub(super) struct PlacedBoard {
    pub pcb: Expr,
    pub problem: crate::board_placer::LoweredPlacement,
    pub first_relaxation: placer::Relaxation,
    pub copper: Copper,
}

/// Sizes the outline (where it is automatic) and places the board with the
/// placer's configuration as the layout gives it, booking the placement's
/// work (its longest seed; the seed pool's excess apart). Hands on the
/// placement; an error where the placement is not legal.
pub(super) fn place(ctx: &LayoutContext, ledger: &mut WorkLedger) -> Result<Placed, String> {
    let config = ctx.config;
    let router_config = &ctx.router_config;
    let mut placer_config = layout_placer_config(config, router_config, ctx.source_directory)?;
    let placement_budget = placement_budget(config);
    // (Only an outline with `shrink` is sized by trial placements; the
    // placer settles any other automatic size as it prepares the board.)
    let outline_sizing = size_outline(
        ctx.source_directory,
        ctx.board_id,
        ctx.output_directory,
        &mut placer_config,
        router_config,
        &mut ledger.work,
        ctx.work_deadline,
        &mut ledger.pool_excess,
    )?;
    eprintln!(
        "layout: placing ({:.0} s, work {:.0} s)",
        ctx.elapsed(),
        ledger.work
    );
    crate::run_status::phase("placing", Some(ledger.work));
    crate::run_status::step(
        "the placer's seeds side by side (their work is counted when they end)",
        None,
    );
    crate::mem_profile::phase("placing");
    // What sizing the outline left of the placement budget (a little at
    // least: without any, placement would not anneal at all).
    placer_config.work_seconds = Some((placement_budget - ledger.work).max(0.1 * placement_budget));
    placer_config.work_seconds_taken = ledger.work.min(0.9 * placement_budget);
    // The pre-ranking ranks more of the placer's seeds than the race
    // could probe, only where the race runs: one router seed, no pin
    // swaps.
    // (A layout continuing a previous board places the few parts that
    // do not keep their poses: no race follows, so no seeds to rank.)
    let continuing = config
        .incremental_reuse
        .as_ref()
        .is_some_and(|plan| plan.status == "planned");
    let pre_ranking = pre_ranks(config, router_config) && !continuing;
    if pre_ranking {
        placer_config.tuning.placement_seeds = race_placement_seeds(config, &placer_config);
    }
    if let Some(line) = router_seeds_note(ctx.seeds, config, &placer_config) {
        eprintln!("{line}");
    }
    // Where parts find no place on an outline of a given size, the placer
    // goes on to find the size that holds them (`room.fitted_outline`):
    // the layout ends there, and the verdict hands the agent that size.
    let mut placement = crate::board_placer::place_kicad_board_fitting(
        ctx.source_directory,
        ctx.board_id,
        &ctx.placed_directory,
        &placer_config,
        Some(ledger.left(ctx.work_deadline) - ctx.check_seconds),
    )?;
    // The kept copper keeps the pads of the parts placed anew off it, but
    // it must not cost a constraint or a part its place: where the
    // placement misses anything, the parts are placed again without it,
    // and that placement is taken where it misses less (the copper under
    // a pad then gives way, `route_reuse`'s `prune`).
    if continuing && !placer_config.kept_copper.is_empty() {
        let missed = |placement: &KiCadBoardPlacerResult| {
            placement
                .constraints
                .iter()
                .filter(|status| !status.requirement_satisfied())
                .count()
                + placement.unplaced.len()
                + placement.illegal.len()
        };
        let first = missed(&placement);
        if first > 0 {
            let aside = ctx.placed_directory.with_extension("off-kept-copper");
            let _ = fs::remove_dir_all(&aside);
            fs::rename(&ctx.placed_directory, &aside)
                .map_err(|error| format!("failed to set the placement aside: {error}"))?;
            let mut free = placer_config.clone();
            free.kept_copper.clear();
            let again = crate::board_placer::place_kicad_board_with_rear_retry(
                ctx.source_directory,
                ctx.board_id,
                &ctx.placed_directory,
                &free,
                Some(ledger.left(ctx.work_deadline) - ctx.check_seconds),
            );
            match again {
                Ok(second) if missed(&second) < first => {
                    eprintln!(
                        "layout: reuse: off the kept copper the placement misses {first} constraint(s) or part(s), on it {}: the parts placed anew may lie on kept copper, which then gives way",
                        missed(&second)
                    );
                    ledger.work += placement.work_seconds;
                    let _ = fs::remove_dir_all(&aside);
                    placement = second;
                    placer_config.kept_copper.clear();
                }
                other => {
                    if let Ok(second) = other {
                        ledger.work += second.work_seconds;
                    }
                    let _ = fs::remove_dir_all(&ctx.placed_directory);
                    fs::rename(&aside, &ctx.placed_directory)
                        .map_err(|error| format!("failed to restore the placement: {error}"))?;
                }
            }
        }
    }
    ledger.work += placement.work_seconds;
    ledger.pool_excess += (placement.pool_work_seconds - placement.work_seconds).max(0.0);
    let work = ledger.work;
    // The marks that belong to a movable part were taken from the input;
    // the placed board's lowerings keep them so.
    placer_config.attached_marks = Some(placement.attached_mark_pairs.clone());
    // The selected seed already used these rows. Recomputing the pitch
    // with the post-placement body relaxation can place them differently.
    placer_config.placed_pair_rows = Some(placement.placed_pair_rows.clone());
    if ctx.wall_passed() {
        core::router::note_wall_cut(
            "placement",
            format_args!("the placement ended past the deadline, {work:.0} s of work done"),
        );
    }
    eprintln!(
        "layout: placed ({:.0} s, work {work:.0} s, {} seeds kept of {} run, seed {} kept; {:.0} s more of it in the pool of seeds, {:.0} s of seeds in all)",
        ctx.elapsed(),
        placement.seeds,
        placement.seeds_run,
        placement.seed_kept,
        ledger.pool_excess,
        placement.seeds_work_seconds
    );
    crate::run_status::phase("first route", Some(ledger.work));
    crate::run_status::step(
        "the race over the placements: a probe route of each of the best-ranked placements (tuning.congestion_probes; fewer where the final route would keep under 45 % of the budget)",
        None,
    );
    // The moves keep parts on `"edge": "any"` at the edges they were given.
    if let Some(KiCadConstraintsSource::Inline(constraints)) = &mut placer_config.constraints {
        for entry in &mut constraints.edge {
            if let Some(edge) = placement.edges_chosen.get(&entry.part) {
                entry.edge = edge.clone();
            }
        }
    }
    // An outline the tool sized stays the placed one in every later
    // application of the constraints.
    if let Some(sized) = &placement.sized_outline
        && let Some(outline) = automatic_outline(&mut placer_config)
    {
        outline.settled = Some(sized.settled());
        eprintln!("layout: {}", sized.summary);
    }
    if !placement.unplaced.is_empty() || !placement.illegal.is_empty() {
        return Err(format!(
            "placement is not legal (unplaced {:?}, illegal {:?}); {}",
            placement.unplaced,
            placement.illegal,
            placement.hints.join("; ")
        ));
    }
    Ok(Placed {
        placement,
        placer_config,
        outline_sizing,
    })
}

/// What the router's `seeds` cost a layout, for its log: with more than
/// one the placement race does not run (`pre_ranks`, `race_and_route`),
/// which an agent setting a router option does not expect (the trial of
/// 2026-11-28: `"seeds": 3` gave `3 seeds kept of 3 run` against 16).
/// `None` with one router seed, where the race runs.
pub(super) fn router_seeds_note(
    seeds: u64,
    config: &KiCadBoardLayoutConfig,
    placer_config: &KiCadBoardPlacerConfig,
) -> Option<String> {
    (seeds > 1).then(|| {
        format!(
            "layout: router seeds {seeds}: no placement race: the placer makes {} placement(s) and its pick is routed {seeds} ways; with one router seed (\"seeds\" unset) the race ranks {} placements and probes the best {}",
            placer_config.tuning.placement_seeds,
            race_placement_seeds(config, placer_config),
            config.tuning.congestion_probes,
        )
    })
}

/// Pins assigned for the placement (`pin_swaps`, a spec file, or
/// `swappable`, groups of the placed board), in `placed/`: the placed
/// project (board and schematic) is what the result is built from. Hands
/// on what was swapped; `None` where neither is set.
pub(super) fn swap_pins(ctx: &LayoutContext) -> Result<Option<KiCadPinSwapResult>, String> {
    let config = ctx.config;
    Ok(match &config.pin_swaps {
        Some(path) => {
            let spec = read_pin_swap_spec(&ctx.source_directory.join(path))?;
            Some(swap_kicad_pins_in_place(
                &ctx.placed_directory,
                ctx.board_id,
                &spec,
                &config.tuning.pin_swap,
            )?)
        }
        None if !config.swappable.is_empty() => {
            let placed = &ctx.placed_board;
            let text = fs::read_to_string(placed)
                .map_err(|error| format!("failed to read {}: {error}", placed.display()))?;
            let spec = swappable_spec(
                &crate::canonical_order::parse_board(&text)?,
                &config.swappable,
            )?;
            Some(swap_kicad_pins_in_place(
                &ctx.placed_directory,
                ctx.board_id,
                &spec,
                &config.tuning.pin_swap,
            )?)
        }
        None => None,
    })
}

/// Reads the placed board back, adds the requested pours (rewriting
/// `placed/`) and the net classes, and lowers it for the moves with the
/// rules the placement needed (`placer_config` gains them). Hands on the
/// board, its lowered placement and the copper facts.
pub(super) fn prepare_placed_board(
    ctx: &LayoutContext,
    placement: &KiCadBoardPlacerResult,
    placer_config: &mut KiCadBoardPlacerConfig,
) -> Result<PlacedBoard, String> {
    let router_config = &ctx.router_config;
    let placed_board = &ctx.placed_board;
    let source = fs::read_to_string(placed_board)
        .map_err(|error| format!("failed to read {}: {error}", placed_board.display()))?;
    let mut pcb = crate::canonical_order::parse_board(&source)?;
    // The standalone placer expanded additions on its own copy of the
    // settings. Keep their authored poses in every layout readback and
    // candidate lowering as well.
    if let Some(KiCadConstraintsSource::Inline(constraints)) = &mut placer_config.constraints {
        crate::placement_constraints::expand_additions(constraints, &pcb)?;
    }
    // Requested pours (a ground plane) join the placed board.
    let planned = planned_pours(&pcb, router_config)?;
    if !planned.is_empty() {
        if router_config.add_pours.is_empty() {
            eprintln!("automatic planes: {}", planned_pours_line(&planned));
        }
        add_pour_zones(&mut pcb, &planned)?;
        fs::write(placed_board, format!("{}\n", encode(&pcb)))
            .map_err(|error| format!("failed to write {}: {error}", placed_board.display()))?;
    }
    if !router_config.net_classes.is_empty() {
        crate::net_classes::write_net_classes(
            &ctx.placed_directory,
            ctx.board_id,
            &pcb,
            &router_config.net_classes,
        )?;
    }
    let layers = LayerTable::from_pcb(&pcb)?;
    let has_pours = !pours(&pcb, &layers)?.is_empty();
    let connect = has_pours && router_config.pours != KiCadPourMode::Tracks;
    // The moves that follow keep to the rules the placement needed: on a
    // board placed with relaxed spacing, a move checked against the full
    // spacing is never legal.
    placer_config.tight_bodies = Some(placement.tight_bodies);
    if placer_config.holes_in_courtyards_error.is_none() {
        placer_config.holes_in_courtyards_error = Some(
            crate::board_placer::holes_in_courtyards_error(&ctx.project_file()),
        );
    }
    if placer_config.silk_over_parts_error.is_none() {
        placer_config.silk_over_parts_error = Some(crate::board_placer::silk_over_parts_error(
            &ctx.project_file(),
        ));
    }
    let mut problem = lower_placement(&pcb, placer_config)?;
    let first_relaxation = first_relaxation(placement);
    first_relaxation.apply(&mut problem.problem);
    Ok(PlacedBoard {
        pcb,
        problem,
        first_relaxation,
        copper: Copper {
            layers,
            has_pours,
            connect,
        },
    })
}

/// The relaxation the placement kept its first placement at (its spacing,
/// grid, halos, edge and courtyard rules, the parts left on marks).
pub(super) fn first_relaxation(placement: &KiCadBoardPlacerResult) -> placer::Relaxation {
    placer::Relaxation {
        spacing: placement.spacing_mm,
        grid: placement.grid_mm,
        halo_scale: placement.halo_scale,
        small_halo_scale: placement.small_halo_scale,
        edge_inset: placement.edge_inset,
        tight: placement.tight_bodies,
        edge_copper: placement.edge_copper,
        edge_rule: placement.edge_rule_mm,
        courtyard_spacing: placement.courtyard_spacing,
        pad_clearance: placement.pad_clearance,
        halos: placement.halos.clone(),
        on_marks: placement.on_marks.clone(),
    }
}

/// `pcb` with its footprints at `poses` (in the board's footprint order).
pub(super) fn posed(
    pcb: &Expr,
    poses: &[placer::Pose],
    pours: &[crate::board_router::KiCadPourRequest],
) -> Result<Expr, String> {
    let mut candidate = pcb.clone();
    {
        let mut footprints = footprint_items(&mut candidate)?;
        for (footprint, pose) in footprints.iter_mut().zip(poses) {
            write_footprint_pose(footprint, *pose)?;
        }
    }
    crate::board_router::refresh_pour_regions(&mut candidate, pours)?;
    Ok(candidate)
}

/// Writes `pcb` without its copper (segments, arcs, vias) to `placed/`:
/// the placement file shows the final poses.
pub(super) fn write_placement_without_copper(
    ctx: &LayoutContext,
    pcb: &Expr,
) -> Result<(), String> {
    let placed_board = &ctx.placed_board;
    let mut placed_pcb = pcb.clone();
    if let Expr::List(items) = &mut placed_pcb {
        items.retain(|item| !matches!(item.head(), Some("segment" | "arc" | "via")));
    }
    write_atomically(
        placed_board,
        format!("{}\n", encode(&placed_pcb)).as_bytes(),
    )
}

#[cfg(test)]
mod readback_tests {
    use super::*;

    #[test]
    fn router_seeds_say_that_they_cost_the_placement_race() {
        let config = KiCadBoardLayoutConfig::default();
        let placer_config = KiCadBoardPlacerConfig::default();
        // One router seed: the race runs, nothing to say.
        assert_eq!(router_seeds_note(1, &config, &placer_config), None);
        let note = router_seeds_note(3, &config, &placer_config).unwrap();
        assert!(
            note.starts_with(
                "layout: router seeds 3: no placement race: the placer makes 3 placement(s)"
            ),
            "{note}"
        );
        assert!(
            note.contains("ranks 16 placements and probes the best 3"),
            "{note}"
        );
        // The coupling itself: with router seeds the layout does not ask
        // the placer for the race's candidates.
        let seeded = KiCadBoardRouterConfig {
            seeds: Some(3),
            ..Default::default()
        };
        assert!(pre_ranks(&config, &KiCadBoardRouterConfig::default()));
        assert!(!pre_ranks(&config, &seeded));
    }

    #[test]
    fn board_only_addition_keeps_its_authored_hold_after_placement_readback() {
        let root = temporary_next_to(&std::env::temp_dir().join("layout-addition-hold"));
        let source = root.join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(
            source.join("board.kicad_pcb"),
            r#"(kicad_pcb (version 20260206) (generator "pcb-maker")
          (general (thickness 1.6)) (paper "A4")
          (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
          (gr_rect (start 0 0) (end 20 20) (stroke (width 0.05) (type default)) (layer "Edge.Cuts"))
          (footprint "fixture" (layer "F.Cu") (at 4 4) (attr board_only)
            (property "Reference" "H1")
            (pad "1" smd circle (at 0 0) (size 1 1) (layers "F.Cu") (net "LINK")))
          (footprint "fixture" (layer "F.Cu") (at 12 12)
            (property "Reference" "C1")
            (pad "1" smd circle (at 0 0) (size 1 1) (layers "F.Cu") (net "LINK"))))"#,
        )
        .unwrap();
        fs::write(source.join("board.kicad_pro"), "{}\n").unwrap();
        let config = KiCadBoardLayoutConfig {
            total_seconds: 50.0,
            placer: KiCadBoardPlacerConfig {
                constraints: Some(KiCadConstraintsSource::Inline(serde_json::from_value(
                    serde_json::json!({"version": 1, "move_all": true, "add": [
                        {"part": "H1", "from_board": true, "x": 4., "y": 4., "origin": "absolute"}
                    ]}),
                ).unwrap())),
                ..Default::default()
            },
            ..Default::default()
        };
        let rules = KiCadBoardRouterConfig::default();
        let output = root.join("layout");
        let (ctx, mut ledger) =
            super::super::setup::prepare(&source, "board", &output, &config, &rules).unwrap();
        let Placed {
            placement,
            mut placer_config,
            ..
        } = place(&ctx, &mut ledger).unwrap();
        let held = placement
            .footprints
            .iter()
            .find(|row| row.reference == "H1")
            .unwrap();
        assert!(held.fixed);
        let PlacedBoard { pcb, problem, .. } =
            prepare_placed_board(&ctx, &placement, &mut placer_config).unwrap();
        let index = problem
            .references
            .iter()
            .position(|part| part == "H1")
            .unwrap();
        assert!(problem.problem.components[index].fixed);
        assert_eq!(problem.problem.poses[index].position, [4.0, 4.0]);
        let refreshed = lower_placement(&pcb, &placer_config).unwrap();
        assert!(refreshed.problem.components[index].fixed);
        fs::remove_dir_all(root).unwrap();
    }
}
