// Copyright (C) 2026 Florian Loitsch.

//! One finding for a mask opening over copper of several nets, however
//! often KiCad's run reported it.
//!
//! An item on a solder mask layer and on no copper layer (a text, a
//! line, a rectangle, a mask-only pad) is a mask aperture to KiCad's
//! DRC. Its `solder_mask_bridge` test remembers the first copper item it
//! meets under the aperture and reports every later one of another net,
//! and the copper items are tested on several threads: which item is the
//! first, which items are reported and how often changes from check to
//! check of the same board bytes (KiCad 10.0.8, OpenESC-20x20's routed
//! board, the text `ESC` on B.Mask over copper of four nets: 33, 35 or
//! 36 findings in eight checks, three different sets of named items,
//! five different multisets). Everything that compares two reports
//! finding by finding inherits the choice: the open repair refused a
//! connection in one run, because the check after its copper named a pad
//! under the text five times and the check before it twice, and accepted
//! it in the next (2026-12-10: one binary, one input, 36 or 38
//! unconnected items).
//!
//! What every check of the board agrees on is that the aperture bares
//! copper of more than one net. `canonical_mask_apertures` rewrites a
//! fresh report to say exactly that: the `solder_mask_bridge` findings
//! of one aperture (same mask side, severity and exclusion) become one
//! finding whose only item is the aperture. Which copper lies under it
//! is not in the report after that, since KiCad's choice of it is no
//! fact of the board. What is lost: copper of one more net under an
//! aperture that already bridges two is no new finding.
//!
//! Bridges between items with copper (a pad's opening over a
//! neighbour's track) are tested pair by pair and stay as KiCad wrote
//! them, as do apertures whose UUID the board holds twice or not at all.

use pcb_kicad_file::kicad_sexpr::Expr;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const BRIDGE: &str = "solder_mask_bridge";

/// Per UUID of `node`'s items: how often it occurs and whether the item
/// is on a mask layer and on no copper layer.
fn mask_only(node: &Expr, found: &mut BTreeMap<String, (usize, bool)>) {
    let mut uuid = None;
    let (mut mask, mut copper) = (false, false);
    for child in node.children() {
        match child.head() {
            Some("uuid" | "tstamp") => {
                uuid = child.children().get(1).and_then(Expr::atom);
            }
            Some("layer" | "layers") => {
                for layer in child.children().iter().skip(1).filter_map(Expr::atom) {
                    mask |= layer.ends_with(".Mask");
                    copper |= layer.ends_with(".Cu");
                }
            }
            _ if matches!(child, Expr::List(_)) => mask_only(child, found),
            _ => {}
        }
    }
    if let Some(uuid) = uuid {
        let entry = found
            .entry(uuid.to_ascii_lowercase())
            .or_insert((0, mask && !copper));
        entry.0 += 1;
    }
}

/// Rewrites the `solder_mask_bridge` violations of `report`, KiCad's DRC
/// of `board`, that name a mask aperture (see the module's text) to one
/// finding per aperture with the aperture as its only item. Returns how
/// many findings were rewritten or dropped.
pub fn canonical_mask_apertures(board: &Expr, report: &mut Value) -> usize {
    let bridges = |report: &Value| {
        report["violations"]
            .as_array()
            .is_some_and(|all| all.iter().any(|finding| finding["type"] == BRIDGE))
    };
    if !bridges(report) {
        return 0;
    }
    let mut found = BTreeMap::new();
    mask_only(board, &mut found);
    // The aperture among a finding's two items: exactly one of them is on
    // the mask alone and has a UUID that is its identity.
    let aperture = |finding: &Value| -> Option<usize> {
        if finding["type"] != BRIDGE {
            return None;
        }
        let items = finding["items"].as_array().filter(|all| all.len() == 2)?;
        let is_aperture = |item: &Value| {
            item["uuid"]
                .as_str()
                .and_then(|uuid| found.get(uuid.to_ascii_lowercase().as_str()))
                == Some(&(1, true))
        };
        match (is_aperture(&items[0]), is_aperture(&items[1])) {
            (true, false) => Some(0),
            (false, true) => Some(1),
            _ => None,
        }
    };
    let Some(findings) = report["violations"].as_array_mut() else {
        return 0;
    };
    let mut seen = BTreeMap::<String, ()>::new();
    let mut changed = 0;
    findings.retain_mut(|finding| {
        let Some(index) = aperture(finding) else {
            return true;
        };
        let item = finding["items"][index].clone();
        finding["items"] = json!([item]);
        changed += 1;
        // Equal but for the copper named: the same opening, said again.
        seen.insert(finding.to_string(), ()).is_none()
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcb_kicad_file::kicad_sexpr::parse;

    fn board() -> Expr {
        parse(
            r#"(kicad_pcb
            (footprint "C" (layer "B.Cu") (at 10 20) (uuid "f1")
                (fp_text user "X" (at 0 0) (layer "B.Mask") (uuid "0d"))
                (pad "1" smd rect (at 1 0) (size 1 1) (layers "B.Cu" "B.Mask") (net "A") (uuid "0a")))
            (footprint "D" (layer "F.Cu") (at 30 20) (uuid "f2")
                (fp_rect (start 0 0) (end 1 1) (layer "F.Mask") (uuid "0e"))
                (pad "1" smd rect (at 1 0) (size 1 1) (layers "F.Cu" "F.Mask") (net "A") (uuid "0f")))
            (footprint "D" (layer "F.Cu") (at 40 20) (uuid "f3")
                (fp_rect (start 0 0) (end 1 1) (layer "F.Mask") (uuid "0e")))
            (segment (start 9 19) (end 10 19) (width 0.2) (layer "B.Cu") (net "B") (uuid "0b"))
            (gr_text "ESC" (at 5 5) (layer "B.Mask") (uuid "0C")))"#,
        )
        .unwrap()
    }

    fn bridge(left: &str, right: &str) -> Value {
        let item =
            |uuid: &str| json!({"uuid": uuid, "description": uuid, "pos": {"x": 1.0, "y": 2.0}});
        json!({"type": BRIDGE, "severity": "warning",
               "description": "Rear solder mask aperture bridges items with different nets",
               "items": [item(left), item(right)]})
    }

    fn items(report: &Value) -> Vec<Vec<&str>> {
        report["violations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|finding| {
                finding["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|item| item["uuid"].as_str().unwrap())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn an_aperture_is_one_finding_whatever_copper_was_named() {
        let board = board();
        let mut first = json!({"violations": [
            bridge("0c", "0a"), bridge("0c", "0a"), bridge("0c", "0b"), bridge("0b", "0a"),
            bridge("0b", "0d"),
        ]});
        let mut second = json!({"violations": [
            bridge("0d", "0a"), bridge("0b", "0a"), bridge("0c", "0b"),
        ]});
        assert_eq!(canonical_mask_apertures(&board, &mut first), 4);
        assert_eq!(canonical_mask_apertures(&board, &mut second), 2);
        // The pad's own opening over a track stays a pair.
        assert_eq!(items(&first), [vec!["0c"], vec!["0b", "0a"], vec!["0d"]]);
        let sorted = |report: &Value| {
            let mut all = items(report);
            all.sort();
            all.into_iter()
                .map(|uuids| uuids.join(" "))
                .collect::<Vec<_>>()
        };
        assert_eq!(sorted(&first), sorted(&second));
        // A rewritten report is left alone.
        assert_eq!(canonical_mask_apertures(&board, &mut first), 0);
    }

    #[test]
    fn other_severities_sides_and_shared_uuids_stay_apart() {
        let board = board();
        let mut error = bridge("0c", "0a");
        error["severity"] = json!("error");
        // 0e is the UUID of two footprints' graphics: no identity.
        let mut report = json!({"violations": [
            bridge("0c", "0a"), error, bridge("0e", "0f"), bridge("0e", "0f"),
            {"type": "clearance", "items": [{"uuid": "0c"}, {"uuid": "0a"}]},
        ]});
        assert_eq!(canonical_mask_apertures(&board, &mut report), 2);
        assert_eq!(
            items(&report),
            [
                vec!["0c"],
                vec!["0c"],
                vec!["0e", "0f"],
                vec!["0e", "0f"],
                vec!["0c", "0a"]
            ]
        );
        assert_eq!(
            canonical_mask_apertures(&board, &mut json!({"violations": []})),
            0
        );
    }
}
