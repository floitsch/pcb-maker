// Copyright (C) 2026 Florian Loitsch.

//! Widened supply tracks that KiCad's check objects to go back to their
//! class's width.
//!
//! The supply widening (`board_router/supply_widen.rs`) keeps every
//! clearance of the model. What the model does not have is KiCad's fill: a
//! track of a poured net is united with its pour, and a wider track across
//! a hatched pour's holes or along a lobe of the fill leaves joints under
//! the board's minimum connection width that the track at its class's
//! width did not (WLED_Matrix, 2026-12-01: a GND track of 0.25 mm over its
//! hatched pour, `connection_width` 0.0502 mm under 0.127 mm, which no
//! repair track could cover). The fill is KiCad's to make, so KiCad's
//! check is asked: every error of the final check that names a track at
//! its supply width has those tracks set back to the class's width, the
//! board is checked again, and it is kept when the errors went down and
//! no type of error and no open connection was added. One check, and only
//! on a board whose check names such a track.

use super::*;
use crate::supply_widths::KiCadSupplyWidth;

/// What `narrow_widened_supplies` did (`supply-narrowing.json` beside the
/// board).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SupplyNarrowing {
    /// KiCad's errors that name a track at its supply width, by type.
    pub findings: BTreeMap<String, usize>,
    /// The tracks they name, and their length.
    pub tracks: usize,
    pub track_mm: f64,
    /// KiCad's errors on the board before, and with those tracks at their
    /// class's width.
    pub errors_before: usize,
    pub errors_after: usize,
    /// Whether the board with the narrower tracks was kept.
    pub kept: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// How near a finding's point a track's end must lie to be the track it
/// names (KiCad reports a track's start to a micron).
const MATCH_MM: f64 = 0.002;

/// A track of the board file at its supply width.
#[derive(Clone, Debug, PartialEq)]
struct WideTrack {
    /// Its index among the board's items.
    item: usize,
    net: String,
    layer: String,
    start: core::Point,
    end: core::Point,
    class_width: f64,
}

fn wide_tracks(pcb: &Expr, supplies: &[KiCadSupplyWidth], names: &NetNames) -> Vec<WideTrack> {
    let mut tracks = Vec::new();
    for (item, segment) in pcb.children().iter().enumerate() {
        if segment.head() != Some("segment") {
            continue;
        }
        let (Some(net), Some(layer), Ok(start), Ok(end)) = (
            node_net(segment),
            form_atom(segment, "layer", 1),
            form_xy(segment, "start"),
            form_xy(segment, "end"),
        ) else {
            continue;
        };
        let Some(width) =
            form_atom(segment, "width", 1).and_then(|width| width.parse::<f64>().ok())
        else {
            continue;
        };
        let Some(supply) = supplies
            .iter()
            .find(|supply| net_matches(names, net, &supply.net) && supply.has_width(width))
        else {
            continue;
        };
        tracks.push(WideTrack {
            item,
            net: net.to_string(),
            layer: layer.to_string(),
            start,
            end,
            class_width: supply.class_width_mm,
        });
    }
    tracks
}

/// The tracks of `tracks` that an error of `report` names (indices into
/// `tracks`, in order, each once), and the errors that name one, by type.
/// A report's track item reads `Track [GND] on F.Cu, length 0.6364 mm`
/// with the track's start as its position.
fn named(
    report: &serde_json::Value,
    tracks: &[WideTrack],
    names: &NetNames,
) -> (Vec<usize>, BTreeMap<String, usize>) {
    let mut found = BTreeSet::new();
    let mut findings: BTreeMap<String, usize> = BTreeMap::new();
    for violation in report["violations"].as_array().into_iter().flatten() {
        if violation["severity"].as_str() != Some("error") {
            continue;
        }
        let mut any = false;
        for item in violation["items"].as_array().into_iter().flatten() {
            let Some(text) = item["description"].as_str() else {
                continue;
            };
            let Some(rest) = text.strip_prefix("Track [") else {
                continue;
            };
            let Some((net, rest)) = rest.split_once("] on ") else {
                continue;
            };
            let layer = rest.split(',').next().unwrap_or("").trim();
            let length = rest
                .split("length ")
                .nth(1)
                .and_then(|tail| tail.split(' ').next())
                .and_then(|value| value.parse::<f64>().ok());
            let (Some(x), Some(y)) = (item["pos"]["x"].as_f64(), item["pos"]["y"].as_f64()) else {
                continue;
            };
            let near = |point: core::Point| (point[0] - x).hypot(point[1] - y) <= MATCH_MM;
            for (index, track) in tracks.iter().enumerate() {
                let long = (track.end[0] - track.start[0]).hypot(track.end[1] - track.start[1]);
                if track.layer == layer
                    && net_matches(names, &track.net, net)
                    && (near(track.start) || near(track.end))
                    && length.is_none_or(|length| (length - long).abs() <= 2.0e-3)
                {
                    found.insert(index);
                    any = true;
                }
            }
        }
        if any {
            *findings
                .entry(violation["type"].as_str().unwrap_or("").to_string())
                .or_default() += 1;
        }
    }
    (found.into_iter().collect(), findings)
}

/// `pcb` with the tracks `chosen` (indices into `tracks`) at their
/// class's width.
fn narrowed(pcb: &Expr, tracks: &[WideTrack], chosen: &[usize]) -> Expr {
    let mut board = pcb.clone();
    if let Expr::List(items) = &mut board {
        for &index in chosen {
            let track = &tracks[index];
            if let Expr::List(fields) = &mut items[track.item] {
                for field in fields.iter_mut() {
                    if field.head() == Some("width") {
                        *field = Expr::List(vec![
                            Expr::Atom("width".into()),
                            Expr::Atom(format!("{}", track.class_width)),
                        ]);
                    }
                }
            }
        }
    }
    board
}

/// Whether the errors `new` are fewer than `old` with no type and no open
/// connection added.
fn better(old: &(BTreeMap<String, usize>, usize), new: &(BTreeMap<String, usize>, usize)) -> bool {
    let total = |counts: &BTreeMap<String, usize>| counts.values().sum::<usize>();
    new.1 <= old.1
        && total(&new.0) < total(&old.0)
        && new
            .0
            .iter()
            .all(|(kind, count)| *count <= old.0.get(kind).copied().unwrap_or(0))
}

/// Sets the widened supply tracks that an error of the board's check names
/// back to their class's width where that removes errors (see the module).
/// `None`: the board has no such net, no check, no such error, or the step
/// ran before; `max_checks` 0: no check is paid for, nothing is tried.
pub(crate) fn narrow_widened_supplies(
    directory: &Path,
    board_id: &str,
    config: &KiCadBoardRouterConfig,
    max_checks: Option<usize>,
) -> Result<Option<SupplyNarrowing>, String> {
    let Some(supplies) = config
        .project_rules
        .as_ref()
        .map(|rules| &rules.supply_widths)
        .filter(|supplies| !supplies.is_empty())
    else {
        return Ok(None);
    };
    let marker = directory.join("supply-narrowing.json");
    if marker.exists() || max_checks == Some(0) {
        return Ok(None);
    }
    let Ok(text) = fs::read_to_string(directory.join("drc.json")) else {
        return Ok(None);
    };
    let Ok(report) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Ok(None);
    };
    let board_path = directory.join(format!("{board_id}.kicad_pcb"));
    let Ok(original) = fs::read_to_string(&board_path) else {
        return Ok(None);
    };
    let pcb = parse(&original)?;
    let names = NetNames::of(&pcb);
    let tracks = wide_tracks(&pcb, supplies, &names);
    let (chosen, findings) = named(&report, &tracks, &names);
    if chosen.is_empty() {
        return Ok(None);
    }
    let old = error_counts(&report);
    let mut narrowing = SupplyNarrowing {
        findings,
        tracks: chosen.len(),
        track_mm: chosen
            .iter()
            .map(|&index| {
                let track = &tracks[index];
                (track.end[0] - track.start[0]).hypot(track.end[1] - track.start[1])
            })
            .sum(),
        errors_before: old.0.values().sum(),
        errors_after: old.0.values().sum(),
        ..Default::default()
    };
    let saved = Saved::take(directory, board_id)?;
    let trial = (|| -> Result<(BTreeMap<String, usize>, usize), String> {
        fs::write(
            &board_path,
            format!("{}\n", encode(&narrowed(&pcb, &tracks, &chosen))),
        )
        .map_err(|error| format!("failed to write {}: {error}", board_path.display()))?;
        verify_materialized_rung(directory, board_id)?;
        Ok(error_counts(&pcb_kicad_file::fs_util::read_json(
            &directory.join("drc.json"),
        )?))
    })();
    match trial {
        Ok(new) if better(&old, &new) => {
            narrowing.errors_after = new.0.values().sum();
            narrowing.kept = true;
        }
        Ok(new) => {
            saved.restore()?;
            narrowing.note = Some(format!(
                "the board with them narrower has {} errors and {} open connections ({} and {} before): kept as it was",
                new.0.values().sum::<usize>(),
                new.1,
                narrowing.errors_before,
                old.1
            ));
        }
        Err(error) => {
            // The directory may hold the trial's board without its report.
            saved.restore()?;
            narrowing.note = Some(format!(
                "{} (the board and its reports are as before)",
                error.trim_end()
            ));
        }
    }
    eprintln!(
        "supply widths: {} of KiCad's errors name {} widened tracks ({:.1} mm): at their class's width {} errors after {}{}",
        narrowing.findings.values().sum::<usize>(),
        narrowing.tracks,
        narrowing.track_mm,
        narrowing.errors_after,
        narrowing.errors_before,
        if narrowing.kept {
            ""
        } else {
            " (board not changed)"
        }
    );
    fs::write(
        &marker,
        serde_json::to_string_pretty(&narrowing).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("failed to write {}: {error}", marker.display()))?;
    Ok(Some(narrowing))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supply() -> Vec<KiCadSupplyWidth> {
        vec![KiCadSupplyWidth {
            net: "GND".into(),
            width_mm: 0.25,
            least_mm: 0.25,
            class_width_mm: 0.127,
            why: "ground".into(),
            pads: 4,
            median_pad_mm: 0.6,
        }]
    }

    const BOARD: &str = r#"(kicad_pcb
        (segment (start 14.52 12.305) (end 14.07 12.755) (width 0.25) (layer "F.Cu") (net "GND"))
        (segment (start 14.07 12.755) (end 14.07 13.73) (width 0.25) (layer "F.Cu") (net "GND"))
        (segment (start 14.07 13.73) (end 14.445 14.105) (width 0.127) (layer "F.Cu") (net "GND"))
        (segment (start 1 1) (end 2 1) (width 0.25) (layer "F.Cu") (net "SIG"))
        (segment (start 14.52 12.305) (end 14.07 12.755) (width 0.25) (layer "B.Cu") (net "GND")))"#;

    fn report() -> serde_json::Value {
        serde_json::json!({"violations": [
            {"type": "connection_width", "severity": "error",
             "description": "Copper connection too narrow (board setup constraints minimum connection width 0.1270 mm; actual 0.0502 mm) (F.Cu)",
             "items": [
                {"description": "Track [GND] on F.Cu, length 0.6364 mm", "pos": {"x": 14.52, "y": 12.305}},
                {"description": "Track [GND] on F.Cu, length 0.9750 mm", "pos": {"x": 14.07, "y": 12.755}}]},
            // A warning, a track at its class's width, another net's.
            {"type": "clearance", "severity": "warning",
             "items": [{"description": "Track [GND] on B.Cu, length 0.6364 mm", "pos": {"x": 14.52, "y": 12.305}}]},
            {"type": "clearance", "severity": "error",
             "items": [{"description": "Track [GND] on F.Cu, length 0.5303 mm", "pos": {"x": 14.07, "y": 13.73}},
                       {"description": "Track [SIG] on F.Cu, length 1.0000 mm", "pos": {"x": 1.0, "y": 1.0}}]}
        ]})
    }

    #[test]
    fn the_widened_tracks_an_error_names_go_back_to_their_class_width() {
        let pcb = parse(BOARD).unwrap();
        let names = NetNames::of(&pcb);
        let tracks = wide_tracks(&pcb, &supply(), &names);
        // The two on F.Cu and the one on B.Cu: not the narrow one, not SIG.
        assert_eq!(
            tracks.iter().map(|track| track.item).collect::<Vec<_>>(),
            vec![1, 2, 5]
        );
        let (chosen, findings) = named(&report(), &tracks, &names);
        assert_eq!(chosen, vec![0, 1]);
        assert_eq!(
            findings,
            BTreeMap::from([("connection_width".to_string(), 1)])
        );
        let board = narrowed(&pcb, &tracks, &chosen);
        let widths: Vec<&str> = board
            .children()
            .iter()
            .filter(|item| item.head() == Some("segment"))
            .map(|segment| form_atom(segment, "width", 1).unwrap())
            .collect();
        assert_eq!(widths, vec!["0.127", "0.127", "0.127", "0.25", "0.25"]);
    }

    #[test]
    fn the_narrower_board_is_kept_only_when_errors_go_and_none_come() {
        let counts = |pairs: &[(&str, usize)], open: usize| {
            (
                pairs
                    .iter()
                    .map(|(kind, count)| (kind.to_string(), *count))
                    .collect::<BTreeMap<_, _>>(),
                open,
            )
        };
        let old = counts(&[("connection_width", 1), ("shorting_items", 3)], 0);
        assert!(better(&old, &counts(&[("shorting_items", 3)], 0)));
        // As many, a new type, or an open connection: not better.
        assert!(!better(&old, &old));
        assert!(!better(
            &old,
            &counts(&[("shorting_items", 3), ("clearance", 1)], 0)
        ));
        assert!(!better(&old, &counts(&[("shorting_items", 3)], 1)));
    }

    #[test]
    fn a_board_without_such_a_finding_is_left_alone() {
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-narrowing-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("b.kicad_pcb"), BOARD).unwrap();
        fs::write(
            directory.join("drc.json"),
            serde_json::json!({"violations": [{"type": "clearance", "severity": "error",
                "items": [{"description": "Track [SIG] on F.Cu, length 1.0000 mm", "pos": {"x": 1.0, "y": 1.0}}]}]})
            .to_string(),
        )
        .unwrap();
        let mut config = KiCadBoardRouterConfig::default();
        assert!(
            narrow_widened_supplies(&directory, "b", &config, None)
                .unwrap()
                .is_none()
        );
        config.project_rules = Some(crate::project_rules::KiCadProjectRulesReport {
            supply_widths: supply(),
            ..Default::default()
        });
        assert!(
            narrow_widened_supplies(&directory, "b", &config, None)
                .unwrap()
                .is_none()
        );
        // A finding that names one, and no check paid for: nothing tried.
        fs::write(directory.join("drc.json"), report().to_string()).unwrap();
        assert!(
            narrow_widened_supplies(&directory, "b", &config, Some(0))
                .unwrap()
                .is_none()
        );
        assert_eq!(
            fs::read_to_string(directory.join("b.kicad_pcb")).unwrap(),
            BOARD
        );
        assert!(!directory.join("supply-narrowing.json").exists());
        fs::remove_dir_all(&directory).unwrap();
    }
}
