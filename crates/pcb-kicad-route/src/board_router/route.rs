// Copyright (C) 2026 Toit contributors.

//! `route_kicad_board`: the attempt ladder, its seeds and the router's
//! configuration, and the finish of the board kept.

use super::*;
use crate::proc_memory::{memory_total_mb, resident_mb};
use pcb_router as core;

/// Routes every connection of `<source>/<board_id>.kicad_pcb` and writes the
/// complete project to `output`.
pub fn route_kicad_board(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    config: &KiCadBoardRouterConfig,
) -> Result<KiCadBoardRouterResult, String> {
    check_route_output(output_directory)?;
    // Route mode's default: the recognised pairs' coupled runs are routed
    // with the board, and the board without them where that left
    // connections open (`pairs_first`).
    if let Some(first) = super::pair_pass::pairs_first(source_directory, board_id, config) {
        return super::pair_pass::route_pairs_first(
            source_directory,
            board_id,
            output_directory,
            config,
            &first,
        );
    }
    let with_deadline;
    let config = match (config.deadline, config.deadline_seconds) {
        // With the wall guard off (`PCB_ROUTER_NO_WALL_GUARD`) work alone
        // ends the run: `deadline_seconds` sets no deadline either.
        (None, Some(seconds)) if pcb_router::router::wall_guard() => {
            // Stretched where a pinned rate is faster than the machine
            // (`KiCadWorkRate::wall_stretch`).
            let stretch = crate::work_rate::work_rate().wall_stretch(false);
            with_deadline = KiCadBoardRouterConfig {
                deadline: Some(
                    std::time::Instant::now()
                        + std::time::Duration::from_secs_f64(seconds.max(0.0) * stretch),
                ),
                ..config.clone()
            };
            &with_deadline
        }
        _ => config,
    };
    let board_settings = config.with_board_settings(source_directory, board_id)?;
    let config = board_settings.as_ref();
    let row_escape = !config.prepared_row_escape_pads.is_empty();
    if row_escape
        && (config.skip_native_verification
            || config.tuning.engine.as_deref() == Some("topological")
            || config.pin_swaps.is_some()
            || !config.retained_pad_tips.is_empty())
    {
        return Err(crate::exit::input_error(
            "prepared_row_escape_pads needs the detailed native-verified router, without pin swaps or existing retained pad tips",
        ));
    }
    // The minimum connection width floors every width, also those of a
    // configuration file or of requested net classes.
    if !config.retained_pad_tips.is_empty()
        && (config.existing_tracks == KiCadExistingTracks::Strip
            || config.skip_native_verification
            || config.tuning.engine.as_deref() == Some("topological"))
    {
        return Err(crate::exit::input_error(
            "retained_pad_tips needs kept copper, the detailed router and native verification",
        ));
    }
    let floored;
    let config = if config.width_floor() > 0.0 {
        let mut copy = config.clone();
        copy.apply_width_floor();
        floored = copy;
        &floored
    } else {
        config
    };
    // With interchangeable pins, the ladder routes a copy with the pins
    // assigned; every attempt copies its project from there.
    // Requested pours and net classes go into a copy of the project that the
    // attempts use.
    let poured_directory = output_directory.with_extension("poured");
    let (planned, strip) = {
        let board = source_directory.join(format!("{board_id}.kicad_pcb"));
        let text = fs::read_to_string(&board)
            .map_err(|error| format!("failed to read {}: {error}", board.display()))?;
        let pcb = crate::canonical_order::parse_board(&text).map_err(crate::exit::input_error)?;
        // `strip`: the board's own tracks and vias go before anything
        // reads the board (by default they are kept, `kept`).
        let strip =
            config.existing_tracks == KiCadExistingTracks::Strip && count_tracks(&pcb) != [0, 0, 0];
        (
            planned_pours(&pcb, config).map_err(crate::exit::input_error)?,
            strip,
        )
    };
    if config.add_pours.is_empty() && !planned.is_empty() {
        eprintln!("automatic planes: {}", planned_pours_line(&planned));
    }
    let prepared = !planned.is_empty() || !config.net_classes.is_empty() || strip || row_escape;
    let mut prepared_escape_work = 0.0;
    let source_directory = if !prepared {
        source_directory
    } else {
        if poured_directory.exists() {
            fs::remove_dir_all(&poured_directory).map_err(|error| error.to_string())?;
        }
        copy_directory_tree(source_directory, &poured_directory)?;
        let board = poured_directory.join(format!("{board_id}.kicad_pcb"));
        let text = fs::read_to_string(&board)
            .map_err(|error| format!("failed to read {}: {error}", board.display()))?;
        let mut pcb = crate::canonical_order::parse_board(&text)?;
        if strip {
            eprintln!(
                "existing tracks: {} track segments, arcs and vias removed (strip)",
                strip_tracks(&mut pcb)
            );
        }
        add_pour_zones(&mut pcb, &planned).map_err(crate::exit::input_error)?;
        if row_escape {
            if count_tracks(&pcb) != [0, 0, 0] {
                return Err(crate::exit::input_error(
                    "prepared_row_escape_pads needs a copper-free placement or --strip",
                ));
            }
            let planned = crate::open_repair::plan_row_escapes(
                &pcb,
                config,
                &config.prepared_row_escape_pads,
            )
            .map_err(crate::exit::input_error)?;
            let Expr::List(items) = &mut pcb else {
                return Err("prepared row escape PCB is not a board list".into());
            };
            for (escape, segment) in planned {
                eprintln!(
                    "prepared row escape: {} on {} at {:.3} mm width",
                    escape.pad, escape.layer, escape.width_mm,
                );
                items.push(segment);
            }
            prepared_escape_work = super::row_escapes::planned_work(config);
        }
        fs::write(&board, format!("{}\n", encode(&pcb)))
            .map_err(|error| format!("failed to write {}: {error}", board.display()))?;
        if !config.net_classes.is_empty() {
            crate::net_classes::write_net_classes(
                &poured_directory,
                board_id,
                &pcb,
                &config.net_classes,
            )?;
        }
        poured_directory.as_path()
    };
    let with_row_escapes;
    let config = if row_escape {
        with_row_escapes = KiCadBoardRouterConfig {
            existing_tracks: KiCadExistingTracks::Keep,
            retained_pad_tips: config.prepared_row_escape_pads.clone(),
            ..config.clone()
        };
        &with_row_escapes
    } else {
        config
    };
    let swapped_directory = output_directory.with_extension("swapped");
    let (source_directory, pin_swaps) = match &config.pin_swaps {
        Some(path) => {
            let spec = read_pin_swap_spec(&source_directory.join(path))
                .map_err(crate::exit::input_error)?;
            let result = swap_kicad_pins(
                source_directory,
                board_id,
                &swapped_directory,
                &spec,
                &config.tuning.pin_swap,
            )?;
            eprintln!(
                "pin swaps: ratsnest {:.0} mm with {} crossings -> {:.0} mm with {} crossings, {} pins changed",
                result.before.length_mm,
                result.before.crossings,
                result.after.length_mm,
                result.after.crossings,
                result.changes.len()
            );
            (swapped_directory.as_path(), Some(result))
        }
        None => (source_directory, None),
    };
    // Differential pairs (`diff_pairs`): each lowering makes the pairs'
    // links nets of the route (`plan_pairs`), each attempt written turns
    // them into the pairs' copper (`finish_pairs`); the pairs' nets route at
    // the pairs' width.
    let paired_config;
    let config = if config.diff_pairs_on() && config.tuning.engine.as_deref() != Some("topological")
    {
        paired_config = with_pairs(config);
        &paired_config
    } else {
        config
    };
    // Length and skew rules (`length_matching`): meanders when each attempt
    // is written (`match_lengths`), the rules reported kept.
    let length_config;
    let config = if !config.length_rules.is_empty() && config.length_matching_on() {
        length_config = with_lengths(config);
        &length_config
    } else {
        config
    };
    // The topological engine makes one attempt, pour nets as tracks.
    if config.tuning.engine.as_deref() == Some("topological") {
        let mut report =
            route_kicad_board_once(source_directory, board_id, output_directory, config, false)?;
        report.pin_swaps = pin_swaps;
        report.pours = "topological (pour nets as tracks)".into();
        if let Some(excluded) = KiCadDiffPairs::exclusions_without_plan(
            config,
            "the topological router does not plan differential pairs",
        ) {
            report.diff_pairs = Some(excluded);
        }
        return Ok(report);
    }
    let source_board = source_directory.join(format!("{board_id}.kicad_pcb"));
    let source = fs::read_to_string(&source_board)
        .map_err(|error| format!("failed to read {}: {error}", source_board.display()))?;
    crate::mem_profile::phase("parse");
    let parsed = crate::canonical_order::parse_board(&source)?;
    crate::mem_profile::phase("parsed");
    let mut input_checks = 0;
    // The provisional reroute's input has already been checked by its
    // caller. Its few generated launch tracks are normal retained copper,
    // with no authored routes for the protected-plane comparison.
    let mut native_input =
        if !prepared && pin_swaps.is_none() && config.provisional_native_check_limit.is_none() {
            super::native_kept::probe_input(
                &parsed,
                &source,
                source_directory,
                board_id,
                output_directory,
                config,
                &mut input_checks,
            )
        } else {
            None
        };
    if native_input.as_ref().is_some_and(|input| input.complete()) {
        let input = native_input.take().expect("complete native input");
        match input.original_result(&parsed, output_directory, config, &mut input_checks, None) {
            Ok(mut unchanged) => {
                if let Some(excluded) = KiCadDiffPairs::exclusions_without_plan(
                    config,
                    "existing copper was kept without routing",
                ) {
                    unchanged.diff_pairs = Some(excluded);
                }
                input.publish_original(output_directory, &mut unchanged, None)?;
                eprintln!(
                    "existing copper: kept the input PCB byte for byte after KiCad's refilled check"
                );
                return Ok(unchanged);
            }
            Err(error) => eprintln!("existing copper: could not publish unchanged input ({error})"),
        }
    }
    let protected_config;
    let config = if let Some(input) = &native_input {
        protected_config = KiCadBoardRouterConfig {
            native_closed_planes: input.protected_planes.clone(),
            ..config.clone()
        };
        eprintln!(
            "existing copper: KiCad found connected plane nets on {}",
            input
                .protected_planes
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
        &protected_config
    } else {
        config
    };
    let layer_table = LayerTable::from_pcb(&parsed)?;
    let pour_nets: Vec<String> = pours(&parsed, &layer_table)?
        .into_iter()
        .map(|pour| pour.net)
        .collect();
    let memory_at_start = MemoryLimits::read(config.memory_mb);
    eprintln!(
        "memory limits: {} (the process holds {:.0} MB resident)",
        memory_at_start.describe(),
        resident_mb()
    );
    // What the via-in-pad rule does on this board (every lowering of it
    // places the same vias).
    let vias_in_pads = plan_vias_in_pads(&parsed, config).report;
    for footprint in &vias_in_pads.footprints {
        eprintln!(
            "vias in pads: {} ({}): {} in {} ({}){}",
            footprint.part,
            footprint.footprint,
            footprint.pads.len(),
            footprint.pads.join(", "),
            footprint.rule,
            footprint
                .refused
                .as_ref()
                .map_or(String::new(), |why| format!("; {why}"))
        );
    }
    for closed in &vias_in_pads.closed {
        eprintln!(
            "vias in pads: {} ({}): {} pads no track leaves, no via allowed ({})",
            closed.part,
            closed.footprint,
            closed.pads.len(),
            closed.pads.join(", ")
        );
    }
    let kept_tracks = count_tracks(&parsed);
    if kept_tracks != [0, 0, 0] || !config.retained_pad_tips.is_empty() {
        eprintln!(
            "existing tracks: {} segments, {} arcs and {} vias kept; the router routes what they leave open (--strip routes from nothing)",
            kept_tracks[0], kept_tracks[1], kept_tracks[2]
        );
    }
    let runner = KiCadRunner {
        kept: std::sync::OnceLock::new(),
        lowering_work: lowering_work(&parsed),
        parsed: &parsed,
        layer_names: layer_table.names.clone(),
        source_directory,
        board_id,
        memory_mb: config.memory_mb,
        shared_reuse_check: config.route_reuse_preserve_input_layers,
        capture_reuse_refill: config.route_reuse_capture_refill,
        attempted_partial_reuse_check: std::sync::atomic::AtomicBool::new(false),
    };
    // The ladder publishes each best attempt into a staging directory
    // beside the output, which becomes the output only when the run is done
    // (the report written last, then one rename): a run killed meanwhile
    // (the OOM killer, a signal) leaves no board-router.json in the output,
    // so that its best attempt so far cannot pass for a result (review
    // 2026-10-21, H1: three such rows had `exit: -9` and a result).
    // The race for the recognised pairs at the ladder's probes
    // (`pair_race`): the settings of the route with them planned.
    let race_config = config.pair_race.as_ref().map(|pairs| {
        with_pairs(&KiCadBoardRouterConfig {
            pair_filter: Some(pairs.clone()),
            pairs_first: true,
            pair_race: None,
            ..config.clone()
        })
    });
    let final_directory = output_directory;
    let staging = temporary_next_to(output_directory);
    let output_directory = staging.as_path();
    let mut ladder = Ladder::new(
        config,
        output_directory,
        pour_nets,
        layer_table.names.len(),
        memory_at_start,
        memory_total_mb(),
    );
    ladder.pair_config = race_config.as_ref();
    ladder.panic_at = TestPanic::from_env();
    ladder.work += prepared_escape_work;
    ladder.charged.lowering_seconds += prepared_escape_work;
    ladder.charge_checks(input_checks);
    ladder.run(&runner)?;
    // The settings the ladder ended with: the route with the recognised
    // pairs planned where their rung led the probes (`Ladder::pairs_probe`).
    let config = ladder.config;
    let Some((final_open, mut result)) = ladder.best.take() else {
        return Err(if ladder.failed.is_empty() {
            "no attempt of the ladder produced a board".to_string()
        } else {
            format!(
                "no attempt of the ladder produced a board: {} failed ({})",
                ladder.failed.len(),
                ladder.failed.join("; ")
            )
        });
    };
    result.pin_swaps = pin_swaps;
    result.vias_in_pads = (vias_in_pads != KiCadViaInPadReport::default()).then_some(vias_in_pads);
    // The connections the board's own copper made, from whichever
    // lowering ran (an attempt's own or the ladder's).
    let kept = result
        .kept_copper
        .take()
        .or_else(|| runner.kept.get().cloned());
    if kept_tracks != [0, 0, 0] {
        let mut kept = kept.unwrap_or_default();
        [kept.segments, kept.arcs, kept.vias] = kept_tracks;
        result.kept_copper = Some(kept);
    }
    if prepared {
        fs::remove_dir_all(&poured_directory).map_err(|error| error.to_string())?;
    }
    if config.pin_swaps.is_some() {
        fs::remove_dir_all(&swapped_directory).map_err(|error| error.to_string())?;
    }
    // Why the pairs were coupled or not (route mode reports it either way).
    let choice = config.diff_pairs_choice();
    if config.diff_pairs_by_need || choice.on || !config.diff_pair_exclusions.is_empty() {
        let report = result
            .diff_pairs
            .get_or_insert_with(KiCadDiffPairs::default);
        report.on = choice.on;
        report.default = choice.default.to_string();
        report.reason = choice.reason;
        report.record_exclusions(config);
        eprintln!(
            "diff pairs: {} ({}: {})",
            if report.on { "on" } else { "off" },
            report.default,
            report.reason
        );
    }
    if !result.lengths.is_empty() {
        let within = result.lengths.iter().filter(|entry| entry.within).count();
        let meanders: f64 = result.lengths.iter().map(|entry| entry.meander_mm).sum();
        eprintln!(
            "lengths: {} of {} nets of length and skew rules within their bounds, meanders {:.2} mm",
            within,
            result.lengths.len(),
            meanders
        );
    }
    if let Some(report) = result.diff_pairs.as_mut().filter(|report| report.on) {
        let board = output_directory.join(format!("{board_id}.kicad_pcb"));
        if let Ok(text) = fs::read_to_string(&board)
            && let Ok(pcb) = parse(&text)
        {
            measure_uncoupled(report, &pcb);
        }
        eprintln!(
            "diff pairs: {} found, {} coupled, {} partly, {} fallen back ({} of {} links coupled, {} through a crossover, {:.1} mm; {} meanders, skew at most {:.3} mm; fallback {:.1} s of work)",
            report.found,
            report.coupled,
            report.partly_coupled,
            report.fallen_back,
            report.links_coupled,
            report.links,
            report.crossovers,
            report.coupled_mm,
            report.meanders,
            report.skew_mm,
            report.work_seconds
        );
    }
    // Pads KiCad finds starved, solid (`solid_starved_thermals`, on unless
    // false). Also the pads whose spokes reach only an isolated island of
    // fill (no spoke count in the finding): solid, the pad joins the piece
    // and the finding goes (kicad-cli 10.0.7 on mackerel-30-proto's route:
    // R14.1, U2.42, U2.43 and U11.61 on In1.Cu and In2.Cu, four starved
    // thermals to none, nothing else changed).
    if config.solid_starved_thermals != Some(false) && !config.skip_native_verification {
        let rounds = config
            .provisional_native_check_limit
            .map_or(SOLID_ROUNDS, |limit| {
                SOLID_ROUNDS.min(limit.saturating_sub(ladder.checks_charged.checks))
            });
        let checks =
            solidify_starved_thermals_in_rounds(&mut result, output_directory, board_id, rounds)?;
        ladder.charge_checks(checks);
    }
    // The neck repair improves a checked board; past the deadline it is
    // skipped. In route mode its KiCad checks count as no work; where a
    // check counts as work (a layout's ladder) it makes only the checks
    // the ladder's budget still pays for (`checks_left`).
    if result.native.is_some() && !ladder.past_deadline() {
        let remaining = config
            .provisional_native_check_limit
            .map(|limit| limit.saturating_sub(ladder.checks_charged.checks));
        if let Some(paid) = ladder.checks_left() {
            eprintln!(
                "ladder: {:.1} s of work before the neck repair: what is left pays for {paid} KiCad checks",
                ladder.work
            );
        }
        let remaining = match (remaining, ladder.checks_left()) {
            (Some(limit), Some(paid)) => Some(limit.min(paid)),
            (limit, paid) => limit.or(paid),
        };
        let checks = repair_necks(&mut result, output_directory, board_id, config, remaining)?;
        ladder.charge_checks(checks);
    }
    if let Some(input) = &native_input {
        let before = input_checks;
        let started = std::time::Instant::now();
        let trial = input.confirm_trial(
            &parsed,
            output_directory,
            final_directory,
            config,
            &mut input_checks,
        );
        let verification_seconds = started.elapsed().as_secs_f64();
        match trial {
            Ok(evidence) => {
                result.native_verification_seconds += input.check_seconds + verification_seconds;
                result.input_connectivity = Some(evidence);
            }
            Err(rejection) => {
                eprintln!(
                    "existing copper: kept the input after protected-plane trial ({})",
                    rejection.reason
                );
                let mut original = input.original_result(
                    &parsed,
                    final_directory,
                    config,
                    &mut input_checks,
                    Some(rejection),
                )?;
                ladder.charge_checks(input_checks - before);
                original.work_seconds = ladder.work;
                original.kicad_checks_charged = ladder.checks_charged.checks;
                original.kicad_check_work_seconds = ladder.checks_charged.work();
                original.attempts = ladder.attempt_ledger();
                original.work_bound_seconds = ladder.work_bound;
                original.native_verification_seconds +=
                    result.native_verification_seconds + verification_seconds;
                original.wall_accounting = Some(KiCadWallAccounting::now(
                    ladder.started.elapsed().as_secs_f64(),
                    ladder.work,
                    ladder.charged,
                ));
                let published =
                    input.publish_original(final_directory, &mut original, Some(output_directory));
                let _ = fs::remove_dir_all(output_directory);
                published?;
                // The input kept is repaired as an attempt's board would be
                // (split72_right on the endgame tier: kept by the trial on
                // one run, by a wall-guarded preflight's absence on another).
                if super::route_open_repair::after_ladder(
                    &mut original,
                    final_directory,
                    board_id,
                    config,
                    &mut ladder,
                )? {
                    original.work_seconds = ladder.work;
                    original.kicad_checks_charged = ladder.checks_charged.checks;
                    write_atomically(
                        &final_directory.join("board-router.json"),
                        &serde_json::to_vec_pretty(&original).map_err(|error| error.to_string())?,
                    )?;
                }
                return Ok(original);
            }
        }
        ladder.charge_checks(input_checks - before);
    }
    // The nets KiCad still finds open, each routed alone against all the
    // copper kept (`route_open_repair.rs`).
    super::route_open_repair::after_ladder(
        &mut result,
        output_directory,
        board_id,
        config,
        &mut ladder,
    )?;
    result.cut = core::router::wall_cuts();
    result.work_seconds = ladder.work;
    result.work_bound_seconds = ladder.work_bound;
    result.memory_limits = ladder.memory_at_start.describe();
    if let Some(bound) = ladder.work_bound {
        eprintln!(
            "ladder: {:.1} s of work of its bound of {bound:.0} s (a budget of {:.0} s)",
            ladder.work, ladder.ladder_budget
        );
    }
    let accounting = KiCadWallAccounting::now(
        ladder.started.elapsed().as_secs_f64(),
        ladder.work,
        ladder.charged,
    );
    eprintln!("{}", accounting.line());
    result.wall_accounting = Some(accounting);
    result.kicad_checks_charged = ladder.checks_charged.checks;
    result.kicad_check_work_seconds = ladder.checks_charged.work();
    result.attempts_failed = std::mem::take(&mut ladder.failed);
    result.attempts = ladder.attempt_ledger();
    result.pin_lines = if config.pin_lines == Some(true) {
        Some("on: pin_lines true in the router config".to_string())
    } else {
        ladder.pin_lines_why.clone()
    };
    // What did not run matters only to a board left incomplete.
    if final_open.0 > 0 || final_open.1 > 0 {
        result.skipped = std::mem::take(&mut ladder.skipped);
    }
    // How whole the pours stayed, after every decision (it counts as no
    // work). A layout's own ladders (`kicad_kept` set) leave it to the
    // layout, which measures the board it keeps.
    // The source board's parse goes first: the measure parses and lowers
    // the board written (jetson: a 25 MB file, 240 MB parsed; the measure
    // was the run's peak with both held).
    drop(runner);
    drop(parsed);
    drop(source);
    crate::mem_profile::phase("pour measure");
    if config.kicad_kept.is_none() {
        // Where KiCad does not check the board, the pads the pour model
        // finds starved are connected solid (the project allowing it,
        // `solid_starved_thermals`), as KiCad's findings are on a checked
        // board below the ladder.
        let measured = measured_board(
            output_directory,
            board_id,
            config,
            config.skip_native_verification && config.solid_starved_thermals != Some(false),
        );
        result.pour_quality = measured.pours;
        result.predicted_starved_thermals = measured.starved;
        result.solid_by_model = measured.solidified;
    }
    let report_path = output_directory.join("board-router.json");
    crate::write_atomically(
        &report_path,
        serde_json::to_string_pretty(&result)
            .map_err(|error| error.to_string())?
            .as_bytes(),
    )?;
    let published = publish_new_route(output_directory, final_directory);
    if published.is_err() {
        let _ = fs::remove_dir_all(output_directory);
    }
    published?;
    Ok(result)
}

fn occupied_route_output(output: &Path) -> String {
    crate::exit::input_error(format!(
        "output directory {} already exists; give a new one",
        output.display()
    ))
}

fn check_route_output(output: &Path) -> Result<(), String> {
    match fs::symlink_metadata(output) {
        Ok(_) => Err(occupied_route_output(output)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("failed to inspect {}: {error}", output.display())),
    }
}

pub(super) fn publish_new_route(stage: &Path, output: &Path) -> Result<(), String> {
    // Reserve the destination with one exclusive mkdir. If another writer
    // already published (or made a reservation), neither route touches it.
    fs::create_dir(output).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            occupied_route_output(output)
        } else {
            format!("failed to reserve {}: {error}", output.display())
        }
    })?;
    if let Err(error) = fs::rename(stage, output) {
        let _ = fs::remove_dir(output);
        return Err(format!("failed to publish {}: {error}", output.display()));
    }
    Ok(())
}

#[cfg(test)]
mod output_tests {
    use super::*;

    #[test]
    fn routing_refuses_an_existing_directory_even_when_it_is_the_source() {
        let root = temporary_next_to(&std::env::temp_dir().join("pcb-maker-route-output"));
        let source = root.join("source");
        let occupied = root.join("occupied");
        for directory in [&source, &occupied] {
            fs::create_dir_all(directory).unwrap();
            fs::write(directory.join("marker"), directory.display().to_string()).unwrap();
        }
        for directory in [&source, &occupied] {
            let error =
                route_kicad_board(&source, "board", directory, &Default::default()).unwrap_err();
            assert!(crate::exit::is_input_error(&error), "{error}");
            assert!(error.contains("already exists"));
            assert_eq!(
                fs::read_to_string(directory.join("marker")).unwrap(),
                directory.display().to_string()
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn concurrent_route_publications_have_one_winner() {
        let root = temporary_next_to(&std::env::temp_dir().join("pcb-maker-route-race"));
        let stages = [root.join("stage-a"), root.join("stage-b")];
        let output = root.join("output");
        for stage in &stages {
            fs::create_dir_all(stage).unwrap();
            fs::write(stage.join("marker"), stage.display().to_string()).unwrap();
        }
        let barrier = std::sync::Barrier::new(2);
        let results = std::thread::scope(|scope| {
            stages
                .each_ref()
                .map(|stage| {
                    let barrier = &barrier;
                    let output = &output;
                    scope.spawn(move || {
                        barrier.wait();
                        publish_new_route(stage, output)
                    })
                })
                .map(|run| run.join().unwrap())
        });
        let winner = results.iter().position(Result::is_ok).unwrap();
        assert!(
            results[1 - winner]
                .as_ref()
                .unwrap_err()
                .contains("already exists")
        );
        assert_eq!(
            fs::read_to_string(output.join("marker")).unwrap(),
            stages[winner].display().to_string()
        );
        assert!(stages[1 - winner].join("marker").is_file());
        fs::remove_dir_all(root).unwrap();
    }
}

/// The ladder's runner on a KiCad board (`LadderRunner`): the rungs'
/// boards lowered from `parsed`, every attempt routed from the project in
/// `source_directory`.
struct KiCadRunner<'a> {
    parsed: &'a Expr,
    /// What the first lowering kept of the board's own copper
    /// (`keep_existing_copper`).
    kept: std::sync::OnceLock<KiCadKeptCopper>,
    layer_names: Vec<String>,
    source_directory: &'a Path,
    board_id: &'a str,
    memory_mb: Option<f64>,
    shared_reuse_check: bool,
    capture_reuse_refill: bool,
    attempted_partial_reuse_check: std::sync::atomic::AtomicBool,
    /// The work of one lowering of `parsed` (`lowering_work`).
    lowering_work: f64,
}

impl LadderRunner for KiCadRunner<'_> {
    type Board = core::Board;
    type Probe = core::router::Router;
    type Routed = core::RoutingResult;
    type Hold = core::router::StaticMapsHold;

    fn lower(
        &self,
        attempt: &KiCadBoardRouterConfig,
        connect: bool,
    ) -> Result<core::Board, String> {
        let mut board = lower(self.parsed, attempt, connect)?.board;
        // The board's own tracks and vias: what they join is connected.
        let kept = super::kept::keep_for_route(&mut board, self.parsed, attempt);
        super::native_kept::protect_planes(&mut board, attempt);
        let _ = self.kept.set(kept);
        if attempt.diff_pairs_on() {
            plan_pairs(&mut board, attempt);
        }
        Ok(board)
    }

    fn size(&self, board: &core::Board) -> (usize, usize) {
        (
            board.layer_count,
            board
                .nets
                .iter()
                .map(|net| net.terminals.len().saturating_sub(1))
                .sum(),
        )
    }

    fn build(
        &self,
        board: &core::Board,
        attempt: &KiCadBoardRouterConfig,
        quiet: bool,
    ) -> core::router::Router {
        let mut config = core_config(attempt);
        config.verbose = config.verbose && !quiet;
        core::router::Router::new(board, &config)
    }

    fn hold(
        &self,
        board: &core::Board,
        attempt: &KiCadBoardRouterConfig,
    ) -> core::router::StaticMapsHold {
        core::router::hold_static_maps(board, &core_config(attempt))
    }

    fn hold_key(&self, hold: &core::router::StaticMapsHold) -> Option<u128> {
        hold.key()
    }

    fn statics_key(&self, board: &core::Board, attempt: &KiCadBoardRouterConfig) -> Option<u128> {
        core::router::static_maps_key(board, &core_config(attempt))
    }

    fn maps_mb(&self, router: &core::router::Router) -> Option<f64> {
        maps_mb_of(&router.memory_report())
    }

    fn statics_mb(&self, router: &core::router::Router) -> Option<f64> {
        statics_mb_of(&router.memory_report())
    }

    fn probe(&self, router: &mut core::router::Router, work: f64, mode: usize) -> usize {
        let unfinished = router.probe(work);
        // Experiment hook (the ladder's judge):
        // the probe's other statistics.
        if std::env::var_os("PCB_LADDER_STATS").is_some() {
            let labels = router.congestion_labels();
            let nets = labels.net_routable.len();
            let routable = |net: usize| labels.net_routable[net];
            let incomplete = (0..nets)
                .filter(|net| routable(*net) && !labels.net_complete[*net])
                .count();
            let conflicted = (0..nets)
                .filter(|net| routable(*net) && labels.net_conflicted[*net])
                .count();
            // Nets conflicted or incomplete; the rest of `unfinished` is
            // pour pads the pour does not reach yet.
            let either = (0..nets)
                .filter(|net| {
                    routable(*net) && (labels.net_conflicted[*net] || !labels.net_complete[*net])
                })
                .count();
            let stranded = unfinished.saturating_sub(either);
            eprintln!(
                "ladder stats: rung {mode} unfinished {unfinished} conflicted {conflicted} incomplete {incomplete} nets {either} stranded {stranded}"
            );
        }
        unfinished
    }

    fn work(&self, router: &core::router::Router) -> RouterWork {
        RouterWork {
            expansions: router.expansions(),
            first_iteration_expansions: router.first_iteration_expansions(),
            pour: router.pour_work(),
            build: router.build_work(),
            shared: router.shared_build(),
        }
    }

    fn lowering_work(&self, _: &core::Board) -> f64 {
        self.lowering_work
    }

    fn speak(&self, router: &mut core::router::Router, attempt: &KiCadBoardRouterConfig) {
        router.config_mut().verbose = core_config(attempt).verbose;
    }

    fn resume(
        &self,
        mut router: core::router::Router,
        limits: ResumeLimits,
    ) -> (core::RoutingResult, RouterWork) {
        // The continuation's limits are search work (the ladder's shares
        // by the routers' proportion of search), whatever the probe's.
        router.config_mut().limits_count_all = false;
        router.config_mut().run_work = Some(limits.run_work);
        if let Some(deadline) = limits.deadline_work {
            router.config_mut().deadline_work = Some(deadline);
        }
        let routed = router.resume(limits.negotiation);
        let work = self.work(&router);
        (routed, work)
    }

    fn write(
        &self,
        board: &core::Board,
        routed: core::RoutingResult,
        attempt: &KiCadBoardRouterConfig,
        directory: &Path,
        routing_seconds: f64,
    ) -> Result<KiCadBoardRouterResult, String> {
        write_attempt(
            self.parsed.clone(),
            board,
            routed,
            &self.layer_names,
            self.source_directory,
            self.board_id,
            directory,
            attempt,
            [0.0, routing_seconds],
        )
    }

    fn route(
        &self,
        directory: &Path,
        attempt: &KiCadBoardRouterConfig,
        connect: bool,
    ) -> Result<KiCadBoardRouterResult, String> {
        route_kicad_board_once(
            self.source_directory,
            self.board_id,
            directory,
            attempt,
            connect,
        )
    }

    fn route_lowered(
        &self,
        directory: &Path,
        attempt: &KiCadBoardRouterConfig,
        connect: bool,
        board: core::Board,
    ) -> Result<KiCadBoardRouterResult, String> {
        route_kicad_board_lowered(
            self.source_directory,
            self.board_id,
            directory,
            attempt,
            connect,
            Some((board, self.lowering_work)),
        )
    }

    fn check(
        &self,
        result: &mut KiCadBoardRouterResult,
        directory: &Path,
    ) -> Result<usize, String> {
        let partial = self.shared_reuse_check
            && router_open(result) == 0
            && !self
                .attempted_partial_reuse_check
                .swap(true, std::sync::atomic::Ordering::Relaxed);
        check_attempt(
            result,
            directory,
            self.board_id,
            self.shared_reuse_check,
            partial,
            partial && self.capture_reuse_refill && result.routable_connections == 0,
        )
    }

    fn starved(&self, directory: &Path) -> usize {
        starved_thermals(directory)
    }

    fn memory_limits(&self) -> MemoryLimits {
        MemoryLimits::read(self.memory_mb)
    }

    fn probe_open_pads(&self, router: &core::router::Router) -> Vec<String> {
        router.unfinished_pads(super::ladder::OPEN_PAD_NEAR)
    }

    fn missed_row_pads(&self, attempt: &KiCadBoardRouterConfig) -> Vec<String> {
        let Ok(board) = lower(self.parsed, attempt, true).map(|lowered| lowered.board) else {
            return Vec::new();
        };
        core::pin_lines::missed_exit_pads(&board, &core_config(attempt).pitches)
    }

    fn pour_loss(&self, directory: &Path, attempt: &KiCadBoardRouterConfig) -> Option<f64> {
        match measure_pours(directory, self.board_id, attempt) {
            Ok(pours) if !pours.is_empty() => Some(pour_loss(&pours)),
            Ok(_) => None,
            Err(error) => {
                eprintln!("pours not measured for the ranking: {error}");
                None
            }
        }
    }
}

/// Routes `board` with seeds `first..first + count` in parallel (seed 0 is
/// the deterministic order) and returns the best result, with the largest
/// router's lattice maps in megabytes (`route_measured`).
pub(super) fn route_seeds(
    board: &core::Board,
    config: &core::Config,
    first: u64,
    count: usize,
    side_by_side: usize,
) -> (core::RoutingResult, f64) {
    // In waves of `side_by_side` (memory), in seed order.
    let seeds: Vec<u64> = (first..first + count.max(1) as u64).collect();
    // The seeds' static maps, held before they start side by side: built
    // once (or held by the ladder already), and shared (the ladder
    // charges the kept seed's own maps once a seed and the shared parts
    // of its build once, `Ladder::lattice_charge`).
    let _held = core::router::hold_static_maps(board, config);
    let mut results: Vec<(Option<u64>, core::RoutingResult)> = Vec::new();
    let mut maps_mb = 0.0f64;
    for wave in seeds.chunks(side_by_side.max(1)) {
        let routed: Vec<(Option<u64>, (core::RoutingResult, f64))> = std::thread::scope(|scope| {
            let handles: Vec<_> = wave
                .iter()
                .map(|&index| {
                    let mut seeded = config.clone();
                    seeded.seed = (index > 0).then_some(index);
                    seeded.verbose = config.verbose && index == first;
                    scope.spawn(move || (seeded.seed, route_measured(board, &seeded)))
                })
                .collect();
            handles
                .into_iter()
                // A seed's panic is the round's, with its own message.
                .map(|handle| {
                    handle
                        .join()
                        .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
                })
                .collect()
        });
        for (seed, (result, maps)) in routed {
            maps_mb = maps_mb.max(maps);
            results.push((seed, result));
        }
    }
    let key = |result: &core::RoutingResult| {
        let open: usize = result
            .status
            .iter()
            .map(|status| match status {
                core::NetStatus::Partial {
                    unconnected_terminals,
                } => *unconnected_terminals,
                core::NetStatus::Unreachable => 1,
                _ => 0,
            })
            .sum::<usize>()
            + core::verify(board, &result.routes).len();
        let vias: usize = result.routes.iter().map(|route| route.vias.len()).sum();
        let length: f64 = result
            .routes
            .iter()
            .flat_map(|route| route.segments.iter())
            .map(|segment| distance_squared(segment.start, segment.end).sqrt())
            .sum();
        (open, vias, length)
    };
    let scored: Vec<_> = results
        .into_iter()
        .map(|(seed, result)| (key(&result), seed, result))
        .collect();
    for (score, seed, _) in &scored {
        eprintln!(
            "seed {seed:?}: {} open, {} vias, {:.0} mm",
            score.0, score.1, score.2
        );
    }
    let best = scored
        .into_iter()
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .expect("at least one seed")
        .2;
    (best, maps_mb)
}

/// The core router configuration for a KiCad configuration.
/// The nets of the project's `length` rules with a maximum, each with the
/// least maximum of its rules (`KiCadBoardRouterConfig::length_rules`, with
/// `length_matching`): `None` without one.
pub fn length_bounded_nets(
    config: &KiCadBoardRouterConfig,
) -> Option<std::sync::Arc<BTreeMap<String, f64>>> {
    if !config.length_matching_on() {
        return None;
    }
    let mut nets: BTreeMap<String, f64> = BTreeMap::new();
    for rule in &config.length_rules {
        let (true, Some(max)) = (rule.constraint == "length", rule.max) else {
            continue;
        };
        for member in &rule.nets {
            let bound = nets.entry(member.net.clone()).or_insert(max);
            *bound = bound.min(max);
        }
    }
    (!nets.is_empty()).then(|| std::sync::Arc::new(nets))
}

/// The nets of the project's `length` rules with a minimum, each with the
/// largest minimum of its rules (`KiCadBoardRouterConfig::length_rules`,
/// with `length_matching`): `None` without one.
pub fn length_floor_nets(
    config: &KiCadBoardRouterConfig,
) -> Option<std::sync::Arc<BTreeMap<String, f64>>> {
    if !config.length_matching_on() {
        return None;
    }
    let mut nets: BTreeMap<String, f64> = BTreeMap::new();
    for rule in &config.length_rules {
        let (true, Some(min)) = (rule.constraint == "length", rule.min) else {
            continue;
        };
        if min <= 0.0 {
            continue;
        }
        for member in &rule.nets {
            let bound = nets.entry(member.net.clone()).or_insert(min);
            *bound = bound.max(min);
        }
    }
    (!nets.is_empty()).then(|| std::sync::Arc::new(nets))
}

pub fn core_config(config: &KiCadBoardRouterConfig) -> core::Config {
    let mut router_config = core::Config {
        verbose: true,
        deadline: config.deadline,
        deadline_work: config.router_deadline_work,
        net_rules: config.net_rules.clone(),
        limits_count_all: config.limits_count_all,
        ..core::Config::default()
    };
    // The tuning group's core fields, each to the core's field of its name.
    config.tuning.apply(&mut router_config);
    router_config.run_work = config.run_work;
    if let Some(seconds) = config.cleanup_seconds {
        router_config.cleanup_seconds = router_config.cleanup_seconds.min(seconds);
    }
    if let Some(iterations) = config.maximum_iterations {
        router_config.max_iterations = iterations;
    }
    if let Some(seconds) = config.tuning.negotiation_seconds {
        // A budget given in seconds is turned into work (search
        // expansions), so that results do not depend on the machine's
        // load; the clock stays as a guard.
        router_config.negotiation_expansions = core::router::negotiation_expansions(seconds);
        router_config.negotiation_seconds = seconds * core::router::guard();
        // The polish after it may not take longer than the negotiation was
        // allowed.
        router_config.via_reduction_seconds = seconds.min(300.0);
    } else {
        // The router's default budget, in work too: left in seconds it was
        // the only limit of an attempt the ladder repeats from a probed
        // rung (its seeds, the narrow-signal and relaxed-clearance steps),
        // and video's narrow-signal attempt stopped at 900 s of wall clock
        // wherever the load had brought it (1124 s of work on one run).
        let seconds = router_config.negotiation_seconds;
        router_config.negotiation_expansions = core::router::negotiation_expansions(seconds);
        router_config.negotiation_seconds = seconds * core::router::guard();
    }
    // The nets a `length` rule bounds from above are shortened where they
    // come out over it (`Config::length_bounded`; docs/router.md, "Length
    // and skew rules"): the meanders lengthen a net, this shortens one.
    router_config.length_bounded = length_bounded_nets(config);
    core_layer_preferences(config, &mut router_config);
    if let Some(pin_lines) = config.pin_lines {
        router_config.pin_lines = if pin_lines {
            core::pin_lines::Lines::Exits
        } else {
            core::pin_lines::Lines::Off
        };
    }
    if let Some(minimum) = config.min_resolved_spokes {
        router_config.min_spokes = minimum;
    }
    if let Some(exclusive) = config.exclusive_planes {
        router_config.exclusive_planes = exclusive;
    }
    if let Some(cost) = config.plane_cut_cost {
        router_config.plane_cut_cost = cost;
    }
    router_config
}

/// The final model check of the emitted copper keeps scoped clearances
/// and layer width floors. Copper between tracks of the two conductors of
/// a kept pair uses their gap for the base clearance.
pub(crate) fn check_copper(
    board: &core::Board,
    routes: &[core::NetRoute],
    config: &KiCadBoardRouterConfig,
) -> Vec<core::Violation> {
    let track_gaps = &board.attachment.verified_pair_track_gaps;
    match config
        .net_rules
        .as_deref()
        .filter(|rules| !rules.layer_widths.is_empty() || !rules.clearances.is_empty())
    {
        Some(rules) => {
            let (split, class_rules) = core::rules::ClassRules::split(board, rules);
            core::verify::verify_with_track_gaps(&split, routes, Some(&class_rules), track_gaps)
        }
        None => core::verify::verify_with_track_gaps(board, routes, None, track_gaps),
    }
}

/// Writes `pcb` (with its copper) as the project in `output_directory`,
/// verifies it natively unless told not to, and builds the report.
#[allow(clippy::too_many_arguments)]
pub fn finish_routed_board(
    pcb: &Expr,
    board: &core::Board,
    result: &core::RoutingResult,
    nets: Vec<KiCadBoardRouterNet>,
    layer_names: &[String],
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    config: &KiCadBoardRouterConfig,
    timings: [f64; 2],
    capture_layout_refill: bool,
) -> Result<KiCadBoardRouterResult, String> {
    let verify_started = std::time::Instant::now();
    let violations = check_copper(board, &result.routes, config);
    let verify_seconds = verify_started.elapsed().as_secs_f64();
    if output_directory.exists() {
        return Err(format!(
            "output directory {} already exists",
            output_directory.display()
        ));
    }
    copy_directory_tree(source_directory, output_directory)?;
    let output_board = output_directory.join(format!("{board_id}.kicad_pcb"));
    fs::write(&output_board, format!("{}\n", encode(pcb)))
        .map_err(|error| format!("failed to write {}: {error}", output_board.display()))?;
    let native_started = std::time::Instant::now();
    let (native, checked_layout_refill, checks) = if config.skip_native_verification {
        (None, None, 0)
    } else if capture_layout_refill {
        let (report, refill, checks) =
            verification::verify_layout_rung(output_directory, board_id)?;
        (Some(report), refill, checks)
    } else {
        (
            Some(verify_materialized_rung(output_directory, board_id)?),
            None,
            0,
        )
    };
    let native_verification_seconds = native_started.elapsed().as_secs_f64();
    let drc_cache = crate::drc_cache_counts();
    let (lowerings, lowering_total) = lowering_totals();
    let (builds, build_total) = core::router::build_totals();
    eprintln!(
        "board check: internal verification {verify_seconds:.1}s, KiCad {} (lowering {:.1}s, routing {:.1}s); drc_cache: {{calls {}, hits {}}}; so far {lowerings} lowerings {lowering_total:.1}s, {builds} lattices {build_total:.1}s",
        if native.is_some() {
            format!("{native_verification_seconds:.1}s")
        } else {
            "not run".to_string()
        },
        timings[0],
        timings[1],
        drc_cache.calls,
        drc_cache.hits
    );
    let routable: Vec<_> = nets.iter().filter(|net| net.terminals >= 2).collect();
    let report = KiCadBoardRouterResult {
        board_id: board_id.into(),
        route_reuse: None,
        closed_reuse_drc: None,
        checked_layout_refill,
        generated_pad_leaf_ids: crate::dangling_repair::generated_pad_leaf_ids(
            pcb,
            board,
            result,
            layer_names,
            &source_directory.join(format!("{board_id}.kicad_pcb")),
        ),
        routable_connections: routable.len(),
        routed_connections: routable.iter().filter(|net| net.status == "routed").count(),
        unconnected_terminals: nets.iter().map(|net| net.unconnected_terminals).sum(),
        vias: nets.iter().map(|net| net.vias).sum(),
        length_mm: nets.iter().map(|net| net.length_mm).sum(),
        saved_copper: Some(pcb_kicad_file::board_stats::saved_copper(pcb)?),
        input_connectivity: None,
        grid_pitch_mm: result.grid.pitch,
        grid_nodes: [result.grid.nx, result.grid.ny],
        iterations: result.iterations,
        searches: result.searches,
        expansions: result.expansions,
        lowering_seconds: timings[0],
        routing_seconds: timings[1],
        internal_verification_seconds: 0.0,
        native_verification_seconds,
        internal_violations: violations
            .iter()
            .map(|violation| KiCadBoardRouterViolation {
                connection: board.nets[violation.net as usize].name.clone(),
                other: violation.other.clone(),
                layer: layer_names[violation.layer].clone(),
                at: violation.at,
                required_mm: violation.required,
                actual_mm: violation.actual,
            })
            .collect(),
        native,
        native_candidate_errors: None,
        model_precedes_additive_repair: false,
        open_repair: None,
        model_precedes_generated_pad_via_repair: false,
        model_precedes_body_near_grid_retry: false,
        pours: String::new(),
        nets,
        congestion: result.congestion.clone(),
        grid_origin: result.grid.origin,
        pin_swaps: None,
        diagnostics: KiCadRoutingDiagnostics {
            starved_thermals: starved_thermal_diagnostics(output_directory),
            ..diagnostics(board, result, layer_names)
        },
        cut: Vec::new(),
        work_seconds: 0.0,
        kicad_check_work_seconds: 0.0,
        kicad_checks_charged: checks,
        skipped: Vec::new(),
        neck_repair: None,
        rules: KiCadRulesSummary::of(board, config),
        maps_mb: 0.0,
        work_bound_seconds: None,
        memory_limits: String::new(),
        attempts_failed: Vec::new(),
        manual_spokes_work_seconds: result.manual_spokes_work,
        first_iteration_expansions: result.first_iteration_expansions,
        pour_work_seconds: result.pour_work,
        build_work_seconds: result.build_work,
        shared_build: result.shared_build,
        lowering_work_seconds: 0.0,
        wall_accounting: None,
        kept_copper: None,
        // What the via-in-pad rule did, from the board without its vias
        // (the written board holds them; route mode replaces this with
        // the plan of its input, whose own vias stay).
        vias_in_pads: {
            let mut bare = pcb.clone();
            if let Expr::List(items) = &mut bare {
                items.retain(|item| item.head() != Some("via"));
            }
            Some(plan_vias_in_pads(&bare, config).report)
                .filter(|report| *report != KiCadViaInPadReport::default())
        },
        diff_pairs: None,
        lengths: Vec::new(),
        length_groups: Vec::new(),
        warnings: input_warnings(pcb),
        pour_quality: Vec::new(),
        pour_loss: None,
        predicted_starved_thermals: Vec::new(),
        solid_by_model: Vec::new(),
        solid_starved: None,
        negotiation_stop: result.negotiation_stop.to_string(),
        attempts: Vec::new(),
        pin_lines: (config.pin_lines == Some(true))
            .then(|| "on: pin_lines true in the router config".to_string()),
        pin_rows_missed: None,
    };
    let report_path = output_directory.join("board-router.json");
    fs::write(
        &report_path,
        serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("failed to write {}: {error}", report_path.display()))?;
    Ok(report)
}

/// Lays tracks over KiCad's connection_width necks on the finished board
/// in `directory` (`necks::repair_connection_width`) and, when the board
/// changed, takes its new native check and starved thermals.
/// Returns the KiCad runs it made: its DRC checks and, when it repaired
/// anything, KiCad's fill of a scratch copy (each a check's work,
/// `check_work`). `max_checks`: the KiCad runs its work may take (a
/// layout's work left over a check's work); with fewer than
/// `NECK_MIN_CHECKS` the repair does not run, and the note says so.
pub fn repair_necks(
    result: &mut KiCadBoardRouterResult,
    directory: &Path,
    board_id: &str,
    config: &KiCadBoardRouterConfig,
    max_checks: Option<usize>,
) -> Result<usize, String> {
    if config.skip_native_verification {
        return Ok(0);
    }
    let calls = crate::drc_cache_counts().calls;
    let mut fills = 0;
    // First the widened supply tracks KiCad's check names, back at their
    // class's width where that removes errors (`necks/widened.rs`): one
    // check of the ones paid for.
    let mut max_checks = max_checks;
    if let Some(narrowing) =
        crate::necks::narrow_widened_supplies(directory, board_id, config, max_checks)?
    {
        max_checks = max_checks.map(|checks| checks.saturating_sub(1));
        if narrowing.kept {
            result.saved_copper = Some(pcb_kicad_file::board_stats::inspect_kicad_saved_copper(
                &directory.join(format!("{board_id}.kicad_pcb")),
            )?);
            result.native = Some(verify_materialized_rung(directory, board_id)?);
            result.diagnostics.starved_thermals = starved_thermal_diagnostics(directory);
        }
    }
    if let Some(repair) =
        crate::necks::repair_connection_width(directory, board_id, config, max_checks)?
    {
        fills = repair.kicad_fills + repair.round_contact_native_checks;
        if repair.kept {
            result.saved_copper = Some(pcb_kicad_file::board_stats::inspect_kicad_saved_copper(
                &directory.join(format!("{board_id}.kicad_pcb")),
            )?);
            result.native = Some(if repair.round_contact.is_some() {
                read_typed_json(&directory.join("verification.json"))?
            } else {
                verify_materialized_rung(directory, board_id)?
            });
            result.diagnostics.starved_thermals = starved_thermal_diagnostics(directory);
        }
        result.neck_repair = Some(repair);
    }
    let checks = crate::drc_cache_counts().calls.saturating_sub(calls) as usize;
    NECK_CHECKS.fetch_add(checks, std::sync::atomic::Ordering::Relaxed);
    Ok(checks + fills)
}

/// KiCad checks the neck repair ran in this process (`repair_necks`).
static NECK_CHECKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many KiCad checks the neck repair ran in this process.
pub fn neck_checks() -> usize {
    NECK_CHECKS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Number of `starved_thermal` findings in the directory's native DRC report.
pub fn starved_thermals(directory: &Path) -> usize {
    let Ok(text) = fs::read_to_string(directory.join("drc.json")) else {
        return 0;
    };
    let Ok(report) = serde_json::from_str::<serde_json::Value>(&text) else {
        return 0;
    };
    report["violations"].as_array().map_or(0, |violations| {
        violations
            .iter()
            .filter(|violation| violation["type"].as_str() == Some("starved_thermal"))
            .count()
    })
}

/// How near a finding's point a pad of its label must lie to be the pad
/// it names (KiCad's DRC report gives the pad's position to a micron or
/// better; the router's anchor is the pad's position in the board file).
pub(crate) const SOLID_PAD_MATCH_MM: f64 = 0.005;

/// A pad the solid step connects solid: its footprint's reference and its
/// number, and where KiCad's findings or the pour model put the starved
/// pads of that label (board coordinates). Without a point, every pad of
/// the label.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SolidPad {
    pub reference: String,
    pub number: String,
    pub at: Vec<[f64; 2]>,
}

/// What `set_pads_solid` changed: the pads given `(zone_connect 2)`, and
/// the labels (`REF.NUMBER`) it set whole because a point matched no pad
/// of theirs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SolidChange {
    pub pads: usize,
    pub whole: Vec<String>,
}

/// Each footprint pad of `pcb` with its footprint's reference, its number
/// and its position on the board (None where an `at` form does not read).
fn pads_on_board(pcb: &Expr) -> Vec<(String, String, Option<[f64; 2]>)> {
    let mut pads = Vec::new();
    for footprint in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let reference = footprint_reference(footprint).unwrap_or_default();
        let footprint_at = form_at(footprint).ok();
        for pad in footprint
            .children()
            .iter()
            .filter(|child| child.head() == Some("pad"))
        {
            let number = pad
                .children()
                .get(1)
                .and_then(Expr::atom)
                .unwrap_or("")
                .to_string();
            pads.push((reference.clone(), number, pad_position(footprint_at, pad)));
        }
    }
    pads
}

/// A footprint pad's position on the board: the footprint's place plus
/// the pad's, turned by the footprint's angle (Y down: a positive angle
/// turns clockwise, `copper_geometry::lower_pad`).
fn pad_position(footprint_at: Option<[f64; 3]>, pad: &Expr) -> Option<[f64; 2]> {
    let footprint_at = footprint_at?;
    let pad_at = form_at(pad).ok()?;
    let offset = crate::geometry::rotate_vector([pad_at[0], pad_at[1]], -footprint_at[2]);
    Some([footprint_at[0] + offset[0], footprint_at[1] + offset[1]])
}

/// Gives the pads `pads` names KiCad's solid zone connection (`(zone_connect
/// 2)`, replacing their own), per pad: of a label (reference and number)
/// only the pads within `SOLID_PAD_MATCH_MM` of one of its points, so that
/// on a panel of copies, or on an exposed pad with thermal vias of its
/// number, the pads not starved keep their relief (0xCB's panel: one
/// starved via of U3.45 made all 60 pads of the label solid until
/// 2026-10-26). KiCad resolves the connection per pad (`EvalZoneConnection`:
/// the pad's own first), so one pad's setting is enough. A label without
/// points, or with a point no pad of it lies at (a pad whose position does
/// not read, a finding's point off the pad's), falls back to all its pads,
/// as before; those labels are in `whole`.
pub(crate) fn set_pads_solid(pcb: &mut Expr, pads: &[SolidPad]) -> SolidChange {
    let board_pads = pads_on_board(pcb);
    let near = |at: [f64; 2], point: [f64; 2]| {
        crate::geometry::distance_squared(at, point) <= SOLID_PAD_MATCH_MM * SOLID_PAD_MATCH_MM
    };
    // Per request, whether it falls back to its whole label.
    let whole: Vec<bool> = pads
        .iter()
        .map(|request| {
            request.at.is_empty()
                || request.at.iter().any(|point| {
                    !board_pads.iter().any(|(reference, number, at)| {
                        *reference == request.reference
                            && *number == request.number
                            && at.is_some_and(|at| near(at, *point))
                    })
                })
        })
        .collect();
    let mut change = SolidChange::default();
    for (request, whole) in pads.iter().zip(&whole) {
        let label = format!("{}.{}", request.reference, request.number);
        if *whole && !change.whole.contains(&label) {
            change.whole.push(label);
        }
    }
    let Expr::List(items) = pcb else {
        return change;
    };
    for footprint in items
        .iter_mut()
        .filter(|item| item.head() == Some("footprint"))
    {
        let reference = footprint_reference(footprint).unwrap_or_default();
        let footprint_at = form_at(footprint).ok();
        let Expr::List(children) = footprint else {
            continue;
        };
        for pad in children
            .iter_mut()
            .filter(|child| child.head() == Some("pad"))
        {
            let number = pad
                .children()
                .get(1)
                .and_then(Expr::atom)
                .unwrap_or("")
                .to_string();
            let at = pad_position(footprint_at, pad);
            let solid = pads.iter().zip(&whole).any(|(request, whole)| {
                request.reference == reference
                    && request.number == number
                    && (*whole
                        || at.is_some_and(|at| request.at.iter().any(|point| near(at, *point))))
            });
            // A pad solid already is no change (a later round of the solid
            // step finds it starved still: nothing more to try for it).
            let already = pad
                .child("zone_connect")
                .and_then(|form| form.children().get(1))
                .and_then(Expr::atom)
                == Some("2");
            if !solid || already {
                continue;
            }
            if let Expr::List(fields) = pad {
                fields.retain(|field| field.head() != Some("zone_connect"));
                fields.push(Expr::List(vec![
                    Expr::Atom("zone_connect".into()),
                    Expr::Atom("2".into()),
                ]));
                change.pads += 1;
            }
        }
    }
    change
}

/// The requests of `starved` (KiCad's findings): per label its findings'
/// points.
pub(crate) fn solid_pads_of_findings(starved: &[KiCadStarvedThermal]) -> Vec<SolidPad> {
    let mut pads: Vec<SolidPad> = Vec::new();
    for finding in starved {
        let text = &finding.pad;
        let (Some(number), Some(reference)) = (
            text.split("ad ")
                .nth(1)
                .and_then(|rest| rest.split(" [").next()),
            text.split(" of ")
                .nth(1)
                .and_then(|rest| rest.split(" on ").next()),
        ) else {
            continue;
        };
        add_solid_pad(&mut pads, reference, number, Some(finding.at));
    }
    pads
}

/// Adds `at` to the request of label (reference, number), or a request.
pub(crate) fn add_solid_pad(
    pads: &mut Vec<SolidPad>,
    reference: &str,
    number: &str,
    at: Option<[f64; 2]>,
) {
    let position = match pads
        .iter()
        .position(|pad| pad.reference == reference && pad.number == number)
    {
        Some(position) => position,
        None => {
            pads.push(SolidPad {
                reference: reference.to_string(),
                number: number.to_string(),
                at: Vec::new(),
            });
            pads.len() - 1
        }
    };
    if let Some(at) = at
        && !pads[position].at.contains(&at)
    {
        pads[position].at.push(at);
    }
}

/// The solid step's rounds at most (`solidify_starved_thermals`). A pad set
/// solid changes the fill, and a pad beside it can be starved only on the
/// board after that round: k30-SBC's J1.39 after J1.14 and its neighbours,
/// ghoul's RN3.3, then RN3.1 and RN3.2 of the same array (the designer
/// tier of 2026-11-06: one more round, then three, and nothing starved,
/// open or new; docs/router.md, "The solid step in rounds").
pub(crate) const SOLID_ROUNDS: usize = 4;

/// What the solid step needs of KiCad (`solid_rounds`): the check of a
/// board, and the best board so far to keep and go back to.
pub(super) trait SolidChecker {
    /// Makes `pcb` the board and checks it: KiCad's report and its starved
    /// thermals.
    fn check(
        &mut self,
        pcb: &Expr,
    ) -> Result<
        (
            crate::verification::VerificationReport,
            Vec<KiCadStarvedThermal>,
        ),
        String,
    >;
    /// Keeps the board as it is now (and its reports) as the best.
    fn keep(&mut self) -> Result<(), String>;
    /// Goes back to the board kept last (`keep`).
    fn restore(&mut self) -> Result<(), String>;
}

/// The checked board's files in its directory: `check` writes the board
/// and runs KiCad's check there, `keep` holds every file as it is,
/// `restore` puts them back (and removes the files written since).
struct BoardFiles<'a> {
    directory: &'a Path,
    board_id: &'a str,
    kept: Vec<(std::path::PathBuf, Vec<u8>)>,
}

impl SolidChecker for BoardFiles<'_> {
    fn check(
        &mut self,
        pcb: &Expr,
    ) -> Result<
        (
            crate::verification::VerificationReport,
            Vec<KiCadStarvedThermal>,
        ),
        String,
    > {
        let board_path = self.directory.join(format!("{}.kicad_pcb", self.board_id));
        fs::write(&board_path, format!("{}\n", encode(pcb)))
            .map_err(|error| format!("failed to write {}: {error}", board_path.display()))?;
        let after = verify_materialized_rung(self.directory, self.board_id)?;
        Ok((after, starved_thermal_diagnostics(self.directory)))
    }

    fn keep(&mut self) -> Result<(), String> {
        self.kept.clear();
        for entry in fs::read_dir(self.directory).map_err(|error| error.to_string())? {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path.is_file() {
                let bytes = fs::read(&path)
                    .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
                self.kept.push((path, bytes));
            }
        }
        Ok(())
    }

    fn restore(&mut self) -> Result<(), String> {
        for entry in fs::read_dir(self.directory).map_err(|error| error.to_string())? {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path.is_file() && !self.kept.iter().any(|(kept, _)| *kept == path) {
                fs::remove_file(&path)
                    .map_err(|error| format!("failed to remove {}: {error}", path.display()))?;
            }
        }
        for (path, bytes) in &self.kept {
            fs::write(path, bytes)
                .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
        }
        Ok(())
    }
}

/// `solid_starved_thermals` on a checked board: the pads KiCad finds
/// starved get `(zone_connect 2)` and the board is checked again, round
/// after round (`solid_rounds`, at most `SOLID_ROUNDS`); the best board
/// KiCad saw is kept (`solid_kept` against the best before). Returns the
/// KiCad checks it ran (0 to `SOLID_ROUNDS`). The layout runs it once, on
/// the board it keeps (its own attempts' comparisons count the starved
/// thermals as KiCad found them).
pub fn solidify_starved_thermals(
    result: &mut KiCadBoardRouterResult,
    output_directory: &Path,
    board_id: &str,
) -> Result<usize, String> {
    solidify_starved_thermals_in_rounds(result, output_directory, board_id, SOLID_ROUNDS)
}

fn solidify_starved_thermals_in_rounds(
    result: &mut KiCadBoardRouterResult,
    output_directory: &Path,
    board_id: &str,
    rounds: usize,
) -> Result<usize, String> {
    if rounds == 0 || solid_pads_of_findings(&result.diagnostics.starved_thermals).is_empty() {
        return Ok(0);
    }
    let board_path = output_directory.join(format!("{board_id}.kicad_pcb"));
    let text = fs::read_to_string(&board_path)
        .map_err(|error| format!("failed to read {}: {error}", board_path.display()))?;
    let mut pcb = parse(&text)?;
    let mut files = BoardFiles {
        directory: output_directory,
        board_id,
        kept: Vec::new(),
    };
    solid_rounds(result, &mut pcb, &mut files, rounds)
}

/// The solid step's rounds on `pcb`, the board `result` describes. Each
/// round sets the pads KiCad found starved on the board before it solid
/// (only pads not solid already: a round that changes nothing ends the
/// step) and has `checker` check the board. A solid pad changes the fill,
/// and the pads beside it may be starved only on the board after the
/// round (k30-SBC's J1.39; ghoul's RN3.3, whose round starves RN3.1 and
/// RN3.2 of the same array: one starved thermal for two, the next round
/// none), so a round whose board has no more unconnected items and no
/// finding more but starved thermals leads to the next, better than the
/// best board or not; a round with anything else new ends the step. The
/// board kept is the best KiCad saw (`solid_kept` against the best
/// before, the board before the step first). `result.solid_starved`
/// records every pad tried, whether the board kept has solid pads, the
/// rounds checked, the pads of the rounds after the kept board's (undone),
/// and KiCad's counts before the first round and on the last board
/// checked. Returns the checks run.
pub(super) fn solid_rounds(
    result: &mut KiCadBoardRouterResult,
    pcb: &mut Expr,
    checker: &mut dyn SolidChecker,
    rounds: usize,
) -> Result<usize, String> {
    let counts = |report: Option<&crate::verification::VerificationReport>| {
        report.map_or([0, 0], |report| {
            [
                report.selected_net_unconnected_items,
                report.drc_design_violations,
            ]
        })
    };
    let spokes = counts(result.native.as_ref());
    let mut checks = 0;
    let mut record: Option<KiCadSolidStarved> = None;
    // The best board's report, starved thermals and the board itself; the
    // pads of the rounds after it.
    let mut best = (
        result.native.clone(),
        result.diagnostics.starved_thermals.clone(),
    );
    let mut best_pcb = pcb.clone();
    let mut after_best: Vec<String> = Vec::new();
    // The board the next round starts from.
    let mut current = best.clone();
    let mut kept_once = false;
    for round in 1..=rounds {
        let starved = solid_pads_of_findings(&current.1);
        if starved.is_empty() {
            break;
        }
        let mut next = pcb.clone();
        let change = set_pads_solid(&mut next, &starved);
        if !change.whole.is_empty() {
            eprintln!(
                "starved pads not found at KiCad's points: all pads of {} connected solid",
                change.whole.join(", ")
            );
        }
        let changed = change.pads;
        if changed == 0 {
            break;
        }
        if !kept_once {
            // The board before the step, to go back to.
            checker.keep()?;
            kept_once = true;
        }
        // As the verdict names the starved pads (`starved_pad`).
        let names: Vec<String> = current
            .1
            .iter()
            .map(|finding| crate::board_router::starved_pad(finding).pad)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let (after, starved_after) = checker.check(&next)?;
        checks += 1;
        let record = record.get_or_insert_with(|| KiCadSolidStarved {
            unconnected: [spokes[0], 0],
            findings: [spokes[1], 0],
            ..KiCadSolidStarved::default()
        });
        for name in &names {
            if !record.pads.contains(name) {
                record.pads.push(name.clone());
            }
        }
        record.pads.sort();
        record.rounds = round;
        let solid = counts(Some(&after));
        record.unconnected[1] = solid[0];
        record.findings[1] = solid[1];
        let before = counts(current.0.as_ref());
        // Nothing new but starved thermals: the findings grew by no more
        // than the starved thermals did.
        let only_thermals = solid[0] <= before[0]
            && solid[1] as i64 - before[1] as i64
                <= starved_after.len() as i64 - current.1.len() as i64;
        if solid_kept(best.0.as_ref(), &after) {
            best = (Some(after.clone()), starved_after.clone());
            best_pcb = next.clone();
            after_best.clear();
            checker.keep()?;
            record.kept = true;
            eprintln!(
                "{changed} starved pads connected solid (round {round}): kept, {} starved thermals left",
                starved_after.len()
            );
        } else {
            after_best.extend(names.iter().cloned());
            eprintln!(
                "{changed} starved pads connected solid (round {round}): not better ({} unconnected, {} findings; best {}, {}){}",
                solid[0],
                solid[1],
                counts(best.0.as_ref())[0],
                counts(best.0.as_ref())[1],
                if only_thermals {
                    ", only starved thermals moved: on"
                } else {
                    ""
                }
            );
        }
        if !only_thermals {
            break;
        }
        current = (Some(after), starved_after);
        *pcb = next;
    }
    if let Some(record) = &mut record {
        if !after_best.is_empty() {
            checker.restore()?;
        }
        after_best.sort();
        after_best.dedup();
        record.undone = after_best;
        result.native = best.0;
        result.diagnostics.starved_thermals = best.1;
        *pcb = best_pcb;
        result.solid_starved = Some(record.clone());
    }
    Ok(checks)
}

/// Whether the board with its starved pads solid is kept: KiCad finds no
/// more unconnected items on it and fewer findings than on the board
/// before (the starved thermals gone, nothing new in their place).
pub(super) fn solid_kept(
    before: Option<&crate::verification::VerificationReport>,
    after: &crate::verification::VerificationReport,
) -> bool {
    before.is_none_or(|before| {
        after.selected_net_unconnected_items <= before.selected_net_unconnected_items
            && after.drc_design_violations < before.drc_design_violations
    })
}
