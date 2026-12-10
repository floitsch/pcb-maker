// Copyright (C) 2026 Florian Loitsch.

//! A board outline carried by a footprint, and a footprint that frames
//! the board's other parts.

use super::*;

/// Whether the body that pin rows would mean for a footprint without a
/// courtyard (`solid_pin_rows`) cannot be there: its pads are all
/// drilled, their box covers at least half of the outline's, and the
/// bodies of the other footprints on its side do not fit in the area the
/// outline has beside it. Such a footprint is the board's own pin rows or the carrier the
/// board's parts stand in (nrfmicro's `pro_micro`: two rows of twelve
/// holes 15.24 mm apart on a board of 18.1 x 33.3 mm, a fabrication
/// rectangle around them, every other part between the rows), so it
/// blocks with its pads and holes. A body that is real leaves the other
/// parts room: a socket on a board that has it does not change (none of
/// the benchmark's 109 designer boards does, docs/experiments/designer-area.md).
pub(super) fn frames_parts(
    pcb: &Expr,
    outline: &[[f64; 2]],
    footprint: &Expr,
    pads: [f64; 4],
) -> bool {
    if outline.len() < 3 {
        return false;
    }
    // Rows of holes only: what stands on pins stands above the board, or
    // is the board. A module soldered flat on its pads (castellations)
    // covers what lies between them, however little room it leaves: the
    // other parts then belong on the other side.
    let drilled = footprint
        .children()
        .iter()
        .filter(|child| child.head() == Some("pad"))
        .all(|pad| {
            matches!(
                pad.children().get(2).and_then(Expr::atom),
                Some("thru_hole" | "np_thru_hole")
            )
        });
    if !drilled {
        return false;
    }
    let extent = |axis: usize| {
        let values = outline.iter().map(|point| point[axis]);
        values.clone().fold(f64::NEG_INFINITY, f64::max) - values.fold(f64::INFINITY, f64::min)
    };
    let body = (pads[2] - pads[0]) * (pads[3] - pads[1]);
    if body < 0.5 * extent(0) * extent(1) {
        return false;
    }
    let area = (0..outline.len())
        .map(|index| {
            let (a, b) = (outline[index], outline[(index + 1) % outline.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        .abs()
        / 2.0;
    let back = on_back(footprint);
    let others: f64 = pcb
        .children()
        .iter()
        .filter(|item| {
            item.head() == Some("footprint")
                && !std::ptr::eq(*item, footprint)
                && on_back(item) == back
                && item
                    .children()
                    .iter()
                    .any(|child| child.head() == Some("pad"))
        })
        .filter_map(|item| local_body(item).ok())
        .map(|(_, size, _)| size[0] * size[1])
        .sum();
    area - body < others
}

/// Whether the footprint is the board: its Edge.Cuts graphics are part of
/// the board's outer contour and the box of its pads covers at least half
/// of the outline's. A module drawn as one footprint with the board's
/// outline and its edge contacts (0xcb-helios: the castellated pads, the
/// pin rows and seven of the outline's twelve edges in one footprint, the
/// other five on the board). What stands on the board stands inside such
/// a footprint, so the body that pin rows otherwise mean cannot be there.
/// A slot or a cutout a part brings (an interior loop) does not count,
/// nor a footprint that draws a body (fabrication shapes, a 3D model),
/// nor a small part that draws a piece of the edge where it stands (a
/// mouse bite, card-edge fingers, a snap-off tab): its pads' box is its
/// own place at the edge.
pub(super) fn carries_outline(
    pcb: &Expr,
    outline: &[[f64; 2]],
    footprint: &Expr,
    pads: [f64; 4],
) -> bool {
    let extent = |axis: usize| {
        let values = outline.iter().map(|point| point[axis]);
        values.clone().fold(f64::NEG_INFINITY, f64::max) - values.fold(f64::INFINITY, f64::min)
    };
    if (pads[2] - pads[0]) * (pads[3] - pads[1]) < 0.5 * extent(0) * extent(1) {
        return false;
    }
    let edge = |item: &Expr| form_atom(item, "layer", 1) == Some("Edge.Cuts");
    let shape = |item: &Expr| {
        matches!(
            item.head(),
            Some("fp_line" | "fp_rect" | "fp_arc" | "fp_circle" | "fp_poly" | "fp_curve")
        )
    };
    let drawn = |layers: &[&str]| {
        footprint.children().iter().any(|item| {
            shape(item) && form_atom(item, "layer", 1).is_some_and(|layer| layers.contains(&layer))
        })
    };
    if !drawn(&["Edge.Cuts"]) || drawn(&["F.Fab", "B.Fab"]) || footprint.child("model").is_some() {
        return false;
    }
    // The board's edges with and without this footprint's.
    let edges_only = |skip: Option<&Expr>, strict: bool| {
        let mut items = vec![Expr::Atom("kicad_pcb".into())];
        for item in pcb.children() {
            if item.head() == Some("footprint") {
                if skip.is_some_and(|skip| std::ptr::eq(skip, item)) {
                    continue;
                }
                let mut own = vec![Expr::Atom("footprint".into())];
                own.extend(
                    item.children()
                        .iter()
                        .filter(|child| child.head() == Some("at") || (shape(child) && edge(child)))
                        .cloned(),
                );
                if own.len() > 2 {
                    items.push(Expr::List(own));
                }
            } else if edge(item) {
                items.push(item.clone());
            }
        }
        let board = Expr::List(items);
        if strict {
            outline::board_loops_strict(&board)
        } else {
            outline::board_loops(&board)
        }
    };
    // Strictly where the drawing closes: a lenient reading closes the gap
    // this footprint's edges would leave with a straight line.
    let (all, strict) = match edges_only(None, true) {
        Ok(all) => (all, true),
        Err(_) => match edges_only(None, false) {
            Ok(all) => (all, false),
            Err(_) => return false,
        },
    };
    edges_only(Some(footprint), strict)
        .map_or(true, |without| without.piece_loops != all.piece_loops)
}
