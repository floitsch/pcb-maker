// Copyright (C) 2026 Florian Loitsch.

//! The design review of a board in its project (docs/agents/review.md):
//! the board's own findings (pcb-kicad-route `quality::review`) and the
//! two rules that need this crate: a power path through a thin track
//! (the project's net classes decide which nets are judged) and a differential
//! pair whose ends hold their pads in opposite orders.

use crate::Expr;
use crate::quality::review::{
    KiCadReview, KiCadReviewExtra, KiCadReviewProfile, KiCadReviewSeverity, PAIR_ORDER_RULE,
    THIN_TRACK_RULE, review_kicad_board,
};
use std::collections::BTreeMap;
use std::path::Path;

/// A stretch: this much track or more at the net's narrowest width (less
/// is a pad's entry).
const STRETCH_MM: f64 = 2.0;
/// The narrowest stretch of a net on a power path is a finding when it
/// carries less than this at a 10 K rise: a track under 0.19 mm. The
/// current is not on the board, so the limit is below what the common
/// default track of 0.2 mm carries (0.74 A): a rail of 100 mA drawn at
/// the default is not named. docs/design-review.md has the counts the
/// limit was set by.
const LEAST_AMPS: f64 = 0.7;

/// A length for a message: one decimal, no trailing zero.
fn mm(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_string()
}

fn width(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The current a track `width_mm` wide carries at a 10 K rise by
/// IPC-2221's formula for an outer layer (I = 0.048 dT^0.44 A^0.725, A in
/// square mils) in 35 um copper. The copper's weight is not read: 70 um
/// carries 1.65 times as much, an inner layer half.
fn amps_at_10_k(width_mm: f64) -> f64 {
    let area = width_mm / 0.0254 * 1.378;
    0.048 * 10.0_f64.powf(0.44) * area.powf(0.725)
}

/// One straight track: layer, ends, width.
type Piece = (String, [f64; 2], [f64; 2], f64);

fn point_to_piece(point: [f64; 2], piece: &Piece) -> f64 {
    let (a, b) = (piece.1, piece.2);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let squared = dx * dx + dy * dy;
    let t = if squared < 1.0e-12 {
        0.0
    } else {
        (((point[0] - a[0]) * dx + (point[1] - a[1]) * dy) / squared).clamp(0.0, 1.0)
    };
    (point[0] - a[0] - t * dx).hypot(point[1] - a[1] - t * dy)
}

/// Whether `piece` lies within a wider piece of `all` on its layer: no
/// narrow copper (the link that joins a track widened to one side to its
/// centre line, a thin track drawn over a wide one).
fn within_wider(piece: &Piece, all: &[Piece]) -> bool {
    all.iter().any(|wider| {
        let slack = (wider.3 - piece.3) / 2.0;
        wider.0 == piece.0
            && slack > 1.0e-6
            && point_to_piece(piece.1, wider) <= slack + 0.01
            && point_to_piece(piece.2, wider) <= slack + 0.01
    })
}

/// The nets on a power path whose narrowest stretch of track carries less
/// than `LEAST_AMPS`: the same statement for a net drawn thin throughout
/// and for one that is wide elsewhere. Which nets are on a power path is
/// the router's finding from the parts (`rules.supply_widths`); a net in
/// a class of the project with a width of its own is the project's.
fn thin_tracks(directory: &Path, board_id: &str, pcb: &Expr) -> Vec<KiCadReviewExtra> {
    let Some((supplies, floors)) = crate::resolve_project_rules(
        &directory.join(format!("{board_id}.kicad_pro")),
        &directory.join(format!("{board_id}.kicad_pcb")),
    )
    .ok()
    .and_then(|config| config.project_rules)
    .map(|rules| (rules.supply_widths, rules.class_width_floors)) else {
        return Vec::new();
    };
    let names = crate::NetNames::of(pcb);
    let codes = crate::net_codes(pcb);
    let mut pieces: BTreeMap<String, Vec<Piece>> = BTreeMap::new();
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
        let layer = crate::form_atom(item, "layer", 1).unwrap_or("").to_string();
        pieces
            .entry(names.normalize(net).to_string())
            .or_default()
            .push((layer, start, end, width));
    }
    let mut findings = Vec::new();
    for supply in supplies.iter().filter(|supply| supply.power_path()) {
        let Some(all) = pieces.get(&supply.net) else {
            continue;
        };
        let long = |piece: &Piece| (piece.1[0] - piece.2[0]).hypot(piece.1[1] - piece.2[1]);
        let total: f64 = all.iter().map(long).sum();
        let mut open: Vec<&Piece> = all
            .iter()
            .filter(|piece| piece.3 > 0.0 && !within_wider(piece, all))
            .collect();
        open.sort_by(|a, b| a.3.total_cmp(&b.3));
        // The narrowest width with a stretch of track at it or under it.
        let mut thin = 0.0;
        let mut narrowest = None;
        for (index, piece) in open.iter().enumerate() {
            thin += long(piece);
            let last_of_width = open
                .get(index + 1)
                .is_none_or(|next| next.3 > piece.3 + 1.0e-6);
            if last_of_width && thin >= STRETCH_MM {
                narrowest = Some((piece.3, index));
                break;
            }
        }
        let Some((narrow, last)) = narrowest else {
            continue;
        };
        let amps = amps_at_10_k(narrow);
        // A width the net's class was given as its minimum is what was
        // asked for (`net_classes[].min_track_width_mm`).
        if amps >= LEAST_AMPS
            || floors
                .get(&supply.net)
                .is_some_and(|floor| narrow >= floor - 1.0e-6)
        {
            continue;
        }
        let longest = open[..=last]
            .iter()
            .max_by(|a, b| long(a).total_cmp(&long(b)))
            .expect("a stretch has a piece");
        findings.push(KiCadReviewExtra {
            rule: THIN_TRACK_RULE.to_string(),
            // The current is not on the board: a note, with the figure
            // to hold against it.
            severity: KiCadReviewSeverity::Note,
            object: supply.net.clone(),
            what: format!(
                "{} is on a power path and {} mm wide at its narrowest, for {} mm of its {} mm of track: that carries about {:.1} A at a 10 K rise (IPC-2221, 35 um outer copper)",
                supply.net,
                width(narrow),
                mm(thin),
                mm(total),
                amps,
            ),
            nets: vec![supply.net.clone()],
            parts: Vec::new(),
            layer: Some(longest.0.clone()),
            at: Some([
                (longest.1[0] + longest.2[0]) / 2.0,
                (longest.1[1] + longest.2[1]) / 2.0,
            ]),
        });
    }
    findings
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
    fn a_thin_stretch_of_a_power_path_is_named_whatever_the_rest_is() {
        // A neck in a wide net and a net thin throughout: the same
        // finding. A wide net and a short thin entry: none.
        let thin = |name: &str, neck: f64| {
            let directory = project(name, neck);
            let review = review_kicad_project(&directory, "t", None, None).unwrap();
            let _ = std::fs::remove_dir_all(directory);
            review
                .findings
                .into_iter()
                .find(|finding| finding.rule == THIN_TRACK_RULE)
        };
        let finding = thin("neck", 0.15).expect("the neck is found");
        assert_eq!(finding.object, "+5V");
        assert_eq!(finding.severity, KiCadReviewSeverity::Note);
        assert!(
            finding
                .what
                .contains("0.15 mm wide at its narrowest, for 6 mm of its 28.5 mm of track: that carries about 0.6 A"),
            "{}",
            finding.what
        );
        assert_eq!(finding.at, Some([123.0, 110.0]));
        assert!(thin("even", 1.0).is_none());
        assert!(thin("default", 0.2).is_none());

        let directory = project("throughout", 0.15);
        let path = directory.join("t.kicad_pcb");
        let board = std::fs::read_to_string(&path)
            .unwrap()
            .replace("(width 1)", "(width 0.15)");
        std::fs::write(&path, board).unwrap();
        let review = review_kicad_project(&directory, "t", None, None).unwrap();
        let _ = std::fs::remove_dir_all(directory);
        let finding = review
            .findings
            .iter()
            .find(|finding| finding.rule == THIN_TRACK_RULE)
            .expect("a net thin throughout is found");
        assert!(
            finding
                .what
                .contains("0.15 mm wide at its narrowest, for 28.5 mm of its 28.5 mm"),
            "{}",
            finding.what
        );
    }

    #[test]
    fn a_thin_track_inside_a_wide_one_is_no_narrow_copper() {
        let wide: Piece = ("F.Cu".into(), [0.0, 0.0], [10.0, 0.0], 1.0);
        let link: Piece = ("F.Cu".into(), [2.0, 0.3], [5.0, 0.3], 0.2);
        let beside: Piece = ("F.Cu".into(), [2.0, 0.6], [5.0, 0.6], 0.2);
        let other_layer: Piece = ("B.Cu".into(), [2.0, 0.0], [5.0, 0.0], 0.2);
        let all = [
            wide.clone(),
            link.clone(),
            beside.clone(),
            other_layer.clone(),
        ];
        assert!(within_wider(&link, &all));
        assert!(!within_wider(&beside, &all));
        assert!(!within_wider(&other_layer, &all));
        assert!(!within_wider(&wide, &all));
        assert!((amps_at_10_k(0.2) - 0.744).abs() < 0.005);
        assert!((amps_at_10_k(0.25) - 0.875).abs() < 0.005);
    }
}
