// Copyright (C) 2026 Florian Loitsch.

//! The opens a net class's minimum track width takes part in
//! (`net_classes[].min_track_width_mm`).

use super::*;

/// Per net in a class with a `min_track_width_mm` that KiCad reports open:
/// its class, the minimum, and its open pads, first those the router found
/// no way out of at that width (`blocked`).
pub(super) fn opens(
    report: &Value,
    rules: &crate::project_rules::KiCadProjectRulesReport,
    blocked: &[crate::board_router::KiCadDeadPad],
) -> Vec<String> {
    if rules.class_width_floors.is_empty() {
        return Vec::new();
    }
    let mut open: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for item in report["unconnected_items"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|open| open["items"].as_array().into_iter().flatten())
    {
        let Some(description) = item["description"].as_str() else {
            continue;
        };
        let Some(net) = item_net(description).map(|net| bare_net(&net).to_string()) else {
            continue;
        };
        if rules.class_width_floors.contains_key(&net) {
            let pads = open.entry(net).or_default();
            pads.extend(report_pad(description).map(|(part, pad)| format!("{part}.{pad}")));
        }
    }
    open.into_iter()
        .map(|(net, pads)| {
            let class = rules
                .net_classes
                .get(&net)
                .and_then(|classes| classes.first())
                .map_or(String::new(), |class| format!("net_classes[{class}]."));
            let (walled, other): (Vec<&String>, Vec<&String>) = pads.iter().partition(|pad| {
                blocked
                    .iter()
                    .any(|dead| dead.pad == **pad && bare_net(&dead.net) == net)
            });
            let list = |pads: &[&String]| {
                let named: Vec<&str> = pads.iter().take(6).map(|pad| pad.as_str()).collect();
                let more = pads.len().saturating_sub(6);
                let more = if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                };
                format!("{}{more}", named.join(", "))
            };
            let mut where_ = Vec::new();
            if !walled.is_empty() {
                where_.push(format!("no way out at that width at {}", list(&walled)));
            }
            if !other.is_empty() {
                where_.push(format!("open at {}", list(&other)));
            }
            if where_.is_empty() {
                where_.push("open between its tracks".into());
            }
            format!(
                "{net} is held to {class}min_track_width_mm {}: {}",
                rules.class_width_floors[&net],
                where_.join(", ")
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_net_with_a_minimum_width_names_it_and_its_pads() {
        let item = |text: &str| serde_json::json!({"description": text});
        let report = serde_json::json!({"unconnected_items": [
            {"items": [item("Pad 30 [/GND] of U2 on F.Cu"), item("Track [/GND] on F.Cu, length 1.0 mm")]},
            {"items": [item("Pad 1 [SIG] of U2 on F.Cu"), item("Pad 1 [SIG] of R1 on F.Cu")]}
        ]});
        let mut rules = crate::project_rules::KiCadProjectRulesReport::default();
        assert!(opens(&report, &rules, &[]).is_empty());
        rules.class_width_floors.insert("GND".into(), 0.4);
        rules.net_classes.insert("GND".into(), vec!["Power".into()]);
        assert_eq!(
            opens(&report, &rules, &[]),
            ["GND is held to net_classes[Power].min_track_width_mm 0.4: open at U2.30"]
        );
    }
}
