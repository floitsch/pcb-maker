// Copyright (C) 2026 Florian Loitsch.

//! `layout-kicad-board` on an outline the tool sizes (`"outline": {}`
//! alone): the compact size first, the designers' size where the layout
//! on it does not end complete (`pcb_kicad::compact_outline`).
//!
//! The attempt on the compact size is this process's own layout, with
//! `ATTEMPT_SHARE` of the budget: where its verdict is complete, that is
//! the run's result and nothing else happened. Where it is not (parts
//! without a place, connections left open, a new DRC error), the layout
//! runs again as given, on the designers' size with the budget the
//! attempt left, as a process of its own that writes this one's output
//! and ends it with its exit code; the attempt's files (its placement,
//! its routed board, its verdict) are kept in `<out>/compact-attempt/`.
//! That layout's `sized_outline.compact_attempt` says what the attempt
//! left.
//!
//! The first attempt keeps every part on the front
//! (`side_assign::kept_on_front`). Where it does not end complete and the
//! tool has parts it would put on the back, the run that follows is a
//! second attempt on the compact size with the sides chosen, with the
//! same share of the budget, and the designers' size comes after that
//! one (the first attempt's files are in `<out>/compact-attempt-one-side/`).

use super::*;

/// Set for the layout on the designers' size after the compact attempt:
/// the attempt's record (`KiCadCompactAttempt`, JSON). Not a setting.
const ATTEMPT_VARIABLE: &str = "PCB_MAKER_COMPACT_ATTEMPT";

/// Where the attempt's files go, in the output directory.
pub(super) const ATTEMPT_DIRECTORY: &str = "compact-attempt";

/// Where the files of the attempt with every part on the front go, where
/// an attempt with the sides chosen follows it.
const ONE_SIDE_DIRECTORY: &str = "compact-attempt-one-side";

/// The attempt's share of the layout's budget. The layout on the
/// designers' size keeps the rest: what a third of the budget completes
/// on the compact size is kept, and no board loses more than that third.
const ATTEMPT_SHARE: f64 = 1.0 / 3.0;

/// The compact attempt of this run, where there is one.
pub(super) struct Attempt {
    sizes: pcb_kicad::KiCadCompactOutline,
    /// The layout's whole budget.
    total_seconds: f64,
    /// The attempt with every part on the front that this one follows.
    one_sided: Option<pcb_kicad::KiCadCompactAttempt>,
}

/// The attempt this run follows (the layout on the designers' size).
pub(super) fn followed() -> Option<pcb_kicad::KiCadCompactAttempt> {
    serde_json::from_str(&std::env::var(ATTEMPT_VARIABLE).ok()?).ok()
}

/// Plans the compact attempt where the tool sizes this project's outline
/// and the compact size is worth trying: `config` becomes the attempt's
/// (the compact factor, its share of the budget). `one_sided` is the
/// attempt with every part on the front that this run follows: the
/// attempt planned is then the one with the sides chosen.
pub(super) fn plan(
    source: &Path,
    board_id: &str,
    config: &mut pcb_kicad::KiCadBoardLayoutConfig,
    router: &pcb_kicad::KiCadBoardRouterConfig,
    one_sided: Option<&pcb_kicad::KiCadCompactAttempt>,
) -> Result<Option<Attempt>, Failure> {
    if config.reuse_routes.is_some() || config.free_dimension.is_some() {
        return Ok(None);
    }
    let placer =
        pcb_kicad::placement_check_config(source, board_id, config, router).map_err(classify)?;
    let Some(sizes) = pcb_kicad::compact_outline(source, board_id, &placer).map_err(classify)?
    else {
        if let Some(previous) = one_sided {
            config.total_seconds = budget_after(config.total_seconds, previous);
        }
        return Ok(None);
    };
    let total_seconds = config.total_seconds;
    match one_sided {
        None => eprintln!(
            "layout: the outline is the tool's: trying the compact size of {} x {} mm ({} times the parts' area with spacing) with {:.0} s of the budget, every part on the front first; where the board does not complete on it, the layout goes on with parts on the back where the tool has some for it, then at {} x {} mm with the rest",
            sizes.size_mm[0],
            sizes.size_mm[1],
            sizes.factor,
            ATTEMPT_SHARE * total_seconds,
            sizes.designers_size_mm[0],
            sizes.designers_size_mm[1],
        ),
        Some(_) => eprintln!(
            "layout: the compact size of {} x {} mm again, with the sides chosen by the tool and {:.0} s of the budget; where the board does not complete on it, the layout goes on at {} x {} mm with the rest",
            sizes.size_mm[0],
            sizes.size_mm[1],
            ATTEMPT_SHARE * total_seconds,
            sizes.designers_size_mm[0],
            sizes.designers_size_mm[1],
        ),
    }
    config.placer.compact_outline = Some(sizes.factor);
    config.placer.compact_both_sides = one_sided.is_some();
    config.total_seconds = ATTEMPT_SHARE * total_seconds;
    Ok(Some(Attempt {
        sizes,
        total_seconds,
        one_sided: one_sided.cloned(),
    }))
}

/// The budget of the layout that follows the attempts: what they left of
/// `total_seconds`, at least the shares kept for it (a third per attempt
/// not made or not used up; two attempts leave it a third at least).
pub(super) fn budget_after(total_seconds: f64, attempt: &pcb_kicad::KiCadCompactAttempt) -> f64 {
    let attempts = if attempt.before.is_some() { 2.0 } else { 1.0 };
    (total_seconds - attempt.work_seconds).max((1.0 - attempts * ATTEMPT_SHARE) * total_seconds)
}

impl Attempt {
    /// The attempt did not end complete (`outcome`, after `work_seconds`):
    /// sets its files aside and lays the board out as given on the
    /// designers' size, in a process of its own whose exit code ends this
    /// one.
    pub(super) fn go_on(
        &self,
        arguments: &[String],
        output: &Path,
        outcome: &str,
        work_seconds: f64,
    ) -> Failure {
        match self.run_again(arguments, output, outcome, work_seconds) {
            Ok(code) => std::process::exit(code),
            Err(error) => Failure::Internal(error),
        }
    }

    fn run_again(
        &self,
        arguments: &[String],
        output: &Path,
        outcome: &str,
        work_seconds: f64,
    ) -> Result<i32, String> {
        // The attempt's directory steps aside for the layout that follows
        // (a layout writes a directory of its own) and comes back into it.
        pcb_kicad::run_status::hand_over();
        let given = output;
        let output = std::path::absolute(output).unwrap_or_else(|_| output.to_path_buf());
        let name = output
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "layout".into());
        let placed = fs::read_to_string(output.join("placed/board-placer.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .unwrap_or_default();
        let size =
            serde_json::from_value(placed["outline_mm"].clone()).unwrap_or(self.sizes.size_mm);
        // The attempt kept every part on the front although the tool has
        // parts for the back: the compact size again, with them there.
        let kept_on_front = self.one_sided.is_none()
            && placed["sides"]["kept_on_front"]
                .as_u64()
                .is_some_and(|parts| parts > 0);
        let directory = if kept_on_front {
            ONE_SIDE_DIRECTORY
        } else {
            ATTEMPT_DIRECTORY
        };
        let aside = output.with_file_name(format!("{name}.{directory}"));
        let kept = output.join(directory);
        let _ = fs::remove_dir_all(&aside);
        fs::rename(&output, &aside)
            .map_err(|error| format!("failed to set {} aside: {error}", output.display()))?;
        let attempt = match &self.one_sided {
            Some(first) => pcb_kicad::KiCadCompactAttempt {
                size_mm: size,
                area_factor: self.sizes.factor,
                outcome: outcome.to_string(),
                work_seconds: first.work_seconds + work_seconds,
                one_sided: false,
                before: Some(Box::new(first.clone())),
                directory: Some(path_text(&kept)),
            },
            None => pcb_kicad::KiCadCompactAttempt {
                size_mm: size,
                area_factor: self.sizes.factor,
                outcome: outcome.to_string(),
                work_seconds,
                one_sided: kept_on_front,
                before: None,
                directory: Some(path_text(&kept)),
            },
        };
        let executable =
            std::env::current_exe().map_err(|error| format!("the running binary: {error}"))?;
        let mut command = std::process::Command::new(executable);
        command.arg("layout-kicad-board").args(arguments).env(
            ATTEMPT_VARIABLE,
            serde_json::to_string(&attempt).map_err(|error| error.to_string())?,
        );
        if kept_on_front {
            println!(
                "layout: the compact outline of {} x {} mm did not complete with every part on the front ({outcome}; {work_seconds:.0} s of work, its files in {}): laying the board out on it again with the sides chosen by the tool",
                size[0],
                size[1],
                kept.display(),
            );
        } else {
            let left = budget_after(self.total_seconds, &attempt);
            println!(
                "layout: the compact outline of {} x {} mm did not complete ({outcome}; {work_seconds:.0} s of work, its files in {}): laying the board out on the designers' size of {} x {} mm with {left:.0} s of the budget",
                size[0],
                size[1],
                kept.display(),
                self.sizes.designers_size_mm[0],
                self.sizes.designers_size_mm[1],
            );
        }
        // It runs inside this process's memory reservation: the attempt is
        // over and this process only waits.
        if let Some(inside) = pcb_kicad::ledger::inside_value() {
            command.env("PCB_MAKER_LEDGER_INSIDE", inside);
        }
        let status = command
            .status()
            .map_err(|error| format!("the layout on the designers' size: {error}"));
        // The attempt's files, beside the layout's (where it left any).
        if output.is_dir() {
            fs::rename(&aside, &kept)
                .map_err(|error| format!("failed to move {}: {error}", aside.display()))?;
            // Its reports name their new place, however the output was
            // spelled.
            free_dimension::rewrite_json_files(&kept, &path_text(&output), &path_text(&kept))?;
            if given != output {
                free_dimension::rewrite_json_files(
                    &kept,
                    &path_text(given),
                    &path_text(&given.join(directory)),
                )?;
            }
        } else {
            fs::rename(&aside, &output)
                .map_err(|error| format!("failed to move {}: {error}", aside.display()))?;
        }
        Ok(status?
            .code()
            .unwrap_or(i32::from(pcb_kicad::EXIT_INTERNAL)))
    }
}
