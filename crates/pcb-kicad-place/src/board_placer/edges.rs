// Copyright (C) 2026 Toit contributors.

//! Parts on `"edge": "any"` settle to their nearest edge.

use super::*;
use pcb_placer as core;

/// Places the movable footprints of `<source>/<board_id>.kicad_pcb`, removes
/// all routed copper, and writes the project plus an HTML playback to
/// `output`.
/// Parts on `"edge": "any"` settle first without that constraint (in a
/// placement thrown away); each then keeps to the board edge nearest to
/// where it settled, the one along its long side on a near tie, and not
/// an edge a part too long to share it lies along (`open_edges`). Rewrites
/// the constraints and returns the choices.
pub(super) fn choose_any_edges(
    source_directory: &Path,
    board_id: &str,
    config: &mut KiCadBoardPlacerConfig,
) -> Result<BTreeMap<String, String>, String> {
    let Some(KiCadConstraintsSource::Inline(constraints)) = &config.constraints else {
        return Ok(BTreeMap::new());
    };
    if !constraints.edge.iter().any(|entry| entry.edge == "any") {
        return Ok(BTreeMap::new());
    }
    let mut free = config.clone();
    if let Some(KiCadConstraintsSource::Inline(constraints)) = &mut free.constraints {
        constraints.edge.retain(|entry| entry.edge != "any");
    }
    let directory = std::env::temp_dir().join(format!(
        "pcb-maker-any-edge-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0)
    ));
    let polygonal = constraints
        .outline
        .as_ref()
        .is_some_and(|outline| outline.polygonal());
    let trial = place_kicad_board(source_directory, board_id, &directory, &free);
    let loops = fs::read_to_string(directory.join(format!("{board_id}.kicad_pcb")))
        .ok()
        .and_then(|text| crate::canonical_order::parse_board(&text).ok())
        .and_then(|pcb| outline::board_loops(&pcb).ok());
    // On a polygon, the distance to the nearest side facing each way.
    let sides = match (&loops, polygonal) {
        (Some(loops), true) => core::constraints::outline_sides(&loops.piece_loops),
        _ => Vec::new(),
    };
    let bounds = loops.map(|loops| {
        loops.outline.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            },
        )
    });
    let _ = fs::remove_dir_all(&directory);
    let trial = trial?;
    let bounds =
        bounds.ok_or("\"edge\": \"any\" needs a board outline (or an `outline` constraint)")?;
    let mut chosen = BTreeMap::new();
    if let Some(KiCadConstraintsSource::Inline(constraints)) = &mut config.constraints {
        for entry in constraints
            .edge
            .iter_mut()
            .filter(|entry| entry.edge == "any")
        {
            let placed = trial
                .footprints
                .iter()
                .find(|footprint| footprint.reference == entry.part)
                .ok_or_else(|| format!("constraint names unknown part {:?}", entry.part))?;
            let others = trial.footprints.iter().filter(|other| {
                other.reference != placed.reference && !trial.unplaced.contains(&other.reference)
            });
            let open = if sides.is_empty() {
                open_edges(
                    placed.body_half,
                    others.map(|other| (other.body_center, other.body_half)),
                    bounds,
                )
            } else {
                [true; 4]
            };
            let name = nearest_open_edge(
                placed.body_center,
                placed.body_half,
                bounds,
                &sides,
                1.0,
                open,
            );
            entry.edge = name.to_string();
            chosen.insert(entry.part.clone(), name.to_string());
        }
    }
    Ok(chosen)
}

/// The edges (left, top, right, bottom) of a rectangular board (its box
/// `bounds`) where a part with the half sizes `part_half` can lie, by the
/// bodies `others` (centre, half sizes) of the placement without its
/// entry: not an edge along which another part lies that is too long to
/// share it (its length along the edge and the part's smaller side
/// together exceed the edge: a pin header as long as the board along a
/// long edge leaves a connector the short edges). Where no edge is left,
/// all four.
fn open_edges(
    part_half: [f64; 2],
    others: impl Iterator<Item = ([f64; 2], [f64; 2])>,
    bounds: [f64; 4],
) -> [bool; 4] {
    let least = part_half[0].min(part_half[1]) * 2.0;
    let mut open = [true; 4];
    for (center, half) in others {
        // The gap from the body to each edge, and its length along it.
        let gaps = [
            center[0] - half[0] - bounds[0],
            center[1] - half[1] - bounds[1],
            bounds[2] - center[0] - half[0],
            bounds[3] - center[1] - half[1],
        ];
        for (slot, gap) in gaps.into_iter().enumerate() {
            let axis = (slot + 1) % 2;
            let edge = bounds[axis + 2] - bounds[axis];
            if gap < least && 2.0 * half[axis] + least > edge + 1.0e-6 {
                open[slot] = false;
            }
        }
    }
    if open.iter().any(|open| *open) {
        open
    } else {
        [true; 4]
    }
}

/// The edge of a board with the bounding box `bounds` (and, on a polygon,
/// the sides `sides`) nearest to a body at `center` with the half sizes
/// `half`; the edge along the body's long side counts `long_side_bonus`
/// millimetres nearer (a part that settled mid-board goes to the edge it
/// lies along; a part that already lies at an edge is asked with 0).
pub fn nearest_edge(
    [x, y]: [f64; 2],
    [half_x, half_y]: [f64; 2],
    bounds: [f64; 4],
    sides: &[(core::constraints::Edge, [[f64; 2]; 2])],
    long_side_bonus: f64,
) -> &'static str {
    nearest_open_edge(
        [x, y],
        [half_x, half_y],
        bounds,
        sides,
        long_side_bonus,
        [true; 4],
    )
}

/// `nearest_edge` among the edges `open` (left, top, right, bottom).
fn nearest_open_edge(
    [x, y]: [f64; 2],
    [half_x, half_y]: [f64; 2],
    bounds: [f64; 4],
    sides: &[(core::constraints::Edge, [[f64; 2]; 2])],
    long_side_bonus: f64,
    open: [bool; 4],
) -> &'static str {
    let along_x = half_x >= half_y;
    let box_distances = [
        x - half_x - bounds[0],
        y - half_y - bounds[1],
        bounds[2] - x - half_x,
        bounds[3] - y - half_y,
    ];
    let distance = |slot: usize, edge: core::constraints::Edge| {
        if sides.is_empty() {
            box_distances[slot]
        } else {
            core::constraints::side_distance(sides, edge, [x, y], [half_x, half_y])
                .unwrap_or(f64::INFINITY)
        }
    };
    use core::constraints::Edge;
    let edges = [
        ("left", distance(0, Edge::Left), !along_x),
        ("top", distance(1, Edge::Top), along_x),
        ("right", distance(2, Edge::Right), !along_x),
        ("bottom", distance(3, Edge::Bottom), along_x),
    ];
    let cost = |(_, distance, along): &(&str, f64, bool)| {
        distance - if *along { long_side_bonus } else { 0.0 }
    };
    edges
        .iter()
        .zip(open)
        .filter_map(|(edge, open)| open.then_some(edge))
        .min_by(|a, b| cost(a).total_cmp(&cost(b)))
        .expect("four edges")
        .0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edge_a_part_as_long_as_the_board_lies_along_is_not_chosen() {
        // A board of 62 x 22 mm with a header of 61.97 x 3.54 mm along the
        // top and one along the bottom; a connector of 10 x 6 mm settled
        // nearest to the top edge.
        let bounds = [0.0, 0.0, 62.0, 22.0];
        let headers = [
            ([31.0, 1.5], [30.985, 1.77]),
            ([31.0, 20.5], [30.985, 1.77]),
        ];
        let connector = ([40.0, 7.0], [5.0, 3.0]);
        let open = open_edges(connector.1, headers.into_iter(), bounds);
        assert_eq!(open, [true, false, true, false]);
        assert_eq!(
            nearest_edge(connector.0, connector.1, bounds, &[], 1.0),
            "top"
        );
        assert_eq!(
            nearest_open_edge(connector.0, connector.1, bounds, &[], 1.0, open),
            "right"
        );
        // A shorter part at the top edge leaves the connector room beside
        // it, a long one in the middle of the board is not at an edge.
        let short = [([20.0, 1.5], [20.0, 1.77]), ([31.0, 11.0], [30.985, 1.77])];
        assert_eq!(
            open_edges(connector.1, short.into_iter(), bounds),
            [true; 4]
        );
        // Long parts along every edge: all four stay, as without the rule.
        let ring = [
            ([31.0, 1.5], [30.985, 1.77]),
            ([31.0, 20.5], [30.985, 1.77]),
            ([1.5, 11.0], [1.77, 10.9]),
            ([60.5, 11.0], [1.77, 10.9]),
        ];
        assert_eq!(open_edges(connector.1, ring.into_iter(), bounds), [true; 4]);
    }
}
