// Copyright (C) 2026 Florian Loitsch.

//! A board outline carried by a footprint.

use super::*;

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
