// Copyright (C) 2026 Florian Loitsch.

//! Supply nets widened on the routed copper (docs/router.md, "Supply
//! widths"): the nets route at their class's width as every other net, and
//! what the router emitted for them is then widened piece by piece where
//! the wider track keeps every clearance, so the width costs no connection.

use super::*;
use pcb_router as core;
use std::collections::HashMap;

/// The length a supply's track is widened in: a piece that cannot take
/// the width keeps its class's, the pieces beside it are widened.
const PIECE_MM: f64 = 1.0;
/// What a widened piece keeps beyond every clearance, on each side: KiCad
/// counts copper that touches a rule area's edge as inside it (ZSWatch: a
/// GND track widened to 0.4 mm, its edge on a keepout's, two
/// `items_not_allowed`).
const MARGIN_MM: f64 = 0.01;
/// Rounds of the check before every piece of a finding is given up.
const ROUNDS: usize = 6;

/// What `widen_supplies` did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Widened {
    pub nets: usize,
    /// The nets' track at their class's width before, and of it what took
    /// the supply width.
    pub length_mm: f64,
    pub wide_mm: f64,
    /// What was not tried: under another net's pour, ending in a narrow
    /// pad of the net.
    pub pour_mm: f64,
    pub pad_mm: f64,
    pub checks: usize,
}

/// A piece of a supply's track: where it came from and what it was.
struct Piece {
    net: usize,
    index: usize,
    origin: usize,
    width: f64,
    /// The supply width it takes.
    target: f64,
    length: f64,
    wide: bool,
}

/// Widens the tracks of the supply nets (`rules.supply_widths` of the
/// project's report) in `routes` to their supply width, in pieces of
/// `PIECE_MM`, wherever the final model check (`check_copper`) finds
/// nothing new: a piece of a finding goes back to its class's width. Left
/// at the class's width without a try: a piece on a layer under another
/// net's pour (the fill is KiCad's, and a wider cut could part it), one
/// that ends in a pad of the net narrower than the supply width, the
/// necks the router made, and the nets of `keep` (length-tuned copper).
pub(super) fn widen_supplies(
    board: &core::Board,
    routes: &mut [core::NetRoute],
    config: &KiCadBoardRouterConfig,
    keep: &BTreeSet<&str>,
) -> Widened {
    let guard = crate::supply_widths::mode() == "guard";
    widen(board, routes, config, keep, guard)
}

fn widen(
    board: &core::Board,
    routes: &mut [core::NetRoute],
    config: &KiCadBoardRouterConfig,
    keep: &BTreeSet<&str>,
    pour_guard: bool,
) -> Widened {
    let mut widened = Widened::default();
    let Some(project) = config.project_rules.as_ref() else {
        return widened;
    };
    if project.supply_widths.is_empty() {
        return widened;
    }
    let mut pieces: Vec<Piece> = Vec::new();
    for supply in &project.supply_widths {
        let Some(net) = board
            .nets
            .iter()
            .position(|net| net.name == supply.net)
            .filter(|net| *net < routes.len() && !keep.contains(supply.net.as_str()))
        else {
            continue;
        };
        let class_width = board.classes[board.nets[net].class].trace_width;
        let wide = supply.width_mm;
        if wide <= class_width + 1.0e-9 {
            continue;
        }
        // The net's pads too narrow for the supply width.
        let narrow_pads: Vec<&core::Shape> = board.nets[net]
            .terminals
            .iter()
            .map(|terminal| {
                terminal
                    .contact
                    .as_ref()
                    .unwrap_or(&board.obstacles[terminal.pad].shape)
            })
            .filter(|shape| {
                let bounds = shape.aabb();
                (bounds.maximum[0] - bounds.minimum[0]).min(bounds.maximum[1] - bounds.minimum[1])
                    < wide - 1.0e-9
            })
            .collect();
        let under_pour = |layer: usize, points: [core::Point; 3]| {
            pour_guard
                && board.planes.iter().any(|plane| {
                    plane.net as usize != net
                        && plane.layer == layer
                        && points
                            .iter()
                            .any(|point| core::geometry::point_in_polygon(*point, &plane.polygon))
                })
        };
        let mut segments = Vec::with_capacity(routes[net].segments.len());
        let mut any = false;
        for (origin, segment) in routes[net].segments.iter().enumerate() {
            if (segment.width - class_width).abs() > 1.0e-6 {
                segments.push(segment.clone());
                continue;
            }
            let length = distance_squared(segment.start, segment.end).sqrt();
            let count = (length / PIECE_MM).ceil().max(1.0) as usize;
            let at = |step: usize| -> core::Point {
                let share = step as f64 / count as f64;
                if step == count {
                    segment.end
                } else {
                    [
                        segment.start[0] + (segment.end[0] - segment.start[0]) * share,
                        segment.start[1] + (segment.end[1] - segment.start[1]) * share,
                    ]
                }
            };
            for step in 0..count {
                let (start, end) = (at(step), at(step + 1));
                let middle = [(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0];
                let at_pad = narrow_pads
                    .iter()
                    .any(|pad| pad.contains(start) || pad.contains(end));
                let poured = !at_pad && under_pour(segment.layer, [start, middle, end]);
                let takes = !at_pad && !poured;
                widened.length_mm += length / count as f64;
                widened.pad_mm += if at_pad { length / count as f64 } else { 0.0 };
                widened.pour_mm += if poured { length / count as f64 } else { 0.0 };
                any = true;
                pieces.push(Piece {
                    net,
                    index: segments.len(),
                    origin,
                    width: segment.width,
                    target: wide,
                    length: length / count as f64,
                    wide: takes,
                });
                segments.push(core::Segment {
                    layer: segment.layer,
                    start,
                    end,
                    // Checked with its margin, set to the width after.
                    width: if takes {
                        wide + 2.0 * MARGIN_MM
                    } else {
                        segment.width
                    },
                });
            }
        }
        routes[net].segments = segments;
        widened.nets += any as usize;
    }
    if pieces.iter().any(|piece| piece.wide) {
        let by_segment: HashMap<(usize, usize), usize> = pieces
            .iter()
            .enumerate()
            .map(|(piece, at)| ((at.net, at.index), piece))
            .collect();
        for round in 0.. {
            widened.checks += 1;
            let mut found: Vec<Vec<usize>> = Vec::new();
            for violation in check_copper(board, routes, config) {
                let involved: Vec<usize> = violation
                    .segment
                    .map(|segment| (violation.net as usize, segment))
                    .into_iter()
                    .chain(
                        violation
                            .other_segment
                            .map(|(net, segment)| (net as usize, segment)),
                    )
                    .filter_map(|key| by_segment.get(&key).copied())
                    .filter(|piece| pieces[*piece].wide)
                    .collect();
                if !involved.is_empty() {
                    found.push(involved);
                }
            }
            if found.is_empty() {
                break;
            }
            for involved in found {
                // Of two widened pieces of a finding the first goes back,
                // the other only if the finding stays; past `ROUNDS`, both.
                let back = if round < ROUNDS {
                    &involved[..1]
                } else {
                    &involved[..]
                };
                if round < ROUNDS && involved.iter().any(|piece| !pieces[*piece].wide) {
                    continue;
                }
                for &piece in back {
                    let at = &mut pieces[piece];
                    at.wide = false;
                    routes[at.net].segments[at.index].width = at.width;
                }
            }
        }
    }
    for piece in pieces.iter().filter(|piece| piece.wide) {
        routes[piece.net].segments[piece.index].width = piece.target;
    }
    // The pieces of one emitted segment that ended at one width are one
    // segment again.
    let mut nets: Vec<usize> = pieces.iter().map(|piece| piece.net).collect();
    nets.dedup();
    for net in nets {
        let origin: HashMap<usize, usize> = pieces
            .iter()
            .filter(|piece| piece.net == net)
            .map(|piece| (piece.index, piece.origin))
            .collect();
        let mut merged: Vec<core::Segment> = Vec::with_capacity(routes[net].segments.len());
        let mut last: Option<usize> = None;
        for (index, segment) in routes[net].segments.iter().enumerate() {
            let from = origin.get(&index).copied();
            match merged.last_mut() {
                Some(previous)
                    if from.is_some()
                        && from == last
                        && (previous.width - segment.width).abs() < 1.0e-9 =>
                {
                    previous.end = segment.end;
                }
                _ => merged.push(segment.clone()),
            }
            last = from;
        }
        routes[net].segments = merged;
    }
    widened.wide_mm = pieces
        .iter()
        .filter(|piece| piece.wide)
        .map(|piece| piece.length)
        .sum::<f64>();
    widened
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A +5V track of 16 mm at 0.2 mm between two pads of 1 mm, a signal
    /// track 0.45 mm beside it from x = 9 to 11, and what `zone` adds.
    fn widened(zone: &str) -> (Vec<core::Segment>, Widened) {
        let pcb = parse(&format!(
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
              (gr_rect (start 0 0) (end 20 10) (layer "Edge.Cuts"))
              (footprint "a" (at 2 5) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "+5V")))
              (footprint "b" (at 18 5) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "+5V")))
              (footprint "c" (at 9 5.45) (pad "1" smd rect (at 0 0) (size 0.2 0.2) (layers "F.Cu") (net "SIG")))
              (footprint "d" (at 11 5.45) (pad "1" smd rect (at 0 0) (size 0.2 0.2) (layers "F.Cu") (net "SIG")))
              (footprint "e" (at 2 1) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "GND")))
              (footprint "f" (at 18 1) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "GND")))
              {zone})"#
        ))
        .unwrap();
        let config = KiCadBoardRouterConfig {
            default_rules: Some(KiCadConnectionRoutingRules {
                trace_width_mm: 0.2,
                clearance_mm: 0.2,
                via_size_mm: 0.6,
                via_drill_mm: 0.3,
            }),
            project_rules: Some(crate::project_rules::KiCadProjectRulesReport {
                supply_widths: vec![crate::KiCadSupplyWidth {
                    net: "+5V".into(),
                    width_mm: 0.4,
                    class_width_mm: 0.2,
                    why: "name".into(),
                    pads: 2,
                    median_pad_mm: 1.0,
                }],
                ..Default::default()
            }),
            ..KiCadBoardRouterConfig::default()
        };
        let board = lower(&pcb, &config, false).unwrap().board;
        let net = |name: &str| board.nets.iter().position(|net| net.name == name).unwrap();
        let mut routes = vec![core::NetRoute::default(); board.nets.len()];
        let track = |from: [f64; 2], to: [f64; 2]| core::Segment {
            layer: 0,
            start: from,
            end: to,
            width: 0.2,
        };
        routes[net("+5V")]
            .segments
            .push(track([2.0, 5.0], [18.0, 5.0]));
        routes[net("SIG")]
            .segments
            .push(track([9.0, 5.45], [11.0, 5.45]));
        assert!(check_copper(&board, &routes, &config).is_empty());
        let report = widen(
            &board,
            &mut routes,
            &config,
            &BTreeSet::new(),
            !zone.is_empty(),
        );
        assert!(check_copper(&board, &routes, &config).is_empty());
        (routes[net("+5V")].segments.clone(), report)
    }

    #[test]
    fn a_supply_is_widened_where_the_wider_track_keeps_its_clearances() {
        let (segments, report) = widened("");
        // Wide up to the signal track, the class's width beside it (the
        // wider track would come 0.15 mm from it under a clearance of
        // 0.2), wide again after it: three segments, end to end.
        let seen: Vec<(f64, f64, f64)> = segments
            .iter()
            .map(|segment| (segment.start[0], segment.end[0], segment.width))
            .collect();
        assert_eq!(
            seen,
            vec![(2.0, 8.0, 0.4), (8.0, 12.0, 0.2), (12.0, 18.0, 0.4)]
        );
        assert_eq!(report.nets, 1);
        assert!((report.length_mm - 16.0).abs() < 1.0e-9);
        assert!((report.wide_mm - 12.0).abs() < 1.0e-9);
    }

    #[test]
    fn a_supply_under_another_nets_pour_keeps_its_class_width() {
        let (segments, report) = widened(
            r#"(zone (net "GND") (layer "F.Cu") (polygon (pts (xy 0 0) (xy 20 0) (xy 20 10) (xy 0 10))))"#,
        );
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].width, 0.2);
        assert_eq!(report.wide_mm, 0.0);
    }
}
