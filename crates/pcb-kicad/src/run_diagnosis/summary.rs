// Copyright (C) 2026 Florian Loitsch.

//! `inspect-routing-run`'s `summary`: the report's first object, what an
//! agent reads before any net's detail. Every count says its unit: the
//! router counts terminals, KiCad pairs of items, the ladder ranks its
//! attempts by a sum of both.

use std::collections::BTreeMap;

use super::KiCadNetDiagnosis;

/// What an attempt's `open` in the ladder's ledger is.
pub(super) const LEDGER_OPEN: &str = "an attempt's open is the ladder's ranking count: the router's unconnected terminals and internal violations plus, when KiCad checked the attempt (counted_by kicad), KiCad's unconnected items on its board (router_unconnected_terminals, router_internal_violations and kicad_unconnected_items where the run recorded them). It ranks attempts; it is not the verdict's count, which is KiCad's unconnected items alone (checks.native.unconnected_pairs)";

const UNITS: &str = "kicad_unconnected_items: the pairs of items KiCad's DRC lists as unconnected after its zone fill, the verdict's count; router_unconnected_terminals: terminals the router's search left unjoined (pads it merged before routing are one terminal); router_connections: the router's connections, one less than a net's terminals; open_nets: nets the router left partial or unreachable; pads_cut_off: pads outside their net's largest group of the result board's copper, pours not counted";

/// The nets a list names before it counts the others.
const NAMED: usize = 12;

/// The parts with the most pads cut off, the most first.
fn cut_off_by_part(nets: &[KiCadNetDiagnosis]) -> Vec<serde_json::Value> {
    let mut parts: BTreeMap<&str, (usize, std::collections::BTreeSet<&str>)> = BTreeMap::new();
    for net in nets {
        for component in net.components.iter().filter(|group| !group.largest) {
            for pad in &component.pads {
                let entry = parts.entry(&pad.reference).or_default();
                entry.0 += 1;
                entry.1.insert(&net.net);
            }
        }
    }
    let mut parts: Vec<_> = parts.into_iter().collect();
    parts.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
    parts
        .into_iter()
        .take(5)
        .map(|(part, (pads, nets))| {
            serde_json::json!({"part": part, "pads_cut_off": pads, "nets": nets.len()})
        })
        .collect()
}

/// The report's `summary`, in the order it is read.
#[derive(Clone, Debug, serde::Serialize)]
pub struct KiCadRunSummary {
    /// The run's verdict (verdict.json): status, reason, whether KiCad
    /// checked; `null` for a run without one.
    pub verdict: serde_json::Value,
    pub counts: KiCadRunSummaryCounts,
    pub nets_inspected: usize,
    /// The first open nets by name, and how many more there are.
    pub open_nets: Vec<String>,
    pub open_nets_not_named: usize,
    pub parts_with_most_pads_cut_off: Vec<serde_json::Value>,
    pub attempts: KiCadRunSummaryAttempts,
    pub read_next: Vec<&'static str>,
}

/// The open counts, each under a name that says its unit (`units` in
/// words).
#[derive(Clone, Debug, serde::Serialize)]
pub struct KiCadRunSummaryCounts {
    pub kicad_unconnected_items: serde_json::Value,
    pub kicad_check: serde_json::Value,
    pub open_nets: serde_json::Value,
    pub router_unconnected_terminals: serde_json::Value,
    pub router_connections_routed: serde_json::Value,
    pub router_connections: serde_json::Value,
    pub units: &'static str,
}

/// The ladder's attempts in short.
#[derive(Clone, Debug, serde::Serialize)]
pub struct KiCadRunSummaryAttempts {
    pub judged: Option<usize>,
    pub selected: serde_json::Value,
    pub selected_ranking_count: serde_json::Value,
    pub selected_counted_by: serde_json::Value,
    pub ranking_count: &'static str,
    pub work_seconds: serde_json::Value,
    pub not_run: serde_json::Value,
    pub cut: serde_json::Value,
}

/// The report's `summary`, from its `run`, `checks` and `attempts` and
/// the nets inspected.
pub(super) fn summarize(
    run: &serde_json::Value,
    checks: &serde_json::Value,
    attempts: &serde_json::Value,
    nets: &[KiCadNetDiagnosis],
) -> KiCadRunSummary {
    let open: Vec<&str> = nets
        .iter()
        .filter(|net| net.status != "routed")
        .map(|net| net.net.as_str())
        .collect();
    let selected = &attempts["selected"];
    KiCadRunSummary {
        verdict: run["verdict"].clone(),
        counts: KiCadRunSummaryCounts {
            kicad_unconnected_items: checks["native"]["unconnected_pairs"].clone(),
            kicad_check: checks["native"]["status"].clone(),
            open_nets: checks["router"]["open_nets"].clone(),
            router_unconnected_terminals: checks["router"]["unconnected_terminals"].clone(),
            router_connections_routed: checks["router"]["routed_connections"].clone(),
            router_connections: checks["router"]["routable_connections"].clone(),
            units: UNITS,
        },
        nets_inspected: nets.len(),
        open_nets: open.iter().take(NAMED).map(|net| net.to_string()).collect(),
        open_nets_not_named: open.len().saturating_sub(NAMED),
        parts_with_most_pads_cut_off: cut_off_by_part(nets),
        attempts: KiCadRunSummaryAttempts {
            judged: attempts["ledger"].as_array().map(Vec::len),
            selected: selected["name"].clone(),
            selected_ranking_count: selected["open"].clone(),
            selected_counted_by: selected["counted_by"].clone(),
            ranking_count: LEDGER_OPEN,
            work_seconds: attempts["work_seconds"].clone(),
            not_run: attempts["skipped"].clone(),
            cut: attempts["cut"].clone(),
        },
        read_next: vec![
            "nets[]: one entry per net inspected (open_at, components, native_pairs, rules, dead_pads, hot_spots_near); --net <net> or --terminal <REF:PAD> gives one net alone",
            "hot_spots[]: where nets fought for room; nearest_open_item_mm tells whether a connection is missing there",
            "attempts.ledger[]: every attempt the ladder judged",
            "--summary prints this object alone",
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_each_counts_unit_and_the_ledgers_ranking_count() {
        let run = serde_json::json!({"verdict": {"status": "incomplete", "reason": "incomplete: 42 unconnected items in KiCad"}});
        let checks = serde_json::json!({
            "router": {"routable_connections": 95, "routed_connections": 65, "open_nets": 30, "unconnected_terminals": 43},
            "native": {"status": "failed", "unconnected_pairs": 42},
        });
        let attempts = serde_json::json!({
            "ledger": [{"name": "a", "open": 85, "counted_by": "kicad", "selected": true}, {"name": "b", "open": 73, "counted_by": "router"}],
            "selected": {"name": "a", "open": 85, "counted_by": "kicad", "selected": true},
            "work_seconds": 770.7,
            "skipped": ["the finer lattice was not tried"],
        });
        let summary = summarize(&run, &checks, &attempts, &[]);
        let text = serde_json::to_string(&summary).unwrap();
        // Read in order: the verdict first, then the counts.
        assert!(text.starts_with("{\"verdict\":{"), "{text}");
        assert!(text.find("\"counts\"").unwrap() < text.find("\"attempts\"").unwrap());
        let summary = serde_json::to_value(&summary).unwrap();
        // The first key an agent reads is the verdict; the counts are
        // told apart by name, never a bare "open".
        assert_eq!(summary["verdict"]["status"], "incomplete");
        assert_eq!(summary["counts"]["kicad_unconnected_items"], 42);
        assert_eq!(summary["counts"]["router_unconnected_terminals"], 43);
        assert_eq!(summary["counts"]["router_connections_routed"], 65);
        assert_eq!(summary["attempts"]["judged"], 2);
        assert_eq!(summary["attempts"]["selected_ranking_count"], 85);
        assert!(
            summary["attempts"]["ranking_count"]
                .as_str()
                .unwrap()
                .contains("not the verdict's count")
        );
        assert!(summary.get("open").is_none());
        assert!(serde_json::to_string(&summary).unwrap().len() < 4000);
    }
}
