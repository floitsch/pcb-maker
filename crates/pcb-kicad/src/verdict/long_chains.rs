// Copyright (C) 2026 Florian Loitsch.

//! Differential pairs through series parts whose two ends a layout left
//! far apart. The placer puts a pair's series parts side by side
//! (`pair_rows`) but nothing in the netlist says that the FPGA belongs
//! beside the socket its pairs go to: the verdict names the chain, how far
//! its ends are apart and the `near` entry that holds the two parts
//! together. It changes no placement.

use crate::Expr;
use std::collections::{BTreeMap, BTreeSet};

/// A pair chain with series parts (`pcb_kicad_route::pair_chains`) whose
/// ends are far apart.
#[derive(Clone, Debug, PartialEq)]
pub struct LongChain {
    /// The chain's first stage, as named.
    pub nets: [String; 2],
    /// The two parts with both lines that are farthest apart, with their
    /// pad counts.
    pub ends: [(String, usize); 2],
    /// The first pair of series parts.
    pub series: [String; 2],
    /// Between the two ends' pads of the chain (their centres).
    pub length_mm: f64,
    /// The two parts' half sizes together (`LongChain::is_long`).
    pub bound_mm: f64,
}

/// A chain shorter than this is not long whatever its parts' sizes.
const MIN_LONG_MM: f64 = 5.0;

/// What the `near` entry asks for between the two bodies.
const NEAR_MM: f64 = 5.0;

/// A part's pads: its pads' box, each pad's centre with its net, and the
/// numbers of its pads with copper on more than one layer (plated holes).
pub(super) struct Part {
    pub(super) bounds: [f64; 4],
    pub(super) pads: Vec<(String, String, [f64; 2])>,
    pub(super) through: BTreeSet<String>,
    /// All its pads with copper, with a net or without.
    pub(super) pad_count: usize,
}

impl Part {
    /// The larger side of the pads' box.
    pub(super) fn size(&self) -> f64 {
        (self.bounds[2] - self.bounds[0]).max(self.bounds[3] - self.bounds[1])
    }

    /// The centre of the pads on `nets`.
    fn centre_on(&self, nets: &BTreeSet<&str>) -> Option<[f64; 2]> {
        let on: Vec<[f64; 2]> = self
            .pads
            .iter()
            .filter(|(_, net, _)| nets.contains(net.as_str()))
            .map(|(.., at)| *at)
            .collect();
        (!on.is_empty()).then(|| {
            let count = on.len() as f64;
            [
                on.iter().map(|at| at[0]).sum::<f64>() / count,
                on.iter().map(|at| at[1]).sum::<f64>() / count,
            ]
        })
    }
}

/// The board's parts by reference with their pads. A reference several
/// footprints share (a panel's copies) is left out: which is meant is not
/// told.
pub(super) fn parts(board: &Expr) -> BTreeMap<String, Part> {
    let mut parts = BTreeMap::new();
    let mut shared = BTreeSet::new();
    for footprint in board
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let Some(reference) = crate::footprint_reference(footprint) else {
            continue;
        };
        let Ok(boxes) = crate::footprint_bodies::named_pad_boxes(footprint) else {
            continue;
        };
        let mut part = Part {
            bounds: [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            pads: Vec::new(),
            through: BTreeSet::new(),
            pad_count: 0,
        };
        for (name, (bounds, layers, _, net)) in boxes {
            if layers.len() > 1 || layers.iter().any(|layer| !is_one_side(layer)) {
                part.through.insert(name.clone());
            }
            part.pad_count += 1;
            part.bounds = [
                part.bounds[0].min(bounds[0]),
                part.bounds[1].min(bounds[1]),
                part.bounds[2].max(bounds[2]),
                part.bounds[3].max(bounds[3]),
            ];
            if let Some(net) = net.filter(|net| !net.is_empty()) {
                part.pads.push((
                    name,
                    net,
                    [(bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0],
                ));
            }
        }
        if parts.insert(reference.clone(), part).is_some() {
            shared.insert(reference);
        }
    }
    for reference in shared {
        parts.remove(&reference);
    }
    parts
}

/// Whether a pad's copper layer name is one outer side's (`F.Cu`, not
/// `*.Cu` or `F&B.Cu`).
fn is_one_side(layer: &str) -> bool {
    matches!(layer, "F.Cu" | "B.Cu")
}

/// The chains with series parts whose two farthest ends are farther apart
/// than the two parts' half sizes together (and `MIN_LONG_MM`): two parts
/// side by side with the pair's pads on their near edges are well inside
/// it, and beyond it there is room between them that the pair has to
/// cross. One per pair of parts (its longest chain), the longest first.
pub(super) fn long_chains(board: &Expr) -> Vec<LongChain> {
    let parts = parts(board);
    let pads: BTreeMap<String, Vec<(String, String)>> = parts
        .iter()
        .map(|(reference, part)| {
            (
                reference.clone(),
                part.pads
                    .iter()
                    .map(|(name, net, _)| (name.clone(), net.clone()))
                    .collect(),
            )
        })
        .collect();
    let mut longest: BTreeMap<[String; 2], LongChain> = BTreeMap::new();
    for chain in pcb_kicad_route::pair_chains::pair_chains(&pads, &|_, _| false) {
        let Some(series) = chain.series.first() else {
            continue;
        };
        let nets: BTreeSet<&str> = chain
            .stages
            .iter()
            .flat_map(|stage| stage.nets.iter().map(String::as_str))
            .collect();
        let ends: Vec<(&String, &Part, [f64; 2])> = chain
            .ends
            .iter()
            .filter_map(|reference| {
                let part = parts.get(reference)?;
                Some((reference, part, part.centre_on(&nets)?))
            })
            .collect();
        let mut far: Option<(f64, usize, usize)> = None;
        for a in 0..ends.len() {
            for b in a + 1..ends.len() {
                let apart = (ends[a].2[0] - ends[b].2[0]).hypot(ends[a].2[1] - ends[b].2[1]);
                if far.is_none_or(|(most, ..)| apart > most) {
                    far = Some((apart, a, b));
                }
            }
        }
        let Some((length_mm, a, b)) = far else {
            continue;
        };
        let bound_mm = ((ends[a].1.size() + ends[b].1.size()) / 2.0).max(MIN_LONG_MM);
        if length_mm <= bound_mm {
            continue;
        }
        let key = [ends[a].0.clone(), ends[b].0.clone()];
        let long = LongChain {
            nets: chain.stages[0].nets.clone(),
            ends: [
                (ends[a].0.clone(), ends[a].1.pads.len()),
                (ends[b].0.clone(), ends[b].1.pads.len()),
            ],
            series: series.parts.clone(),
            length_mm,
            bound_mm,
        };
        match longest.get_mut(&key) {
            Some(known) if known.length_mm >= length_mm => {}
            Some(known) => *known = long,
            None => {
                longest.insert(key, long);
            }
        }
    }
    let mut chains: Vec<LongChain> = longest.into_values().collect();
    chains.sort_by(|a, b| b.length_mm.total_cmp(&a.length_mm));
    chains
}

/// How the action starts (`next_lines` ranks it with what a complete
/// board can still have).
pub(crate) const LINE: &str = "a differential pair runs long between its two parts: ";

/// The action for `chains` (`long_chains`): the longest whose two parts
/// are not both in `fixed`, with the `near` entry for the free part (of
/// two the one with fewer pads); none without one.
pub(super) fn action(chains: &[LongChain], fixed: &BTreeSet<String>) -> Option<String> {
    let free = |chain: &&LongChain| chain.ends.iter().any(|(part, _)| !fixed.contains(part));
    let chain = chains.iter().find(free)?;
    let others = chains.iter().filter(free).count() - 1;
    let [(first, first_pads), (second, second_pads)] = &chain.ends;
    let mover = if fixed.contains(first) || (!fixed.contains(second) && second_pads < first_pads) {
        1
    } else {
        0
    };
    let (part, anchor) = (&chain.ends[mover].0, &chain.ends[1 - mover].0);
    let entry = serde_json::json!({"near": [{"part": part, "part_of": anchor, "max_mm": NEAR_MM}]});
    let more = match others {
        0 => String::new(),
        1 => " (and one more pair of parts)".into(),
        count => format!(" (and {count} more pairs of parts)"),
    };
    Some(format!(
        "{LINE}{} and {} are {:.1} mm from {first} to {second} through {} and {}, beyond the two parts' half sizes together ({:.1} mm){more}. Nothing in the netlist says that {first} and {second} belong together; {entry} in constraints.json holds them together",
        chain.nets[0],
        chain.nets[1],
        chain.length_mm,
        chain.series[0],
        chain.series[1],
        chain.bound_mm
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_through_series_parts_between_far_parts_is_named() {
        let part = |reference: &str, x: f64, pads: &str| {
            format!(
                r#"(footprint "lib:P" (layer "F.Cu") (at {x} 20)
              (property "Reference" "{reference}") {pads})"#
            )
        };
        let two = |a: &str, b: &str| {
            format!(
                r#"(pad "1" smd rect (at -0.5 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "{a}"))
              (pad "2" smd rect (at 0.5 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "{b}"))"#
            )
        };
        let wide = |a: &str, b: &str| {
            format!(
                r#"(pad "1" smd rect (at -4 -0.5) (size 0.5 0.5) (layers "F.Cu") (net 1 "{a}"))
              (pad "2" smd rect (at -4 0.5) (size 0.5 0.5) (layers "F.Cu") (net 2 "{b}"))
              (pad "3" smd rect (at 4 0) (size 0.5 0.5) (layers "F.Cu") (net 3 "GND"))"#
            )
        };
        let board = |socket_x: f64| {
            crate::parse(&format!(
                "(kicad_pcb {} {} {} {})",
                part("U1", 10.0, &wide("/tx_p", "/tx_n")),
                part("R1", 17.0, &two("/tx_p", "/HDMI_P")),
                part("R2", 18.5, &two("/tx_n", "/HDMI_N")),
                part("J1", socket_x, &wide("/HDMI_P", "/HDMI_N")),
            ))
            .unwrap()
        };
        // U1's pair pads at x 6, J1's at x 36: 30 mm, the parts 8.5 mm each.
        let chains = long_chains(&board(40.0));
        assert_eq!(chains.len(), 1, "{chains:?}");
        assert!((chains[0].length_mm - 30.0).abs() < 1e-6);
        assert!((chains[0].bound_mm - 8.5).abs() < 1e-6);
        let line = action(&chains, &BTreeSet::new()).unwrap();
        assert!(line.starts_with(LINE), "{line}");
        assert!(
            line.contains(r#"{"near":[{"max_mm":5.0,"part":"J1","part_of":"U1"}]}"#),
            "{line}"
        );
        // A fixed socket: the other part moves. Both fixed: nothing to say.
        let line = action(&chains, &BTreeSet::from(["J1".to_string()])).unwrap();
        assert!(line.contains(r#""part":"U1","part_of":"J1""#), "{line}");
        let both = BTreeSet::from(["J1".to_string(), "U1".to_string()]);
        assert_eq!(action(&chains, &both), None);
        // The socket beside the series parts: 8 mm between the pair's
        // pads, within the parts' half sizes together.
        assert!(long_chains(&board(18.0)).is_empty());
        assert_eq!(action(&[], &BTreeSet::new()), None);
    }
}
