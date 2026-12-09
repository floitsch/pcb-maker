// Copyright (C) 2026 Toit contributors.

//! Courtyards: their shapes and slabs, and pads standing in pin rows.

use super::*;

/// Whether a footprint's pads (own-frame centres) stand in rows of pins:
/// a row or column of three or more whose neighbours are at most 2.6 mm
/// apart counts, and either such rows hold three quarters of at least
/// four pads (a QFP's sides, a header's rows, a card slot), or one of
/// them has four pins or more and the footprint draws a part that is not
/// smaller than its pads' box (`drawn`, `contact_row_body`: a card
/// socket's or a shielded connector's contacts, whose shell's lugs and
/// pegs stand around them). Pads at one position
/// count once. A key switch's or a hot-swap socket's few pads, spread
/// over its box, do not.
pub(super) fn pads_in_pin_rows(centers: &[[f64; 2]], drawn: bool) -> bool {
    const PITCH: f64 = 2.6;
    const TOLERANCE: f64 = 0.05;
    // The census of docs/experiments/courtless-body.md: none of the
    // benchmark's 348 key switches with a part between their pads has
    // four pads in a row, and of 713 footprints with such a row 18 hold
    // a part of the designer's inside their pads' box on their side.
    // The one such footprint that draws nothing is a castellated joint
    // between boards (PolyKybd's AtomConnectCS: pads, no part): a
    // mouse bite's hole lies in its pads' box's corner.
    const CONTACT_ROW: usize = 4;
    let mut pads: Vec<[f64; 2]> = Vec::new();
    for center in centers {
        if !pads
            .iter()
            .any(|pad| (pad[0] - center[0]).abs() < 1.0e-3 && (pad[1] - center[1]).abs() < 1.0e-3)
        {
            pads.push(*center);
        }
    }
    let mut member = vec![false; pads.len()];
    let mut longest = 0;
    for axis in 0..2 {
        // Lines of pads sharing the other coordinate (within the tolerance
        // of the line's first pad).
        let mut lines: Vec<(f64, Vec<usize>)> = Vec::new();
        for (index, pad) in pads.iter().enumerate() {
            let across = pad[1 - axis];
            match lines
                .iter_mut()
                .find(|(at, _)| (at - across).abs() <= TOLERANCE)
            {
                Some((_, line)) => line.push(index),
                None => lines.push((across, vec![index])),
            }
        }
        for (_, mut line) in lines {
            line.sort_by(|a, b| pads[*a][axis].total_cmp(&pads[*b][axis]));
            let mut start = 0;
            for end in 1..=line.len() {
                let broken = end == line.len() || {
                    let gap = pads[line[end]][axis] - pads[line[end - 1]][axis];
                    gap <= 1.0e-6 || gap > PITCH
                };
                if broken {
                    if end - start >= 3 {
                        longest = longest.max(end - start);
                        for index in &line[start..end] {
                            member[*index] = true;
                        }
                    }
                    start = end;
                }
            }
        }
    }
    (drawn && longest >= CONTACT_ROW)
        || (pads.len() >= 4
            && member.iter().filter(|member| **member).count() as f64 >= 0.75 * pads.len() as f64)
}

/// Whether a footprint draws a part: a line, circle or polygon on a
/// fabrication, silkscreen, drawing or user layer. One of pads and texts
/// alone (a joint between boards, a test pattern) has no part on it.
pub(super) fn draws_part(footprint: &Expr) -> bool {
    footprint.children().iter().any(|child| {
        matches!(
            child.head(),
            Some("fp_line" | "fp_rect" | "fp_arc" | "fp_circle" | "fp_poly")
        ) && form_atom(child, "layer", 1).is_some_and(|layer| {
            layer.ends_with(".Fab")
                || layer.ends_with(".SilkS")
                || layer.ends_with(".User")
                || layer.starts_with("User.")
        })
    })
}

/// The length a graphic draws (a circle's or a rectangle's whole line).
pub(super) fn drawn_length(child: &Expr) -> f64 {
    let along = |points: &[[f64; 2]], close: bool| {
        let mut length: f64 = points
            .windows(2)
            .map(|pair| distance_squared(pair[0], pair[1]).sqrt())
            .sum();
        if close && points.len() > 2 {
            length += distance_squared(points[points.len() - 1], points[0]).sqrt();
        }
        length
    };
    match child.head() {
        Some("fp_rect") => match (form_xy(child, "start"), form_xy(child, "end")) {
            (Ok(start), Ok(end)) => 2.0 * ((end[0] - start[0]).abs() + (end[1] - start[1]).abs()),
            _ => 0.0,
        },
        Some("fp_circle") => match (form_xy(child, "center"), form_xy(child, "end")) {
            (Ok(center), Ok(end)) => {
                2.0 * std::f64::consts::PI * distance_squared(center, end).sqrt()
            }
            _ => 0.0,
        },
        Some("fp_line" | "fp_arc") => {
            along(&outline::outline_points(child).unwrap_or_default(), false)
        }
        Some("fp_poly") => along(&outline::pts_points(child).unwrap_or_default(), true),
        _ => 0.0,
    }
}

/// Whether a fabrication outline says the part is smaller than its
/// pads' box: an outline on F.Fab or B.Fab that goes around (its lines
/// three quarters of its box's perimeter long) and covers less than
/// half of that box. PolyKybd's jog switch is 8 mm square by its
/// outline; its pads, with a header's row and a slot in the board, span
/// 22 x 16 mm, and its designer put a header and a diode there.
pub(super) fn outline_smaller_than_pads(footprint: &Expr) -> bool {
    let Ok((center, size, _)) = local_body(footprint) else {
        return false;
    };
    let pads = [
        center[0] - size[0] / 2.0,
        center[1] - size[1] / 2.0,
        center[0] + size[0] / 2.0,
        center[1] + size[1] / 2.0,
    ];
    ["F.Fab", "B.Fab"].iter().any(|side| {
        let mut outline: Option<[f64; 4]> = None;
        let mut length = 0.0;
        for child in footprint.children() {
            if form_atom(child, "layer", 1) != Some(*side) {
                continue;
            }
            let Ok(Some(graphic)) = graphic_box(child) else {
                continue;
            };
            outline = Some(outline.map_or(graphic, |all| {
                [
                    all[0].min(graphic[0]),
                    all[1].min(graphic[1]),
                    all[2].max(graphic[2]),
                    all[3].max(graphic[3]),
                ]
            }));
            length += drawn_length(child);
        }
        outline.is_some_and(|outline| {
            let around = 2.0 * ((outline[2] - outline[0]) + (outline[3] - outline[1]));
            let covered = (outline[2].min(pads[2]) - outline[0].max(pads[0])).max(0.0)
                * (outline[3].min(pads[3]) - outline[1].max(pads[1])).max(0.0);
            length >= 0.75 * around && covered < 0.5 * size[0] * size[1]
        })
    })
}

/// Whether a row of four contacts gives a courtless footprint its pads'
/// box as its body (`pads_in_pin_rows`'s `drawn`): it draws a part, and
/// no fabrication outline says the part is smaller than that box.
pub(super) fn contact_row_body(footprint: &Expr) -> bool {
    draws_part(footprint) && !outline_smaller_than_pads(footprint)
}

/// Whether a footprint that draws no part has a shell around its pins:
/// pads sharing one number (the legs of one piece of metal: a shielding
/// can's or a module's tabs) whose centres' box, wider and higher than
/// nothing, holds the centre of every other numbered pad, of which there
/// is at least one. The piece spans its legs and covers the pins between
/// them, so the pads' box is the part's body (OpenTendo's RF modulator:
/// five pins and four shield tabs, no courtyard, no line; three parts
/// were placed inside it). A frame of shell pads alone (a shielding can
/// over the circuit it shields) has no pin inside and stays open, and a
/// footprint that draws a part is `pads_in_pin_rows`'s to judge.
pub(super) fn shell_around_pins(footprint: &Expr) -> bool {
    if draws_part(footprint) {
        return false;
    }
    let pads: Vec<(&str, [f64; 2])> = footprint
        .children()
        .iter()
        .filter(|child| child.head() == Some("pad"))
        .filter_map(|pad| {
            let number = pad.children().get(1).and_then(Expr::atom)?;
            let at = form_at(pad).ok()?;
            (!number.is_empty()).then_some((number, [at[0], at[1]]))
        })
        .collect();
    let mut numbers: Vec<&str> = pads.iter().map(|pad| pad.0).collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers.iter().any(|shell| {
        type Pads<'a> = Vec<&'a (&'a str, [f64; 2])>;
        let (legs, pins): (Pads, Pads) = pads.iter().partition(|pad| pad.0 == *shell);
        if legs.len() < 2 || pins.is_empty() {
            return false;
        }
        let span = |axis: usize| {
            let along = legs.iter().map(|leg| leg.1[axis]);
            (
                along.clone().fold(f64::INFINITY, f64::min),
                along.fold(f64::NEG_INFINITY, f64::max),
            )
        };
        let (x, y) = (span(0), span(1));
        x.1 - x.0 > 1.0e-3
            && y.1 - y.0 > 1.0e-3
            && pins
                .iter()
                .all(|pin| pin.1[0] > x.0 && pin.1[0] < x.1 && pin.1[1] > y.0 && pin.1[1] < y.1)
    })
}

/// Whether a courtless footprint's pads give it their box as its body
/// (`tuning.solid_pin_rows`): they stand in rows of pins
/// (`pads_in_pin_rows`), or a shell's legs stand around its pins
/// (`shell_around_pins`).
pub fn footprint_pads_in_pin_rows(footprint: &Expr) -> bool {
    let centers: Vec<[f64; 2]> = footprint
        .children()
        .iter()
        .filter(|child| child.head() == Some("pad"))
        .filter_map(|pad| form_at(pad).ok())
        .map(|at| [at[0], at[1]])
        .collect();
    pads_in_pin_rows(&centers, contact_row_body(footprint)) || shell_around_pins(footprint)
}

/// The courtyard (own frame) as horizontal strips, one per span between
/// the corners' heights, each as wide as the courtyard there (slanted
/// sides counted at their wider end); strips alike stacked into one.
/// Empty when the courtyard is not closed or has too many corners (arcs).
pub fn courtyard_slabs(footprint: &Expr, skip: Option<&str>) -> Result<Vec<[f64; 4]>, String> {
    let mut edges: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let chain = |points: &[[f64; 2]], closed: bool, edges: &mut Vec<([f64; 2], [f64; 2])>| {
        for pair in points.windows(2) {
            edges.push((pair[0], pair[1]));
        }
        if closed && points.len() > 2 {
            edges.push((points[points.len() - 1], points[0]));
        }
    };
    for child in footprint.children() {
        if !form_atom(child, "layer", 1).is_some_and(|layer| {
            layer.ends_with(".CrtYd") && !skip.is_some_and(|side| layer.starts_with(side))
        }) {
            continue;
        }
        match child.head() {
            Some("fp_line" | "fp_arc") => {
                chain(&outline::outline_points(child)?, false, &mut edges)
            }
            Some("fp_rect") => {
                let (a, b) = (form_xy(child, "start")?, form_xy(child, "end")?);
                chain(&[a, [b[0], a[1]], b, [a[0], b[1]]], true, &mut edges);
            }
            Some("fp_poly") => chain(&outline::pts_points(child)?, true, &mut edges),
            Some("fp_circle") => {
                let center = form_xy(child, "center")?;
                let radius = distance_squared(center, form_xy(child, "end")?).sqrt();
                chain(&outline::circle_points(center, radius), false, &mut edges);
            }
            _ => {}
        }
    }
    let mut heights: Vec<f64> = edges.iter().flat_map(|(a, b)| [a[1], b[1]]).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() < 1.0e-6);
    if edges.is_empty() || heights.len() > 64 {
        return Ok(Vec::new());
    }
    let x_at = |(a, b): ([f64; 2], [f64; 2]), y: f64| {
        let t = ((y - a[1]) / (b[1] - a[1])).clamp(0.0, 1.0);
        a[0] + t * (b[0] - a[0])
    };
    let mut slabs: Vec<[f64; 4]> = Vec::new();
    for span in heights.windows(2) {
        let (low, high) = (span[0], span[1]);
        let middle = (low + high) / 2.0;
        let mut crossing: Vec<([f64; 2], [f64; 2])> = edges
            .iter()
            .copied()
            .filter(|(a, b)| (a[1] > middle) != (b[1] > middle))
            .collect();
        if !crossing.len().is_multiple_of(2) {
            return Ok(Vec::new());
        }
        crossing.sort_by(|p, q| x_at(*p, middle).total_cmp(&x_at(*q, middle)));
        for pair in crossing.chunks(2) {
            let left = x_at(pair[0], low).min(x_at(pair[0], high));
            let right = x_at(pair[1], low).max(x_at(pair[1], high));
            match slabs.iter_mut().find(|slab| {
                (slab[3] - low).abs() < 1.0e-6
                    && (slab[0] - left).abs() < 1.0e-6
                    && (slab[2] - right).abs() < 1.0e-6
            }) {
                Some(slab) => slab[3] = high,
                None => slabs.push([left, low, right, high]),
            }
        }
    }
    Ok(slabs)
}

/// Boxes ([min x, min y, max x, max y], own frame) of the separate shapes
/// a footprint's courtyard is drawn as (empty when it is one shape, or
/// none), and whether the courtyard is malformed: lines and arcs whose end
/// points do not each join exactly two of them (a zero-length line does
/// not), which KiCad cannot build and does not check. Lines and arcs that
/// share end points form one shape. `skip`: leaves out the courtyard on
/// that side's layers.
pub(super) fn courtyard_shapes_on_side(
    footprint: &Expr,
    skip: Option<&str>,
) -> Result<(Vec<[f64; 4]>, bool), String> {
    let mut degrees: Vec<([f64; 2], usize)> = Vec::new();
    let mut shapes: Vec<(Vec<[f64; 2]>, [f64; 4])> = Vec::new();
    let grow = |bounds: &mut [f64; 4], point: [f64; 2], radius: f64| {
        bounds[0] = bounds[0].min(point[0] - radius);
        bounds[1] = bounds[1].min(point[1] - radius);
        bounds[2] = bounds[2].max(point[0] + radius);
        bounds[3] = bounds[3].max(point[1] + radius);
    };
    let empty = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for child in footprint.children() {
        if !form_atom(child, "layer", 1).is_some_and(|layer| {
            layer.ends_with(".CrtYd") && !skip.is_some_and(|side| layer.starts_with(side))
        }) {
            continue;
        }
        let mut bounds = empty;
        let mut ends = Vec::new();
        match child.head() {
            Some("fp_line" | "fp_arc") => {
                for point in outline::outline_points(child)? {
                    grow(&mut bounds, point, 0.0);
                }
                ends = vec![form_xy(child, "start")?, form_xy(child, "end")?];
                for end in &ends {
                    match degrees
                        .iter_mut()
                        .find(|(point, _)| distance_squared(*point, *end) < 1.0e-6)
                    {
                        Some((_, degree)) => *degree += 1,
                        None => degrees.push((*end, 1)),
                    }
                }
            }
            Some("fp_rect") => {
                grow(&mut bounds, form_xy(child, "start")?, 0.0);
                grow(&mut bounds, form_xy(child, "end")?, 0.0);
            }
            Some("fp_circle") => {
                let center = form_xy(child, "center")?;
                grow(
                    &mut bounds,
                    center,
                    distance_squared(center, form_xy(child, "end")?).sqrt(),
                );
            }
            Some("fp_poly") => {
                for point in outline::pts_points(child)? {
                    grow(&mut bounds, point, 0.0);
                }
            }
            _ => continue,
        }
        // Merge with every shape sharing an end point.
        let touches = |points: &[[f64; 2]]| {
            ends.iter().any(|end| {
                points
                    .iter()
                    .any(|point| distance_squared(*end, *point) < 1.0e-6)
            })
        };
        let (mut merged, rest): (Vec<_>, Vec<_>) =
            shapes.drain(..).partition(|(points, _)| touches(points));
        shapes = rest;
        let mut points = ends.clone();
        for (other_points, other_bounds) in merged.drain(..) {
            points.extend(other_points);
            grow(&mut bounds, [other_bounds[0], other_bounds[1]], 0.0);
            grow(&mut bounds, [other_bounds[2], other_bounds[3]], 0.0);
        }
        shapes.push((points, bounds));
    }
    let malformed = degrees.iter().any(|(_, degree)| *degree != 2);
    if shapes.len() < 2 {
        return Ok((Vec::new(), malformed));
    }
    Ok((
        shapes.into_iter().map(|(_, bounds)| bounds).collect(),
        malformed,
    ))
}
