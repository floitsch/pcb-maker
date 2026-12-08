// Copyright (C) 2026 Florian Loitsch.

//! Exact native DRC delta for route-reuse admission and diagnostics.

use super::{BTreeMap, Path, Serialize, read_typed_json};
use serde_json::Value;

const EXAMPLE_LIMIT: usize = 6;
const ITEM_LIMIT: usize = 3;
const TEXT_LIMIT: usize = 256;

#[derive(Clone, Debug, Serialize)]
pub struct KiCadRouteReuseFinding {
    #[serde(rename = "type")]
    pub kind: String,
    pub severity: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub excluded: bool,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    pub items: Vec<KiCadRouteReuseFindingItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct KiCadRouteReuseFindingItem {
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net: Option<String>,
    /// The position KiCad reports for this item, such as a track's start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor_mm: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
}

#[derive(Default)]
pub(super) struct Delta {
    pub counts: BTreeMap<String, usize>,
    /// Of `counts`, the findings of severity `error` that are not
    /// excluded: the ones a board's verdict counts.
    pub errors: BTreeMap<String, usize>,
    pub examples: Vec<KiCadRouteReuseFinding>,
}

fn findings<'a>(report: &'a Value, field: &str) -> Result<&'a [Value], String> {
    report[field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("KiCad's reuse check did not report {field}"))
}

/// Whether a schematic parity finding of this type can make prior copper
/// wrong. Reuse copies copper to the nets the current board's pads carry,
/// so a finding that says the board's footprints, pads or nets differ
/// from the schematic blocks it; one that compares a footprint's text
/// fields with its symbol's (KiCad's `footprint_symbol_field_mismatch`: a
/// description or a value spelled differently) says nothing about a pad's
/// net and does not. Every other type blocks, also one unknown here.
pub(crate) fn parity_blocks_reuse(kind: &str) -> bool {
    kind != "footprint_symbol_field_mismatch"
}

/// The parity findings that block reuse (`parity_blocks_reuse`), by type.
pub(super) fn parity_counts(report: &Value) -> Result<BTreeMap<String, usize>, String> {
    let mut counts = BTreeMap::new();
    for item in findings(report, "schematic_parity")? {
        let kind = item["type"].as_str().unwrap_or("unknown");
        if parity_blocks_reuse(kind) {
            *counts.entry(kind.to_string()).or_default() += 1;
        }
    }
    Ok(counts)
}

/// KiCad's unconnected items in a report of `write_drc`.
pub(super) fn unconnected_count(report: &Value) -> Result<usize, String> {
    findings(report, "unconnected_items").map(<[Value]>::len)
}

/// KiCad's unconnected items per net: the net its first item names
/// (both ends of an unconnected item are on one net), `""` where none.
fn unconnected_by_net(report: &Value) -> Result<BTreeMap<String, usize>, String> {
    let mut nets = BTreeMap::new();
    for finding in findings(report, "unconnected_items")? {
        let net = finding["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|item| reported_net(item["description"].as_str()?))
            .unwrap_or("");
        *nets.entry(net.to_string()).or_default() += 1;
    }
    Ok(nets)
}

/// A net's name without the sheet's slash, as the pads' and KiCad's
/// reports' names are compared here.
pub(super) fn bare(net: &str) -> &str {
    net.strip_prefix('/').unwrap_or(net)
}

/// Whether every net that kept its previous copper (`kept`) has no more
/// unconnected items on the trial's board than on the previous board
/// (both reports of `write_drc`): the nets a change did not touch must be
/// no worse for it. `Err` names the nets that are; `Ok` the other nets
/// that have more than before (the ones routed anew that stayed open),
/// each with its counts before and now.
pub(super) fn kept_nets_no_worse(
    previous: &Value,
    trial: &Value,
    kept: &[String],
) -> Result<BTreeMap<String, [usize; 2]>, String> {
    let before = unconnected_by_net(previous)?;
    let before: BTreeMap<&str, usize> = before
        .iter()
        .map(|(net, count)| (bare(net), *count))
        .collect();
    let kept: std::collections::BTreeSet<&str> = kept.iter().map(|net| bare(net)).collect();
    let mut worse = Vec::new();
    let mut added = BTreeMap::new();
    for (net, count) in unconnected_by_net(trial)? {
        let was = before.get(bare(&net)).copied().unwrap_or(0);
        if count <= was {
            continue;
        }
        if kept.contains(bare(&net)) {
            worse.push(format!("{net} {count} against {was}"));
        } else {
            added.insert(net, [was, count]);
        }
    }
    if worse.is_empty() {
        Ok(added)
    } else {
        Err(format!(
            "nets that kept their copper have more unconnected items than on the previous board ({})",
            worse.join(", ")
        ))
    }
}

/// The nets named by the findings of `candidate` that `baseline` does not
/// have (unconnected items aside): the tracks, vias and pads KiCad lists
/// as their items. `baseline` is the board without the prior copper and
/// `candidate` the same board with it, before anything is routed, so each
/// such finding is one the prior copper causes on the current board, and
/// the nets it names are the ones whose prior copper is withheld. Also
/// returns how many new findings name no net at all (they cannot be
/// withheld; the comparison after the route decides on them).
pub(super) fn new_finding_nets(
    baseline: &Value,
    candidate: &Value,
) -> Result<(std::collections::BTreeSet<String>, usize), String> {
    let mut counts = BTreeMap::<String, usize>::new();
    for item in findings(baseline, "violations")? {
        *counts.entry(finding_key(item)).or_default() += 1;
    }
    let mut nets = std::collections::BTreeSet::new();
    let mut unnamed = 0;
    for finding in findings(candidate, "violations")? {
        if withholds_nothing(finding) {
            continue;
        }
        if let Some(count) = counts
            .get_mut(&finding_key(finding))
            .filter(|count| **count != 0)
        {
            *count -= 1;
            continue;
        }
        let named: Vec<&str> = finding["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                // (A witness-neutral item is its net.) Only tracks, arcs
                // and vias are prior copper: a pad or a pour a finding
                // names beside them is the current board's, and its net
                // has done nothing (a moved part's GND pad on another
                // net's track blames that track's net, not GND).
                item["net"].as_str().or_else(|| {
                    let description = item["description"].as_str()?;
                    (!description.starts_with("Pad ")
                        && !description.starts_with("PTH pad ")
                        && !description.starts_with("NPTH pad ")
                        && !description.starts_with("Zone "))
                    .then(|| reported_net(description))
                    .flatten()
                })
            })
            .collect();
        if named.is_empty() {
            unnamed += 1;
        }
        nets.extend(named.into_iter().map(str::to_string));
    }
    Ok((nets, unnamed))
}

/// Whether a new finding of the board with the prior copper withholds no
/// net's copper: one a board's verdict does not count against it
/// (`native_report::count_scoped_drc_errors`: a warning, an excluded
/// finding, a type that is never counted: silkscreen, texts, library
/// comparisons). The continued board is judged by the errors it adds
/// (`Delta::errors`), so only those cost a net its copper; a warning the
/// previous board was accepted with comes back with the kept copper and
/// is reported (`new_findings`). On cynthion-hardware, whose custom rules
/// keep silkscreen off vias, 32 `silk_overlap` warnings at vias the
/// previous board has too withheld the copper of 30 nets for one
/// resistor's footprint (28 unconnected items against the previous 8),
/// and one dangling plane stub of the previous board, a warning, all of
/// GND's.
fn withholds_nothing(finding: &Value) -> bool {
    finding["severity"] != "error"
        || finding["excluded"].as_bool() == Some(true)
        || finding["type"]
            .as_str()
            .is_some_and(pcb_kicad_check::native_report::is_cosmetic_drc)
}

/// Why the report of the current input without the prior copper already
/// rules the trial out, before anything is routed: a severity it does not
/// cover, or a finding type copper can change at KiCad's cap (the trial's
/// report has at least as many, and its comparison would refuse the board
/// after the whole route).
pub(super) fn input_refusal(baseline: &Value) -> Result<(), String> {
    covers_all_severities(baseline)?;
    match crate::open_repair::copper_finding_types_at_cap(baseline).first() {
        Some(kind) => Err(format!(
            "KiCad's check of the current input reached the DRC finding cap for {kind}: what the prior copper adds cannot be told"
        )),
        None => Ok(()),
    }
}

fn covers_all_severities(report: &Value) -> Result<(), String> {
    let severities = findings(report, "included_severities")?;
    if ["error", "warning", "exclusion"]
        .iter()
        .any(|severity| !severities.iter().any(|known| known == *severity))
    {
        return Err("KiCad's reuse check did not cover all DRC severities".into());
    }
    Ok(())
}

fn finding_key(finding: &Value) -> String {
    // Match the full native finding, including item identity, position,
    // severity and exclusion, with item order ignored.
    let mut copy = finding.clone();
    if let Some(items) = copy["items"].as_array_mut() {
        items.sort_by_cached_key(Value::to_string);
    }
    copy.to_string()
}

/// Returns the count of each new KiCad finding of any severity. Missing
/// parity evidence, an incomplete route, or an incomplete DRC rejects reuse.
pub fn check_route_reuse(
    baseline_drc: &Path,
    trial_drc: &Path,
) -> Result<BTreeMap<String, usize>, String> {
    compare_drc(baseline_drc, trial_drc).map(|delta| delta.counts)
}

pub(super) fn compare_drc(baseline_drc: &Path, trial_drc: &Path) -> Result<Delta, String> {
    compare_reports(
        &read_typed_json(baseline_drc)?,
        &read_typed_json(trial_drc)?,
        0,
    )
}

/// A report of `write_drc` as the comparisons read it: the findings of
/// one-net rules name their net, not the items KiCad happened to pick
/// (`pcb_kicad_check::net_witness`: which tracks of a joint KiCad names
/// for a narrow connection follows the path of the checked file, and the
/// baseline and the trial are checked in two directories). `board` is the
/// trial's board, which holds every item of the baseline's too. A board
/// that cannot be read leaves the report as KiCad wrote it.
fn witness_neutral(report: &Path, board: &Path) -> Result<Value, String> {
    let report = read_typed_json(report)?;
    let parsed = std::fs::read_to_string(board)
        .ok()
        .and_then(|text| pcb_kicad_file::canonical_order::parse_board(&text).ok());
    Ok(match parsed {
        Some(board) => pcb_kicad_check::net_witness::net_witness_neutral(&board, &report),
        None => report,
    })
}

/// `compare_drc` on the witness-neutral reports (`witness_neutral`, by
/// the trial's `board`), for a trial that may leave up to `allowed_open`
/// unconnected items (a layout continuing a previous board that was not
/// complete: as many as KiCad counts on that board; 0 otherwise).
pub(super) fn compare_drc_allowing(
    baseline_drc: &Path,
    trial_drc: &Path,
    board: &Path,
    allowed_open: usize,
) -> Result<Delta, String> {
    compare_reports(
        &witness_neutral(baseline_drc, board)?,
        &witness_neutral(trial_drc, board)?,
        allowed_open,
    )
}

/// `new_finding_nets` on the witness-neutral reports, by the board with
/// the prior copper.
pub(super) fn blamed_nets(
    baseline_drc: &Path,
    candidate_drc: &Path,
    board: &Path,
) -> Result<(std::collections::BTreeSet<String>, usize), String> {
    new_finding_nets(
        &witness_neutral(baseline_drc, board)?,
        &witness_neutral(candidate_drc, board)?,
    )
}

fn compare_reports(baseline: &Value, trial: &Value, allowed_open: usize) -> Result<Delta, String> {
    for report in [baseline, trial] {
        covers_all_severities(report)?;
    }
    let open = unconnected_count(trial)?;
    if open > allowed_open {
        return Err(if allowed_open == 0 {
            "KiCad found open connections in the seeded trial".into()
        } else {
            format!(
                "KiCad found {open} open connections in the seeded trial, more than the previous board's {allowed_open}"
            )
        });
    }
    if !parity_counts(baseline)?.is_empty() || !parity_counts(trial)?.is_empty() {
        return Err(
            "KiCad found schematic parity issues in the current input or seeded trial".into(),
        );
    }
    // The findings copper cannot change (`COPPER_INDEPENDENT_TYPES`) are
    // not compared and their cap refuses nothing, as in the open repairs:
    // where KiCad caps them, two checks may list different ones.
    let copper =
        |item: &&Value| !pcb_kicad_check::native_report::is_copper_independent_finding(item);
    if let Some(kind) = crate::open_repair::copper_finding_types_at_cap(trial).first() {
        return Err(format!(
            "KiCad's seeded trial reached the DRC finding cap for {kind}"
        ));
    }
    let mut counts = BTreeMap::<String, usize>::new();
    for item in findings(baseline, "violations")?.iter().filter(copper) {
        *counts.entry(finding_key(item)).or_default() += 1;
    }
    let metric = trial["coordinate_units"] == "mm";
    let mut delta = Delta::default();
    let mut extra_examples = Vec::new();
    for item in findings(trial, "violations")?.iter().filter(copper) {
        let kind = item["type"]
            .as_str()
            .ok_or("KiCad DRC finding has no type")?;
        if let Some(count) = counts
            .get_mut(&finding_key(item))
            .filter(|count| **count != 0)
        {
            *count -= 1;
            continue;
        }
        *delta.counts.entry(kind.to_string()).or_default() += 1;
        if item["severity"] == "error" && item["excluded"].as_bool() != Some(true) {
            *delta.errors.entry(kind.to_string()).or_default() += 1;
        }
        if delta.examples.len() == EXAMPLE_LIMIT {
            continue;
        }
        // Give each reported type a representative before using the spare
        // slots for additional findings of the same type.
        let samples = if delta.examples.iter().any(|example| example.kind == kind) {
            &mut extra_examples
        } else {
            &mut delta.examples
        };
        if samples.len() < EXAMPLE_LIMIT
            && let Some(example) = finding_example(kind, item, metric)
        {
            samples.push(example);
        }
    }
    delta.examples.extend(
        extra_examples
            .into_iter()
            .take(EXAMPLE_LIMIT - delta.examples.len()),
    );
    Ok(delta)
}

fn short_text(text: &str) -> String {
    let mut chars = text.chars();
    let mut shown: String = chars.by_ref().take(TEXT_LIMIT).collect();
    if chars.next().is_some() {
        shown.push('…');
    }
    shown
}

fn finding_example(kind: &str, finding: &Value, metric: bool) -> Option<KiCadRouteReuseFinding> {
    let description = finding["description"].as_str()?;
    let named_rule = finding["rule"].as_str().or_else(|| {
        // KiCad puts simple named rules at the end of the description.
        // The full description also preserves other native rule formats.
        description.split_once("(rule '")?.1.strip_suffix("')")
    });
    Some(KiCadRouteReuseFinding {
        kind: kind.into(),
        severity: short_text(finding["severity"].as_str()?),
        excluded: finding["excluded"].as_bool().unwrap_or(false),
        description: short_text(description),
        rule: named_rule.filter(|rule| !rule.is_empty()).map(short_text),
        items: finding["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| item_example(item, metric))
            .take(ITEM_LIMIT)
            .collect(),
    })
}

fn item_example(item: &Value, metric: bool) -> Option<KiCadRouteReuseFindingItem> {
    let description = item["description"].as_str()?;
    let anchor_mm = if metric {
        item["pos"]["x"]
            .as_f64()
            .zip(item["pos"]["y"].as_f64())
            .map(|(x, y)| [x, y])
            .filter(|at| !(description.starts_with("Zone ") && *at == [0.0, 0.0]))
    } else {
        None
    };
    Some(KiCadRouteReuseFindingItem {
        description: short_text(description),
        net: reported_net(description).map(short_text),
        anchor_mm,
        uuid: item["uuid"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(short_text),
    })
}

fn reported_net(description: &str) -> Option<&str> {
    let net = if let Some(pad) = description.strip_prefix("Pad ") {
        pad.split_once(" [")?.1.rsplit_once("] of ")?.0
    } else {
        let copper = [
            "Track [",
            "Arc [",
            "Via [",
            "Through via [",
            "Blind via [",
            "Buried via [",
            "Micro via [",
            "Zone [",
        ]
        .into_iter()
        .find_map(|kind| description.strip_prefix(kind))?;
        copper.rsplit_once("] on ")?.0
    };
    (!net.is_empty() && net != "<no net>").then_some(net)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(violations: Vec<Value>) -> Value {
        json!({
            "coordinate_units": "mm",
            "included_severities": ["error", "warning", "exclusion"],
            "unconnected_items": [],
            "schematic_parity": [],
            "violations": violations,
        })
    }

    #[test]
    fn the_preflight_counts_native_parity_types() {
        let mut baseline = report(vec![]);
        assert!(parity_counts(&baseline).unwrap().is_empty());
        baseline["schematic_parity"] = json!([
            {"type": "missing_footprint"},
            {"type": "net_conflict"},
            {"type": "net_conflict"},
        ]);
        assert_eq!(
            parity_counts(&baseline).unwrap(),
            BTreeMap::from([("missing_footprint".into(), 1), ("net_conflict".into(), 2)])
        );
        let trial = report(vec![]);
        assert!(compare_reports(&baseline, &trial, 0).is_err());
        assert!(parity_counts(&json!({})).is_err());
    }

    #[test]
    fn a_narrow_connection_is_the_same_finding_whichever_tracks_kicad_names() {
        // KiCad 10.0.8 names other tracks of the same joint when the
        // checked file lies in another directory: the baseline's and the
        // trial's reports must still agree on the finding.
        let root = std::env::temp_dir().join(format!("reuse-witness-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let board = root.join("b.kicad_pcb");
        std::fs::write(
            &board,
            r#"(kicad_pcb (version 20241229) (generator "pcbnew")
            (segment (start 1 1) (end 2 1) (width 0.09) (layer "F.Cu") (net "+3V3") (uuid "a"))
            (segment (start 2 1) (end 3 1) (width 0.09) (layer "F.Cu") (net "+3V3") (uuid "b"))
            (segment (start 3 1) (end 4 1) (width 0.09) (layer "F.Cu") (net "+3V3") (uuid "c"))
            (segment (start 1 5) (end 2 5) (width 0.09) (layer "F.Cu") (net "GND") (uuid "d")))"#,
        )
        .unwrap();
        let neck = |first: &str, second: &str| {
            json!({
                // (An error: a warning withholds no copper.)
                "type": "connection_width", "severity": "error",
                "description": "Copper connection too narrow (rule min 0.2 mm; actual 0.09 mm)",
                "items": [
                    {"description": "Track [+3V3] on F.Cu", "uuid": first, "pos": {"x": 1, "y": 1}},
                    {"description": "Track [+3V3] on F.Cu", "uuid": second, "pos": {"x": 2, "y": 1}},
                ],
            })
        };
        let write = |name: &str, violations: Vec<Value>| {
            let path = root.join(name);
            std::fs::write(&path, report(violations).to_string()).unwrap();
            path
        };
        let baseline = write("baseline.json", vec![neck("a", "b")]);
        let same_joint = write("trial.json", vec![neck("b", "c")]);
        // By full item identity the trial's finding would be new.
        assert_eq!(
            compare_drc(&baseline, &same_joint).unwrap().counts["connection_width"],
            1
        );
        assert!(
            compare_drc_allowing(&baseline, &same_joint, &board, 0)
                .unwrap()
                .counts
                .is_empty()
        );
        assert!(
            blamed_nets(&baseline, &same_joint, &board)
                .unwrap()
                .0
                .is_empty()
        );
        // A second neck, or one on another net, is still new, and blamed.
        let another = write("another.json", vec![neck("a", "b"), neck("d", "d")]);
        assert_eq!(
            compare_drc_allowing(&baseline, &another, &board, 0)
                .unwrap()
                .counts["connection_width"],
            1
        );
        assert_eq!(
            blamed_nets(&baseline, &another, &board)
                .unwrap()
                .0
                .into_iter()
                .collect::<Vec<_>>(),
            ["GND".to_string()]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_text_field_mismatch_does_not_block_and_other_parity_does() {
        let mut baseline = report(vec![]);
        baseline["schematic_parity"] = json!([
            {"type": "footprint_symbol_field_mismatch"},
            {"type": "footprint_symbol_field_mismatch"},
        ]);
        assert!(parity_counts(&baseline).unwrap().is_empty());
        assert!(compare_reports(&baseline, &baseline, 0).is_ok());
        baseline["schematic_parity"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type": "some_future_type"}));
        assert_eq!(parity_counts(&baseline).unwrap()["some_future_type"], 1);
        assert!(compare_reports(&baseline, &baseline, 0).is_err());
    }

    #[test]
    fn opens_are_admitted_up_to_the_previous_boards_count() {
        let baseline = report(vec![]);
        let mut trial = report(vec![]);
        trial["unconnected_items"] =
            json!([{"type": "unconnected_items"}, {"type": "unconnected_items"}]);
        assert_eq!(unconnected_count(&trial).unwrap(), 2);
        assert!(compare_reports(&baseline, &trial, 0).is_err());
        let refused = compare_reports(&baseline, &trial, 1).err().unwrap();
        assert!(refused.contains("2 open connections") && refused.contains("previous board's 1"));
        assert!(
            compare_reports(&baseline, &trial, 2)
                .unwrap()
                .counts
                .is_empty()
        );
    }

    #[test]
    fn a_net_that_kept_its_copper_must_be_no_worse_and_the_others_are_listed() {
        let open = |nets: &[&str]| {
            let mut value = report(vec![]);
            value["unconnected_items"] = nets
                .iter()
                .map(|net| {
                    json!({"type": "unconnected_items", "items": [
                        {"description": format!("Pad 1 [{net}] of U1 on F.Cu")},
                        {"description": format!("Track [{net}] on F.Cu, length 1 mm")}]})
                })
                .collect();
            value
        };
        let previous = open(&["/ICE_2", "/ICE_25", "/ICE_25", "GND"]);
        let kept: Vec<String> = ["ICE_2", "/ICE_25", "GND", "+3V3"]
            .map(String::from)
            .to_vec();
        // The kept nets as before; the nets routed anew are listed.
        let trial = open(&[
            "/ICE_2", "/ICE_25", "/ICE_25", "GND", "/LED_G", "/LED_G", "/XIN",
        ]);
        assert_eq!(
            kept_nets_no_worse(&previous, &trial, &kept).unwrap(),
            BTreeMap::from([("/LED_G".to_string(), [0, 2]), ("/XIN".to_string(), [0, 1])])
        );
        // A net without copper to keep that was open before and is as
        // open now is not listed: nothing was added.
        let unrouted = open(&["/ICE_2", "/ADC3"]);
        assert!(
            kept_nets_no_worse(&open(&["/ICE_2", "/ADC3"]), &unrouted, &kept)
                .unwrap()
                .is_empty()
        );
        // A kept net with one more open item, or newly open, refuses.
        let worse = open(&["/ICE_2", "/ICE_2", "+3V3"]);
        let refusal = kept_nets_no_worse(&previous, &worse, &kept).err().unwrap();
        assert!(
            refusal.contains("/ICE_2 2 against 1") && refusal.contains("+3V3 1 against 0"),
            "{refusal}"
        );
        // Fewer is fine.
        assert!(
            kept_nets_no_worse(&previous, &open(&["GND"]), &kept)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn new_findings_name_the_nets_whose_prior_copper_causes_them() {
        let old = json!({
            "type": "silk_overlap", "severity": "warning", "description": "Silkscreen overlap",
            "items": [{"description": "Text 'A' on F.Silkscreen", "pos": {"x": 1, "y": 2}}],
        });
        let short = json!({
            "type": "shorting_items", "severity": "error", "description": "Items shorting two nets",
            "items": [
                {"description": "Track [/SCK] on F.Cu, length 1.2 mm", "pos": {"x": 3, "y": 4}},
                {"description": "Pad 2 [/BTN] of SW1 on F.Cu", "pos": {"x": 3, "y": 4}},
            ],
        });
        let courtyard = json!({
            "type": "courtyards_overlap", "severity": "error", "description": "Courtyards overlap",
            "items": [{"description": "Footprint R1", "pos": {"x": 5, "y": 6}}],
        });
        let baseline = report(vec![old.clone()]);
        let candidate = report(vec![old, short, courtyard]);
        let (nets, unnamed) = new_finding_nets(&baseline, &candidate).unwrap();
        // The track's net, not the moved pad's.
        assert_eq!(nets.into_iter().collect::<Vec<_>>(), ["/SCK".to_string()]);
        assert_eq!(unnamed, 1);
        let (nets, unnamed) = new_finding_nets(&candidate, &candidate).unwrap();
        assert!(nets.is_empty() && unnamed == 0);
    }

    /// Trial 2026-12-03 (cynthion-hardware, 348 footprints): the checks
    /// run without the user's libraries, so every footprint has a library
    /// warning and the type is at KiCad's cap on the input and the trial
    /// alike. The trial's own cap test refused the continued board after
    /// its whole route.
    #[test]
    fn the_cap_of_findings_copper_cannot_change_refuses_nothing() {
        let library = |first: usize| -> Vec<Value> {
            (first..first + 199)
                .map(|index| {
                    json!({"type": "lib_footprint_issues", "severity": "warning",
                        "description": "library", "items": [{"uuid": index.to_string()}]})
                })
                .collect()
        };
        // Two checks list different findings of the capped type.
        let baseline = report(library(0));
        let trial = report(library(100));
        let delta = compare_reports(&baseline, &trial, 0).unwrap();
        assert!(delta.counts.is_empty() && delta.errors.is_empty());
        assert!(input_refusal(&baseline).is_ok());
        let (nets, unnamed) = new_finding_nets(&baseline, &trial).unwrap();
        assert!(nets.is_empty() && unnamed == 0);
        // A type copper changes at its cap is told at once, on the input.
        let widths = report(vec![
            json!({"type": "track_width", "severity": "error",
                "description": "width", "items": []});
            199
        ]);
        let refusal = input_refusal(&widths).unwrap_err();
        assert!(refusal.contains("the current input reached the DRC finding cap for track_width"));
        let Err(refusal) = compare_reports(&baseline, &widths, 0) else {
            panic!("a capped type copper changes");
        };
        assert_eq!(
            refusal,
            "KiCad's seeded trial reached the DRC finding cap for track_width"
        );
    }

    /// Same trial: the board's custom rules keep silkscreen off vias, the
    /// previous board has 61 such warnings, and the 32 at kept vias gave
    /// up the copper of 30 nets for one resistor's footprint.
    #[test]
    fn a_finding_no_verdict_counts_withholds_no_copper() {
        let silk = json!({
            "type": "silk_overlap", "severity": "warning",
            "description": "Silkscreen clearance (rule 'silk_graphic_over_via')",
            "items": [
                {"description": "Segment of J8 on F.Silkscreen", "pos": {"x": 1, "y": 2}},
                {"description": "Via [/B7] on F.Cu - B.Cu", "pos": {"x": 1, "y": 2}},
            ],
        });
        let clearance = json!({
            "type": "clearance", "severity": "error", "description": "Clearance violation",
            "items": [
                {"description": "Via [/B8] on F.Cu - B.Cu", "pos": {"x": 3, "y": 4}},
                {"description": "Pad 1 [GND] of R30 on F.Cu", "pos": {"x": 3, "y": 4}},
            ],
        });
        // The previous board's own dangling plane stub, a warning.
        let dangling = json!({
            "type": "track_dangling", "severity": "warning",
            "description": "Track has unconnected end",
            "items": [{"description": "Track [GND] on In1.Cu, length 0.9899 mm",
                "pos": {"x": 5, "y": 6}}],
        });
        let mut excluded = clearance.clone();
        excluded["excluded"] = json!(true);
        excluded["items"][0]["description"] = json!("Via [/B9] on F.Cu - B.Cu");
        let (nets, unnamed) = new_finding_nets(
            &report(vec![]),
            &report(vec![silk, clearance, dangling, excluded]),
        )
        .unwrap();
        assert_eq!(nets.into_iter().collect::<Vec<_>>(), ["/B8".to_string()]);
        assert_eq!(unnamed, 0);
    }

    #[test]
    fn examples_share_exact_multiset_subtraction_with_counts() {
        let mut warning = json!({
            "type": "items_not_allowed",
            "severity": "warning",
            "description": "Items not allowed (rule 'BACK track width restriction')",
            "items": [
                {"description": "Track [BACK] on F.Cu, length 0.5958 mm",
                 "uuid": "track", "pos": {"x": 92.655, "y": 109.025}},
                {"description": "Rule Area [comment] on F.Cu",
                 "uuid": "area", "pos": {"x": 47.635, "y": 20.32}},
            ]
        });
        let baseline = report(vec![warning.clone()]);
        warning["items"].as_array_mut().unwrap().reverse();
        assert!(
            compare_reports(&baseline, &report(vec![warning.clone()]), 0)
                .unwrap()
                .examples
                .is_empty()
        );
        let delta = compare_reports(&baseline, &report(vec![warning.clone(), warning]), 0).unwrap();
        assert_eq!(delta.counts["items_not_allowed"], 1);
        assert_eq!(delta.examples.len(), 1);
        assert_eq!(delta.examples[0].severity, "warning");
        assert_eq!(
            delta.examples[0].rule.as_deref(),
            Some("BACK track width restriction")
        );
        assert_eq!(
            delta.examples[0].items[1].anchor_mm,
            Some([92.655, 109.025])
        );
        assert_eq!(delta.examples[0].items[1].net.as_deref(), Some("BACK"));
        assert_eq!(delta.examples[0].items[0].net, None);
    }

    #[test]
    fn evidence_is_bounded_and_prefers_distinct_finding_types() {
        let item = json!({"description": "Pad 3 [N[2]] of U1 on F.Cu", "pos": {"x": 1, "y": 2}});
        let warning = json!({
            "type": "track_width", "severity": "warning", "description": "a".repeat(300),
            "items": vec![item; 5],
        });
        let error = json!({
            "type": "clearance", "severity": "error", "description": "Copper clearance",
            "items": [{"description": "Zone [<no net>] on F.Cu", "pos": {"x": 0, "y": 0}}],
        });
        let mut violations = vec![warning; 12];
        violations.push(error);
        let delta = compare_reports(&report(vec![]), &report(violations), 0).unwrap();
        assert_eq!(delta.counts["track_width"], 12);
        assert_eq!(delta.counts["clearance"], 1);
        // Only the error counts for a board's verdict.
        assert_eq!(delta.errors, BTreeMap::from([("clearance".to_string(), 1)]));
        assert_eq!(delta.examples.len(), EXAMPLE_LIMIT);
        assert_eq!(delta.examples[0].items.len(), ITEM_LIMIT);
        assert_eq!(delta.examples[0].items[0].net.as_deref(), Some("N[2]"));
        assert_eq!(
            delta.examples[0].description.chars().count(),
            TEXT_LIMIT + 1
        );
        assert_eq!(delta.examples[1].kind, "clearance");
        assert_eq!(delta.examples[1].items[0].anchor_mm, None);
    }
}
