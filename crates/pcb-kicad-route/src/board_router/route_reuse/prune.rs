// Copyright (C) 2026 Florian Loitsch.

//! What a net keeps of its prior copper when some of its pads moved.
//!
//! The leaf splice (`partial`) keeps a straight-segment tree with one
//! moved leaf and reconnects it. This is the general form for every other
//! shape of copper (vias, loops, several moved pads, nets with pours): the
//! copper that hangs on a pad that is no longer there is taken away, up to
//! the first junction or the first pad that is, and everything else stays.
//! The router connects the moved pads to what stayed.
//!
//! An item hangs when one of its ends is not anchored: a track's end is
//! anchored by a current pad of the net it lies in, by another kept track
//! it ends on or that ends on it, by a kept via at that point, or by a
//! pour of the net on its layer (but not where the end lay in a pad that
//! is gone: that track led to the pad, not into the pour); a via is
//! anchored where two of these meet at it (a pour counts once). Hanging items are removed until none is
//! left. Copper that lies on a current pad of another net is removed
//! first (a part moved onto the track; a pad that left the net): that
//! pad was not there before, and what then hangs goes with it.

use super::{BTreeSet, Expr, form_atom};

/// Coordinates in nanometres.
type Point = [i64; 2];

/// How far a track's end may lie from another track's centre line and
/// still end on it, nm.
const ON_TRACK: i64 = 1_000;

/// A current pad: its box on the board (mm), its copper layers by name
/// (`*.Cu` and `F&B.Cu` as KiCad writes them) and whether it is on the
/// net whose copper is pruned.
pub(super) struct PadArea {
    pub bounds: [f64; 4],
    pub layers: Vec<String>,
    pub own: bool,
    /// The pad's copper, where it could be read: what decides whether
    /// another net's copper lies on it (else only an end inside its box).
    pub shape: Option<pcb_router::geometry::Shape>,
}

impl PadArea {
    fn holds(&self, point: Point, layer: Option<&str>) -> bool {
        let [x, y] = point.map(|value| value as f64 * 1.0e-6);
        self.on(layer) && {
            x >= self.bounds[0] - 1.0e-6
                && x <= self.bounds[2] + 1.0e-6
                && y >= self.bounds[1] - 1.0e-6
                && y <= self.bounds[3] + 1.0e-6
        }
    }

    fn on(&self, layer: Option<&str>) -> bool {
        layer.is_none_or(|layer| {
            self.layers.iter().any(|name| {
                name == layer
                    || name == "*.Cu"
                    || (name == "F&B.Cu" && matches!(layer, "F.Cu" | "B.Cu"))
            })
        })
    }

    /// Whether `copper` (of another net) lies on this pad's copper.
    fn under(&self, copper: &Copper) -> bool {
        let mm = |point: Point| point.map(|value| value as f64 * 1.0e-6);
        match (copper, &self.shape) {
            (Copper::Track { ends, layer, half }, Some(shape)) => {
                self.on(Some(layer)) && shape.distance_to_segment(mm(ends[0]), mm(ends[1])) < *half
            }
            (Copper::Via { at, half }, Some(shape)) => shape.distance_to_point(mm(*at)) < *half,
            (Copper::Track { ends, layer, .. }, None) => {
                ends.iter().any(|end| self.holds(*end, Some(layer)))
            }
            (Copper::Via { at, .. }, None) => self.holds(*at, None),
        }
    }
}

enum Copper {
    /// A segment or an arc: its ends, its layer and half its width (mm).
    Track {
        ends: [Point; 2],
        layer: String,
        half: f64,
    },
    /// A via: on every layer (a blind via's span is not read: it then
    /// anchors a little more than it reaches), with half its size (mm).
    Via { at: Point, half: f64 },
}

fn point(form: &Expr) -> Option<Point> {
    let coordinate = |index: usize| -> Option<i64> {
        let value: f64 = form.children().get(index)?.atom()?.parse().ok()?;
        value.is_finite().then(|| (value * 1.0e6).round() as i64)
    };
    Some([coordinate(1)?, coordinate(2)?])
}

/// Half of an item's `key` (a track's width, a via's size), mm; 0 where
/// it cannot be read.
fn half(item: &Expr, key: &str) -> f64 {
    form_atom(item, key, 1)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .map_or(0.0, |value| value / 2.0)
}

fn copper(item: &Expr) -> Option<Copper> {
    match item.head()? {
        "segment" | "arc" => Some(Copper::Track {
            ends: [point(item.child("start")?)?, point(item.child("end")?)?],
            layer: form_atom(item, "layer", 1)?.to_string(),
            half: half(item, "width"),
        }),
        "via" => Some(Copper::Via {
            at: point(item.child("at")?)?,
            half: half(item, "size"),
        }),
        _ => None,
    }
}

/// Whether `point` lies on the segment from `a` to `b` (within
/// `ON_TRACK` of its line, between its ends).
fn on_segment(point: Point, [a, b]: [Point; 2]) -> bool {
    let (dx, dy) = ((b[0] - a[0]) as f64, (b[1] - a[1]) as f64);
    let length = dx.hypot(dy);
    if length == 0.0 {
        return point == a;
    }
    let (px, py) = ((point[0] - a[0]) as f64, (point[1] - a[1]) as f64);
    let along = (px * dx + py * dy) / length;
    let across = (px * dy - py * dx).abs() / length;
    across <= ON_TRACK as f64 && along >= -(ON_TRACK as f64) && along <= length + ON_TRACK as f64
}

/// How many of `items` lie on a pad of another net (`pads` with `own`
/// false).
pub(super) fn crossed(items: &[&Expr], pads: &[PadArea]) -> usize {
    items
        .iter()
        .filter_map(|item| copper(item))
        .filter(|item| pads.iter().any(|pad| !pad.own && pad.under(item)))
        .count()
}

/// The items of `items` (a net's prior tracks, arcs and vias) that do not
/// hang once the net's pads are the current ones (`pads`, the board's
/// pads with whether each is the net's), how many were taken away, and
/// how many of those because they lay on another net's pad. `gone` are
/// the net's pads of the prior board that are no longer where they were.
/// `zone_layers` names the layers the net has a pour on. An item that
/// cannot be read is kept out.
pub(super) fn keep_anchored<'a>(
    items: &[&'a Expr],
    pads: &[PadArea],
    zone_layers: &BTreeSet<String>,
    gone: &[PadArea],
) -> (Vec<&'a Expr>, usize, usize) {
    let read: Vec<Option<Copper>> = items.iter().map(|item| copper(item)).collect();
    let mut kept: Vec<bool> = read.iter().map(Option::is_some).collect();
    // Copper that lies on another net's pad.
    let mut crossed = 0;
    for (index, item) in read.iter().enumerate() {
        if let Some(item) = item
            && pads.iter().any(|pad| !pad.own && pad.under(item))
        {
            kept[index] = false;
            crossed += 1;
        }
    }
    loop {
        let mut removed = false;
        for index in 0..read.len() {
            if !kept[index] {
                continue;
            }
            let anchored = match read[index].as_ref().expect("kept items are read") {
                Copper::Track { ends, layer, .. } => ends.iter().all(|end| {
                    (zone_layers.contains(layer)
                        && !gone.iter().any(|pad| pad.holds(*end, Some(layer))))
                        || pads
                            .iter()
                            .any(|pad| pad.own && pad.holds(*end, Some(layer)))
                        || read.iter().enumerate().any(|(other, item)| {
                            other != index
                                && kept[other]
                                && match item.as_ref().expect("kept items are read") {
                                    Copper::Track {
                                        ends: theirs,
                                        layer: their_layer,
                                        ..
                                    } => their_layer == layer && on_segment(*end, *theirs),
                                    Copper::Via { at, .. } => at == end,
                                }
                        })
                }),
                Copper::Via { at, .. } => {
                    let tracks = read
                        .iter()
                        .enumerate()
                        .filter(|(other, item)| {
                            *other != index
                                && kept[*other]
                                && matches!(item, Some(Copper::Track { ends, .. }) if on_segment(*at, *ends))
                        })
                        .count();
                    let pad = pads.iter().any(|pad| pad.own && pad.holds(*at, None));
                    tracks + usize::from(pad) + usize::from(!zone_layers.is_empty()) >= 2
                }
            };
            if !anchored {
                kept[index] = false;
                removed = true;
            }
        }
        if !removed {
            break;
        }
    }
    let retained: Vec<&Expr> = items
        .iter()
        .zip(&kept)
        .filter_map(|(item, kept)| kept.then_some(*item))
        .collect();
    let pruned = items.len() - retained.len();
    (retained, pruned, crossed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcb_kicad_file::kicad_sexpr::parse;

    fn pad(x: f64, y: f64, own: bool) -> PadArea {
        PadArea {
            bounds: [x - 0.5, y - 0.5, x + 0.5, y + 0.5],
            layers: vec!["F.Cu".into()],
            own,
            shape: None,
        }
    }

    fn track(a: [f64; 2], b: [f64; 2], layer: &str) -> Expr {
        parse(&format!(
            r#"(segment (start {} {}) (end {} {}) (width 0.2) (layer "{layer}") (net "N"))"#,
            a[0], a[1], b[0], b[1]
        ))
        .unwrap()
    }

    fn via(at: [f64; 2]) -> Expr {
        parse(&format!(
            r#"(via (at {} {}) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net "N"))"#,
            at[0], at[1]
        ))
        .unwrap()
    }

    /// A trunk from pad A to pad B with a tee to pad C, and from the tee's
    /// branch a via down and a track on the back to pad D (through hole).
    fn tree() -> Vec<Expr> {
        vec![
            track([0.0, 0.0], [10.0, 0.0], "F.Cu"), // 0: A to B, the trunk
            track([5.0, 0.0], [5.0, 4.0], "F.Cu"),  // 1: tee up
            track([5.0, 4.0], [5.0, 8.0], "F.Cu"),  // 2: on to C
            via([5.0, 4.0]),                        // 3
            track([5.0, 4.0], [12.0, 4.0], "B.Cu"), // 4: to D on the back
        ]
    }

    fn pads(c: [f64; 2]) -> Vec<PadArea> {
        vec![
            pad(0.0, 0.0, true),
            pad(10.0, 0.0, true),
            pad(c[0], c[1], true),
            PadArea {
                layers: vec!["*.Cu".into()],
                ..pad(12.0, 4.0, true)
            },
        ]
    }

    #[test]
    fn a_net_whose_pads_all_stayed_keeps_everything() {
        let items = tree();
        let items: Vec<&Expr> = items.iter().collect();
        let (kept, pruned, _) = keep_anchored(&items, &pads([5.0, 8.0]), &BTreeSet::new(), &[]);
        assert_eq!((kept.len(), pruned), (5, 0));
    }

    #[test]
    fn a_moved_pad_costs_its_branch_up_to_the_junction_and_nothing_else() {
        let items = tree();
        let refs: Vec<&Expr> = items.iter().collect();
        // C moved away: only the track to it hangs; the via still joins
        // the tee and the back track.
        let (kept, pruned, _) = keep_anchored(&refs, &pads([20.0, 20.0]), &BTreeSet::new(), &[]);
        assert_eq!(pruned, 1);
        assert!(!kept.iter().any(|item| std::ptr::eq(*item, &items[2])));
        // D moved away too: the back track hangs, then the via (one track
        // left at it), then the tee, and the trunk stays.
        let mut without_d = pads([20.0, 20.0]);
        without_d.pop();
        let (kept, pruned, _) = keep_anchored(&refs, &without_d, &BTreeSet::new(), &[]);
        assert_eq!(pruned, 4);
        assert!(std::ptr::eq(kept[0], &items[0]));
    }

    #[test]
    fn a_pour_anchors_a_via_and_a_track_end_on_its_layer() {
        // A pad, a short track and a via into a plane: nothing else at
        // the via. Without the plane the pair hangs; with it both stay.
        let items = [track([0.0, 0.0], [2.0, 0.0], "F.Cu"), via([2.0, 0.0])];
        let refs: Vec<&Expr> = items.iter().collect();
        let own = [pad(0.0, 0.0, true)];
        assert_eq!(keep_anchored(&refs, &own, &BTreeSet::new(), &[]).1, 2);
        let plane = BTreeSet::from(["In1.Cu".to_string()]);
        assert_eq!(keep_anchored(&refs, &own, &plane, &[]).1, 0);
        // A track into a pad that is gone, on a layer with the net's
        // pour: it led to the pad, and goes; one that ends in the open
        // pour stays.
        let stub = [track([0.0, 0.0], [3.0, 0.0], "F.Cu")];
        let refs: Vec<&Expr> = stub.iter().collect();
        let front = BTreeSet::from(["F.Cu".to_string()]);
        assert_eq!(keep_anchored(&refs, &own, &front, &[]).1, 0);
        assert_eq!(
            keep_anchored(&refs, &own, &front, &[pad(3.0, 0.0, true)]).1,
            1
        );
    }

    #[test]
    fn a_track_under_another_nets_pad_is_cut_out_and_the_rest_stays_anchored() {
        // A to B straight, in three pieces; a pad of another net (a part
        // moved there) lies on the middle piece, nowhere near an end.
        let items = [
            track([0.0, 0.0], [4.0, 0.0], "F.Cu"),
            track([4.0, 0.0], [6.0, 0.0], "F.Cu"),
            track([6.0, 0.0], [10.0, 0.0], "F.Cu"),
        ];
        let refs: Vec<&Expr> = items.iter().collect();
        let foreign = PadArea {
            shape: Some(pcb_router::geometry::Shape::Circle {
                center: [5.0, 0.2],
                radius: 0.3,
            }),
            ..pad(5.0, 0.2, false)
        };
        let now = [pad(0.0, 0.0, true), pad(10.0, 0.0, true), foreign];
        let (kept, pruned, crossed) = keep_anchored(&refs, &now, &BTreeSet::new(), &[]);
        // The piece under the pad goes; the two others each hang on it
        // at one end, so they go too: nothing joins A or B to anything.
        assert_eq!((kept.len(), pruned, crossed), (0, 3, 1));
        // With a branch that still joins two pads, that branch stays.
        let more = [
            track([0.0, 0.0], [4.0, 0.0], "F.Cu"),
            track([4.0, 0.0], [6.0, 0.0], "F.Cu"),
            track([6.0, 0.0], [10.0, 0.0], "F.Cu"),
            track([2.0, 0.0], [2.0, 5.0], "F.Cu"),
        ];
        let refs: Vec<&Expr> = more.iter().collect();
        let now = [
            pad(0.0, 0.0, true),
            pad(10.0, 0.0, true),
            pad(2.0, 5.0, true),
            PadArea {
                shape: Some(pcb_router::geometry::Shape::Circle {
                    center: [5.0, 0.2],
                    radius: 0.3,
                }),
                ..pad(5.0, 0.2, false)
            },
        ];
        let (kept, pruned, crossed) = keep_anchored(&refs, &now, &BTreeSet::new(), &[]);
        // A's piece ends on nothing at (4, 0) now: it goes, and the tee
        // that ended on it. B's piece goes. Only what joins two pads
        // without the cut piece would stay, and nothing does here.
        assert_eq!(crossed, 1);
        assert_eq!(kept.len() + pruned, 4);
        // A pad a clearance away from the track cuts nothing.
        let beside = [
            pad(0.0, 0.0, true),
            pad(10.0, 0.0, true),
            PadArea {
                shape: Some(pcb_router::geometry::Shape::Circle {
                    center: [5.0, 0.6],
                    radius: 0.3,
                }),
                ..pad(5.0, 0.6, false)
            },
        ];
        let refs: Vec<&Expr> = items.iter().collect();
        assert_eq!(
            keep_anchored(&refs, &beside, &BTreeSet::new(), &[]),
            (refs.clone(), 0, 0)
        );
    }

    #[test]
    fn copper_that_ends_in_another_nets_pad_goes_with_what_hangs_on_it() {
        let items = tree();
        let refs: Vec<&Expr> = items.iter().collect();
        // Where C was, a pad of another net now lies.
        let mut now = pads([20.0, 20.0]);
        now.push(pad(5.0, 8.0, false));
        let (kept, pruned, _) = keep_anchored(&refs, &now, &BTreeSet::new(), &[]);
        assert_eq!(pruned, 1);
        assert_eq!(kept.len(), 4);
    }
}
