// Copyright (C) 2026 Florian Loitsch.

//! The review's mechanical rules.

use super::*;

/// Connectors with a plug side (`connector_mouth`) that do not face out
/// at an edge (`connectors_of`).
pub(super) fn connector_not_at_edge(context: &Context, out: &mut Vec<Raw>) {
    for reference in connectors_of(&context.parts, context.board).not_facing_out {
        // A connector a plug comes to from outside, by its footprint
        // (a key switch and a module have a mouth too).
        let Some(part) = context.parts.iter().find(|part| {
            part.reference == reference
                && !part.unfitted
                && crate::footprint_bodies::edge_connector(&part.footprint)
                && matches!(part.prefix(), "J" | "P" | "CN" | "CON" | "USB" | "X")
        }) else {
            continue;
        };
        let gap = context.box_edge_gap(part.body);
        // At an edge of the real outline (a notch, a cutout) the box of
        // the board says nothing: only a connector away from every edge,
        // or at one and turned from it, is a finding.
        let what = match gap {
            Some(gap) if gap > 2.0 => format!(
                "{reference} ({}) has a plug side and its body is {} mm from the nearest board edge",
                part.footprint.rsplit(':').next().unwrap_or(""),
                mm(gap)
            ),
            Some(_) => {
                // At an edge: does the mouth point at it?
                let Some(mouth) = part.mouth else {
                    continue;
                };
                let b = part.body;
                let center = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
                let reach = (b[2] - b[0]).max(b[3] - b[1]) / 2.0 + 2.5;
                let ahead = [center[0] + mouth[0] * reach, center[1] + mouth[1] * reach];
                let inside = context
                    .edges
                    .first()
                    .is_some_and(|outline| point_in_polygon(ahead, outline))
                    && !context.edges[1..]
                        .iter()
                        .any(|cutout| point_in_polygon(ahead, cutout));
                if !inside {
                    continue;
                }
                format!(
                    "{reference} ({}) is at a board edge with its plug side turned to the board",
                    part.footprint.rsplit(':').next().unwrap_or("")
                )
            }
            None => continue,
        };
        out.push(
            Raw::new(
                "mech.connector-not-at-edge",
                WorthALook,
                reference.clone(),
                what,
            )
            .parts([reference])
            .at([
                (part.body[0] + part.body[2]) / 2.0,
                (part.body[1] + part.body[3]) / 2.0,
            ]),
        );
    }
}

/// A mounting hole of its own: by its reference or its footprint's
/// library name, not a connector's footprint that has mounting holes.
fn mounting_hole(part: &Part) -> bool {
    let name = part
        .footprint
        .rsplit(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(part.prefix(), "H" | "MH" | "HOLE" | "MNT")
        || name.starts_with("mountinghole")
        || name.starts_with("mounting_hole")
}

/// A hole of this diameter or more in a mounting-hole footprint takes a
/// screw (M2 and up).
const SCREW_HOLE_MM: f64 = 2.0;
/// A screw head's radius over its hole's diameter (an M3 pan head of
/// 5.6 mm over a 3.2 mm hole).
const HEAD_RADIUS_PER_HOLE: f64 = 0.875;

/// Tracks of other nets on the outer layers and pads of other parts
/// inside a mounting screw's head circle.
pub(super) fn mounting_hole_clearance(context: &Context, out: &mut Vec<Raw>) {
    for (index, (part, footprint)) in context.parts.iter().zip(&context.footprints).enumerate() {
        if !mounting_hole(part) {
            continue;
        }
        let Some((pad, drill)) = part
            .pads
            .iter()
            .zip(holes_of(footprint))
            .map(|(pad, (_, drill))| (pad, drill))
            .filter(|(_, drill)| *drill >= SCREW_HOLE_MM)
            .max_by(|a, b| a.1.total_cmp(&b.1))
        else {
            continue;
        };
        let radius = HEAD_RADIUS_PER_HOLE * drill;
        let center = pad.center;
        let mut nets: BTreeSet<String> = BTreeSet::new();
        for track in context
            .tracks
            .iter()
            .filter(|track| matches!(track.layer.as_str(), "F.Cu" | "B.Cu"))
        {
            let Some(net) = &track.net else {
                continue;
            };
            if pad.net.as_ref() == Some(net) {
                continue;
            }
            let gap = point_segment_distance_squared(center, track.start, track.end).sqrt()
                - track.width / 2.0;
            if gap < radius - 0.05 {
                nets.insert(net.clone());
            }
        }
        let mut parts: BTreeSet<String> = BTreeSet::new();
        for (other_index, other) in context.parts.iter().enumerate() {
            if other_index == index || other.unfitted {
                continue;
            }
            let near = other
                .pads
                .iter()
                .filter(|other_pad| other_pad.copper)
                .any(|other_pad| {
                    let b = [
                        other_pad.center[0] - other_pad.half[0],
                        other_pad.center[1] - other_pad.half[1],
                        other_pad.center[0] + other_pad.half[0],
                        other_pad.center[1] + other_pad.half[1],
                    ];
                    box_gap(b, [center[0], center[1], center[0], center[1]]) < radius - 0.05
                });
            if near {
                parts.insert(other.reference.clone());
            }
        }
        if nets.is_empty() && parts.is_empty() {
            continue;
        }
        let nets: Vec<String> = nets.into_iter().collect();
        let parts: Vec<String> = parts.into_iter().collect();
        let mut inside = Vec::new();
        if !nets.is_empty() {
            inside.push(format!("tracks of {}", listed(&nets, 3)));
        }
        if !parts.is_empty() {
            inside.push(format!("pads of {}", listed(&parts, 3)));
        }
        out.push(
            Raw::new(
                "mech.mounting-hole-clearance",
                WorthALook,
                part.reference.clone(),
                format!(
                    "{} ({} mm hole) has {} within {} mm of its centre, where the screw's head lands",
                    part.reference,
                    fine(drill),
                    inside.join(" and "),
                    mm(radius)
                ),
            )
            .parts(std::iter::once(part.reference.clone()).chain(parts))
            .nets(nets)
            .at(center),
        );
    }
}

/// A board of this area and with both sides this long is held by screws
/// more often than not.
const HELD_BOARD_MM2: f64 = 2500.0;
const HELD_SIDE_MM: f64 = 30.0;

/// No mounting hole on a board of some size: no mounting-hole footprint,
/// no unplated hole of a screw's size, no round cutout of one.
pub(super) fn no_mounting_holes(context: &Context, out: &mut Vec<Raw>) {
    let Some(board) = context.board else {
        return;
    };
    let (width, height) = (board[2] - board[0], board[3] - board[1]);
    if width * height < HELD_BOARD_MM2 || width.min(height) < HELD_SIDE_MM {
        return;
    }
    let footprint_holes = context
        .parts
        .iter()
        .zip(&context.footprints)
        .any(|(part, footprint)| {
            is_mounting(part)
            || holes_of(footprint)
                .iter()
                .any(|(kind, drill)| *kind == "np_thru_hole" && *drill >= SCREW_HOLE_MM)
            // A lone plated hole of a screw's size without a net.
            || (part.pads.len() == 1
                && part.pads[0].net.is_none()
                && holes_of(footprint).iter().any(|(_, drill)| *drill >= SCREW_HOLE_MM))
        });
    let round_cutouts = context.edges.iter().skip(1).any(|cutout| {
        let b = bounds_of(cutout);
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        (w - h).abs() < 0.2 && (SCREW_HOLE_MM..=8.0).contains(&w)
    });
    if footprint_holes || round_cutouts {
        return;
    }
    out.push(Raw::new(
        "mech.no-mounting-holes",
        Note,
        "board",
        format!(
            "the board is {} x {} mm and has no mounting hole",
            mm(width),
            mm(height)
        ),
    ));
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use KiCadReviewProfile::Personal;

    fn hole(x: f64, y: f64) -> String {
        format!(
            "  (footprint \"MountingHole:MountingHole_3.2mm_M3\" (layer \"F.Cu\") (at {x} {y})\n    (property \"Reference\" \"H1\" (at 0 -4) (layer \"F.SilkS\"))\n    (pad \"\" np_thru_hole circle (at 0 0) (size 3.2 3.2) (drill 3.2) (layers \"*.Cu\" \"*.Mask\")))\n"
        )
    }

    #[test]
    fn a_track_under_a_screw_head_is_found() {
        let close =
            board(&(hole(105.0, 105.0) + &track("A", "F.Cu", [100.5, 107.2], [110.0, 107.2], 0.2)));
        assert_eq!(
            objects(&review(&close, Personal), "mech.mounting-hole-clearance"),
            ["H1"]
        );
        let clear =
            board(&(hole(105.0, 105.0) + &track("A", "F.Cu", [100.5, 109.0], [110.0, 109.0], 0.2)));
        assert!(objects(&review(&clear, Personal), "mech.mounting-hole-clearance").is_empty());
        // An inner layer is not under the head.
        let inner = board(
            &(hole(105.0, 105.0) + &track("A", "In1.Cu", [100.5, 107.2], [110.0, 107.2], 0.2)),
        );
        assert!(objects(&review(&inner, Personal), "mech.mounting-hole-clearance").is_empty());
    }

    fn big_board(items: &str) -> String {
        board(items).replace("(end 140 130)", "(end 180 170)")
    }

    #[test]
    fn a_large_board_without_holes_is_noted() {
        assert_eq!(
            objects(&review(&big_board(""), Personal), "mech.no-mounting-holes"),
            ["board"]
        );
        assert!(
            objects(
                &review(&big_board(&hole(105.0, 105.0)), Personal),
                "mech.no-mounting-holes"
            )
            .is_empty()
        );
        // The small board of the other tests is not asked.
        assert!(objects(&review(&board(""), Personal), "mech.no-mounting-holes").is_empty());
        let cutout = "  (gr_circle (center 110 110) (end 111.6 110) (layer \"Edge.Cuts\") (stroke (width 0.1) (type default)) (fill no))\n";
        assert!(
            objects(
                &review(&big_board(cutout), Personal),
                "mech.no-mounting-holes"
            )
            .is_empty()
        );
    }

    fn usb(x: f64, angle: f64) -> String {
        format!(
            "  (footprint \"Connector_USB:USB_Micro-B_Molex-105017-0001\" (layer \"F.Cu\") (at {x} 115 {angle})\n    (property \"Reference\" \"J1\" (at 0 -4) (layer \"F.SilkS\"))\n    (property \"Value\" \"USB_B_Micro\" (at 0 4) (layer \"F.Fab\"))\n    (fp_rect (start -4 -2.5) (end 4 2.5) (layer \"F.CrtYd\") (stroke (width 0.05) (type default)) (fill no))\n    (pad \"1\" smd rect (at -1.3 -2) (size 0.4 1.3) (layers \"F.Cu\" \"F.Mask\" \"F.Paste\") (net \"VBUS\"))\n    (pad \"5\" smd rect (at 1.3 -2) (size 0.4 1.3) (layers \"F.Cu\" \"F.Mask\" \"F.Paste\") (net \"GND\"))\n    (pad \"6\" thru_hole oval (at -3.5 1.5) (size 1.2 1.9) (drill oval 0.6 1.3) (layers \"*.Cu\" \"*.Mask\") (net \"GND\"))\n    (pad \"6\" thru_hole oval (at 3.5 1.5) (size 1.2 1.9) (drill oval 0.6 1.3) (layers \"*.Cu\" \"*.Mask\") (net \"GND\")))\n"
        )
    }

    #[test]
    fn a_plug_connector_in_the_middle_is_found() {
        let middle = review(&board(&usb(120.0, 0.0)), Personal);
        let found = objects(&middle, "mech.connector-not-at-edge");
        // Whether this footprint shows a mouth is the footprint reader's
        // to say; where it does, the middle of the board is a finding.
        let parts = parts_of(
            &parse(&board(&usb(120.0, 0.0))).unwrap(),
            &NetNames::of(&parse(&board(&usb(120.0, 0.0))).unwrap()),
        )
        .unwrap();
        if parts[0].mouth.is_some() {
            assert_eq!(found, ["J1"]);
        } else {
            assert!(found.is_empty());
        }
    }
}
