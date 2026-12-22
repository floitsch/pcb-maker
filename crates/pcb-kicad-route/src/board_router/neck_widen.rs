// Copyright (C) 2026 Florian Loitsch.

//! Necks as wide and as short as their place asks (docs/router.md,
//! "Necks"). The search routes a net at the board's neck width everywhere
//! within `neck_reach` of a pad that is narrower than its track and its
//! clearance together, whether or not the class's track would fit there:
//! the zone keeps the search to two widths. On the emitted copper every
//! track under its class's width is widened again, piece by piece, to the
//! widest the clearances leave it there, at most the class's. Nothing is
//! routed, so the width costs no connection.

use super::*;
use pcb_router as core;
use std::collections::HashMap;

/// The length a neck is widened in: how close behind a tight place the
/// class's width may begin again.
const PIECE_MM: f64 = 0.25;
/// What a widened piece keeps beyond every clearance on each side: KiCad
/// counts copper that touches a rule area's edge as inside it.
const MARGIN_MM: f64 = 0.002;
/// Widths under the class's are written in steps of this.
const GRID_MM: f64 = 0.01;
/// Pieces of one track whose widths lie this close together are written at
/// the narrowest of them, so that a neck along a slanted neighbour is not
/// written as a staircase.
const STEP_MM: f64 = 0.05;
/// How far beyond its clearance a widened piece stays from the thermal
/// spokes of another net's pad in its pour (`guards.rs`, `supply_widen.rs`).
const SPOKE_MARGIN_MM: f64 = 0.1;
/// The way along a net's copper within which what lies between two of its
/// places is a pocket: too small to hold a pad of the pour beside it.
const POCKET_MM: f64 = 3.0;
/// Rounds of the check before every piece of a finding goes back to the
/// width it was routed at.
const ROUNDS: usize = 12;

/// What `widen_necks` did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WidenedNecks {
    /// The track routed under its class's width, and of it what is at the
    /// class's width now and what is wider than it was but under it.
    pub length_mm: f64,
    pub full_mm: f64,
    pub part_mm: f64,
    pub checks: usize,
}

impl WidenedNecks {
    /// The run's log line (none where the board has no neck).
    pub fn log(&self, seconds: f64) {
        if self.length_mm > 0.0 {
            eprintln!(
                "necks: of {:.1} mm of track under its class's width {:.1} mm set to it and {:.1} mm widened as far as the clearances leave, {} checks, {seconds:.2}s",
                self.length_mm, self.full_mm, self.part_mm, self.checks,
            );
        }
    }
}

/// A piece of a neck: the segment it is, the emitted one it came from, the
/// width it was routed at and the one it has.
struct Piece {
    net: usize,
    index: usize,
    origin: usize,
    routed: f64,
    full: f64,
    width: f64,
    length: f64,
}

impl Piece {
    fn wider(&self) -> bool {
        self.width > self.routed + 1.0e-9
    }

    /// The width it is checked at.
    fn checked_width(&self) -> f64 {
        if self.wider() {
            self.width + 2.0 * MARGIN_MM
        } else {
            self.routed
        }
    }

    /// Narrows it to `width`, never under what it was routed at.
    fn narrow(&mut self, width: f64) {
        self.width = self.width.min(width).max(self.routed);
        if self.width < self.routed + GRID_MM / 2.0 {
            self.width = self.routed;
        }
    }
}

/// The width `net` routes at on `layer`: its class's, within the layer's
/// bounds where the custom rules give it widths per layer.
pub(super) fn class_width_on(
    board: &core::Board,
    config: &KiCadBoardRouterConfig,
    net: usize,
    layer: usize,
) -> f64 {
    let net = &board.nets[net];
    let width = board.classes[net.class].trace_width;
    config
        .net_rules
        .as_deref()
        .and_then(|rules| rules.layer_widths.get(&net.name))
        .and_then(|layers| layers.get(layer))
        .map_or(width, |bounds| bounds.width(width))
}

/// Widens the tracks of `routes` that are narrower than their net's class
/// to the widest that keeps every clearance of the final model check
/// (`check_copper`), at most the class's width, in pieces of `PIECE_MM`.
/// The pour model counted the pours with the narrow track, so a piece also
/// leaves a pour what it had: the thermal spokes of a pad of another net
/// (it comes no closer to the pad than the net's routed track is, or stays
/// out of the spokes' reach) and a passage between the track and the
/// copper beside it that the pour's fill flows through. The nets of `keep`
/// (tuned lengths, coupled pairs) stay as routed.
pub fn widen_necks(
    board: &core::Board,
    routes: &mut [core::NetRoute],
    config: &KiCadBoardRouterConfig,
    keep: &BTreeSet<&str>,
) -> WidenedNecks {
    let mut widened = WidenedNecks::default();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut split: Vec<(usize, Vec<core::Segment>)> = Vec::new();
    for (net, route) in routes.iter().enumerate() {
        if net >= board.nets.len() || keep.contains(board.nets[net].name.as_str()) {
            continue;
        }
        let mut segments = Vec::with_capacity(route.segments.len());
        let before = pieces.len();
        for (origin, segment) in route.segments.iter().enumerate() {
            let full = class_width_on(board, config, net, segment.layer);
            if segment.width > full - 1.0e-6 {
                segments.push(segment.clone());
                continue;
            }
            let length = distance_squared(segment.start, segment.end).sqrt();
            let count = (length / PIECE_MM).ceil().max(1.0) as usize;
            let at = |step: usize| -> core::Point {
                if step == count {
                    return segment.end;
                }
                let share = step as f64 / count as f64;
                [
                    segment.start[0] + (segment.end[0] - segment.start[0]) * share,
                    segment.start[1] + (segment.end[1] - segment.start[1]) * share,
                ]
            };
            let joined = Joined::to(board, route, net, segment);
            for step in 0..count {
                let (start, end) = (at(step), at(step + 1));
                let mut piece = Piece {
                    net,
                    index: segments.len(),
                    origin,
                    routed: segment.width,
                    full,
                    width: full,
                    length: length / count as f64,
                };
                let limit = pour_limit(board, routes, net, segment, &joined, [start, end], full);
                piece.narrow(limit);
                segments.push(core::Segment {
                    layer: segment.layer,
                    start,
                    end,
                    width: piece.checked_width(),
                });
                pieces.push(piece);
            }
        }
        if pieces.len() > before {
            split.push((net, segments));
        }
    }
    if pieces.is_empty() {
        return widened;
    }
    for (net, segments) in split {
        routes[net].segments = segments;
    }
    let by_segment: HashMap<(usize, usize), usize> = pieces
        .iter()
        .enumerate()
        .map(|(piece, at)| ((at.net, at.index), piece))
        .collect();
    // Every finding says by how much its copper is too close: the piece of
    // it gives that up, two pieces half each. A piece back at its routed
    // width gives nothing, so the other one gives the rest in the next
    // round.
    for round in 0.. {
        if !pieces.iter().any(Piece::wider) {
            break;
        }
        widened.checks += 1;
        let mut limits: HashMap<usize, f64> = HashMap::new();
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
                .filter(|piece| pieces[*piece].wider())
                .collect();
            let short = 2.0 * (violation.required - violation.actual) / involved.len() as f64;
            for piece in involved {
                let to = if round < ROUNDS {
                    pieces[piece].width - short
                } else {
                    0.0
                };
                let limit = limits.entry(piece).or_insert(f64::INFINITY);
                *limit = limit.min(to);
            }
        }
        if limits.is_empty() {
            break;
        }
        for (piece, limit) in limits {
            let at = &mut pieces[piece];
            at.narrow(limit);
            routes[at.net].segments[at.index].width = at.checked_width();
        }
    }
    write_widths(&mut pieces);
    let of: HashMap<(usize, usize), &Piece> = pieces
        .iter()
        .map(|piece| ((piece.net, piece.index), piece))
        .collect();
    let mut nets: Vec<usize> = pieces.iter().map(|piece| piece.net).collect();
    nets.dedup();
    for net in nets {
        let mut merged: Vec<core::Segment> = Vec::with_capacity(routes[net].segments.len());
        let mut last: Option<usize> = None;
        for (index, segment) in routes[net].segments.iter().enumerate() {
            let piece = of.get(&(net, index));
            let origin = piece.map(|piece| piece.origin);
            let width = piece.map_or(segment.width, |piece| piece.width);
            match merged.last_mut() {
                Some(previous)
                    if origin.is_some()
                        && origin == last
                        && (previous.width - width).abs() < 1.0e-9 =>
                {
                    previous.end = segment.end;
                }
                _ => merged.push(core::Segment {
                    width,
                    ..segment.clone()
                }),
            }
            last = origin;
        }
        routes[net].segments = merged;
    }
    for piece in &pieces {
        widened.length_mm += piece.length;
        if piece.width > piece.full - 1.0e-9 {
            widened.full_mm += piece.length;
        } else if piece.wider() {
            widened.part_mm += piece.length;
        }
    }
    widened
}

/// The widths as written: under the class's down to `GRID_MM`, and pieces
/// side by side of one track within `STEP_MM` of each other at their
/// narrowest. A width only falls, so no clearance is lost.
fn write_widths(pieces: &mut [Piece]) {
    for piece in pieces.iter_mut() {
        if piece.width < piece.full - 1.0e-9 {
            let written = (piece.width / GRID_MM + 1.0e-6).floor() * GRID_MM;
            // (Clean decimals in the file: 0.3, not 0.30000000000000004.)
            piece.narrow((written * 1.0e4).round() / 1.0e4);
        }
    }
    let mut start = 0;
    while start < pieces.len() {
        let (mut least, mut most) = (pieces[start].width, pieces[start].width);
        let mut end = start + 1;
        while end < pieces.len() {
            let (last, next) = (&pieces[end - 1], &pieces[end]);
            let (low, high) = (least.min(next.width), most.max(next.width));
            let full = |piece: &Piece| piece.width > piece.full - 1.0e-9;
            if (next.net, next.origin) != (last.net, last.origin)
                || full(next) != full(last)
                || high - low > STEP_MM + 1.0e-9
            {
                break;
            }
            (least, most) = (low, high);
            end += 1;
        }
        for piece in &mut pieces[start..end] {
            piece.width = least;
        }
        start = end;
    }
}

/// The copper of a net that a segment of it is joined to on its layer
/// within `POCKET_MM` of its ends. No fill flows through between the two:
/// what lies there is a pocket that their joint closes.
struct Joined {
    /// Into the net's segments, the segment itself among them.
    segments: BTreeSet<usize>,
    /// The net's pads, into the board's obstacles.
    obstacles: BTreeSet<usize>,
    /// The ends reached.
    points: Vec<core::Point>,
}

impl Joined {
    fn to(
        board: &core::Board,
        route: &core::NetRoute,
        net: usize,
        segment: &core::Segment,
    ) -> Self {
        let mut joined = Self {
            segments: BTreeSet::new(),
            obstacles: BTreeSet::new(),
            points: Vec::new(),
        };
        // The ends to go on from, with the way there: the nearest first.
        let mut open: Vec<(f64, core::Point)> = vec![(0.0, segment.start), (0.0, segment.end)];
        while let Some(next) = open
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.0.total_cmp(&b.1.0))
            .map(|(index, _)| index)
        {
            let (way, point) = open.swap_remove(next);
            let known = |at: &core::Point| distance_squared(*at, point) < 1.0e-12;
            if way > POCKET_MM || joined.points.iter().any(known) {
                continue;
            }
            joined.points.push(point);
            for terminal in &board.nets[net].terminals {
                if terminal.layers & (1 << segment.layer) != 0
                    && board.obstacles[terminal.pad].shape.contains(point)
                {
                    joined.obstacles.insert(terminal.pad);
                }
            }
            for (index, track) in route.segments.iter().enumerate() {
                if track.layer != segment.layer || !(known(&track.start) || known(&track.end)) {
                    continue;
                }
                joined.segments.insert(index);
                let along = way + distance_squared(track.start, track.end).sqrt();
                let other = if known(&track.start) {
                    track.end
                } else {
                    track.start
                };
                open.push((along, other));
            }
        }
        joined
    }
}

/// How far two pads lie apart, by their boxes (0 where they overlap):
/// never more than the copper does.
fn gap_between(a: &core::Shape, b: &core::Shape) -> f64 {
    let (a, b) = (a.aabb(), b.aabb());
    let axis = |axis: usize| {
        (a.minimum[axis] - b.maximum[axis])
            .max(b.minimum[axis] - a.maximum[axis])
            .max(0.0)
    };
    axis(0).hypot(axis(1))
}

/// The widest a piece of `net` from `start` to `end`, routed as part of
/// `segment`, may be for the pours of other nets, at most `full`
/// (`widen_necks`).
fn pour_limit(
    board: &core::Board,
    routes: &[core::NetRoute],
    net: usize,
    segment: &core::Segment,
    joined: &Joined,
    [start, end]: [core::Point; 2],
    full: f64,
) -> f64 {
    let layer = segment.layer;
    let clearance = board.classes[board.nets[net].class].clearance;
    let bounds = core::geometry::Aabb {
        minimum: [start[0].min(end[0]), start[1].min(end[1])],
        maximum: [start[0].max(end[0]), start[1].max(end[1])],
    };
    let mut limit = full;
    // Lowers the limit so that `distance` from the centre line leaves
    // `gap` beside the track.
    let leave = |limit: &mut f64, distance: f64, gap: f64| {
        *limit = limit.min(2.0 * (distance - gap));
    };
    for plane in &board.planes {
        if plane.layer != layer || plane.net as usize == net {
            continue;
        }
        if plane.thermal_reach > 0.0 {
            let reach = plane.thermal_reach + clearance + SPOKE_MARGIN_MM;
            for terminal in &board.nets[plane.net as usize].terminals {
                let pad = &board.obstacles[terminal.pad].shape;
                if terminal.layers & (1 << layer) == 0
                    || !pad.aabb().inflated(reach + full / 2.0).intersects(bounds)
                    || !core::geometry::point_in_polygon(terminal.anchor, &plane.polygon)
                {
                    continue;
                }
                let distance = pad.distance_to_segment(start, end);
                if distance - full / 2.0 >= reach {
                    continue;
                }
                // The net's copper nearest the pad: its tracks, and its
                // pads, which take the fill beside them whatever the track.
                let routed = routes[net]
                    .segments
                    .iter()
                    .filter(|routed| routed.layer == layer)
                    .map(|routed| {
                        pad.distance_to_segment(routed.start, routed.end) - routed.width / 2.0
                    })
                    .chain(
                        board.nets[net]
                            .terminals
                            .iter()
                            .filter(|own| own.layers & (1 << layer) != 0)
                            .map(|own| gap_between(&board.obstacles[own.pad].shape, pad)),
                    )
                    .fold(f64::INFINITY, f64::min);
                leave(&mut limit, distance, reach.min(routed));
            }
        }
        let middle = [(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0];
        if !plane.connect || !core::geometry::point_in_polygon(middle, &plane.polygon) {
            continue;
        }
        // A point just off the piece's middle to each side.
        let along = distance_squared(segment.start, segment.end)
            .sqrt()
            .max(1.0e-9);
        let off = [
            (segment.end[1] - segment.start[1]) / along * 1.0e-3,
            (segment.start[0] - segment.end[0]) / along * 1.0e-3,
        ];
        let sides = [
            [middle[0] + off[0], middle[1] + off[1]],
            [middle[0] - off[0], middle[1] - off[1]],
        ];
        let pour = &board.classes[plane.class];
        let passage = 2.0 * pour.clearance + pour.trace_width;
        let near = bounds.inflated(passage + full / 2.0);
        // The copper nearest to the piece on each side of it: a passage the
        // fill had between the two stays open. Where that copper is too
        // close for one, what lies behind it bounds none either.
        let mut nearest = [f64::INFINITY; 2];
        let mut beside = |distance: f64, to: &dyn Fn(core::Point) -> f64| {
            let side = usize::from(to(sides[0]) > to(sides[1]));
            nearest[side] = nearest[side].min(distance);
        };
        for (index, obstacle) in board.obstacles.iter().enumerate() {
            if obstacle.layers & (1 << layer) != 0
                && obstacle.net != Some(plane.net)
                && obstacle.shape.aabb().intersects(near)
                && !joined.obstacles.contains(&index)
                && board.fill_passes.binary_search(&index).is_err()
            {
                beside(obstacle.shape.distance_to_segment(start, end), &|point| {
                    obstacle.shape.distance_to_point(point)
                });
            }
        }
        for (other, route) in routes.iter().enumerate() {
            if other == plane.net as usize {
                continue;
            }
            for (index, track) in route.segments.iter().enumerate() {
                if track.layer != layer || other == net && joined.segments.contains(&index) {
                    continue;
                }
                let box_of = core::geometry::Aabb {
                    minimum: [
                        track.start[0].min(track.end[0]),
                        track.start[1].min(track.end[1]),
                    ],
                    maximum: [
                        track.start[0].max(track.end[0]),
                        track.start[1].max(track.end[1]),
                    ],
                };
                if box_of.inflated(track.width / 2.0).intersects(near) {
                    let distance = core::geometry::segment_segment_distance(
                        start,
                        end,
                        track.start,
                        track.end,
                    );
                    beside(distance - track.width / 2.0, &|point| {
                        core::geometry::point_segment_distance(point, track.start, track.end)
                    });
                }
            }
            for via in &route.vias {
                let own = other == net
                    && joined
                        .points
                        .iter()
                        .any(|point| distance_squared(*point, via.at) < 1.0e-12);
                if via.mask(board.layer_count) & (1 << layer) != 0 && !own {
                    let distance = core::geometry::point_segment_distance(via.at, start, end);
                    beside(distance - via.diameter / 2.0, &|point| {
                        core::geometry::distance(point, via.at)
                    });
                }
            }
        }
        for (a, b) in core::geometry::polygon_edges(&board.outline) {
            beside(
                core::geometry::segment_segment_distance(start, end, a, b),
                &|point| core::geometry::point_segment_distance(point, a, b),
            );
        }
        for distance in nearest {
            if distance - segment.width / 2.0 >= passage && distance.is_finite() {
                leave(&mut limit, distance, passage);
            }
        }
    }
    limit
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `track` of a 0.5 mm class routed at 0.127 mm on a 20 x 10 mm board
    /// with a pad of the net at each end, and what `more` adds.
    fn necks(from: core::Point, to: core::Point, more: &str) -> (Vec<core::Segment>, WidenedNecks) {
        let pcb = parse(&format!(
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
              (gr_rect (start 0 0) (end 20 10) (layer "Edge.Cuts"))
              (footprint "a" (at {} {}) (pad "1" smd rect (at 0 0) (size 0.4 0.4) (layers "F.Cu") (net "VCC")))
              (footprint "b" (at {} {}) (pad "1" smd rect (at 0 0) (size 0.4 0.4) (layers "F.Cu") (net "VCC")))
              {more})"#,
            from[0], from[1], to[0], to[1]
        ))
        .unwrap();
        let config = KiCadBoardRouterConfig {
            default_rules: Some(KiCadConnectionRoutingRules {
                trace_width_mm: 0.5,
                clearance_mm: 0.2,
                via_size_mm: 0.6,
                via_drill_mm: 0.3,
            }),
            neck_width_mm: Some(0.127),
            ..KiCadBoardRouterConfig::default()
        };
        let board = lower(&pcb, &config, more.contains("(zone")).unwrap().board;
        let mut routes = vec![core::NetRoute::default(); board.nets.len()];
        let net = board.nets.iter().position(|net| net.name == "VCC").unwrap();
        routes[net].segments.push(core::Segment {
            layer: 0,
            start: from,
            end: to,
            width: 0.127,
        });
        let widened = widen_necks(&board, &mut routes, &config, &BTreeSet::new());
        assert!(check_copper(&board, &routes, &config).is_empty());
        (std::mem::take(&mut routes[net].segments), widened)
    }

    #[test]
    fn a_neck_with_room_takes_its_class_width() {
        // Two pads of 0.4 mm, nothing beside them: the pads' own width
        // asks for no neck.
        let (segments, widened) = necks([5.0, 5.0], [6.5, 5.0], "");
        assert_eq!(segments.len(), 1, "{segments:?}");
        assert_eq!(segments[0].width, 0.5);
        assert_eq!(
            (segments[0].start, segments[0].end),
            ([5.0, 5.0], [6.5, 5.0])
        );
        assert!((widened.full_mm - 1.5).abs() < 1.0e-9, "{widened:?}");
    }

    #[test]
    fn a_neck_is_as_wide_as_the_gap_and_ends_behind_it() {
        // Two pads of another net leave 0.7 mm at x = 10: 0.3 mm of track.
        let gate = r#"(footprint "c" (at 10 5) (pad "1" smd rect (at 0 -0.6) (size 0.5 0.5) (layers "F.Cu") (net "SIG"))
            (pad "2" smd rect (at 0 0.6) (size 0.5 0.5) (layers "F.Cu") (net "SIG")))"#;
        let (segments, widened) = necks([5.0, 5.0], [15.0, 5.0], gate);
        let narrow: Vec<&core::Segment> = segments
            .iter()
            .filter(|segment| segment.width < 0.5)
            .collect();
        let least = narrow
            .iter()
            .map(|segment| segment.width)
            .fold(9.0, f64::min);
        assert!((0.28..=0.3).contains(&least), "{narrow:?}");
        // The pads are 0.5 mm long; the class's width begins again within
        // its round end, the clearance and a piece of them.
        let (first, last) = (narrow[0], narrow[narrow.len() - 1]);
        assert!(last.end[0] - first.start[0] <= 1.5 + 1.0e-9, "{narrow:?}");
        assert!(widened.full_mm > 8.4, "{widened:?}");
        // The copper is one line from pad to pad.
        assert!(segments.windows(2).all(|pair| pair[0].end == pair[1].start));
    }

    #[test]
    fn a_gap_of_the_neck_width_keeps_it() {
        let gate = r#"(footprint "c" (at 10 5) (pad "1" smd rect (at 0 -0.514) (size 0.5 0.5) (layers "F.Cu") (net "SIG"))
            (pad "2" smd rect (at 0 0.514) (size 0.5 0.5) (layers "F.Cu") (net "SIG")))"#;
        let (segments, _) = necks([5.0, 5.0], [15.0, 5.0], gate);
        let least = segments
            .iter()
            .map(|segment| segment.width)
            .fold(9.0, f64::min);
        assert_eq!(least, 0.127, "{segments:?}");
        assert_eq!(segments[0].width, 0.5);
    }

    #[test]
    fn a_wider_neck_leaves_a_pour_its_passage_and_a_pad_its_spokes() {
        // GND's pour covers the board. A signal pad 1 mm from the neck's
        // line leaves the fill 0.69 mm there, enough to pass (0.2 to each
        // and 0.2 of fill): the neck takes only what is left over it.
        let pour = r#"(zone (net "GND") (layer "F.Cu") (connect_pads (clearance 0.2)) (min_thickness 0.2)
              (fill yes (thermal_gap 0.2) (thermal_bridge_width 0.2))
              (polygon (pts (xy 0 0) (xy 20 0) (xy 20 10) (xy 0 10))))
            (footprint "g" (at 2 2) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "GND")))
            (footprint "h" (at 18 2) (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "GND")))"#;
        let at_x = |segments: &[core::Segment], x: f64| {
            segments
                .iter()
                .find(|segment| segment.start[0] <= x && x <= segment.end[0])
                .unwrap()
                .width
        };
        let signal = r#"(footprint "c" (at 10 6) (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net "SIG")))"#;
        let (segments, _) = necks([5.0, 5.0], [15.0, 5.0], &format!("{pour}{signal}"));
        let beside = at_x(&segments, 10.0);
        assert!((0.25..=0.31).contains(&beside), "{segments:?}");
        assert_eq!(at_x(&segments, 7.0), 0.5);
        // A pad of another signal in between closes the passage already:
        // what lies behind it holds nothing open.
        let between = r#"(footprint "e" (at 10 5.55) (pad "1" smd rect (at 0 0) (size 0.8 0.1) (layers "F.Cu") (net "SIG2")))"#;
        let (segments, _) = necks([5.0, 5.0], [15.0, 5.0], &format!("{pour}{signal}{between}"));
        assert_eq!(at_x(&segments, 10.0), 0.5, "{segments:?}");
        // Without the pour it is a neck for no reason.
        let (segments, _) = necks([5.0, 5.0], [15.0, 5.0], signal);
        assert_eq!(at_x(&segments, 10.0), 0.5);
        // A GND pad at that place joins the pour by spokes: the neck comes
        // no closer to it.
        let ground = r#"(footprint "c" (at 10 6) (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net "GND")))"#;
        let (segments, _) = necks([5.0, 5.0], [15.0, 5.0], &format!("{pour}{ground}"));
        assert_eq!(at_x(&segments, 10.0), 0.127, "{segments:?}");
        assert_eq!(at_x(&segments, 7.0), 0.5);
        // The same pad beside the net's own: on its pad the neck is as wide
        // as the pad, whose copper keeps the fill off already.
        let ground = r#"(footprint "c" (at 5 5.85) (pad "1" smd rect (at 0 0) (size 0.4 0.4) (layers "F.Cu") (net "GND")))"#;
        let (segments, _) = necks([5.0, 5.0], [15.0, 5.0], &format!("{pour}{ground}"));
        assert!((segments[0].width - 0.4).abs() < 0.011, "{segments:?}");
    }
}
