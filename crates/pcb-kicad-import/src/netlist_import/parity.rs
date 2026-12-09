// Copyright (C) 2026 Florian Loitsch.

//! KiCad's schematic parity check on the imported project, against the
//! source project's own where the source has a board beside its schematic:
//! what the import itself introduced (a footprint ID changed on one unit of
//! a multi-unit symbol only blocked `--reuse-routes` three steps later).

use super::*;
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize)]
pub struct KiCadImportParity {
    /// Whether KiCad ran the check on the imported board.
    pub checked: bool,
    /// Why it did not (kicad-cli missing or failing).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_checked: Option<String>,
    /// Findings on the imported board against the copied schematic.
    pub findings: usize,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub by_type: BTreeMap<String, usize>,
    /// The source project's board the findings were compared with (the
    /// board beside the schematic, under its name).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compared_with: Option<PathBuf>,
    /// Findings the source project does not have (`U1:
    /// footprint_symbol_mismatch (...)`); without a source board, every
    /// finding. The import or the footprints it chose brought them in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub introduced: Vec<String>,
    /// Every finding, the source's own too, of a type that keeps
    /// `--reuse-routes` from continuing a board (`type`, part, line);
    /// the report's `blocking` says them.
    #[serde(skip)]
    pub(super) blocks_reuse: Vec<(String, String, String)>,
}

type Key = (String, String);

fn findings(report: &Value) -> Vec<(Key, String)> {
    report["schematic_parity"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|finding| {
            let kind = finding["type"].as_str().unwrap_or_default().to_string();
            let description = finding["description"].as_str().unwrap_or_default();
            // `Footprint U1`, `Symbol U1 [value]`; a missing footprint has
            // no item and names the part in its description.
            let subject = finding["items"][0]["description"]
                .as_str()
                .and_then(|item| item.split_whitespace().nth(1))
                .or_else(|| {
                    description
                        .strip_prefix("Missing footprint ")
                        .and_then(|rest| rest.split_whitespace().next())
                })
                .unwrap_or(description)
                .to_string();
            let line = format!("{subject}: {kind} ({description})");
            ((kind, subject), line)
        })
        .collect()
}

fn run(board: &Path, report: &Path) -> Result<Value, String> {
    let prl = board.with_extension("kicad_prl");
    let had_prl = prl.exists();
    // The plain command, as the pad check runs it: a fresh import has no
    // outline yet, which the layout's report reading needs.
    let mut command = Command::new(crate::native_report::kicad_cli());
    command
        .args([
            "pcb",
            "drc",
            "--schematic-parity",
            "--severity-all",
            "--format",
            "json",
            "-o",
        ])
        .arg(report)
        .arg(board);
    crate::kicad_config::configure_drc(&mut command, &crate::native_report::kicad_cli(), board);
    let ran = crate::native_report::with_one_rerun(|| {
        let _ = fs::remove_file(report);
        let output = match crate::ledger::kicad_check(|| command.output()) {
            Ok(output) => output,
            Err(error) => return Err(format!("kicad-cli did not run: {error}")),
        };
        if !output.status.success() {
            return Err(format!(
                "kicad-cli pcb drc failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        Ok(crate::native_report::read_kicad_report(report))
    });
    if !had_prl {
        let _ = fs::remove_file(prl);
    }
    let _ = fs::remove_file(report);
    ran
}

/// The source project's findings, checked on a copy (KiCad writes beside
/// the board it checks); `None` without a board beside the schematic.
fn source_findings(input: &Path, output: &Path) -> Option<(PathBuf, BTreeSet<Key>)> {
    let board = input.with_extension("kicad_pcb");
    let project = input.parent().filter(|path| !path.as_os_str().is_empty());
    let project = project.unwrap_or(Path::new("."));
    if !board.is_file() {
        return None;
    }
    let scratch = temporary_next_to(&output.join("parity-source"));
    fs::create_dir(&scratch).ok()?;
    let keys = (|| {
        copy_schematic_project(input, project, &scratch, "source").ok()?;
        let copy = scratch.join("source.kicad_pcb");
        fs::copy(&board, &copy).ok()?;
        let report = run(&copy, &scratch.join("parity.json")).ok()?;
        Some(findings(&report).into_iter().map(|(key, _)| key).collect())
    })();
    let _ = fs::remove_dir_all(&scratch);
    Some((board, keys?))
}

/// Checks the imported project (`<output>/<board_id>.kicad_pcb` against the
/// schematic copied beside it).
pub(super) fn check(input: &Path, output: &Path, board_id: &str) -> KiCadImportParity {
    let board = output.join(format!("{board_id}.kicad_pcb"));
    let report = temporary_next_to(&output.join("parity.json"));
    let report = match run(&board, &report) {
        Ok(report) => report,
        Err(error) => {
            return KiCadImportParity {
                not_checked: Some(error),
                ..Default::default()
            };
        }
    };
    let found = findings(&report);
    let mut parity = KiCadImportParity {
        checked: true,
        findings: found.len(),
        ..Default::default()
    };
    for ((kind, _), _) in &found {
        *parity.by_type.entry(kind.clone()).or_default() += 1;
    }
    if found.is_empty() {
        return parity;
    }
    let own = pcb_kicad_file::fs_util::canonical_path(input.with_extension("kicad_pcb"))
        .ok()
        .zip(pcb_kicad_file::fs_util::canonical_path(&board).ok())
        .is_some_and(|(source, imported)| source == imported);
    let source = if own {
        None
    } else {
        source_findings(input, output)
    };
    let known = source.as_ref().map(|(_, keys)| keys);
    parity.blocks_reuse = found
        .iter()
        .filter(|((kind, _), _)| crate::board_router::parity_blocks_route_reuse(kind))
        .map(|((kind, subject), line)| (kind.clone(), subject.clone(), line.clone()))
        .collect();
    parity.introduced = found
        .into_iter()
        .filter(|(key, _)| known.is_none_or(|known| !known.contains(key)))
        .map(|(_, line)| line)
        .collect();
    parity.compared_with = source.map(|(board, _)| board);
    parity
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_are_keyed_by_type_and_part() {
        let report = serde_json::json!({"schematic_parity": [
            {"type": "footprint_symbol_mismatch",
             "description": "a:X doesn't match footprint given by symbol (b:X)",
             "items": [{"description": "Footprint U1"}]},
            {"type": "missing_footprint", "description": "Missing footprint J3 (Conn)",
             "items": []},
        ]});
        let found = findings(&report);
        assert_eq!(
            found[0].0,
            ("footprint_symbol_mismatch".to_string(), "U1".to_string())
        );
        assert_eq!(
            found[1].0,
            ("missing_footprint".to_string(), "J3".to_string())
        );
        assert!(found[0].1.starts_with("U1: footprint_symbol_mismatch ("));
    }
}
