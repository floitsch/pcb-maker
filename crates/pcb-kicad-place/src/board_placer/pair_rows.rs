// Copyright (C) 2026 Toit contributors.

//! A differential pair's two series parts as a row of two (`pair_rows`,
//! docs/placer.md "Pair rows").
//!
//! The router couples a pair only between parts whose pads of the pair lie
//! side by side (router.md, "Pair points and links"); a pair's AC-coupling
//! capacitors placed apart leave the pair uncoupled through them (trial 5:
//! 13 of ducktop2 right_io's 19 fallen-back pairs). Two parts of one
//! footprint, two pads each, whose pads of one number lie on the two nets
//! of a pair KiCad pairs by name, become a `row` of two across their pads
//! (`KiCadRowConstraint::pair`), the positive net's part first, at the
//! pair's own pitch where the footprint allows it (`pair_pitch`: the
//! coupled run's tracks `w + g` apart, at least the courtyards' width and
//! the pads' clearance), and turned after the placement to face the pair's
//! two ends (`pcb_placer::facing`).

use super::PairGeometry;
use crate::board_router::KiCadBoardRouterConfig;
use crate::placement_constraints::KiCadRowConstraint;
use pcb_kicad_route::pair_chains::Chain;
use pcb_placer as core;
use std::collections::BTreeMap;

/// Per positive net of a pair (normalized, as the pads' nets are): its
/// geometry from the router's configuration, as `diff_pairs::find_pairs`
/// takes it (the rules' width and gap on the first layer they allow the
/// pair, else the net's width and its clearance).
pub fn pair_geometry(config: &KiCadBoardRouterConfig) -> BTreeMap<String, PairGeometry> {
    let mut out = BTreeMap::new();
    for (name, rules) in &config.connection_rules {
        let Some((partner, _, true)) = crate::project_rules::diff_pair_of(name) else {
            continue;
        };
        if config.excludes_diff_pair(name, &partner) {
            continue;
        }
        let Some(other) = config.connection_rules.get(&partner) else {
            continue;
        };
        let clearance = rules.clearance_mm.max(other.clearance_mm);
        let (mut width, mut gap) = (rules.trace_width_mm, clearance);
        if let Some(rule) = config.diff_pair_rules.get(name)
            && let Some(&(w, g)) = (0..rule.layers.len())
                .find(|layer| !rule.disallowed.get(*layer).copied().unwrap_or(false))
                .and_then(|layer| rule.layers.get(layer))
        {
            (width, gap) = (w, g);
        }
        out.insert(
            name.clone(),
            PairGeometry {
                width,
                gap,
                clearance,
            },
        );
    }
    out
}

/// A pair row: the row, the nets of its two sides (the pair's pads' nets,
/// positive first, then the nets of the parts' other pads) and what its
/// pitch is (`constraints[]`'s detail).
#[derive(Clone, Debug)]
pub struct PairRow {
    pub(crate) row: KiCadRowConstraint,
    pub(crate) nets: [[String; 2]; 2],
    pub(crate) detail: String,
}

/// A pair row as the lowered placement keeps it: its parts (first,
/// other), its leader's facing (`pcb_placer::facing`) and the pitch's
/// detail.
#[derive(Clone, Debug)]
pub struct LoweredPairRow {
    pub first: usize,
    pub other: usize,
    pub facing: Option<core::facing::Facing>,
    pub(crate) plan: PairRow,
    /// The follower's offset in the leader's frame.
    offset: [f64; 2],
}

/// A footprint as the pair rows see it.
#[derive(Clone, Debug)]
pub(crate) struct PairCandidate {
    pub reference: String,
    /// The footprint's library name (`Capacitor_SMD:C_0402_1005Metric`).
    pub footprint: String,
    /// Its pads with a net: number, net, centre and copper's box ([min x,
    /// min y, max x, max y]) in the footprint's frame.
    pub pads: Vec<PadNet>,
    /// The body's full geometry in the footprint's frame, including its
    /// courtyard. Its own row should leave that clearance even on a
    /// board where the placer may tighten unrelated bodies.
    pub body_center: [f64; 2],
    pub body_size: [f64; 2],
    pub angle: f64,
    pub side: core::Side,
    /// Movable and free of authored position or rotation constraints.
    pub free: bool,
}

/// A footprint's pad with a net: number, net, centre and copper's box in
/// the footprint's frame.
pub(crate) type PadNet = (String, String, [f64; 2], [f64; 4]);

/// The pair rows of a lowered board's footprints (`references`, with
/// their library names and pads with nets): its free parts are those not
/// fixed or named by an authored relation (a reference, a glob, a
/// `pin_of`'s part), so that no such constraint lands on a row's second
/// part. Face assignments have already taken effect. Both row parts must
/// share a face.
/// `geometry`: the pairs' widths and gaps (`pair_geometry`; empty: the
/// rows at the bodies' width). `recognised`: the pairs whose chains get
/// rows (`None`: every chain).
pub(crate) fn implicit_pair_rows(
    problem: &core::Problem,
    references: &[String],
    (library_names, pad_nets): (&[String], &[Vec<PadNet>]),
    explicitly_held: &[bool],
    constraints: Option<&crate::placement_constraints::KiCadPlacementConstraints>,
    geometry: &BTreeMap<String, PairGeometry>,
    (router_rules, recognised): (Option<&KiCadBoardRouterConfig>, Option<&[[String; 2]]>),
) -> Vec<PairRow> {
    let mut named: Vec<String> = Vec::new();
    if let Some(serde_json::Value::Object(brief)) =
        constraints.and_then(|constraints| serde_json::to_value(constraints).ok())
    {
        for (kind, value) in &brief {
            if !matches!(kind.as_str(), "front" | "back") {
                strings_of(value, &mut named);
            }
        }
    }
    let candidates: Vec<PairCandidate> = references
        .iter()
        .enumerate()
        .map(|(index, reference)| PairCandidate {
            reference: reference.clone(),
            footprint: library_names.get(index).cloned().unwrap_or_default(),
            pads: pad_nets.get(index).cloned().unwrap_or_default(),
            body_center: problem.components[index].body_center,
            body_size: problem.components[index].body_size,
            angle: problem.poses[index].angle,
            side: problem.components[index].side,
            free: !problem.components[index].fixed
                && !explicitly_held[index]
                && !named
                    .iter()
                    .any(|name| crate::kicad_nets::glob_matches(name, reference)),
        })
        .collect();
    // A reference several footprints share (a panel's copies) is no
    // pair's: which is meant is not told.
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for reference in references {
        *counts.entry(reference.as_str()).or_default() += 1;
    }
    let candidates: Vec<PairCandidate> = candidates
        .into_iter()
        .map(|mut candidate| {
            candidate.free &= counts[candidate.reference.as_str()] == 1;
            candidate
        })
        .collect();
    let rows = pair_rows(&candidates, geometry, router_rules, recognised);
    if !rows.is_empty() {
        eprintln!(
            "placer: pair rows: {} pairs' series parts as rows of two ({})",
            rows.len(),
            rows.iter()
                .map(|row| format!("{} at {} mm", row.row.parts.join(" and "), row.row.pitch_mm))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    rows
}

/// The pair rows of a lowered placement: their parts' indices and their
/// leaders' facings (by the nets' ids of `net_ids`).
pub(crate) fn lowered_pair_rows(
    rows: &[PairRow],
    problem: &core::Problem,
    references: &[String],
    net_ids: &BTreeMap<String, usize>,
) -> Vec<LoweredPairRow> {
    rows.iter()
        .filter_map(|pair_row| {
            let index = |reference: &String| references.iter().position(|r| r == reference);
            let (first, other) = (
                index(&pair_row.row.parts[0])?,
                index(&pair_row.row.parts[1])?,
            );
            let offset = problem
                .constraints
                .followers
                .iter()
                .find(|follower| follower.leader == first && follower.part == other)?
                .offset;
            let side = |nets: &[String; 2]| -> Option<Vec<usize>> {
                nets.iter().map(|net| net_ids.get(net).copied()).collect()
            };
            let facing = side(&pair_row.nets[0])
                .zip(side(&pair_row.nets[1]))
                .map(|(near, far)| core::facing::Facing {
                    part: first,
                    nets: [near, far],
                });
            Some(LoweredPairRow {
                first,
                other,
                facing,
                plan: pair_row.clone(),
                offset,
            })
        })
        .collect()
}

/// Measure each row against the supplied poses. A caller checking a saved
/// board must use its actual poses, before lowering syncs its followers.
pub fn pair_row_statuses(
    pair_rows: &[LoweredPairRow],
    problem: &core::Problem,
    poses: &[core::Pose],
    references: &[String],
) -> Vec<crate::placement_constraints::KiCadConstraintStatus> {
    pair_rows
        .iter()
        .map(|row| {
            let (first, other) = (poses[row.first], poses[row.other]);
            let actual = [
                other.position[0] - first.position[0],
                other.position[1] - first.position[1],
            ];
            let expected = core::problem::rotate(row.offset, -first.angle);
            let distance = actual[0].hypot(actual[1]);
            let offset_error = (actual[0] - expected[0]).hypot(actual[1] - expected[1]);
            let angle_error = ((other.angle - first.angle + 180.0).rem_euclid(360.0) - 180.0).abs();
            let satisfied = offset_error <= 1.0e-5 && angle_error <= 1.0e-5;
            let faced = row
                .facing
                .as_ref()
                .filter(|facing| facing.part < problem.components.len())
                .map(|facing| core::facing::faced(problem, poses, facing));
            let facing = match faced {
                Some(core::facing::Faced::Faces) => "; it faces the pair's two ends",
                Some(core::facing::Faced::Ambiguous) | None => {
                    "; the pair's two ends lie to one side of it: turned as the placement gave it"
                }
                Some(core::facing::Faced::Away(_)) => {
                    "; it does not face the pair's two ends: no room to turn it"
                }
            };
            crate::placement_constraints::KiCadConstraintStatus {
                advisory: false,
                kind: "pair_row".into(),
                part: references[row.first].clone(),
                other: Some(references[row.other].clone()),
                satisfied,
                violation_mm: if satisfied { 0.0 } else { offset_error },
                distance_mm: Some(distance),
                pad_near: None,
                body_near_pin: None,
                near_geometry: None,
                detail: Some(if satisfied {
                    format!("{}{facing}", row.plan.detail)
                } else {
                    format!(
                        "{}; actual origin separation {distance:.3} mm, row offset error {offset_error:.3} mm, relative angle {angle_error:.3} degrees",
                        row.plan.detail
                    )
                }),
            }
        })
        .collect()
}

/// Every string in `value` (a `pin_of`'s `J1:11` as its part `J1`).
fn strings_of(value: &serde_json::Value, into: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => {
            into.push(text.split(':').next().unwrap_or(text).to_string());
        }
        serde_json::Value::Array(items) => {
            for item in items {
                strings_of(item, into);
            }
        }
        serde_json::Value::Object(map) => {
            for item in map.values() {
                strings_of(item, into);
            }
        }
        _ => {}
    }
}

/// What lies between two pair parts' bodies across the row: courtyards
/// that touch are legal in KiCad, the margin keeps rounding from making
/// them overlap.
const PAIR_ROW_MARGIN_MM: f64 = 0.01;

/// The pair chains of a board's footprints (`pair_chains`): `references`
/// with their pads with nets. A reference several footprints share (a
/// panel's copies) is left out: which is meant is not told.
pub(crate) fn chains_of<'a>(
    parts: impl Iterator<Item = (&'a str, &'a [PadNet])>,
    router_rules: Option<&KiCadBoardRouterConfig>,
) -> Vec<Chain> {
    let mut by_reference: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut shared: Vec<String> = Vec::new();
    for (reference, pads) in parts {
        let pads = pads
            .iter()
            .map(|pad| (pad.0.clone(), pad.1.clone()))
            .collect();
        if by_reference.insert(reference.to_string(), pads).is_some() {
            shared.push(reference.to_string());
        }
    }
    for reference in shared {
        by_reference.remove(&reference);
    }
    pcb_kicad_route::pair_chains::pair_chains(&by_reference, &|first, second| {
        router_rules.is_some_and(|rules| rules.excludes_diff_pair(first, second))
    })
}

/// The pair rows of `candidates` (each part in one at most), in the order
/// of their first parts' references, at their pairs' pitch (`geometry` by
/// positive net): the two series parts between two stages of a pair chain
/// (`chains_of`), where both are free, of one footprint and on one side.
/// With `recognised` (pairs of nets, by name with or without the sheet's
/// slash) only the chains with one of those pairs as a stage.
pub(crate) fn pair_rows(
    candidates: &[PairCandidate],
    geometry: &BTreeMap<String, PairGeometry>,
    router_rules: Option<&KiCadBoardRouterConfig>,
    recognised: Option<&[[String; 2]]>,
) -> Vec<PairRow> {
    let bare = |net: &str| net.trim_start_matches('/').to_string();
    let recognised: Option<std::collections::BTreeSet<[String; 2]>> = recognised.map(|pairs| {
        pairs
            .iter()
            .map(|pair| {
                let mut nets = [bare(&pair[0]), bare(&pair[1])];
                nets.sort();
                nets
            })
            .collect()
    });
    let chains = chains_of(
        candidates
            .iter()
            .map(|candidate| (candidate.reference.as_str(), candidate.pads.as_slice())),
        router_rules,
    );
    let by_reference = |reference: &str| {
        let mut found = candidates
            .iter()
            .filter(|candidate| candidate.reference == reference);
        found.next().filter(|_| found.next().is_none())
    };
    let mut rows = Vec::new();
    for chain in &chains {
        if let Some(recognised) = &recognised
            && !chain.stages.iter().any(|stage| {
                let mut nets = [bare(&stage.nets[0]), bare(&stage.nets[1])];
                nets.sort();
                recognised.contains(&nets)
            })
        {
            continue;
        }
        for series in &chain.series {
            let (Some(positive), Some(negative)) = (
                by_reference(&series.parts[0]),
                by_reference(&series.parts[1]),
            ) else {
                continue;
            };
            if !positive.free
                || !negative.free
                || positive.footprint != negative.footprint
                || positive.side != negative.side
            {
                continue;
            }
            // The row's first side is its first part's first pad's.
            let (mut near, mut far) = (
                &chain.stages[series.stages[0]],
                &chain.stages[series.stages[1]],
            );
            if positive
                .pads
                .first()
                .is_some_and(|pad| pad.1 == far.nets[0])
            {
                (near, far) = (far, near);
            }
            let Some(at) = positive
                .pads
                .iter()
                .find(|pad| pad.1 == near.nets[0])
                .map(|pad| pad.2)
            else {
                continue;
            };
            // The pitch of the chain's pair the rules know (by its
            // positive net's name).
            let pair = near
                .nets
                .iter()
                .chain(&far.nets)
                .find_map(|net| geometry.get(net));
            let Some((row, detail)) = pair_row(positive, negative, at, pair) else {
                continue;
            };
            rows.push(PairRow {
                row,
                nets: [near.nets.clone(), far.nets.clone()],
                detail,
            });
        }
    }
    rows.sort_by(|a, b| crate::canonical_order::natural_cmp(&a.row.parts[0], &b.row.parts[0]));
    rows
}

/// The row of `positive` and `negative` across their pads (`at`: the
/// pair's pad of `positive` in its frame) at the pair's pitch
/// (`pair_pitch`), with what the pitch is; `None` where `positive` is not
/// at a quarter turn.
fn pair_row(
    positive: &PairCandidate,
    negative: &PairCandidate,
    at: [f64; 2],
    geometry: Option<&PairGeometry>,
) -> Option<(KiCadRowConstraint, String)> {
    let other = positive.pads.iter().find(|pad| pad.2 != at)?.2;
    let along = [other[0] - at[0], other[1] - at[1]];
    // Across the pads, in the part's frame.
    let (across, size) = if along[0].abs() >= along[1].abs() {
        ([0.0, 1.0], 1)
    } else {
        ([1.0, 0.0], 0)
    };
    let turns = positive.angle.rem_euclid(360.0) / 90.0;
    if (turns - turns.round()).abs() > 1.0e-6 {
        return None;
    }
    // A row's axis is the board's (`apply_rows` turns it into the first
    // part's frame by its angle).
    let board = core::problem::rotate(across, -positive.angle);
    let axis = if board[0].abs() > 0.5 { "x" } else { "y" };
    let (pitch, detail) = pair_pitch(positive, negative, size, geometry);
    Some((
        KiCadRowConstraint {
            parts: vec![positive.reference.clone(), negative.reference.clone()],
            pitch_mm: pitch,
            axis: Some(axis.into()),
            columns: None,
            row_pitch_mm: None,
            pair: true,
        },
        detail,
    ))
}

/// Rounds up to the hundredth of a millimetre (a hair below it stays).
fn hundredths_up(value: f64) -> f64 {
    ((value - 1.0e-6) * 100.0).ceil() / 100.0
}

/// The pitch of a pair row across its parts' frame axis `size` (0: x, 1:
/// y) and what it is: the pair's track width plus gap (the coupled run's
/// tracks' centres apart, so that the stubs run straight from the pads to
/// it), at least the courtyards' width and the pads' extent plus the
/// pair's clearance. A row can turn either way, so cover both signs.
fn pair_pitch(
    positive: &PairCandidate,
    negative: &PairCandidate,
    size: usize,
    geometry: Option<&PairGeometry>,
) -> (f64, String) {
    let courtyards = (positive.body_size[size] + negative.body_size[size]) / 2.0
        + (positive.body_center[size] - negative.body_center[size]).abs();
    let courtyard_bound = hundredths_up(courtyards + PAIR_ROW_MARGIN_MM);
    let Some(geometry) = geometry else {
        return (
            courtyard_bound,
            format!(
                "pitch {courtyard_bound} mm, the courtyards' {courtyards:.2} mm across (the pair's track width and gap unknown)"
            ),
        );
    };
    let extent = |part: &PairCandidate| {
        let low = part
            .pads
            .iter()
            .map(|pad| pad.3[size])
            .fold(f64::INFINITY, f64::min);
        let high = part
            .pads
            .iter()
            .map(|pad| pad.3[size + 2])
            .fold(f64::NEG_INFINITY, f64::max);
        (low, high)
    };
    let a = extent(positive);
    let b = extent(negative);
    let pads = (a.1 - b.0).max(b.1 - a.0);
    let copper_bound = hundredths_up(pads + geometry.clearance);
    let wanted = geometry.width + geometry.gap;
    let pitch = hundredths_up(wanted).max(courtyard_bound).max(copper_bound);
    let pair = format!(
        "the pair's track width and gap ({:.3} + {:.3} = {:.2} mm)",
        geometry.width, geometry.gap, wanted
    );
    let detail = if hundredths_up(wanted) >= pitch {
        format!("pitch {pitch} mm, {pair}: the pads in line with the coupled run's tracks")
    } else if courtyard_bound >= copper_bound {
        format!(
            "pitch {pitch} mm, the courtyards' {courtyards:.2} mm across: {pair} cannot be met by the footprint, the stubs narrow to the run"
        )
    } else {
        format!(
            "pitch {pitch} mm, the pads' {pads:.2} mm across and the pair's clearance {:.2} mm: {pair} cannot be met by the footprint, the stubs narrow to the run",
            geometry.clearance
        )
    };
    (pitch, detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An 0402 capacitor: pads 0.56 x 0.62 mm at x = -0.48 and 0.48, its
    /// courtyard 1.82 x 0.92 mm.
    fn capacitor(reference: &str, nets: [&str; 2], angle: f64) -> PairCandidate {
        let pad = |x: f64| [x - 0.28, -0.31, x + 0.28, 0.31];
        PairCandidate {
            reference: reference.into(),
            footprint: "Capacitor_SMD:C_0402_1005Metric".into(),
            pads: vec![
                ("1".into(), nets[0].into(), [-0.48, 0.0], pad(-0.48)),
                ("2".into(), nets[1].into(), [0.48, 0.0], pad(0.48)),
            ],
            body_center: [0.0, 0.0],
            body_size: [1.82, 0.92],
            angle,
            side: core::Side::Front,
            free: true,
        }
    }

    fn rows_of(parts: &[PairCandidate]) -> Vec<KiCadRowConstraint> {
        pair_rows(parts, &BTreeMap::new(), None, None)
            .into_iter()
            .map(|row| row.row)
            .collect()
    }

    #[test]
    fn a_pairs_series_capacitors_become_a_row_across_their_pads() {
        // Trial 5's right_io: C150 and C151 on TCP2_TX0_P and _N, the
        // HDMI side behind them; C152 and C153 the next pair, listed N
        // first.
        let parts = vec![
            capacitor("C150", ["/TCP2_TX0_P", "/HDMI/D2_P"], 0.0),
            capacitor("C151", ["/TCP2_TX0_N", "/HDMI/D2_N"], 180.0),
            capacitor("C153", ["/TCP2_TX1_N", "/HDMI/D1_N"], 90.0),
            capacitor("C152", ["/TCP2_TX1_P", "/HDMI/D1_P"], 90.0),
        ];
        let pair_rows = pair_rows(&parts, &BTreeMap::new(), None, None);
        let rows: Vec<_> = pair_rows.iter().map(|row| row.row.clone()).collect();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0].parts, vec!["C150", "C151"]);
        // Pads along x: across is y, at the bodies' 0.92 mm and the margin.
        assert_eq!(rows[0].axis.as_deref(), Some("y"));
        assert_eq!(rows[0].pitch_mm, 0.93);
        assert!(rows[0].pair);
        // The sides: the pair's pads' nets, then the far side's.
        assert_eq!(
            pair_rows[0].nets,
            [
                ["/TCP2_TX0_P".to_string(), "/TCP2_TX0_N".to_string()],
                ["/HDMI/D2_P".to_string(), "/HDMI/D2_N".to_string()]
            ]
        );
        // The positive part leads; turned a quarter, across is x.
        assert_eq!(rows[1].parts, vec!["C152", "C153"]);
        assert_eq!(rows[1].axis.as_deref(), Some("x"));
    }

    #[test]
    fn an_excluded_pair_does_not_make_a_series_row() {
        let parts = [
            capacitor("C1", ["Power+", "Output_P"], 0.0),
            capacitor("C2", ["Power-", "Output_N"], 0.0),
            capacitor("C3", ["TX_P", "Junction_P"], 0.0),
            capacitor("C4", ["TX_N", "Junction_N"], 0.0),
        ];
        let router = KiCadBoardRouterConfig {
            excluded_pair_connections: vec![["Power+".into(), "Power-".into()]],
            ..Default::default()
        };
        let rows = pair_rows(&parts, &BTreeMap::new(), Some(&router), None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].row.parts, ["C3", "C4"]);
    }

    #[test]
    fn a_pair_rows_pitch_is_the_pairs_width_and_gap_where_the_footprint_allows() {
        let pair = |a: &str, b: &str, part: fn(&str, [&str; 2], f64) -> PairCandidate| {
            vec![
                part("C1", [&format!("{a}_P"), &format!("{b}_P")], 0.0),
                part("C2", [&format!("{a}_N"), &format!("{b}_N")], 0.0),
            ]
        };
        let geometry = |width: f64, gap: f64, clearance: f64| {
            BTreeMap::from([(
                "TX_P".to_string(),
                PairGeometry {
                    width,
                    gap,
                    clearance,
                },
            )])
        };
        // Right_io's DIFF_100 on the outer layers: 0.152 + 0.254 mm, far
        // below two 0402s' courtyards: the courtyards' pitch, said so.
        let rows = pair_rows(
            &pair("TX", "HDMI", capacitor),
            &geometry(0.1521, 0.254, 0.15),
            None,
            None,
        );
        assert_eq!(rows[0].row.pitch_mm, 0.93);
        assert!(
            rows[0].detail.contains("courtyards' 0.92 mm across")
                && rows[0].detail.contains("0.152 + 0.254 = 0.41 mm")
                && rows[0].detail.contains("cannot be met by the footprint"),
            "{}",
            rows[0].detail
        );
        // Two 0201s (courtyards 1.4 x 0.7 mm, pads 0.3 mm across) on a wide
        // pair (0.3 + 0.5 mm): the pair's pitch, the pads in line with the
        // run's tracks.
        fn small(reference: &str, nets: [&str; 2], angle: f64) -> PairCandidate {
            let mut part = capacitor(reference, nets, angle);
            part.footprint = "Capacitor_SMD:C_0201_0603Metric".into();
            part.body_size = [1.4, 0.7];
            for pad in &mut part.pads {
                let x = pad.2[0] * 0.65;
                pad.2 = [x, 0.0];
                pad.3 = [x - 0.15, -0.15, x + 0.15, 0.15];
            }
            part
        }
        let rows = pair_rows(
            &pair("TX", "Y", small),
            &geometry(0.3, 0.5, 0.2),
            None,
            None,
        );
        assert_eq!(rows[0].row.pitch_mm, 0.8);
        assert!(
            rows[0]
                .detail
                .contains("in line with the coupled run's tracks"),
            "{}",
            rows[0].detail
        );
        // The pads' clearance can require more than the courtyard width.
        let rows = pair_rows(
            &pair("TX", "Y", capacitor),
            &geometry(0.15, 0.2, 0.37),
            None,
            None,
        );
        assert_eq!(rows[0].row.pitch_mm, 0.99);
        assert!(
            rows[0].detail.contains("the pads' 0.62 mm across"),
            "{}",
            rows[0].detail
        );
        // Without the pair's geometry: the courtyards.
        let rows = pair_rows(&pair("TX", "Y", capacitor), &BTreeMap::new(), None, None);
        assert_eq!(rows[0].row.pitch_mm, 0.93);
        assert!(rows[0].detail.contains("unknown"), "{}", rows[0].detail);
    }

    #[test]
    fn only_free_series_parts_of_one_footprint_pair() {
        let mut fixed = capacitor("C2", ["D_N", "X_N"], 0.0);
        fixed.free = false;
        let mut other_footprint = capacitor("C4", ["E_N", "Y_N"], 0.0);
        other_footprint.footprint = "Capacitor_SMD:C_0603_1608Metric".into();
        let parts = vec![
            capacitor("C1", ["D_P", "X_P"], 0.0),
            fixed,
            capacitor("C3", ["E_P", "Y_P"], 0.0),
            other_footprint,
            // Both to one rail: a pair's ESD diodes, no series parts.
            capacitor("D1", ["USB_D+", "GND"], 0.0),
            capacitor("D2", ["USB_D-", "GND"], 0.0),
            // The pair's pads of different numbers (one part turned in
            // the schematic's pinout): not told which way to row them.
            capacitor("R1", ["F_P", "Z_P"], 0.0),
            capacitor("R2", ["Z_N", "F_N"], 0.0),
            // A pair net on one part alone.
            capacitor("R3", ["G_P", "W"], 0.0),
        ];
        assert!(rows_of(&parts).is_empty());
        // Series resistors whose far side is no pair (the IC's own nets)
        // pair by the near side.
        let parts = vec![
            capacitor("R5", ["Net-(U1-DP)", "USB_DP"], 0.0),
            capacitor("R6", ["Net-(U1-DN)", "USB_DN"], 0.0),
            capacitor("U1", ["Net-(U1-DP)", "Net-(U1-DN)"], 0.0),
        ];
        let rows = rows_of(&parts);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].parts, vec!["R5", "R6"]);
        // Without a part that carries both lines behind the resistors
        // (two lines that part ways there) they are no pair's.
        assert!(rows_of(&parts[..2]).is_empty());
        // Told the recognised pairs, only their chains get rows: by either
        // stage of the chain, the names with or without the sheet's slash.
        let only = |positive: &str, negative: &str| {
            pair_rows(
                &parts,
                &BTreeMap::new(),
                None,
                Some(&[[positive.to_string(), negative.to_string()]]),
            )
            .len()
        };
        assert_eq!(only("/USB_DP", "/USB_DN"), 1);
        assert_eq!(only("Net-(U1-DN)", "Net-(U1-DP)"), 1);
        assert_eq!(only("C1P", "C1N"), 0);
    }
}
