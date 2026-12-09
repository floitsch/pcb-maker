// Copyright (C) 2026 Florian Loitsch.

//! Differential pairs whose two ends hold their pads in opposite orders.
//!
//! Two lines that run side by side on one layer keep their order: the
//! line on the left of the way out of one part arrives on the left of the
//! way into the other. Whether the pads at the two ends allow that is told
//! by the netlist and the footprints alone, wherever the parts are placed
//! and however they are turned (a turn keeps left and right). Where they
//! do not, a coupled route has to cross the two lines: one of them changes
//! layer twice, or passes under the other line's series part between its
//! pads. The router plans a crossing through vias where it finds room and
//! leaves the pair as two nets where it does not; around fine-pitch pads
//! it mostly does not. A pair's series parts side by side (`pair_rows`)
//! pass the order on, so the chain's two ends decide
//! (`pcb_kicad_route::pair_chains`).
//!
//! The verdict names such pairs with the pins to exchange. It changes no
//! placement and no route.

use super::long_chains::{Part, parts};
use crate::Expr;
use std::collections::BTreeMap;

/// A pair whose two ends hold its pads in opposite orders.
#[derive(Clone, Debug, PartialEq)]
pub struct CrossedPair {
    /// The chain's first stage, as named.
    pub nets: [String; 2],
    /// The two end parts, each with its pads on the pair's two lines (the
    /// first line's pad first).
    pub ends: [(String, [String; 2]); 2],
    /// The series parts the lines pass through between the ends.
    pub series: Vec<String>,
}

/// The pair's pads lie within this of an edge of their part's pads' box,
/// in the box's smaller side: further in, no direction is the way out (a
/// ball inside a grid escapes through a via, to either side).
const OUTSIDE: f64 = 0.25;
/// The sine, at least, between the pads' line and the way out: below it
/// one pad lies behind the other and either order can be had.
const ACROSS: f64 = 0.5;

/// The way out of a part's pads' box (`bounds`) from `at`: the outward
/// normal of the nearest edge; of the two nearest where `at` is within
/// `corner` of being as near to both (a pair round a corner of a pad
/// ring leaves diagonally). `None` where `at` is not near an edge.
fn way_out(bounds: [f64; 4], at: [f64; 2], corner: f64) -> Option<[f64; 2]> {
    let edges = [
        (at[0] - bounds[0], [-1.0, 0.0]),
        (bounds[2] - at[0], [1.0, 0.0]),
        (at[1] - bounds[1], [0.0, -1.0]),
        (bounds[3] - at[1], [0.0, 1.0]),
    ];
    let nearest = edges
        .iter()
        .map(|edge| edge.0)
        .fold(f64::INFINITY, f64::min);
    let smaller = (bounds[2] - bounds[0]).min(bounds[3] - bounds[1]);
    if nearest > OUTSIDE * smaller {
        return None;
    }
    let mut out = [0.0_f64, 0.0];
    for (distance, normal) in edges {
        if distance <= nearest + corner {
            out = [out[0] + normal[0], out[1] + normal[1]];
        }
    }
    let length = out[0].hypot(out[1]);
    (length > 1.0e-9).then(|| [out[0] / length, out[1] / length])
}

/// On which side of the way out of `part` the first line's pad lies (1:
/// left, -1: right, the board's coordinates as written), for its pads
/// `first` and `second` on the pair's two lines; `None` where the pads
/// tell no side: a plated hole (a track reaches it from any side), a
/// part of these two pads alone, pads away from the part's edges, or one
/// pad behind the other.
fn side(part: &Part, first: &str, second: &str) -> Option<f64> {
    if part.through.contains(first) || part.through.contains(second) || part.pad_count <= 2 {
        return None;
    }
    let at = |name: &str| part.pads.iter().find(|pad| pad.0 == name).map(|pad| pad.2);
    let (p, n) = (at(first)?, at(second)?);
    let across = [n[0] - p[0], n[1] - p[1]];
    let apart = across[0].hypot(across[1]);
    if apart < 1.0e-6 {
        return None;
    }
    let middle = [(p[0] + n[0]) / 2.0, (p[1] + n[1]) / 2.0];
    let out = way_out(part.bounds, middle, apart / 2.0)?;
    let sine = (across[0] * out[1] - across[1] * out[0]) / apart;
    (sine.abs() >= ACROSS).then(|| sine.signum())
}

/// The pairs between exactly two parts (through any series parts) whose
/// pads' order at one part is opposite to that at the other: both ends
/// have the first line on the same side of their way out. In the order
/// of the chains.
pub(super) fn crossed_pairs(board: &Expr) -> Vec<CrossedPair> {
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
    let mut crossed = Vec::new();
    for chain in pcb_kicad_route::pair_chains::pair_chains(&pads, &|_, _| false) {
        let [first, second] = chain.ends.as_slice() else {
            continue;
        };
        // An end's pads on the two lines: of the stage that has exactly
        // one pad of the part on each.
        let end = |reference: &String| -> Option<(f64, [String; 2])> {
            let part = parts.get(reference)?;
            chain.stages.iter().find_map(|stage| {
                let on = |net: &String| {
                    let mut found = part.pads.iter().filter(|pad| pad.1 == *net);
                    found
                        .next()
                        .filter(|_| found.next().is_none())
                        .map(|pad| pad.0.clone())
                };
                let (p, n) = (on(&stage.nets[0])?, on(&stage.nets[1])?);
                Some((side(part, &p, &n)?, [p, n]))
            })
        };
        let (Some((side_a, pads_a)), Some((side_b, pads_b))) = (end(first), end(second)) else {
            continue;
        };
        // Leaving one part with the first line on the left, the pair
        // arrives against the other's way out: the first line on that
        // way's right. The same side at both ends is a crossing.
        if side_a != side_b {
            continue;
        }
        crossed.push(CrossedPair {
            nets: chain.stages[0].nets.clone(),
            ends: [(first.clone(), pads_a), (second.clone(), pads_b)],
            series: chain
                .series
                .iter()
                .flat_map(|series| series.parts.iter().cloned())
                .collect(),
        });
    }
    crossed
}

/// How the action starts (`next_lines` ranks it with what a complete
/// board can still have).
pub(crate) const LINE: &str = "differential pairs reach their two parts in opposite orders: ";

/// The pairs named in the line; the rest are counted.
const NAMED: usize = 4;

/// The action for `pairs` (`crossed_pairs`); none without one.
pub(super) fn action(pairs: &[CrossedPair]) -> Option<String> {
    let first = pairs.first()?;
    let named: Vec<String> = pairs
        .iter()
        .take(NAMED)
        .map(|pair| {
            let [(a, pads_a), (b, pads_b)] = &pair.ends;
            let through = match pair.series.as_slice() {
                [] => String::new(),
                series => format!(" through {}", series.join(", ")),
            };
            format!(
                "{} and {} ({a} pins {} and {}, {b} pins {} and {}{through})",
                pair.nets[0], pair.nets[1], pads_a[0], pads_a[1], pads_b[0], pads_b[1]
            )
        })
        .collect();
    let more = match pairs.len().saturating_sub(NAMED) {
        0 => String::new(),
        count => format!(" and {count} more"),
    };
    let (a, b) = (&first.ends[0].0, &first.ends[1].0);
    Some(format!(
        "{LINE}{}{more}. Side by side on one layer two lines keep their order, and these pads ask for the other one wherever the parts stand: a coupled route has to cross the pair (two vias on one line, or one line under the other's series part between its pads), and where there is no room for that the pair is routed as two nets. Exchanging the pair's two pins at one of its parts in the schematic removes the crossing where the part allows it (assignable pins of an FPGA or a microcontroller, a link whose polarity the receiver may invert): at {a} or at {b} for the first",
        named.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part at `x` with `pads` (number, x and y in its frame, net),
    /// surface pads unless `through`.
    fn part(reference: &str, x: f64, pads: &[(&str, f64, f64, &str)], through: bool) -> String {
        let pads: String = pads
            .iter()
            .map(|(number, px, py, net)| {
                let kind = if through {
                    r#"thru_hole circle (at {x} {y}) (size 0.5 0.5) (drill 0.3) (layers "*.Cu")"#
                } else {
                    r#"smd rect (at {x} {y}) (size 0.3 0.3) (layers "F.Cu")"#
                };
                let kind = kind
                    .replace("{x}", &px.to_string())
                    .replace("{y}", &py.to_string());
                format!(r#"(pad "{number}" {kind} (net 1 "{net}"))"#)
            })
            .collect();
        format!(
            r#"(footprint "lib:P" (layer "F.Cu") (at {x} 20)
              (property "Reference" "{reference}") {pads})"#
        )
    }

    /// A driver at x 10 whose pair leaves on its right side (pads 1 and 2
    /// at +4, ground pads at -4), two series resistors, and a socket at
    /// x 40 whose pair's pads are on its left side: the positive line at
    /// the top there, or at the bottom with `swapped`.
    fn board(swapped: bool, through: bool) -> Expr {
        let (top, bottom) = if swapped {
            ("/HDMI_N", "/HDMI_P")
        } else {
            ("/HDMI_P", "/HDMI_N")
        };
        crate::parse(&format!(
            "(kicad_pcb {} {} {} {})",
            part(
                "U1",
                10.0,
                &[
                    ("1", 4.0, -0.25, "/tx_p"),
                    ("2", 4.0, 0.25, "/tx_n"),
                    ("3", -4.0, -3.0, "GND"),
                    ("4", -4.0, 3.0, "GND")
                ],
                false
            ),
            part(
                "R1",
                25.0,
                &[("1", -0.5, 0.0, "/tx_p"), ("2", 0.5, 0.0, "/HDMI_P")],
                false
            ),
            part(
                "R2",
                25.0,
                &[("1", -0.5, 1.5, "/tx_n"), ("2", 0.5, 1.5, "/HDMI_N")],
                false
            ),
            part(
                "J1",
                40.0,
                &[
                    ("1", -4.0, -0.5, top),
                    ("2", -4.0, 0.5, bottom),
                    ("3", 4.0, -3.0, "GND"),
                    ("4", 4.0, 3.0, "GND")
                ],
                through
            ),
        ))
        .unwrap()
    }

    #[test]
    fn a_pair_whose_ends_hold_its_pads_in_opposite_orders_is_named() {
        // The positive line at the top at both parts, the parts facing
        // each other: two straight lines side by side, nothing to cross.
        assert!(crossed_pairs(&board(false, false)).is_empty());
        assert_eq!(action(&[]), None);
        // The socket's pads the other way round: the lines must cross.
        let crossed = crossed_pairs(&board(true, false));
        assert_eq!(crossed.len(), 1, "{crossed:?}");
        assert_eq!(
            crossed[0].nets,
            ["/HDMI_P".to_string(), "/HDMI_N".to_string()]
        );
        assert_eq!(
            crossed[0].ends,
            [
                ("J1".to_string(), ["2".to_string(), "1".to_string()]),
                ("U1".to_string(), ["1".to_string(), "2".to_string()]),
            ]
        );
        assert_eq!(crossed[0].series, ["R1".to_string(), "R2".to_string()]);
        let line = action(&crossed).unwrap();
        assert!(line.starts_with(LINE), "{line}");
        assert!(
            line.contains("/HDMI_P and /HDMI_N (J1 pins 2 and 1, U1 pins 1 and 2 through R1, R2)"),
            "{line}"
        );
        // Plated holes take a track from any side: no order to hold.
        assert!(crossed_pairs(&board(true, true)).is_empty());
    }

    #[test]
    fn where_the_parts_stand_and_how_they_are_turned_changes_nothing() {
        // The same footprints, the socket on the driver's other side and
        // turned half round (its pair's pads face the driver again): the
        // order is the footprints', not the placement's.
        let turned = |swapped: bool| {
            let (top, bottom) = if swapped {
                ("/HDMI_N", "/HDMI_P")
            } else {
                ("/HDMI_P", "/HDMI_N")
            };
            crate::parse(&format!(
                "(kicad_pcb {} {})",
                part(
                    "U1",
                    10.0,
                    &[
                        ("1", 4.0, -0.25, "/HDMI_P"),
                        ("2", 4.0, 0.25, "/HDMI_N"),
                        ("3", -4.0, -3.0, "GND"),
                        ("4", -4.0, 3.0, "GND")
                    ],
                    false
                ),
                // Turned half round by its pads' places: the pair's pads
                // at +4, the first of them at the bottom.
                part(
                    "J1",
                    -20.0,
                    &[
                        ("1", 4.0, 0.5, top),
                        ("2", 4.0, -0.5, bottom),
                        ("3", -4.0, -3.0, "GND"),
                        ("4", -4.0, 3.0, "GND")
                    ],
                    false
                ),
            ))
            .unwrap()
        };
        assert!(crossed_pairs(&turned(false)).is_empty());
        assert_eq!(crossed_pairs(&turned(true)).len(), 1);
    }

    #[test]
    fn pads_that_tell_no_side_make_no_crossing() {
        // The socket's pair pads one behind the other along its way out
        // (either line can take either side), and a two-pad part across
        // the pair (no way out): nothing is said.
        let behind = crate::parse(&format!(
            "(kicad_pcb {} {})",
            part(
                "U1",
                10.0,
                &[
                    ("1", 4.0, -0.25, "/D_P"),
                    ("2", 4.0, 0.25, "/D_N"),
                    ("3", -4.0, -3.0, "GND"),
                    ("4", -4.0, 3.0, "GND")
                ],
                false
            ),
            part(
                "J1",
                40.0,
                &[
                    ("1", -4.0, 0.0, "/D_N"),
                    ("2", -3.0, 0.0, "/D_P"),
                    ("3", 4.0, -3.0, "GND"),
                    ("4", 4.0, 3.0, "GND")
                ],
                false
            ),
        ))
        .unwrap();
        assert!(crossed_pairs(&behind).is_empty());
        let across = crate::parse(&format!(
            "(kicad_pcb {} {})",
            part(
                "U1",
                10.0,
                &[
                    ("1", 4.0, -0.25, "/D_P"),
                    ("2", 4.0, 0.25, "/D_N"),
                    ("3", -4.0, -3.0, "GND"),
                    ("4", -4.0, 3.0, "GND")
                ],
                false
            ),
            part(
                "R9",
                40.0,
                &[("1", 0.0, 0.5, "/D_P"), ("2", 0.0, -0.5, "/D_N")],
                false
            ),
        ))
        .unwrap();
        assert!(crossed_pairs(&across).is_empty());
    }
}
