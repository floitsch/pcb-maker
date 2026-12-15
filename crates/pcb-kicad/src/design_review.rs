// Copyright (C) 2026 Florian Loitsch.

//! The design review of a board in its project (docs/agents/review.md):
//! the board's own findings (pcb-kicad-route `quality::review`) and the
//! two rules that need this crate: a power path through a thin track
//! (the project's net classes decide what thin is) and a differential
//! pair whose ends hold their pads in opposite orders.

use crate::Expr;
use crate::quality::review::{
    KiCadReview, KiCadReviewExtra, KiCadReviewProfile, KiCadReviewSeverity, PAIR_ORDER_RULE,
    THIN_TRACK_RULE, review_kicad_board,
};
use std::collections::BTreeMap;
use std::path::Path;

/// A neck is this long at least, in a net that runs `WIDE_SHARE` of its
/// length `WIDE_FACTOR` times as wide.
const NECK_MM: f64 = 2.0;
const WIDE_FACTOR: f64 = 1.8;
const WIDE_SHARE: f64 = 0.3;

/// A length for a message: one decimal, no trailing zero.
fn mm(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_string()
}

fn width(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The nets on a power path with a stretch of track under their least
/// supply width (what the verdict's and the release's line name).
fn thin_tracks(directory: &Path, board_id: &str, pcb: &Expr) -> Vec<KiCadReviewExtra> {
    let Some(supplies) = crate::resolve_project_rules(
        &directory.join(format!("{board_id}.kicad_pro")),
        &directory.join(format!("{board_id}.kicad_pcb")),
    )
    .ok()
    .and_then(|config| config.project_rules)
    .map(|rules| rules.supply_widths) else {
        return Vec::new();
    };
    // Per net: its track length by width (micrometres).
    let names = crate::NetNames::of(pcb);
    let codes = crate::net_codes(pcb);
    let mut widths: BTreeMap<String, BTreeMap<i64, f64>> = BTreeMap::new();
    for item in pcb.children() {
        if !matches!(item.head(), Some("segment" | "arc")) {
            continue;
        }
        let (Some(net), Ok(start), Ok(end), Ok(width)) = (
            crate::item_net(item, &codes),
            crate::form_xy(item, "start"),
            crate::form_xy(item, "end"),
            crate::form_f64(item, "width", 1),
        ) else {
            continue;
        };
        *widths
            .entry(names.normalize(net).to_string())
            .or_default()
            .entry((width * 1000.0).round() as i64)
            .or_default() += (start[0] - end[0]).hypot(start[1] - end[1]);
    }
    crate::class_view::supply_track_widths(&supplies, pcb)
        .into_iter()
        .filter(|net| net.power_path && net.necked_mm >= crate::class_view::THIN_MM)
        // A neck: the net runs `WIDE_SHARE` of its length at `WIDE_FACTOR`
        // times its narrow run's width or wider, and the narrow run is
        // longer than a pad's entry. A net drawn thin throughout is the
        // designer's (or the class's) width, which the verdict's line on
        // supply widths names; here it would fire on most boards.
        .filter(|net| {
            let narrow = net.narrow_run_width_mm.unwrap_or(net.class_width_mm);
            let by_width = widths.get(&net.net);
            let total: f64 = by_width.map_or(0.0, |widths| widths.values().sum());
            let wide: f64 = by_width.map_or(0.0, |widths| {
                widths
                    .iter()
                    .filter(|(width, _)| **width as f64 / 1000.0 >= WIDE_FACTOR * narrow - 1e-6)
                    .map(|(_, length)| *length)
                    .sum()
            });
            net.narrow_run_mm >= NECK_MM && total > 0.0 && wide >= WIDE_SHARE * total
        })
        .map(|net| {
            let place = net.narrow_run_at.as_ref();
            KiCadReviewExtra {
                rule: THIN_TRACK_RULE.to_string(),
                severity: KiCadReviewSeverity::WorthALook,
                object: net.net.clone(),
                what: format!(
                    "{} is on a power path and necks down to {} mm for {} mm, while much of its {} mm of track is at least {} times as wide{}",
                    net.net,
                    width(net.narrow_run_width_mm.unwrap_or(net.class_width_mm)),
                    mm(net.narrow_run_mm),
                    mm(net.length_mm),
                    WIDE_FACTOR,
                    place
                        .and_then(|place| place.pad.as_ref())
                        .map_or(String::new(), |pad| format!(", the longest run near {pad}")),
                ),
                nets: vec![net.net.clone()],
                parts: Vec::new(),
                layer: place.map(|place| place.layer.clone()),
                at: place.map(|place| [place.x_mm, place.y_mm]),
            }
        })
        .collect()
}

/// The pairs whose two ends hold their pads in opposite orders.
fn crossed_pairs(pcb: &Expr) -> Vec<KiCadReviewExtra> {
    crate::verdict::crossed_pairs(pcb)
        .into_iter()
        .map(|pair| KiCadReviewExtra {
            rule: PAIR_ORDER_RULE.to_string(),
            severity: KiCadReviewSeverity::Note,
            object: pair.nets[0].clone(),
            what: format!(
                "{} and {} leave {} at pads {} and {} and arrive at {} at pads {} and {}: in the opposite order, so the lines must cross",
                pair.nets[0],
                pair.nets[1],
                pair.ends[0].0,
                pair.ends[0].1[0],
                pair.ends[0].1[1],
                pair.ends[1].0,
                pair.ends[1].1[0],
                pair.ends[1].1[1],
            ),
            nets: pair.nets.to_vec(),
            parts: vec![pair.ends[0].0.clone(), pair.ends[1].0.clone()],
            layer: None,
            at: None,
        })
        .collect()
}

/// Reviews `<directory>/<board_id>.kicad_pcb`: every rule, with the
/// project's `review.json` (`settings_file`, else the one beside the
/// board) and `profile` over the file's.
pub fn review_kicad_project(
    directory: &Path,
    board_id: &str,
    settings_file: Option<&Path>,
    profile: Option<KiCadReviewProfile>,
) -> Result<KiCadReview, String> {
    review_kicad_board(directory, board_id, settings_file, profile, |pcb| {
        let mut extra = thin_tracks(directory, board_id, pcb);
        extra.extend(crossed_pairs(pcb));
        extra
    })
}

/// Reviews a run's result and writes the findings beside it: for a
/// layout, a route and a release. `settings_from` is where the project's
/// `review.json` is looked for first (the input project), then beside
/// the board. Never an error of the run: a review that fails says so in
/// one line.
pub fn review_result(
    directory: &Path,
    board_id: &str,
    settings_from: Option<&Path>,
    findings_file: &Path,
) -> Vec<String> {
    let settings = settings_from
        .map(|from| from.join(crate::quality::review::REVIEW_FILE))
        .filter(|path| path.is_file());
    match review_kicad_project(directory, board_id, settings.as_deref(), None) {
        Ok(review) => {
            let written = serde_json::to_string_pretty(&review)
                .map_err(|error| error.to_string())
                .and_then(|text| crate::write_atomically(findings_file, text.as_bytes()));
            let mut lines = review.brief(3, written.is_ok().then_some(findings_file));
            if let Err(error) = written {
                lines.push(format!(
                    "review: the findings file was not written: {error}"
                ));
            }
            lines
        }
        Err(error) => vec![format!("review: not made: {error}")],
    }
}
