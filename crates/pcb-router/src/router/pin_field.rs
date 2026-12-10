// Copyright (C) 2026 Florian Loitsch.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! The pin field: the short links a via would cut.
//!
//! A via is copper on every layer it pierces. Standing on the straight
//! way between two near pads of another net (a series resistor and its
//! pin, a capacitor and the pin it decouples) it takes that way on all of
//! them at once, and between the pins of a part there is seldom another.
//! A track there takes one layer and the negotiation's present price
//! tells the two nets apart; a via among pins was priced only by the pours
//! it happened to pierce (docs/experiments/supply-planes.md, "The fifth
//! round"). The field gives that price a source of its own: the nodes
//! where a via's keep-out crosses the straight track of a short link,
//! with the link's net. A via of another net there costs
//! `thermal_guard_cost` times its price, as a track that starves another
//! net's thermal spokes does: both take a pad's connection.

use super::*;

/// A link is short up to this many times `via_cost` (as millimetres)
/// between its pads' anchors: at half a via's price (4 mm) the way around
/// over another layer, two vias, costs the link four times its length or
/// more, so the straight track is the only way it has at a price near its
/// own.
pub(super) const SHORT_LINK: f64 = 0.5;

/// The bit of `Router::via_marks` for a node in the pin field.
pub(super) const VIA_MARK_PIN_FIELD: u8 = 4;

/// The second net of a node of `Router::pin_field` that three nets or
/// more have links at: every net's via pays there.
const MANY: u32 = crate::grid::BLOCKED16 as u32;

impl Router {
    /// Sets `pin_field` and its bit of `via_marks` from the board's pads
    /// (after `mark_via_cells`, which builds the marks anew). Per net, the
    /// short links are the edges of the minimum spanning forest over its
    /// terminals' anchors that are no longer than `SHORT_LINK` (the links
    /// a tree of the net has whatever its order), without the terminals
    /// that join a pour and need no track. A link's nodes are those within
    /// the keep-out of its straight track: where a via's centre is nearer
    /// than half its diameter, the clearance and half a track (of the
    /// link's class). Nothing on a single layer (no vias). Returns the
    /// nodes and pairs visited.
    pub(super) fn mark_pin_field(&mut self) -> u64 {
        self.pin_field = Vec::new();
        if self.board.layer_count < 2 || self.pin_field_cost <= 1.0 {
            return 0;
        }
        let short = self.pin_field_reach;
        let mut field: Vec<u32> = Vec::new();
        let mut work = 0u64;
        for (net, description) in self.board.nets.iter().enumerate() {
            if description.terminals.len() < 2
                || net + 2 >= crate::grid::BLOCKED16 as usize
                || description.class >= self.board.classes.len()
            {
                continue;
            }
            let class = &self.board.classes[description.class];
            let keep = class.via_diameter / 2.0 + class.clearance + class.trace_width / 2.0;
            let state = &self.nets[net];
            let anchors: Vec<crate::geometry::Point> = description
                .terminals
                .iter()
                .enumerate()
                .filter(|(index, _)| !state.on_plane.get(*index).copied().unwrap_or(false))
                .map(|(_, terminal)| terminal.anchor)
                .collect();
            let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
            for (a, from) in anchors.iter().enumerate() {
                for (b, to) in anchors.iter().enumerate().skip(a + 1) {
                    let length = (to[0] - from[0]).hypot(to[1] - from[1]);
                    if length <= short && length > 1.0e-9 {
                        pairs.push((length, a, b));
                    }
                }
            }
            work += (anchors.len() * anchors.len() / 2) as u64;
            pairs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let mut tree: Vec<usize> = (0..anchors.len()).collect();
            let owner = crate::grid::owner(net as NetId);
            for (length, a, b) in pairs {
                let root = |tree: &mut Vec<usize>, mut node: usize| {
                    while tree[node] != node {
                        tree[node] = tree[tree[node]];
                        node = tree[node];
                    }
                    node
                };
                let (root_a, root_b) = (root(&mut tree, a), root(&mut tree, b));
                if root_a == root_b {
                    continue;
                }
                tree[root_a] = root_b;
                let (from, to) = (anchors[a], anchors[b]);
                let bounds = crate::geometry::Aabb {
                    minimum: [from[0].min(to[0]), from[1].min(to[1])],
                    maximum: [from[0].max(to[0]), from[1].max(to[1])],
                }
                .inflated(keep);
                let Some((x0, y0, x1, y1)) = self.grid.node_range(bounds) else {
                    continue;
                };
                work += ((x1 - x0 + 1) * (y1 - y0 + 1)) as u64;
                let (ux, uy) = ((to[0] - from[0]) / length, (to[1] - from[1]) / length);
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let point = self.grid.center(x, y);
                        let (px, py) = (point[0] - from[0], point[1] - from[1]);
                        let along = (px * ux + py * uy).clamp(0.0, length);
                        let distance = (px - along * ux).hypot(py - along * uy);
                        if distance >= keep {
                            continue;
                        }
                        if field.is_empty() {
                            field = vec![0u32; self.grid.cells()];
                        }
                        let packed = &mut field[self.grid.index(x, y)];
                        let (first, second) = (*packed & 0xffff, *packed >> 16);
                        if first == 0 {
                            *packed = owner;
                        } else if first != owner && second != owner {
                            *packed = first | (if second == 0 { owner } else { MANY }) << 16;
                        }
                    }
                }
            }
        }
        for (mark, packed) in self.via_marks.iter_mut().zip(&field) {
            if *packed != 0 {
                *mark |= VIA_MARK_PIN_FIELD;
            }
        }
        self.pin_field = field;
        work
    }

    /// Whether a via of the net `own` (an `owner`) at `cell` would cut a
    /// short link of another net.
    #[inline]
    pub(super) fn cuts_a_short_link(&self, cell: usize, own: u32) -> bool {
        let Some(&packed) = self.pin_field.get(cell) else {
            return false;
        };
        // The net's own links alone: a first net that is its own and no
        // second.
        packed != 0 && packed != own
    }

    /// What a via of the net `own` at `cell` pays for the pin field: the
    /// factor on its price.
    #[inline]
    pub(super) fn pin_field_factor(&self, cell: usize, own: u32) -> f32 {
        if self.cuts_a_short_link(cell, own) {
            self.pin_field_cost
        } else {
            1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Net, Obstacle, ObstacleKind, RuleClass, Terminal};
    use crate::geometry::Shape;

    const BACK: u32 = 2;

    /// The signal S from a front pad at (2, 5) to a back pad at (13, 8).
    /// The back pad lies in a channel between two walls of copper (x from
    /// 12.5 to 13.5, y from 5.4 to 9.4), and the net N has a link of 2 mm
    /// on the back across the channel's upper mouth, from (12, 5) to
    /// (14, 5), with a third pad 5 mm away that is no short link. A wall
    /// on the front from y = 5.8 keeps the front's tracks and so the vias
    /// above it. The signal's short way is a via in the upper mouth, on
    /// N's link (N then goes around it); the way around is a via beside
    /// the link and 8 mm more on the back, around a wall and up the
    /// channel from below.
    fn crossing() -> Board {
        let mut obstacles = Vec::new();
        let wall = |center: [f64; 2], half: [f64; 2], layers: u32| Obstacle {
            shape: Shape::rectangle(center, half, 0.0),
            layers,
            kind: ObstacleKind::Copper,
            net: None,
            clearance: 0.0,
            clearance_override: None,
            plated: false,
            blocks_tracks: true,
            blocks_vias: true,
            label: "wall".into(),
        };
        obstacles.push(wall([11.9, 7.4], [0.6, 2.0], BACK));
        obstacles.push(wall([14.1, 7.4], [0.6, 2.0], BACK));
        obstacles.push(wall([10.5, 6.4], [9.0, 0.6], 1));
        let mut pad = |at: [f64; 2], net: NetId, layers: u32, label: &str| {
            obstacles.push(Obstacle {
                shape: Shape::rectangle(at, [0.3, 0.2], 0.0),
                layers,
                kind: ObstacleKind::Copper,
                net: Some(net),
                clearance: 0.0,
                clearance_override: None,
                plated: false,
                blocks_tracks: true,
                blocks_vias: true,
                label: label.into(),
            });
            Terminal {
                anchor: at,
                layers,
                pad: obstacles.len() - 1,
                contact: None,
                label: label.into(),
            }
        };
        let nets = vec![
            Net {
                name: "S".into(),
                class: 0,
                terminals: vec![
                    pad([2.0, 5.0], 0, 1, "S.0"),
                    pad([13.0, 8.0], 0, BACK, "S.1"),
                ],
            },
            Net {
                name: "N".into(),
                class: 0,
                terminals: vec![
                    pad([12.0, 5.0], 1, BACK, "N.0"),
                    pad([14.0, 5.0], 1, BACK, "N.1"),
                    pad([18.0, 2.0], 1, BACK, "N.2"),
                ],
            },
        ];
        Board {
            fixed_pad_route_clearance: Default::default(),
            layer_count: 2,
            outline: vec![[0.0, 0.0], [21.0, 0.0], [21.0, 10.0], [0.0, 10.0]],
            edge_clearance: 0.1,
            hole_clearance: 0.25,
            hole_to_hole: 0.25,
            classes: vec![RuleClass {
                trace_width: 0.2,
                clearance: 0.15,
                via_diameter: 0.5,
                via_drill: 0.3,
                layers: 0,
            }],
            neck_width: 0.2,
            obstacles,
            nets,
            planes: Vec::new(),
            solid_pads: Vec::new(),
            isolated_pads: Vec::new(),
            solid_pad_obstacles: Vec::new(),
            isolated_pad_obstacles: Vec::new(),
            pad_spokes: Default::default(),
            merged_pads: Vec::new(),
            no_via_pads: Vec::new(),
            fill_passes: Vec::new(),
            pin_row_gaps: Vec::new(),
            terminal_copper: Vec::new(),
            attachment: Default::default(),
            via_spans: Vec::new(),
        }
    }

    fn config() -> Config {
        Config {
            pitches: vec![0.1],
            ..Config::default()
        }
    }

    /// Whether each of the signal's vias cuts N's short link.
    fn vias_cutting(router: &Router, result: &RoutingResult) -> Vec<bool> {
        result.routes[0]
            .vias
            .iter()
            .map(|via| {
                let cell = router.grid.nearest_node(via.at).unwrap();
                router.cuts_a_short_link(cell, crate::grid::owner(0))
            })
            .collect()
    }

    #[test]
    fn the_field_is_the_keep_out_of_the_short_links_straight_tracks() {
        let router = Router::new(&crossing(), &config());
        let cuts = |x: f64, y: f64, net: NetId| {
            let cell = router.grid.nearest_node([x, y]).unwrap();
            router.cuts_a_short_link(cell, crate::grid::owner(net))
        };
        // The keep-out is 0.25 + 0.15 + 0.1 = 0.5 mm.
        assert!(cuts(13.0, 5.0, 0));
        assert!(cuts(13.0, 5.4, 0));
        assert!(!cuts(13.0, 5.5, 0));
        assert!(!cuts(13.0, 4.5, 0));
        // Not for the link's own net.
        assert!(!cuts(13.0, 5.0, 1));
        // N.1 to N.2 is 5 mm: no short link (4 mm at a via's price of 8).
        assert!(!cuts(16.0, 3.5, 0));
        // The signal has none either (11.4 mm).
        assert!(!cuts(7.0, 6.4, 1));
    }

    #[test]
    fn a_via_does_not_cut_a_short_link_when_a_way_around_exists() {
        let board = crossing();
        let mut router = Router::new(&board, &config());
        let result = router.run_in_place();
        assert!(
            result
                .status
                .iter()
                .all(|status| matches!(status, NetStatus::Routed))
        );
        let cutting = vias_cutting(&router, &result);
        assert_eq!(cutting, [false], "{:?}", result.routes[0].vias);

        // Without the price the via stands on the link's straight way.
        let mut router = Router::new(&board, &config());
        router.pin_field_cost = 1.0;
        let result = router.run_in_place();
        let cutting = vias_cutting(&router, &result);
        assert_eq!(cutting, [true], "{:?}", result.routes[0].vias);
    }
}
