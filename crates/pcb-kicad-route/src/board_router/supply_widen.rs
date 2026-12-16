// Copyright (C) 2026 Florian Loitsch.

//! Supply nets widened on the routed copper (docs/router.md, "Supply
//! widths"): the nets route at their class's width as every other net, and
//! what the router emitted for them is then widened piece by piece where
//! the wider track keeps every clearance, so the width costs no connection.
//! A piece of a net on a power path with no room on one side takes its
//! least width on the other, and beside a pad in another net's pour it
//! grows where it comes no closer to the pad than the routed track.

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
/// How far beyond its clearance a widened piece stays from a walled pad's
/// corridor: the margin the corridor is cut with (`own_copper.rs`,
/// `EXIT_MARGIN`).
const CORRIDOR_MARGIN_MM: f64 = 0.1;
/// How far beyond its clearance a widened piece stays from the thermal
/// spokes of another net's pad in its pour (the router's own guard has
/// the same, `guards.rs`).
const SPOKE_MARGIN_MM: f64 = 0.1;
/// Rounds of the check before every piece of a finding is given up.
const ROUNDS: usize = 6;

/// A pad that joins a pour of its net by thermal spokes.
struct SpokePad<'a> {
    layer: usize,
    net: core::NetId,
    shape: &'a core::Shape,
    /// The pour's gap and bridge width: how far from the pad a spoke ends
    /// in the fill.
    reach: f64,
}

/// What `widen_supplies` did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Widened {
    pub nets: usize,
    /// The nets' track at their class's width before, and of it what took
    /// the supply width.
    pub length_mm: f64,
    pub wide_mm: f64,
    /// What was not tried: at a narrow pad of the net, at a walled pad's
    /// corridor, at the thermal spokes of another net's pad.
    pub kept_mm: f64,
    pub checks: usize,
}

impl Widened {
    /// The run's log line (none where the board has no such net).
    pub fn log(&self, seconds: f64) {
        if self.nets > 0 {
            eprintln!(
                "supply widths: {:.0} of {:.0} mm of {} nets' track widened ({:.0} mm at narrow or walled pads and at thermal spokes not tried), {} checks, {seconds:.2}s",
                self.wide_mm, self.length_mm, self.nets, self.kept_mm, self.checks,
            );
        }
    }
}

/// A piece of a supply's track: where it came from and what it was.
struct Piece {
    net: usize,
    index: usize,
    origin: usize,
    width: f64,
    /// The widths it may take, widest first (the net's `steps` from the
    /// first one its pads, corridors and spokes admit), and the one it
    /// has: past the last it keeps its class's width. Each with the side
    /// it grows to: 0 both, 1 and -1 the left and the right of its
    /// direction alone (`shifts`).
    steps: Vec<(f64, f64)>,
    step: usize,
    /// Its ends on the emitted track's centre line, and the left normal
    /// of its direction.
    ends: [core::Point; 2],
    normal: core::Point,
    /// What it keeps beyond its clearance on each side at a step wider
    /// than the net's least: over another net's pour that connects pads,
    /// the room that pour needs to pass beside it (`pour_passage`).
    passage: f64,
    least: f64,
    length: f64,
}

impl Piece {
    fn wide(&self) -> bool {
        self.step < self.steps.len()
    }

    /// The width it is checked at: its step's, with the margin, and with
    /// the pour's passage on both sides above the least width.
    fn checked_width(&self) -> f64 {
        let Some(&(width, _)) = self.steps.get(self.step) else {
            return self.width;
        };
        let passage = if width > self.least + 1.0e-9 {
            self.passage
        } else {
            0.0
        };
        width + 2.0 * (MARGIN_MM + passage)
    }

    /// Its ends at its step: the centre line's, or moved to the side it
    /// grows to by half of what it is checked wider than the emitted
    /// track, so that its other edge stays the emitted track's.
    fn placed(&self) -> [core::Point; 2] {
        let side = self.steps.get(self.step).map_or(0.0, |step| step.1);
        let by = side * (self.checked_width() - self.width) / 2.0;
        self.ends
            .map(|end| [end[0] + by * self.normal[0], end[1] + by * self.normal[1]])
    }

    /// Sets `segment` to its step: the width it is checked at, its place.
    fn apply(&self, segment: &mut core::Segment) {
        segment.width = self.checked_width();
        [segment.start, segment.end] = self.placed();
    }
}

/// The steps of a piece from the net's widths: each width growing to both
/// sides, then (`one_sided`: a net on a power path) the least growing to
/// one side alone, left and right. The router lays a track at its
/// clearance from what it passes, pad or track; a piece that has that on
/// one side only takes the least width on the other
/// (docs/experiments/power-paths.md, "Thin remainders").
fn shifts(steps: &[f64], one_sided: bool) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = steps.iter().map(|&width| (width, 0.0)).collect();
    if let Some(&least) = steps.last()
        && one_sided
    {
        all.extend([(least, 1.0), (least, -1.0)]);
    }
    all
}

/// What a track wider than its net's least supply width keeps free on
/// each side of a piece at `point` on `layer`, beyond its own clearance:
/// where a pour of another net that connects its pads covers the piece,
/// that pour's clearance to the track and to the copper beyond plus its
/// minimum width, less the track's clearance, so that the pour still
/// passes between the wider track and its neighbour. The pour model
/// counted the pour's pieces with the track at its class's width; a
/// passage it found open stays open.
fn pour_passage(board: &core::Board, net: usize, layer: usize, point: core::Point) -> f64 {
    let clearance = board.classes[board.nets[net].class].clearance;
    board
        .planes
        .iter()
        .filter(|plane| {
            plane.connect
                && plane.layer == layer
                && plane.net as usize != net
                && core::geometry::point_in_polygon(point, &plane.polygon)
        })
        .map(|plane| {
            let pour = &board.classes[plane.class];
            (2.0 * pour.clearance + pour.trace_width - clearance).max(0.0)
        })
        .fold(0.0, f64::max)
}

/// Widens the tracks of the supply nets (`rules.supply_widths` of the
/// project's report) in `routes` to their supply width, in pieces of
/// `PIECE_MM`, wherever the final model check (`check_copper`) finds
/// nothing new: a piece of a finding takes its next step (`shifts`: the
/// narrower widths, then the least to one side alone) and past the last
/// goes back to its class's width on the emitted line. Left
/// at the class's width without a try: a piece that ends in a pad of the
/// net narrower than the supply width, lies at a corridor out of a pad its
/// footprint's copper walls in or within the thermal spokes' reach of a
/// pad that joins another net's pour (a net on a power path: where every
/// step would bring it closer to that pad than its routed track is), the
/// necks the router made, and the nets of `keep` (length-tuned copper).
pub fn widen_supplies(
    board: &core::Board,
    routes: &mut [core::NetRoute],
    config: &KiCadBoardRouterConfig,
    keep: &BTreeSet<&str>,
) -> Widened {
    let mut widened = Widened::default();
    let Some(project) = config.project_rules.as_ref() else {
        return widened;
    };
    if project.supply_widths.is_empty() {
        return widened;
    }
    // The pads that join a pour of their net by thermal spokes, with the
    // spokes' reach: a wider track of another net beside one cuts KiCad's
    // fill back over a spoke (Castor: three starved thermals on the
    // attempt with the pours connected, and the ladder went on to the
    // pours as tracks).
    let mut spoke_pads: Vec<SpokePad> = Vec::new();
    for plane in board
        .planes
        .iter()
        .filter(|plane| plane.thermal_reach > 0.0)
    {
        for terminal in &board.nets[plane.net as usize].terminals {
            if terminal.layers & (1 << plane.layer) != 0
                && core::geometry::point_in_polygon(terminal.anchor, &plane.polygon)
            {
                spoke_pads.push(SpokePad {
                    layer: plane.layer,
                    net: plane.net,
                    shape: &board.obstacles[terminal.pad].shape,
                    reach: plane.thermal_reach,
                });
            }
        }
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
        let steps: Vec<f64> = supply
            .steps()
            .into_iter()
            .filter(|step| *step > class_width + 1.0e-9)
            .collect();
        let Some(&least) = steps.last() else {
            continue;
        };
        // The net's pads with their narrower side: a piece that ends in
        // one takes no width beyond it.
        let pads: Vec<(&core::Shape, f64)> = board.nets[net]
            .terminals
            .iter()
            .map(|terminal| {
                let shape = terminal
                    .contact
                    .as_ref()
                    .unwrap_or(&board.obstacles[terminal.pad].shape);
                let bounds = shape.aabb();
                (
                    shape,
                    (bounds.maximum[0] - bounds.minimum[0])
                        .min(bounds.maximum[1] - bounds.minimum[1]),
                )
            })
            .filter(|(_, side)| *side < steps[0] - 1.0e-9)
            .collect();
        // The corridors out of the net's pads that their footprint's own
        // copper walls in (`lower/own_copper.rs`): cut for the class's
        // track with a margin the graphic has no part in, so a wider track
        // there is KiCad's finding and not the model's (nrf24_remote: a
        // GND piece 0.111 mm from its antenna's polygon under 0.1397).
        let clearance = board.classes[board.nets[net].class].clearance;
        let corridors: Vec<&core::Obstacle> = board
            .obstacles
            .iter()
            .filter(|obstacle| {
                obstacle.net == Some(net as core::NetId) && obstacle.label.ends_with(" copper exit")
            })
            .collect();
        let in_corridor = |wide: f64, layer: usize, start: core::Point, end: core::Point| {
            corridors.iter().any(|corridor| {
                corridor.layers & (1 << layer) != 0
                    && corridor.shape.distance_to_segment(start, end)
                        < wide / 2.0 + clearance + CORRIDOR_MARGIN_MM
            })
        };
        // Within the spokes' reach of a pad, all round it, a supply is not
        // tried. A net on a power path is tried there where it comes no
        // closer to the pad (`nearer_pad`).
        let by_pad = supply.power_path();
        let at_spokes = |wide: f64, layer: usize, start: core::Point, end: core::Point| {
            let reach = wide / 2.0 + clearance + SPOKE_MARGIN_MM;
            let bounds = core::geometry::Aabb {
                minimum: [start[0].min(end[0]), start[1].min(end[1])],
                maximum: [start[0].max(end[0]), start[1].max(end[1])],
            };
            !by_pad
                && spoke_pads.iter().any(|pad| {
                    pad.layer == layer
                        && pad.net as usize != net
                        && pad
                            .shape
                            .aabb()
                            .inflated(pad.reach + reach)
                            .intersects(bounds)
                        && pad.shape.distance_to_segment(start, end) < pad.reach + reach
                })
        };
        // Whether a piece from `start` to `end` at `wide`, grown to `side`
        // along `normal`, takes fill from a poured pad's spokes: its
        // copper comes within their reach of the pad (the gap and the
        // bridge width, the clearance and 0.1 mm) and closer to the pad
        // than the net's routed track on the layer is anywhere
        // (`routed_gaps`, per pad). The router laid that track where its
        // guard left the spokes their fill, so a piece that grows away
        // from the pad, its near edge where the track's was, leaves the
        // fill between the pad and the track as it was.
        let routed_gaps: std::cell::RefCell<HashMap<usize, f64>> = Default::default();
        let routed_segments = &routes[net].segments;
        let nearer_pad = |wide: f64,
                          side: f64,
                          normal: core::Point,
                          layer: usize,
                          start: core::Point,
                          end: core::Point| {
            let wide = wide + 2.0 * MARGIN_MM;
            let by = side * (wide - class_width) / 2.0;
            let moved = |point: core::Point| [point[0] + by * normal[0], point[1] + by * normal[1]];
            let (placed_start, placed_end) = (moved(start), moved(end));
            let keep = clearance + SPOKE_MARGIN_MM;
            let bounds = core::geometry::Aabb {
                minimum: [
                    placed_start[0].min(placed_end[0]),
                    placed_start[1].min(placed_end[1]),
                ],
                maximum: [
                    placed_start[0].max(placed_end[0]),
                    placed_start[1].max(placed_end[1]),
                ],
            };
            spoke_pads.iter().enumerate().any(|(index, pad)| {
                if pad.layer != layer
                    || pad.net as usize == net
                    || !pad
                        .shape
                        .aabb()
                        .inflated(pad.reach + keep + wide / 2.0)
                        .intersects(bounds)
                {
                    return false;
                }
                let gap = pad.shape.distance_to_segment(placed_start, placed_end) - wide / 2.0;
                gap < pad.reach + keep
                    && gap
                        < *routed_gaps.borrow_mut().entry(index).or_insert_with(|| {
                            routed_segments
                                .iter()
                                .filter(|routed| routed.layer == layer)
                                .map(|routed| {
                                    pad.shape.distance_to_segment(routed.start, routed.end)
                                        - routed.width / 2.0
                                })
                                .fold(f64::INFINITY, f64::min)
                        }) - 1.0e-6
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
                // The first of the net's widths that the pads at the
                // piece's ends, the corridors and the spokes admit.
                let admits = |wide: f64| {
                    !pads.iter().any(|(pad, side)| {
                        *side < wide - 1.0e-9 && (pad.contains(start) || pad.contains(end))
                    }) && !in_corridor(wide, segment.layer, start, end)
                        && !at_spokes(wide, segment.layer, start, end)
                };
                let first = steps.iter().position(|&wide| admits(wide));
                // A net on a power path may grow to one side. The least
                // width then reaches as far there as a track of twice the
                // growth would: the pads, the corridors and the spokes
                // admit that or it is not tried.
                let one_sided =
                    supply.power_path() && first.is_some() && admits(2.0 * least - class_width);
                let piece_length = (length / count as f64).max(1.0e-12);
                let along = [
                    (end[0] - start[0]) / piece_length,
                    (end[1] - start[1]) / piece_length,
                ];
                let normal = [along[1], -along[0]];
                let mut steps = shifts(&steps[first.unwrap_or(steps.len())..], one_sided);
                if by_pad {
                    steps.retain(|&(wide, side)| {
                        !nearer_pad(wide, side, normal, segment.layer, start, end)
                    });
                }
                widened.length_mm += length / count as f64;
                widened.kept_mm += if steps.is_empty() {
                    length / count as f64
                } else {
                    0.0
                };
                any = true;
                let piece = Piece {
                    net,
                    index: segments.len(),
                    origin,
                    width: segment.width,
                    steps,
                    step: 0,
                    ends: [start, end],
                    normal,
                    passage: pour_passage(
                        board,
                        net,
                        segment.layer,
                        [(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0],
                    ),
                    least,
                    length: length / count as f64,
                };
                // Checked with its margin, set to the width after; where
                // its first step grows to one side, there.
                let [start, end] = piece.placed();
                segments.push(core::Segment {
                    layer: segment.layer,
                    start,
                    end,
                    width: piece.checked_width(),
                });
                pieces.push(piece);
            }
        }
        routes[net].segments = segments;
        widened.nets += any as usize;
    }
    if pieces.iter().any(Piece::wide) {
        let by_segment: HashMap<(usize, usize), usize> = pieces
            .iter()
            .enumerate()
            .map(|(piece, at)| ((at.net, at.index), piece))
            .collect();
        // A piece of a finding takes its next narrower width, past the
        // last its class's.
        let most = pieces.iter().map(|piece| piece.steps.len()).max();
        let rounds = ROUNDS * most.unwrap_or(1).max(1);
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
                    .filter(|piece| pieces[*piece].wide())
                    .collect();
                if !involved.is_empty() {
                    found.push(involved);
                }
            }
            if found.is_empty() {
                break;
            }
            let mut stepped: BTreeSet<usize> = BTreeSet::new();
            for involved in found {
                // Of two widened pieces of a finding the first steps down,
                // the other only if the finding stays; past `rounds`, both
                // go back to their class's width.
                if round < rounds && involved.iter().any(|piece| stepped.contains(piece)) {
                    continue;
                }
                let back = if round < rounds {
                    &involved[..1]
                } else {
                    &involved[..]
                };
                for &piece in back {
                    let at = &mut pieces[piece];
                    at.step = if round < rounds {
                        at.step + 1
                    } else {
                        at.steps.len()
                    };
                    at.apply(&mut routes[at.net].segments[at.index]);
                    stepped.insert(piece);
                }
            }
        }
    }
    for piece in pieces.iter().filter(|piece| piece.wide()) {
        routes[piece.net].segments[piece.index].width = piece.steps[piece.step].0;
    }
    // The pieces of one emitted segment that ended at one width and on
    // one line are one segment again; one that grew to one side is joined
    // to the centre line at its ends by a link at the class's width, which
    // lies within the piece's and its neighbour's copper.
    let mut nets: Vec<usize> = pieces.iter().map(|piece| piece.net).collect();
    nets.dedup();
    for net in nets {
        let of: HashMap<usize, &Piece> = pieces
            .iter()
            .filter(|piece| piece.net == net)
            .map(|piece| (piece.index, piece))
            .collect();
        // Each merged segment with its ends on the centre line.
        let mut merged: Vec<(core::Segment, [core::Point; 2], f64)> =
            Vec::with_capacity(routes[net].segments.len());
        let mut last: Option<usize> = None;
        for (index, segment) in routes[net].segments.iter().enumerate() {
            let piece = of.get(&index);
            let from = piece.map(|piece| piece.origin);
            let ends = piece.map_or([segment.start, segment.end], |piece| piece.ends);
            match merged.last_mut() {
                Some((previous, centre, _))
                    if from.is_some()
                        && from == last
                        && (previous.width - segment.width).abs() < 1.0e-9
                        && distance_squared(previous.end, segment.start) < 1.0e-18 =>
                {
                    previous.end = segment.end;
                    centre[1] = ends[1];
                }
                _ => merged.push((
                    segment.clone(),
                    ends,
                    piece.map_or(segment.width, |piece| piece.width),
                )),
            }
            last = from;
        }
        let mut segments: Vec<core::Segment> = Vec::with_capacity(merged.len());
        for (segment, centre, class_width) in merged {
            let link = |from: core::Point, to: core::Point| {
                (distance_squared(from, to) > 1.0e-18).then_some(core::Segment {
                    layer: segment.layer,
                    start: from,
                    end: to,
                    width: class_width,
                })
            };
            segments.extend(link(centre[0], segment.start));
            let after = link(segment.end, centre[1]);
            segments.push(segment);
            segments.extend(after);
        }
        routes[net].segments = segments;
    }
    widened.wide_mm = pieces
        .iter()
        .filter(|piece| piece.wide())
        .map(|piece| piece.length)
        .sum::<f64>();
    widened
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A +5V track of 16 mm at 0.2 mm between two pads of 1 mm, a signal
    /// track 0.45 mm beside it from x = 9 to 11, and what `more` adds.
    fn widened(more: &str) -> (Vec<core::Segment>, Widened) {
        widened_as(0.4, "name", more)
    }

    /// `widened` with +5V on a power path, as wide as `width` at most.
    fn widened_to(width: f64, more: &str) -> (Vec<core::Segment>, Widened) {
        widened_as(width, "name, inductor or fuse", more)
    }

    /// `widened` with +5V as wide as `width` at most, a supply by `why`.
    fn widened_as(width: f64, why: &str, more: &str) -> (Vec<core::Segment>, Widened) {
        let pcb = parse(&format!(
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
              (gr_rect (start 0 0) (end 20 10) (layer "Edge.Cuts"))
              (footprint "a" (at 2 5) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "+5V")))
              (footprint "b" (at 18 5) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "+5V")))
              (footprint "c" (at 9 5.45) (pad "1" smd rect (at 0 0) (size 0.2 0.2) (layers "F.Cu") (net "SIG")))
              (footprint "d" (at 11 5.45) (pad "1" smd rect (at 0 0) (size 0.2 0.2) (layers "F.Cu") (net "SIG")))
              (footprint "e" (at 2 1) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "GND")))
              (footprint "f" (at 18 1) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "GND")))
              {more})"#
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
                    width_mm: width,
                    least_mm: 0.4,
                    class_width_mm: 0.2,
                    why: why.into(),
                    pads: 2,
                    median_pad_mm: 1.0,
                }],
                ..Default::default()
            }),
            ..KiCadBoardRouterConfig::default()
        };
        // A pour in `more` connects its pads.
        let board = lower(&pcb, &config, more.contains("(zone")).unwrap().board;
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
        let report = widen_supplies(&board, &mut routes, &config, &BTreeSet::new());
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
    fn a_power_path_with_room_on_one_side_takes_its_least_width_there() {
        // Beside the signal track the wider track would come 0.15 mm
        // from it under a clearance of 0.2, so it grows to the other side
        // alone (its near edge where the track's at 0.2 mm was, 0.01 mm
        // of margin), joined to the centre line at both ends by a link at
        // the class's width.
        let (segments, report) = widened_to(0.4, "");
        let seen: Vec<(f64, f64, f64, f64)> = segments
            .iter()
            .map(|segment| {
                (
                    segment.start[0],
                    segment.end[0],
                    segment.width,
                    (segment.end[1] * 1000.0).round() / 1000.0,
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                (2.0, 8.0, 0.4, 5.0),
                (8.0, 8.0, 0.2, 4.89),
                (8.0, 12.0, 0.4, 4.89),
                (12.0, 12.0, 0.2, 5.0),
                (12.0, 18.0, 0.4, 5.0)
            ]
        );
        assert!((report.wide_mm - 16.0).abs() < 1.0e-9);
        // Copper on both sides: the class's width between them, on the
        // routed line.
        let (segments, report) = widened_to(
            0.4,
            r#"(footprint "i" (at 10 4.55) (pad "1" smd rect (at 0 0) (size 2 0.2) (layers "F.Cu") (net "SIG3")))"#,
        );
        let narrow: f64 = segments
            .iter()
            .filter(|segment| segment.width < 0.3)
            .map(|segment| (segment.end[0] - segment.start[0]).abs())
            .sum();
        assert!((narrow - 4.0).abs() < 1.0e-9, "{segments:?}");
        assert!((report.wide_mm - 12.0).abs() < 1.0e-9);
        assert!(segments.iter().all(|segment| segment.start[1] == 5.0));
    }

    #[test]
    fn a_power_path_takes_the_widest_step_that_has_room() {
        // Pads of 1 mm, a signal track 0.45 mm beside the centre line from
        // x = 9 to 11: 0.8 mm in the open, 0.4 mm where 0.8 mm would come
        // under the clearance but 0.4 mm does not (one piece each side),
        // the class's 0.2 mm beside the track.
        let (segments, report) = widened_to(0.8, "");
        let seen: Vec<(f64, f64, f64)> = segments
            .iter()
            .map(|segment| (segment.start[0], segment.end[0], segment.width))
            .collect();
        // Beside the track the least width, grown to the other side.
        assert_eq!(
            seen,
            vec![
                (2.0, 8.0, 0.8),
                (8.0, 8.0, 0.2),
                (8.0, 12.0, 0.4),
                (12.0, 12.0, 0.2),
                (12.0, 18.0, 0.8)
            ]
        );
        assert!((report.wide_mm - 16.0).abs() < 1.0e-9);
        // A pad of 0.6 mm at the far end: the last piece takes 0.4 mm.
        let (segments, _) = widened_to(
            0.8,
            r#"(footprint "h" (at 18 5) (pad "2" smd rect (at 0 0) (size 0.6 0.6) (layers "B.Cu") (net "SIG2")))"#,
        );
        assert_eq!(segments.last().map(|segment| segment.width), Some(0.8));
    }

    #[test]
    fn over_another_nets_pour_a_wider_step_leaves_the_pour_its_passage() {
        // A ground pour on the layer that connects its pads, and a ground
        // pad 3 mm above the track at x = 6 (beyond its spokes' reach). At
        // 0.8 mm the track must leave the pour 0.85 mm to pass on each side
        // (two clearances of 0.2 mm and its width of 0.25 mm, less the
        // track's clearance of 0.2 mm ... as the zone gives them); the
        // signal track at 0.45 mm from the centre line takes that room
        // from x = 8 to 12 and more, where the least width stays.
        let (segments, _) = widened_to(
            0.8,
            r#"(footprint "g" (at 6 1.5) (pad "1" smd rect (at 0 0) (size 0.6 0.6) (layers "F.Cu") (net "GND")))
               (zone (net "GND") (layer "F.Cu") (polygon (pts (xy 0 0) (xy 20 0) (xy 20 10) (xy 0 10))))"#,
        );
        let widths: Vec<f64> = segments.iter().map(|segment| segment.width).collect();
        assert!(widths.contains(&0.8), "{widths:?}");
        assert!(widths.contains(&0.4), "{widths:?}");
        let (plain, _) = widened_to(0.8, "");
        let wide = |segments: &[core::Segment]| -> f64 {
            segments
                .iter()
                .filter(|segment| segment.width > 0.79)
                .map(|segment| (segment.end[0] - segment.start[0]).abs())
                .sum()
        };
        // Less of it at the full width than without the pour.
        assert!(wide(&segments) < wide(&plain), "{segments:?}");
    }

    #[test]
    fn a_supply_keeps_its_class_width_at_the_spokes_of_another_nets_poured_pad() {
        // A ground pour on the layer and a ground pad 0.7 mm beside the
        // track at x = 6: within the spokes' reach of it (1 mm of gap and
        // bridge, the half width, the clearance, 0.1 mm) the track stays
        // at 0.2 mm, from x = 4 on.
        let (segments, _) = widened(
            r#"(footprint "g" (at 6 4) (pad "1" smd rect (at 0 0) (size 0.6 0.6) (layers "F.Cu") (net "GND")))
               (zone (net "GND") (layer "F.Cu") (polygon (pts (xy 0 0) (xy 20 0) (xy 20 10) (xy 0 10))))"#,
        );
        let seen: Vec<(f64, f64, f64)> = segments
            .iter()
            .map(|segment| (segment.start[0], segment.end[0], segment.width))
            .collect();
        assert_eq!(
            seen,
            vec![(2.0, 4.0, 0.4), (4.0, 12.0, 0.2), (12.0, 18.0, 0.4)]
        );
    }

    #[test]
    fn a_power_path_beside_a_poured_pad_grows_no_closer_to_it() {
        // The same pour and pad, 0.6 mm from the track's edge. A net on a
        // power path grows away from the pad where a centred piece would
        // come closer to it (from x = 5 to 7: its near edge stays, the
        // line moves to y = 5.11), and to both sides where it stays as
        // far from the pad as the routed track is beside it.
        let pour = r#"(zone (net "GND") (layer "F.Cu") (polygon (pts (xy 0 0) (xy 20 0) (xy 20 10) (xy 0 10))))"#;
        let pad = |y: f64| {
            format!(
                r#"(footprint "g{y}" (at 6 {y}) (pad "1" smd rect (at 0 0) (size 0.6 0.6) (layers "F.Cu") (net "GND")))"#
            )
        };
        let narrow = |segments: &[core::Segment]| -> Vec<(f64, f64)> {
            segments
                .iter()
                .filter(|segment| segment.width < 0.3 && segment.start[0] != segment.end[0])
                .map(|segment| (segment.start[0], segment.end[0]))
                .collect()
        };
        let (segments, _) = widened_to(0.4, &format!("{}{pour}", pad(4.0)));
        assert_eq!(narrow(&segments), vec![], "{segments:?}");
        assert!(
            segments.iter().any(|segment| segment.width > 0.3
                && (segment.start, segment.end) == ([5.0, 5.11], [7.0, 5.11])),
            "{segments:?}"
        );
        // A second pad as far on the other side: between the two the
        // track keeps the class's width.
        let (segments, _) = widened_to(0.4, &format!("{}{}{pour}", pad(4.0), pad(6.0)));
        assert_eq!(narrow(&segments), vec![(5.0, 7.0)], "{segments:?}");
    }
}
