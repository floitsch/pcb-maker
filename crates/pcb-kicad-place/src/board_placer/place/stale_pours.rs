// Copyright (C) 2026 Florian Loitsch.

//! The input's pours that the placement left without a pad.
//!
//! A layout of a designer's board keeps the board's copper zones and moves
//! its parts. A zone the designer drew around some pads of its net (the
//! pour of a motor phase under its MOSFETs, of an LED's current at its
//! connector) stays where those pads were: with every one of them moved
//! away it joins nothing, KiCad fills it as islands on no pad
//! (`isolated_copper`: 41 on xESC's layout in the trial of 2026-12-10,
//! which that project rates errors), and the copper lies in the way of the
//! tracks that now carry the net.
//!
//! So the placement leaves such a zone out of the board it writes: a zone
//! with a net that held a pad of that net on the input and holds none
//! where the parts are now. It lost its pads by this run's moves, and only
//! then: a zone whose pads stay (a ground pour over the board, a plane on
//! an inner layer under its parts, every zone of a board whose parts keep
//! their places) is kept as it is, and so is a zone that held no pad of
//! its net before (it never was a pour at pads; whatever it is for is not
//! the placement's to judge).

use super::*;

/// A zone left out of the placed board (`dropped_pours` in
/// board-placer.json).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KiCadDroppedPour {
    pub net: String,
    pub layers: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
    /// The pads of the net inside the zone's outline on the input.
    pub pads_before: usize,
}

/// A pad of a net: its centre on the board and how far its copper reaches
/// from it at most (half its size's diagonal).
struct NetPad {
    center: [f64; 2],
    reach: f64,
}

/// The board's pads by net, at the poses its footprints have.
pub(super) struct BoardPads(BTreeMap<String, Vec<NetPad>>);

impl BoardPads {
    pub(super) fn of(pcb: &Expr) -> Result<Self, String> {
        let mut pads: BTreeMap<String, Vec<NetPad>> = BTreeMap::new();
        for footprint in pcb
            .children()
            .iter()
            .filter(|item| item.head() == Some("footprint"))
        {
            let at = form_at(footprint)?;
            for pad in footprint
                .children()
                .iter()
                .filter(|child| child.head() == Some("pad"))
            {
                let Some(net) = node_net(pad).filter(|net| !net.is_empty()) else {
                    continue;
                };
                let size = |index: usize| {
                    form_atom(pad, "size", index)
                        .and_then(|value| value.parse::<f64>().ok())
                        .unwrap_or(0.0)
                };
                pads.entry(net.to_string()).or_default().push(NetPad {
                    center: lower_pad(pad, at)?.center,
                    reach: 0.5 * size(1).hypot(size(2)),
                });
            }
        }
        Ok(Self(pads))
    }
}

/// A zone's outlines, where every one is plain corners (`None` for an
/// outline with arcs, which is then not judged).
fn outlines(zone: &Expr) -> Option<Vec<Vec<[f64; 2]>>> {
    let mut outlines = Vec::new();
    for polygon in zone
        .children()
        .iter()
        .filter(|child| child.head() == Some("polygon"))
    {
        let mut corners = Vec::new();
        for point in polygon.child("pts")?.children().iter().skip(1) {
            if point.head() != Some("xy") {
                return None;
            }
            let coordinate =
                |index: usize| point.children().get(index)?.atom()?.parse::<f64>().ok();
            corners.push([coordinate(1)?, coordinate(2)?]);
        }
        if corners.len() < 3 {
            return None;
        }
        outlines.push(corners);
    }
    (!outlines.is_empty()).then_some(outlines)
}

fn distance_to_outline(point: [f64; 2], outline: &[[f64; 2]]) -> f64 {
    (0..outline.len())
        .map(|index| {
            let (a, b) = (outline[index], outline[(index + 1) % outline.len()]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length = dx * dx + dy * dy;
            let along = if length > 0.0 {
                (((point[0] - a[0]) * dx + (point[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (point[0] - a[0] - along * dx).hypot(point[1] - a[1] - along * dy)
        })
        .fold(f64::INFINITY, f64::min)
}

/// Takes out of `pcb` (the poses written) the zones with a net that held
/// a pad's centre of that net at `before` and that no pad of the net
/// reaches now (its centre inside the outline, or within the pad's reach
/// of it: generous, so that a zone a pad still touches stays). Pads count
/// on whatever layer: a plane on an inner layer is joined by vias from
/// the pads above it. Rule areas, zones without a net, zones inside
/// footprints and outlines with arcs are not judged.
pub(super) fn drop_stale_pours(
    pcb: &mut Expr,
    before: &BoardPads,
) -> Result<Vec<KiCadDroppedPour>, String> {
    let after = BoardPads::of(pcb)?;
    let Expr::List(items) = pcb else {
        return Err("PCB root is not a list".into());
    };
    let mut dropped = Vec::new();
    items.retain(|item| {
        if item.head() != Some("zone") || item.child("keepout").is_some() {
            return true;
        }
        let Some(net) = node_net(item)
            .or_else(|| form_atom(item, "net_name", 1))
            .filter(|net| !net.is_empty())
        else {
            return true;
        };
        let Some(outlines) = outlines(item) else {
            return true;
        };
        let held = |pads: &BoardPads, generous: bool| {
            pads.0.get(net).map_or(0, |pads| {
                pads.iter()
                    .filter(|pad| {
                        outlines.iter().any(|outline| {
                            point_in_polygon(pad.center, outline)
                                || (generous
                                    && distance_to_outline(pad.center, outline) <= pad.reach)
                        })
                    })
                    .count()
            })
        };
        let pads_before = held(before, false);
        if pads_before == 0 || held(&after, true) > 0 {
            return true;
        }
        let layers = match form_atom(item, "layer", 1) {
            Some(layer) => vec![layer.to_string()],
            None => item
                .child("layers")
                .map(Expr::children)
                .unwrap_or_default()
                .iter()
                .skip(1)
                .filter_map(Expr::atom)
                .map(str::to_string)
                .collect(),
        };
        dropped.push(KiCadDroppedPour {
            net: net.to_string(),
            layers,
            uuid: form_atom(item, "uuid", 1)
                .or_else(|| form_atom(item, "tstamp", 1))
                .map(str::to_string),
            pads_before,
        });
        false
    });
    Ok(dropped)
}

/// The report's line for them (`constraint_warnings`, which the verdict
/// passes on).
pub(super) fn warning(dropped: &[KiCadDroppedPour]) -> Option<String> {
    if dropped.is_empty() {
        return None;
    }
    let mut labels: Vec<String> = dropped
        .iter()
        .map(|pour| format!("{} on {}", pour.net, pour.layers.join(", ")))
        .collect();
    labels.dedup();
    let shown = labels
        .iter()
        .take(6)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ");
    let more = labels.len().saturating_sub(6);
    Some(format!(
        "{} of the input's copper zones {} left out of the result: every pad of {} net that lay in {} moved away, so the zone would fill as copper on no pad ({shown}{}). Their nets are routed as tracks; draw a pour where the parts are now with the router's add_pours, or hold the parts (fixed) to keep the designer's (dropped_pours in board-placer.json)",
        dropped.len(),
        if dropped.len() == 1 { "is" } else { "are" },
        if dropped.len() == 1 { "its" } else { "their" },
        if dropped.len() == 1 { "it" } else { "them" },
        if more > 0 {
            format!("; and {more} more")
        } else {
            String::new()
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(c1: [f64; 2], c2: [f64; 2]) -> Expr {
        let footprint = |reference: &str, at: [f64; 2], net: &str| {
            format!(
                "(footprint \"C\" (layer \"F.Cu\") (at {} {}) (property \"Reference\" \"{reference}\") (pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\") (net \"{net}\")))",
                at[0], at[1]
            )
        };
        let zone = |net: &str, layer: &str, [x, y, w, h]: [f64; 4], extra: &str| {
            format!(
                "(zone (net \"{net}\") (layer \"{layer}\") (uuid \"{net}-{layer}\") {extra} (polygon (pts (xy {x} {y}) (xy {} {y}) (xy {} {}) (xy {x} {}))))",
                x + w,
                x + w,
                y + h,
                y + h
            )
        };
        parse(&format!(
            "(kicad_pcb {} {} {} {} {} {})",
            footprint("C1", c1, "PHASE"),
            footprint("C2", c2, "GND"),
            // The phase's pour at C1's pad, a ground pour over the board, a
            // plane of the phase's net elsewhere that never held a pad, and
            // a rule area.
            zone("PHASE", "F.Cu", [0.0, 0.0, 4.0, 4.0], ""),
            zone("GND", "B.Cu", [0.0, 0.0, 40.0, 40.0], ""),
            zone("PHASE", "In1.Cu", [30.0, 30.0, 5.0, 5.0], ""),
            zone(
                "",
                "F.Cu",
                [0.0, 0.0, 4.0, 4.0],
                "(keepout (tracks not_allowed))"
            ),
        ))
        .unwrap()
    }

    fn zones(pcb: &Expr) -> Vec<String> {
        pcb.children()
            .iter()
            .filter(|item| item.head() == Some("zone"))
            .filter_map(|zone| form_atom(zone, "uuid", 1).map(str::to_string))
            .collect()
    }

    #[test]
    fn a_pour_whose_pads_all_moved_away_is_left_out() {
        let input = board([2.0, 2.0], [10.0, 10.0]);
        let before = BoardPads::of(&input).unwrap();
        // C1 moved across the board: its phase pour holds no pad.
        let mut moved = board([20.0, 20.0], [12.0, 30.0]);
        let dropped = drop_stale_pours(&mut moved, &before).unwrap();
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].net, "PHASE");
        assert_eq!(dropped[0].layers, ["F.Cu"]);
        assert_eq!(dropped[0].pads_before, 1);
        assert_eq!(zones(&moved), ["GND-B.Cu", "PHASE-In1.Cu", "-F.Cu"]);
        assert!(warning(&dropped).unwrap().starts_with(
            "1 of the input's copper zones is left out of the result: every pad of its net"
        ));
    }

    #[test]
    fn a_pour_a_pad_still_reaches_stays() {
        let input = board([2.0, 2.0], [10.0, 10.0]);
        let before = BoardPads::of(&input).unwrap();
        // Nothing moved; C1 moved within the pour; C1's pad half over its
        // edge (centre 0.3 mm outside, the pad reaches 0.7 mm).
        for c1 in [[2.0, 2.0], [3.0, 1.0], [4.3, 2.0]] {
            let mut moved = board(c1, [10.0, 10.0]);
            assert!(drop_stale_pours(&mut moved, &before).unwrap().is_empty());
            assert_eq!(zones(&moved).len(), 4);
        }
        assert_eq!(warning(&[]), None);
    }
}
