// Copyright (C) 2026 Florian Loitsch.

//! A pair's skew along its paths. Where a net joins more than two pads (a
//! USB-C receptacle's two rows, a protection array in the line, a branch to
//! a third part) the sum of its tracks counts the branches too, and two
//! such sums a few millimetres apart say nothing about the lengths the
//! signal runs. Here each net is measured from part to part.

use super::pair_pass::tracks_of;
use super::*;
use pcb_kicad_file::footprint_bodies::pad_boxes;
use pcb_kicad_file::kicad_nets::node_net;

/// Points nearer than this are one, in millimetres.
const SAME: f64 = 1.0e-3;

/// Ways between parts (their indices among the board's footprints), in
/// millimetres.
type Ways = BTreeMap<(usize, usize), f64>;

/// The parts `net` joins, and the shortest way along its tracks between
/// each two of them. Copper inside a pad or a via is no length. Parts
/// whose tracks only overlap, without a common point, or that a pour
/// joins, have no way.
fn part_paths(pcb: &Expr, net: &str) -> (BTreeSet<usize>, Ways) {
    let tracks = tracks_of(pcb, net);
    let mut nodes: Vec<(&str, [f64; 2])> = Vec::new();
    let distance = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    for (layer, start, end, _) in &tracks {
        for at in [*start, *end] {
            if !nodes
                .iter()
                .any(|(known, point)| *known == layer.as_str() && distance(*point, at) < SAME)
            {
                nodes.push((layer.as_str(), at));
            }
        }
    }
    let mut edges: Vec<Vec<(usize, f64)>> = vec![Vec::new(); nodes.len()];
    let mut join = |a: usize, b: usize, long: f64| {
        edges[a].push((b, long));
        edges[b].push((a, long));
    };
    // A track joins the points that lie on it, in their order.
    for (layer, start, end, _) in &tracks {
        let mut on: Vec<(f64, usize)> = nodes
            .iter()
            .enumerate()
            .filter(|(_, (known, at))| {
                *known == layer.as_str()
                    && pcb_router::geometry::point_segment_distance(*at, *start, *end) < SAME
            })
            .map(|(index, (_, at))| (distance(*start, *at), index))
            .collect();
        on.sort_by(|a, b| a.0.total_cmp(&b.0));
        for two in on.windows(2) {
            join(two[0].1, two[1].1, two[1].0 - two[0].0);
        }
    }
    let mut join_all = |members: &[usize]| {
        for two in members.windows(2) {
            join(two[0], two[1], 0.0);
        }
    };
    for via in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("via") && node_net(item) == Some(net))
    {
        let (Ok(at), Some(size)) = (
            form_xy(via, "at"),
            form_atom(via, "size", 1).and_then(|size| size.parse::<f64>().ok()),
        ) else {
            continue;
        };
        let members: Vec<usize> = (0..nodes.len())
            .filter(|index| distance(nodes[*index].1, at) <= size / 2.0)
            .collect();
        join_all(&members);
    }
    // The parts' points: the tracks' ends in their pads.
    let mut parts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (part, footprint) in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
        .enumerate()
    {
        for (bounds, layers, _, pad_net) in pad_boxes(footprint).unwrap_or_default() {
            if pad_net.as_deref() != Some(net) {
                continue;
            }
            let members: Vec<usize> = (0..nodes.len())
                .filter(|index| {
                    let (layer, at) = nodes[*index];
                    at[0] >= bounds[0] - SAME
                        && at[1] >= bounds[1] - SAME
                        && at[0] <= bounds[2] + SAME
                        && at[1] <= bounds[3] + SAME
                        && layers.iter().any(|on| {
                            on == layer
                                || on == "*.Cu"
                                || (on == "F&B.Cu" && matches!(layer, "F.Cu" | "B.Cu"))
                        })
                })
                .collect();
            join_all(&members);
            parts.entry(part).or_default().extend(members);
        }
    }
    let mut paths = Ways::new();
    for (&from, starts) in &parts {
        let mut reached = vec![f64::INFINITY; nodes.len()];
        for &start in starts {
            reached[start] = 0.0;
        }
        let mut open = vec![true; nodes.len()];
        while let Some(at) = (0..nodes.len())
            .filter(|index| open[*index] && reached[*index].is_finite())
            .min_by(|a, b| reached[*a].total_cmp(&reached[*b]))
        {
            open[at] = false;
            for &(next, long) in &edges[at] {
                reached[next] = reached[next].min(reached[at] + long);
            }
        }
        for (&to, ends) in parts.range(from + 1..) {
            let long = ends
                .iter()
                .map(|end| reached[*end])
                .fold(f64::INFINITY, f64::min);
            if long.is_finite() {
                paths.insert((from, to), long);
            }
        }
    }
    (parts.into_keys().collect(), paths)
}

/// The largest difference of the two nets' ways between two parts both
/// join. `None` where they have no two parts in common (each net ends at a
/// series part of its own), or a way of one could not be followed.
pub(super) fn path_skew(pcb: &Expr, positive: &str, negative: &str) -> Option<f64> {
    let (parts_p, p) = part_paths(pcb, positive);
    let (parts_n, n) = part_paths(pcb, negative);
    let common: Vec<usize> = parts_p.intersection(&parts_n).copied().collect();
    let mut largest = None;
    for (index, from) in common.iter().enumerate() {
        for to in &common[index + 1..] {
            let skew = (p.get(&(*from, *to))? - n.get(&(*from, *to))?).abs();
            largest = Some(skew.max(largest.unwrap_or(0.0)));
        }
    }
    largest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part with one pad of `net` at each of `pads`.
    fn part(net: &str, at: &[[f64; 2]]) -> String {
        let pads: String = at
            .iter()
            .enumerate()
            .map(|(index, [x, y])| {
                format!(
                    "(pad \"{index}\" smd rect (at {x} {y}) (size 0.6 0.6) (layers \"F.Cu\") (net \"{net}\"))"
                )
            })
            .collect();
        format!("(footprint \"x\" (layer \"F.Cu\") (at 0 0) {pads})")
    }

    fn track(net: &str, layer: &str, a: [f64; 2], b: [f64; 2]) -> String {
        format!(
            "(segment (start {} {}) (end {} {}) (width 0.2) (layer \"{layer}\") (net \"{net}\"))",
            a[0], a[1], b[0], b[1]
        )
    }

    /// Two parts that both nets join: the first with D+ at two pads.
    fn board(copper: &str) -> Expr {
        let both = |p: &[[f64; 2]], n: &[[f64; 2]]| {
            let (p, n) = (part("D+", p), part("D-", n));
            // One footprint with the pads of both.
            let pads = n.split_once("(at 0 0) ").unwrap().1;
            format!("{} {pads}", p.strip_suffix(')').unwrap())
        };
        parse(&format!(
            "(kicad_pcb {} {} {copper})",
            both(&[[0.0, 0.0], [0.0, 5.0]], &[[0.0, 1.0]]),
            both(&[[20.0, 0.0]], &[[20.0, 1.0]]),
        ))
        .unwrap()
    }

    #[test]
    fn a_branch_to_a_second_pad_is_no_skew() {
        let run = [
            track("D+", "F.Cu", [0.0, 0.0], [20.0, 0.0]),
            track("D-", "F.Cu", [0.0, 1.0], [20.0, 1.0]),
        ]
        .concat();
        // The second pad's branch joins the run in its middle.
        let branch = [
            track("D+", "F.Cu", [0.0, 5.0], [10.0, 5.0]),
            track("D+", "F.Cu", [10.0, 5.0], [10.0, 0.0]),
        ]
        .concat();
        let skew = path_skew(&board(&format!("{run}{branch}")), "D+", "D-").unwrap();
        assert!(skew < 1.0e-6, "{skew}");
    }

    #[test]
    fn a_detour_through_a_via_counts() {
        let copper = [
            track("D-", "F.Cu", [0.0, 1.0], [20.0, 1.0]),
            track("D+", "F.Cu", [0.0, 0.0], [0.0, -3.0]),
            "(via (at 0 -3) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net \"D+\"))".into(),
            track("D+", "B.Cu", [0.0, -3.0], [20.0, -3.0]),
        ]
        .concat();
        let end = track("D+", "F.Cu", [20.0, -3.0], [20.0, 0.0]);
        // Without the second via the way cannot be followed.
        assert_eq!(
            path_skew(&board(&format!("{copper}{end}")), "D+", "D-"),
            None
        );
        let via = "(via (at 20 -3) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net \"D+\"))";
        let skew = path_skew(&board(&format!("{copper}{end}{via}")), "D+", "D-").unwrap();
        assert!((skew - 6.0).abs() < 1.0e-6, "{skew}");
    }

    #[test]
    fn nets_without_two_parts_in_common_have_no_path_skew() {
        let pcb = parse(&format!(
            "(kicad_pcb {} {} {} {} {} {})",
            part("D+", &[[0.0, 0.0]]),
            part("D+", &[[9.0, 0.0]]),
            part("D-", &[[0.0, 1.0]]),
            part("D-", &[[9.0, 1.0]]),
            track("D+", "F.Cu", [0.0, 0.0], [9.0, 0.0]),
            track("D-", "F.Cu", [0.0, 1.0], [9.0, 1.0]),
        ))
        .unwrap();
        assert_eq!(path_skew(&pcb, "D+", "D-"), None);
    }
}
