// Copyright (C) 2026 Florian Loitsch.

//! Another edge for a part on `"edge": "any"`. The edge is the one nearest
//! to where the part settles in a placement without the entry
//! (`choose_any_edges`), which knows nothing of what else needs that
//! edge. Where the placement then leaves parts without a place and such
//! a part is among them, the board is placed again with the part at each
//! other edge, before any larger outline is tried
//! (`place_kicad_board_fitting`): UPduino's USB receptacle settled at a
//! long edge, where the two pin headers as long as the board have their
//! only places; nrfmicro's between its pin rows needs the short edge.

use super::*;

/// The most placements the search runs.
const MOST_TRIALS: usize = 3;

/// The other edges in the order tried: the two across the chosen one's
/// axis (a part that found no room along a long edge goes to a short
/// one), then the opposite.
pub(super) fn other_edges(chosen: &str) -> [&'static str; 3] {
    match chosen {
        "left" => ["top", "bottom", "right"],
        "right" => ["top", "bottom", "left"],
        "top" => ["left", "right", "bottom"],
        _ => ["left", "right", "top"],
    }
}

fn without_place(result: &KiCadBoardPlacerResult) -> BTreeSet<&str> {
    result
        .unplaced
        .iter()
        .chain(&result.illegal)
        .map(String::as_str)
        .collect()
}

fn broken(result: &KiCadBoardPlacerResult) -> usize {
    result
        .constraints
        .iter()
        .filter(|status| !status.requirement_satisfied())
        .count()
}

/// Places the board again with a part of `"edge": "any"` that `failed`
/// left without a place at another edge (the other parts on `any` at the
/// edges they had), and returns the first placement that gives every
/// part a place and breaks no constraint `failed` kept, written to
/// `output_directory` in place of `failed`'s. `None` where no such part
/// is without a place or no edge tried holds every part.
pub(super) fn place_on_other_edges(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    config: &KiCadBoardPlacerConfig,
    layout_work_available: Option<f64>,
    failed: &KiCadBoardPlacerResult,
) -> Option<KiCadBoardPlacerResult> {
    if failed.edges_chosen.is_empty()
        || failed.sub_boards.is_some()
        || failed.panel_copies.is_some()
        || !config.kept_poses.is_empty()
    {
        return None;
    }
    let mut resolved = resolve_constraints(config, source_directory).ok()?;
    let Some(KiCadConstraintsSource::Inline(constraints)) = &mut resolved.constraints else {
        return None;
    };
    // The parts on `any` without a place, in the file's order; every part
    // on `any` at the edge it had, so that the trials move one part.
    let missing = without_place(failed);
    let mut candidates: Vec<(usize, String)> = Vec::new();
    for (index, entry) in constraints.edge.iter_mut().enumerate() {
        if entry.edge != "any" {
            continue;
        }
        let Some(chosen) = failed.edges_chosen.get(&entry.part) else {
            continue;
        };
        entry.edge = chosen.clone();
        if missing.contains(entry.part.as_str()) {
            candidates.push((index, chosen.clone()));
        }
    }
    let trial_directory = output_directory.join(".other-edge");
    let mut trials = 0;
    for (index, chosen) in candidates {
        for edge in other_edges(&chosen) {
            if trials == MOST_TRIALS {
                let _ = fs::remove_dir_all(&trial_directory);
                return None;
            }
            trials += 1;
            let mut trial = resolved.clone();
            let Some(KiCadConstraintsSource::Inline(constraints)) = &mut trial.constraints else {
                return None;
            };
            constraints.edge[index].edge = edge.to_string();
            let part = constraints.edge[index].part.clone();
            let _ = fs::remove_dir_all(&trial_directory);
            let placed = place_kicad_board_with_rear_retry(
                source_directory,
                board_id,
                &trial_directory,
                &trial,
                layout_work_available,
            );
            let left = match &placed {
                Ok(result) => {
                    without_place(result).len() + broken(result).saturating_sub(broken(failed))
                }
                Err(_) => usize::MAX,
            };
            eprintln!(
                "placer: {part} at the {edge} edge tried (the {chosen} one, nearest to where it settled, left {} parts without a place): {}",
                missing.len(),
                match left {
                    0 => "every part placed".to_string(),
                    usize::MAX => "refused".to_string(),
                    left => format!("{left} parts without a place or constraints broken"),
                }
            );
            let Ok(mut result) = placed else {
                continue;
            };
            if left != 0 {
                continue;
            }
            // The trial's placement becomes the placement written.
            if take_over(&trial_directory, output_directory).is_err() {
                let _ = fs::remove_dir_all(&trial_directory);
                return None;
            }
            result.edges_chosen = failed.edges_chosen.clone();
            result.edges_chosen.insert(part.clone(), edge.to_string());
            result.hints.push(format!(
                "{part} is at the {edge} edge: at the {chosen} one, the nearest to where it settled without its \"edge\": \"any\" entry, {} parts found no place ({}); \"edge\": \"{edge}\" in constraints.json says it at once (board-placer.json: edges_chosen)",
                missing.len(),
                missing.iter().copied().collect::<Vec<_>>().join(", ")
            ));
            let report_path = output_directory.join("board-placer.json");
            let written = serde_json::to_string_pretty(&result)
                .map_err(|error| error.to_string())
                .and_then(|text| {
                    fs::write(&report_path, text)
                        .map_err(|error| format!("{}: {error}", report_path.display()))
                });
            if let Err(error) = written {
                eprintln!("warning: {error}");
            }
            return Some(result);
        }
    }
    let _ = fs::remove_dir_all(&trial_directory);
    None
}

/// Moves what a trial placement wrote to `from` over what the placement
/// before it wrote to `to` (the same files by name), and removes `from`.
fn take_over(from: &Path, to: &Path) -> Result<(), String> {
    let entries = fs::read_dir(from)
        .map_err(|error| format!("failed to read {}: {error}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let target = to.join(entry.file_name());
        if target.is_dir() {
            fs::remove_dir_all(&target)
                .map_err(|error| format!("failed to replace {}: {error}", target.display()))?;
        }
        fs::rename(entry.path(), &target)
            .map_err(|error| format!("failed to write {}: {error}", target.display()))?;
    }
    fs::remove_dir_all(from)
        .map_err(|error| format!("failed to remove {}: {error}", from.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edges_across_come_before_the_opposite_one() {
        assert_eq!(other_edges("bottom"), ["left", "right", "top"]);
        assert_eq!(other_edges("top"), ["left", "right", "bottom"]);
        assert_eq!(other_edges("left"), ["top", "bottom", "right"]);
        assert_eq!(other_edges("right"), ["top", "bottom", "left"]);
    }

    #[test]
    fn a_trials_files_replace_the_placements() {
        let root = std::env::temp_dir().join(format!(
            "pcb-maker-other-edge-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        let trial = root.join(".other-edge");
        fs::create_dir_all(trial.join("lib.pretty")).unwrap();
        fs::create_dir_all(root.join("lib.pretty")).unwrap();
        fs::write(root.join("board.kicad_pcb"), "first").unwrap();
        fs::write(root.join("lib.pretty/old.kicad_mod"), "first").unwrap();
        fs::write(trial.join("board.kicad_pcb"), "trial").unwrap();
        fs::write(trial.join("lib.pretty/new.kicad_mod"), "trial").unwrap();
        take_over(&trial, &root).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("board.kicad_pcb")).unwrap(),
            "trial"
        );
        assert!(root.join("lib.pretty/new.kicad_mod").exists());
        assert!(!root.join("lib.pretty/old.kicad_mod").exists());
        assert!(!trial.exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
