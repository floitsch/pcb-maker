// Copyright (C) 2026 Florian Loitsch.

//! The compact size of an outline the tool sizes (`"outline": {}` alone).
//!
//! The designers' factor (`default_area_factor`: 2 times the parts' area
//! with spacing on two copper layers, 1.5 on more) is the median board of
//! the benchmark: half of the designers build smaller, with parts on both
//! sides. The tool tries the compact size first, `COMPACT_AREA_FACTOR`
//! times the parts' area with the same raise for what the parts need
//! beside area (`settle_outline`), and goes on at the designers' size
//! where the board does not come out at it: the place check where parts
//! find no place (`place_kicad_board_compact_first`), the layout also
//! where its attempt does not end complete (src/agent_cli/compact_outline.rs).
//! docs/experiments/compact-outline.md has the frontier it was chosen on.

use super::*;

/// Board area per unit of part area (bodies with spacing) of the compact
/// size.
pub const COMPACT_AREA_FACTOR: f64 = 1.25;

/// The compact size is tried where it has at most this share of the
/// designers' size's area: nearer to it (the room's raise sets both) the
/// attempt would buy nothing.
const WORTH_TRYING: f64 = 0.9;

/// The two sizes of an outline the tool sizes.
#[derive(Clone, Debug, PartialEq, Serialize, serde::Deserialize)]
pub struct KiCadCompactOutline {
    /// The compact size's factor (`COMPACT_AREA_FACTOR`).
    pub factor: f64,
    /// The compact size, as the placer settles it.
    pub size_mm: [f64; 2],
    /// The size the designers' factor gives, settled likewise.
    pub designers_size_mm: [f64; 2],
}

/// The compact size of this project's outline and the designers' one,
/// where the tool sizes the outline and the compact size is worth trying
/// (`WORTH_TRYING`); `None` otherwise (an outline of the input or of a
/// given size, a factor or `shrink` of the user's, a panel in pieces).
/// Two lowerings, no placement: parts on `"edge": "any"` are left out of
/// the estimate (their edge is chosen by a placement), so the sizes here
/// may differ by such a part's length from the ones the placement settles.
pub fn compact_outline(
    source_directory: &Path,
    board_id: &str,
    config: &KiCadBoardPlacerConfig,
) -> Result<Option<KiCadCompactOutline>, String> {
    let mut resolved =
        resolve_constraints(config, source_directory).map_err(crate::exit::input_error)?;
    let Some(KiCadConstraintsSource::Inline(constraints)) = &mut resolved.constraints else {
        return Ok(None);
    };
    if !constraints
        .outline
        .as_ref()
        .is_some_and(|outline| outline.sized_by_tool() && outline.settled.is_none())
        || !resolved.kept_poses.is_empty()
    {
        return Ok(None);
    }
    constraints.edge.retain(|entry| entry.edge != "any");
    let size = |factor: Option<f64>| -> Result<Option<[f64; 2]>, String> {
        let mut config = resolved.clone();
        config.compact_outline = factor;
        // The size is the same with every part on the front (`prepare`).
        config.compact_both_sides = true;
        Ok(prepare_board(source_directory, board_id, &config, None)?.outline_size)
    };
    let (Some(compact), Some(designers)) = (size(Some(COMPACT_AREA_FACTOR))?, size(None)?) else {
        return Ok(None);
    };
    if compact[0] * compact[1] > WORTH_TRYING * designers[0] * designers[1] {
        return Ok(None);
    }
    Ok(Some(KiCadCompactOutline {
        factor: COMPACT_AREA_FACTOR,
        size_mm: compact,
        designers_size_mm: designers,
    }))
}

/// The place check's placement: on the compact size first where the tool
/// sizes the outline (`compact_outline`), and where that leaves parts
/// without a place, on the designers' size as before
/// (`place_kicad_board_fitting`, with its search for a larger rectangle).
/// The result says which size it is on (`sized_outline.compact`) and, on
/// the designers' size after the compact one, what the compact placement
/// left (`sized_outline.compact_attempt`).
pub fn place_kicad_board_compact_first(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    config: &KiCadBoardPlacerConfig,
    layout_work_available: Option<f64>,
) -> Result<KiCadBoardPlacerResult, String> {
    let fitting = |config: &KiCadBoardPlacerConfig| {
        place_kicad_board_fitting(
            source_directory,
            board_id,
            output_directory,
            config,
            layout_work_available,
        )
    };
    if config.compact_outline.is_some() {
        return fitting(config);
    }
    let Some(sizes) = compact_outline(source_directory, board_id, config)? else {
        return fitting(config);
    };
    let mut compact = config.clone();
    compact.compact_outline = Some(sizes.factor);
    let missed = |result: &KiCadBoardPlacerResult| result.unplaced.len() + result.illegal.len();
    // Every part on the front first; with the sides chosen where that
    // leaves parts without a place and the choice has parts for the back.
    let mut result = fitting(&compact)?;
    if missed(&result) > 0
        && result
            .sides
            .as_ref()
            .is_some_and(|sides| sides.kept_on_front > 0)
    {
        eprintln!(
            "placer: the compact outline leaves {} parts without a place on one side: choosing parts for the back",
            missed(&result)
        );
        fs::remove_dir_all(output_directory)
            .map_err(|error| format!("failed to remove {}: {error}", output_directory.display()))?;
        compact.compact_both_sides = true;
        result = fitting(&compact)?;
    }
    let without_place: BTreeSet<&str> = result
        .unplaced
        .iter()
        .chain(&result.illegal)
        .map(String::as_str)
        .collect();
    if without_place.is_empty() {
        return Ok(result);
    }
    let attempt = KiCadCompactAttempt {
        size_mm: result.outline_mm.unwrap_or(sizes.size_mm),
        area_factor: sizes.factor,
        outcome: format!(
            "{} parts without a place ({})",
            without_place.len(),
            without_place
                .iter()
                .take(8)
                .copied()
                .collect::<Vec<_>>()
                .join(", ")
        ),
        work_seconds: result.work_seconds,
        one_sided: false,
        before: None,
        directory: None,
    };
    eprintln!(
        "placer: the compact outline of {:.1} x {:.1} mm leaves {}: placing on the designers' size",
        attempt.size_mm[0], attempt.size_mm[1], attempt.outcome
    );
    fs::remove_dir_all(output_directory)
        .map_err(|error| format!("failed to remove {}: {error}", output_directory.display()))?;
    let mut result = fitting(config)?;
    if let Some(sized) = &mut result.sized_outline {
        sized.note_compact_attempt(attempt);
        let report_path = output_directory.join("board-placer.json");
        fs::write(
            &report_path,
            serde_json::to_string_pretty(&result).map_err(|error| error.to_string())?,
        )
        .map_err(|error| format!("failed to write {}: {error}", report_path.display()))?;
    }
    Ok(result)
}
