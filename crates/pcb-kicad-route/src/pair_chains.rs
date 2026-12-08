// Copyright (C) 2026 Florian Loitsch.

//! Differential pairs from the netlist, continued through series parts
//! (docs/router.md, "Differential pairs"; docs/placer.md, "Pair chains").
//!
//! A pair is two nets KiCad's name rule pairs (`diff_pair_of`). Its two
//! lines often pass through a series part each (a series resistor, an
//! AC-coupling capacitor, a ferrite) before they reach the other end, and
//! the nets behind those parts carry whatever names the schematic gave
//! them (`/HDMI_D2_P` at the socket, `/tmds_d2_p` at the FPGA: KiCad
//! pairs the first two and not the second). The pair is the *chain*: the
//! named pair, the two series parts, the two nets behind them, and so on.
//! The router couples every stage of a chain and the placer keeps its
//! series parts side by side and its ends together, so both read the
//! chains from here.

use crate::project_rules::diff_pair_of;
use std::collections::{BTreeMap, BTreeSet};

/// A net behind a series part with more pads than this is no line of a
/// pair (a rail: a pull-up on one line and a pull-down on the other end
/// on two rails, not on a pair).
pub const LINE_PADS: usize = 6;

/// A stage of a chain: the two nets of a pair, by line (the first line is
/// the positive net's of the chain's first named pair), and whether
/// KiCad's name rule pairs them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    pub nets: [String; 2],
    pub named: bool,
}

/// Two series parts between two stages of a chain: the parts by line, and
/// the stages (indices into `Chain::stages`) their pads lie on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    pub parts: [String; 2],
    pub stages: [usize; 2],
}

/// A pair with everything its lines pass through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain {
    pub stages: Vec<Stage>,
    pub series: Vec<Series>,
    /// The parts with pads on both lines of one stage (the chain's ends
    /// and what hangs on it between them: a transceiver, a connector, an
    /// ESD array), without its series parts.
    pub ends: Vec<String>,
}

impl Chain {
    /// Whether the chain joins parts differentially: two parts or more
    /// carry both of its lines. A name the rule pairs by accident (two
    /// rails `V+` and `V-`, two keys' columns) rarely does.
    pub fn joins_parts(&self) -> bool {
        self.ends.len() >= 2
    }
}

/// The kind of a part by its reference: its letters (`R` of `R69`), so
/// that a line's series resistor is matched with the other line's
/// resistor and not with its capacitor.
fn kind(reference: &str) -> &str {
    reference.trim_end_matches(|character: char| !character.is_ascii_alphabetic())
}

/// The chains of a board. `parts`: per part (its reference) its pads with
/// a net (pad number, net name). `excluded`: pairs of nets the settings
/// take out (`diff_pair_exclusions`).
pub fn pair_chains(
    parts: &BTreeMap<String, Vec<(String, String)>>,
    excluded: &dyn Fn(&str, &str) -> bool,
) -> Vec<Chain> {
    let mut on_net: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (reference, pads) in parts {
        for (_, net) in pads {
            on_net.entry(net.as_str()).or_default().push(reference);
        }
    }
    // A series part: two pads, of two numbers, on two nets.
    let series_part = |reference: &str| -> Option<&[(String, String)]> {
        let pads = parts.get(reference)?;
        (pads.len() == 2 && pads[0].0 != pads[1].0 && pads[0].1 != pads[1].1)
            .then_some(pads.as_slice())
    };
    // The pad number on `net` and the net of the other pad.
    let through = |reference: &str, net: &str| -> Option<(&str, &str)> {
        let pads = series_part(reference)?;
        let at = pads.iter().position(|pad| pad.1 == net)?;
        Some((pads[at].0.as_str(), pads[1 - at].1.as_str()))
    };
    let named = |a: &str, b: &str| {
        diff_pair_of(a).is_some_and(|(partner, _, _)| partner == b) && !excluded(a, b)
    };
    // Whether the name rule gives `net` a partner on the board.
    let paired_by_name = |net: &str| {
        diff_pair_of(net).is_some_and(|(partner, _, _)| on_net.contains_key(partner.as_str()))
    };
    let mut in_chain: BTreeSet<String> = BTreeSet::new();
    let mut used_parts: BTreeSet<String> = BTreeSet::new();
    let mut chains = Vec::new();
    for &net in on_net.keys() {
        let Some((partner, _, true)) = diff_pair_of(net) else {
            continue;
        };
        if !on_net.contains_key(partner.as_str())
            || excluded(net, &partner)
            || in_chain.contains(net)
            || in_chain.contains(&partner)
        {
            continue;
        }
        let mut chain = Chain {
            stages: vec![Stage {
                nets: [net.to_string(), partner.clone()],
                named: true,
            }],
            series: Vec::new(),
            ends: Vec::new(),
        };
        in_chain.insert(net.to_string());
        in_chain.insert(partner);
        let mut at = 0;
        while at < chain.stages.len() {
            let [p, n] = chain.stages[at].nets.clone();
            // The series parts leaving this stage: a part of each line of
            // one kind, the same pad on the stage, the nets behind them
            // two more lines. Where a part has two possible partners
            // none is taken (which is meant is not told).
            let mut found: Vec<[&str; 4]> = Vec::new();
            for &a in on_net.get(p.as_str()).into_iter().flatten() {
                let Some((pad_a, far_a)) = through(a, &p) else {
                    continue;
                };
                for &b in on_net.get(n.as_str()).into_iter().flatten() {
                    let Some((pad_b, far_b)) = through(b, &n) else {
                        continue;
                    };
                    if a == b
                        || kind(a) != kind(b)
                        || pad_a != pad_b
                        || far_a == far_b
                        || used_parts.contains(a)
                        || used_parts.contains(b)
                        || in_chain.contains(far_a)
                        || in_chain.contains(far_b)
                        || excluded(far_a, far_b)
                    {
                        continue;
                    }
                    let lines = |net: &str| on_net.get(net).map_or(0, Vec::len) <= LINE_PADS;
                    if !lines(far_a) || !lines(far_b) {
                        continue;
                    }
                    // A net the name rule pairs with a third net is that
                    // pair's.
                    if !named(far_a, far_b) && (paired_by_name(far_a) || paired_by_name(far_b)) {
                        continue;
                    }
                    found.push([a, b, far_a, far_b]);
                }
            }
            let once = |at: usize, value: &str| {
                found.iter().filter(|entry| entry[at] == value).count() == 1
            };
            let taken: Vec<[String; 4]> = found
                .iter()
                .filter(|entry| (0..4).all(|at| once(at, entry[at])))
                .map(|entry| entry.map(str::to_string))
                .collect();
            for [a, b, far_a, far_b] in taken {
                if in_chain.contains(&far_a) || in_chain.contains(&far_b) {
                    continue;
                }
                chain.series.push(Series {
                    parts: [a.clone(), b.clone()],
                    stages: [at, chain.stages.len()],
                });
                chain.stages.push(Stage {
                    named: named(&far_a, &far_b),
                    nets: [far_a.clone(), far_b.clone()],
                });
                used_parts.insert(a);
                used_parts.insert(b);
                in_chain.insert(far_a);
                in_chain.insert(far_b);
            }
            at += 1;
        }
        // A stage behind series parts that the name rule does not pair is
        // a pair's where a part carries both of its lines, or where it
        // leads on to such a stage or a named one: two
        // lines that part ways behind their resistors (a status LED on
        // each line of a USB pair) are no pair there.
        loop {
            let ends = stage_ends(&chain, &on_net);
            let Some(leaf) = (1..chain.stages.len()).find(|&stage| {
                !chain.stages[stage].named
                    && ends[stage].is_empty()
                    && chain
                        .series
                        .iter()
                        .filter(|series| series.stages.contains(&stage))
                        .count()
                        == 1
            }) else {
                chain.ends = ends
                    .into_iter()
                    .flatten()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                break;
            };
            let link = chain
                .series
                .iter()
                .position(|series| series.stages.contains(&leaf))
                .expect("a leaf has its link");
            for part in chain.series.remove(link).parts {
                used_parts.remove(&part);
            }
            for net in chain.stages.remove(leaf).nets {
                in_chain.remove(&net);
            }
            for series in &mut chain.series {
                for stage in &mut series.stages {
                    if *stage > leaf {
                        *stage -= 1;
                    }
                }
            }
        }
        chains.push(chain);
    }
    chains
}

/// Per stage of `chain`: the parts with pads on both of its lines, without
/// the chain's series parts.
fn stage_ends(chain: &Chain, on_net: &BTreeMap<&str, Vec<&str>>) -> Vec<Vec<String>> {
    let series: BTreeSet<&str> = chain
        .series
        .iter()
        .flat_map(|series| series.parts.iter().map(String::as_str))
        .collect();
    chain
        .stages
        .iter()
        .map(|stage| {
            let on_negative: BTreeSet<&str> = on_net
                .get(stage.nets[1].as_str())
                .into_iter()
                .flatten()
                .copied()
                .collect();
            let ends: BTreeSet<&str> = on_net
                .get(stage.nets[0].as_str())
                .into_iter()
                .flatten()
                .copied()
                .filter(|part| on_negative.contains(part) && !series.contains(part))
                .collect();
            ends.into_iter().map(str::to_string).collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(parts: &[(&str, &[(&str, &str)])]) -> BTreeMap<String, Vec<(String, String)>> {
        parts
            .iter()
            .map(|(reference, pads)| {
                (
                    reference.to_string(),
                    pads.iter()
                        .map(|(pad, net)| (pad.to_string(), net.to_string()))
                        .collect(),
                )
            })
            .collect()
    }

    fn none(_: &str, _: &str) -> bool {
        false
    }

    #[test]
    fn a_pair_continues_through_its_series_resistors_to_nets_the_name_rule_does_not_pair() {
        let parts = board(&[
            ("J1", &[("1", "/HDMI_D2_P"), ("3", "/HDMI_D2_N")]),
            ("R69", &[("1", "/tmds_d2_p"), ("2", "/HDMI_D2_P")]),
            ("R70", &[("1", "/tmds_d2_n"), ("2", "/HDMI_D2_N")]),
            ("U1", &[("40", "/tmds_d2_p"), ("41", "/tmds_d2_n")]),
        ]);
        let chains = pair_chains(&parts, &none);
        assert_eq!(chains.len(), 1);
        let chain = &chains[0];
        assert_eq!(
            chain.stages,
            vec![
                Stage {
                    nets: ["/HDMI_D2_P".into(), "/HDMI_D2_N".into()],
                    named: true
                },
                Stage {
                    nets: ["/tmds_d2_p".into(), "/tmds_d2_n".into()],
                    named: false
                },
            ]
        );
        assert_eq!(
            chain.series,
            vec![Series {
                parts: ["R69".into(), "R70".into()],
                stages: [0, 1]
            }]
        );
        assert_eq!(chain.ends, vec!["J1".to_string(), "U1".to_string()]);
        assert!(chain.joins_parts());
    }

    #[test]
    fn two_named_pairs_through_capacitors_are_one_chain_and_a_chain_has_several_stages() {
        let parts = board(&[
            ("U1", &[("1", "TX_P"), ("2", "TX_N")]),
            ("C1", &[("1", "TX_P"), ("2", "TXC_P")]),
            ("C2", &[("1", "TX_N"), ("2", "TXC_N")]),
            ("R1", &[("1", "TXC_P"), ("2", "Net-(J1-A)")]),
            ("R2", &[("1", "TXC_N"), ("2", "Net-(J1-B)")]),
            ("J1", &[("1", "Net-(J1-A)"), ("2", "Net-(J1-B)")]),
        ]);
        let chains = pair_chains(&parts, &none);
        assert_eq!(chains.len(), 1);
        assert_eq!(chains[0].stages.len(), 3);
        assert_eq!(
            chains[0]
                .stages
                .iter()
                .map(|stage| stage.named)
                .collect::<Vec<_>>(),
            vec![true, true, false]
        );
        assert_eq!(chains[0].series.len(), 2);
        assert_eq!(chains[0].ends, vec!["J1".to_string(), "U1".to_string()]);
    }

    #[test]
    fn pulls_to_rails_terminations_and_ambiguous_parts_continue_no_pair() {
        // A pull-up and a pull-down on two rails with many pads.
        let mut rails: Vec<(String, Vec<(String, String)>)> = (0..8)
            .map(|index| {
                (
                    format!("C{index}"),
                    vec![
                        ("1".to_string(), "+3V3".to_string()),
                        ("2".to_string(), "GND".to_string()),
                    ],
                )
            })
            .collect();
        rails.push((
            "R1".into(),
            vec![("1".into(), "A_P".into()), ("2".into(), "+3V3".into())],
        ));
        rails.push((
            "R2".into(),
            vec![("1".into(), "A_N".into()), ("2".into(), "GND".into())],
        ));
        let chains = pair_chains(&rails.into_iter().collect(), &none);
        assert_eq!(chains.len(), 1);
        assert!(chains[0].series.is_empty());
        assert!(!chains[0].joins_parts());

        // A termination between the lines, both lines' parts on one net
        // behind them, and two resistors on one line.
        let parts = board(&[
            ("R1", &[("1", "B_P"), ("2", "B_N")]),
            ("R2", &[("1", "C_P"), ("2", "VREF")]),
            ("R3", &[("1", "C_N"), ("2", "VREF")]),
            ("R4", &[("1", "D_P"), ("2", "X1")]),
            ("R5", &[("1", "D_P"), ("2", "X2")]),
            ("R6", &[("1", "D_N"), ("2", "X3")]),
        ]);
        let chains = pair_chains(&parts, &none);
        assert_eq!(chains.len(), 3);
        assert!(chains.iter().all(|chain| chain.series.is_empty()));

        // Two lines that part ways behind their resistors.
        let parts = board(&[
            ("U1", &[("1", "D+"), ("2", "D-")]),
            ("R1", &[("1", "D+"), ("2", "Net-(D1-A)")]),
            ("R2", &[("1", "D-"), ("2", "Net-(D2-A)")]),
            ("D1", &[("1", "GND"), ("2", "Net-(D1-A)")]),
            ("D2", &[("1", "GND"), ("2", "Net-(D2-A)")]),
        ]);
        let chains = pair_chains(&parts, &none);
        assert_eq!(chains.len(), 1);
        assert!(chains[0].series.is_empty() && chains[0].stages.len() == 1);

        // An excluded pair is none.
        let parts = board(&[
            ("U1", &[("1", "V+"), ("2", "V-")]),
            ("U2", &[("1", "V+"), ("2", "V-")]),
        ]);
        assert_eq!(pair_chains(&parts, &none).len(), 1);
        assert!(pair_chains(&parts, &|a, b| a.starts_with('V') && b.starts_with('V')).is_empty());
    }
}
