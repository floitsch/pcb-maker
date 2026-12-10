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

use super::*;

/// Set for the layout on the designers' size after the compact attempt:
/// the attempt's record (`KiCadCompactAttempt`, JSON). Not a setting.
const ATTEMPT_VARIABLE: &str = "PCB_MAKER_COMPACT_ATTEMPT";

/// Where the attempt's files go, in the output directory.
pub(super) const ATTEMPT_DIRECTORY: &str = "compact-attempt";

/// The attempt's share of the layout's budget. The layout on the
/// designers' size keeps the rest: what a third of the budget completes
/// on the compact size is kept, and no board loses more than that third.
const ATTEMPT_SHARE: f64 = 1.0 / 3.0;

/// The compact attempt of this run, where there is one.
pub(super) struct Attempt {
    sizes: pcb_kicad::KiCadCompactOutline,
    /// The layout's whole budget.
    total_seconds: f64,
}

/// The attempt this run follows (the layout on the designers' size).
pub(super) fn followed() -> Option<pcb_kicad::KiCadCompactAttempt> {
    serde_json::from_str(&std::env::var(ATTEMPT_VARIABLE).ok()?).ok()
}

/// Plans the compact attempt where the tool sizes this project's outline
/// and the compact size is worth trying: `config` becomes the attempt's
/// (the compact factor, its share of the budget).
pub(super) fn plan(
    source: &Path,
    board_id: &str,
    config: &mut pcb_kicad::KiCadBoardLayoutConfig,
    router: &pcb_kicad::KiCadBoardRouterConfig,
) -> Result<Option<Attempt>, Failure> {
    if config.reuse_routes.is_some() || config.free_dimension.is_some() {
        return Ok(None);
    }
    let placer =
        pcb_kicad::placement_check_config(source, board_id, config, router).map_err(classify)?;
    let Some(sizes) = pcb_kicad::compact_outline(source, board_id, &placer).map_err(classify)?
    else {
        return Ok(None);
    };
    let total_seconds = config.total_seconds;
    eprintln!(
        "layout: the outline is the tool's: trying the compact size of {} x {} mm ({} times the parts' area with spacing) with {:.0} s of the budget; where the board does not complete on it, the layout goes on at {} x {} mm with the rest",
        sizes.size_mm[0],
        sizes.size_mm[1],
        sizes.factor,
        ATTEMPT_SHARE * total_seconds,
        sizes.designers_size_mm[0],
        sizes.designers_size_mm[1],
    );
    config.placer.compact_outline = Some(sizes.factor);
    config.total_seconds = ATTEMPT_SHARE * total_seconds;
    Ok(Some(Attempt {
        sizes,
        total_seconds,
    }))
}

/// The budget of the layout that follows an attempt: what the attempt
/// left of `total_seconds`, at least the share kept for it.
pub(super) fn budget_after(total_seconds: f64, attempt: &pcb_kicad::KiCadCompactAttempt) -> f64 {
    (total_seconds - attempt.work_seconds).max((1.0 - ATTEMPT_SHARE) * total_seconds)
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
        let aside = output.with_file_name(format!("{name}.{ATTEMPT_DIRECTORY}"));
        let kept = output.join(ATTEMPT_DIRECTORY);
        let _ = fs::remove_dir_all(&aside);
        fs::rename(&output, &aside)
            .map_err(|error| format!("failed to set {} aside: {error}", output.display()))?;
        let size = fs::read_to_string(aside.join("placed/board-placer.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|placed| serde_json::from_value(placed["outline_mm"].clone()).ok())
            .unwrap_or(self.sizes.size_mm);
        let attempt = pcb_kicad::KiCadCompactAttempt {
            size_mm: size,
            area_factor: self.sizes.factor,
            outcome: outcome.to_string(),
            work_seconds,
            directory: Some(path_text(&kept)),
        };
        let left = budget_after(self.total_seconds, &attempt);
        println!(
            "layout: the compact outline of {} x {} mm did not complete ({outcome}; {work_seconds:.0} s of work, its files in {}): laying the board out on the designers' size of {} x {} mm with {left:.0} s of the budget",
            size[0],
            size[1],
            kept.display(),
            self.sizes.designers_size_mm[0],
            self.sizes.designers_size_mm[1],
        );
        let executable =
            std::env::current_exe().map_err(|error| format!("the running binary: {error}"))?;
        let mut command = std::process::Command::new(executable);
        command.arg("layout-kicad-board").args(arguments).env(
            ATTEMPT_VARIABLE,
            serde_json::to_string(&attempt).map_err(|error| error.to_string())?,
        );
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
                    &path_text(&given.join(ATTEMPT_DIRECTORY)),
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
