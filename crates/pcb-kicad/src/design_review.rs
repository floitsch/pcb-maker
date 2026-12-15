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

/// A neck: this much track or more at the net's narrowest width, in a net
/// that runs `WIDE_SHARE` of its length `WIDE_FACTOR` times as wide.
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
        // times its narrow run's width or wider, and has more track at
        // that narrow width than a pad's entry. A net drawn thin throughout is the
        // designer's (or the class's) width, which the verdict's line on
        // supply widths names; here it would fire on most boards.
        .filter_map(|net| {
            let narrow = net.narrow_run_width_mm.unwrap_or(net.class_width_mm);
            let by_width = widths.get(&net.net)?;
            let total: f64 = by_width.values().sum();
            let at = |from: f64, to: f64| -> f64 {
                by_width
                    .iter()
                    .filter(|(width, _)| {
                        let width = **width as f64 / 1000.0;
                        width >= from - 1e-6 && width <= to + 1e-6
                    })
                    .map(|(_, length)| *length)
                    .sum()
            };
            let thin = at(0.0, narrow);
            let wide = at(WIDE_FACTOR * narrow, f64::INFINITY);
            (thin >= NECK_MM && wide >= WIDE_SHARE * total).then_some((net, thin))
        })
        .map(|(net, thin)| {
            let place = net.narrow_run_at.as_ref();
            KiCadReviewExtra {
                rule: THIN_TRACK_RULE.to_string(),
                severity: KiCadReviewSeverity::WorthALook,
                object: net.net.clone(),
                what: format!(
                    "{} is on a power path and necks down to {} mm for {} mm, while much of its {} mm of track is at least {} times as wide{}",
                    net.net,
                    width(net.narrow_run_width_mm.unwrap_or(net.class_width_mm)),
                    mm(thin),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// +5V from an inductor (a power path) to a header: `neck` mm wide
    /// between x 120 and 126, 1 mm wide elsewhere.
    fn project(name: &str, neck: f64) -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "pcb-maker-design-review-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let board = format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (general (thickness 1.6))
  (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (5 "F.SilkS" user) (25 "Edge.Cuts" user))
  (gr_rect (start 100 100) (end 140 130) (layer "Edge.Cuts") (stroke (width 0.1) (type default)) (fill no))
  (footprint "Inductor_SMD:L_1210_3225Metric" (layer "F.Cu") (at 105 110)
    (property "Reference" "L1" (at 0 -2) (layer "F.SilkS"))
    (property "Value" "4u7" (at 0 2) (layer "F.Fab"))
    (pad "1" smd rect (at -1.5 0) (size 1.2 2.4) (layers "F.Cu" "F.Mask" "F.Paste") (net "VIN"))
    (pad "2" smd rect (at 1.5 0) (size 1.2 2.4) (layers "F.Cu" "F.Mask" "F.Paste") (net "+5V")))
  (footprint "Connector_PinHeader_2.54mm:PinHeader_1x02" (layer "F.Cu") (at 135 110)
    (property "Reference" "J1" (at 0 -2) (layer "F.SilkS"))
    (property "Value" "OUT" (at 0 2) (layer "F.Fab"))
    (pad "1" thru_hole rect (at 0 0) (size 1.7 1.7) (drill 1) (layers "*.Cu" "*.Mask") (net "+5V"))
    (pad "2" thru_hole rect (at 0 2.54) (size 1.7 1.7) (drill 1) (layers "*.Cu" "*.Mask") (net "GND")))
  (segment (start 106.5 110) (end 120 110) (width 1) (layer "F.Cu") (net "+5V"))
  (segment (start 120 110) (end 126 110) (width {neck}) (layer "F.Cu") (net "+5V"))
  (segment (start 126 110) (end 135 110) (width 1) (layer "F.Cu") (net "+5V"))
)"#
        );
        std::fs::write(directory.join("t.kicad_pcb"), board).unwrap();
        directory
    }

    #[test]
    fn a_neck_in_a_power_path_is_found_and_an_even_width_is_not() {
        let necked = project("neck", 0.2);
        let review = review_kicad_project(&necked, "t", None, None).unwrap();
        let finding = review
            .findings
            .iter()
            .find(|finding| finding.rule == THIN_TRACK_RULE)
            .expect("the neck is found");
        assert_eq!(finding.object, "+5V");
        assert!(
            finding.what.contains("necks down to 0.2 mm for 6 mm"),
            "{}",
            finding.what
        );
        let even = project("even", 1.0);
        let review = review_kicad_project(&even, "t", None, None).unwrap();
        assert!(
            !review
                .findings
                .iter()
                .any(|finding| finding.rule == THIN_TRACK_RULE)
        );
        for directory in [necked, even] {
            let _ = std::fs::remove_dir_all(directory);
        }
    }
}
