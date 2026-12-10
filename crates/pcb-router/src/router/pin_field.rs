// Copyright (C) 2026 Florian Loitsch.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! The pin field: what a via takes from the pads around it.
//!
//! A via is copper on every layer it pierces, so beside a pad of another
//! net it closes a part of that pad's ways out on all of them at once. A
//! track there takes one layer and the negotiation's present price tells
//! the two nets apart; a via among pins was priced only by the pours it
//! happened to pierce (docs/experiments/supply-planes.md, "The fifth
//! round"). The field gives that price a source of its own: per node, the
//! pads' exits a via standing there would take.
//!
//! For a pad at the distance `d` (the via's centre to the pad's copper) a
//! via keeps another net's track centre `keep` away from its own centre
//! (its ring, the clearance and half a track, of the pad's class); seen
//! from the pad that disc covers the angle `2 asin(keep / d)`, and the
//! share of the pad's directions it takes is `asin(keep / d) / pi` (a half
//! when the disc reaches the pad). A node's field is the sum of the shares
//! over the pads of routed nets, and a via of another net there costs
//! `1 + PIN_FIELD_COST * field` times its price.

use super::*;

/// What a via pays per pad whose exits it takes completely, in vias: the
/// pad's net then needs a via of its own to leave on another layer, and
/// the room for it beside the pad, which is one more via's worth.
pub(super) const PIN_FIELD_COST: f32 = 2.0;

/// The field's reach around a pad, in keep-out radii. At four the share
/// is `asin(1/4) / pi`, a twelfth of the pad's directions: beyond it a
/// via is one obstacle among the board's others.
const PIN_FIELD_REACH: f64 = 4.0;

/// The field's unit: a 32nd of a pad's directions.
const UNIT: f32 = 32.0;

/// The bit of `Router::via_marks` for a node in the pin field.
pub(super) const VIA_MARK_PIN_FIELD: u8 = 4;

impl Router {
    /// Sets `pin_field` and its bit of `via_marks` from the board's pads
    /// (after `mark_via_cells`, which builds the marks anew): the pads of
    /// nets with at least two terminals, less those that join a pour and
    /// need no way out. Nothing on a single layer (no vias). Returns the
    /// nodes visited.
    pub(super) fn mark_pin_field(&mut self) -> u64 {
        self.pin_field = Vec::new();
        if self.board.layer_count < 2 {
            return 0;
        }
        let cells = self.grid.cells();
        let mut field = vec![0u64; cells];
        // One net's shares, and the nodes they lie on.
        let mut shares = vec![0f32; cells];
        let mut touched: Vec<u32> = Vec::new();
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
            if keep <= 0.0 {
                continue;
            }
            let reach = PIN_FIELD_REACH * keep;
            let state = &self.nets[net];
            for (index, terminal) in description.terminals.iter().enumerate() {
                if state.on_plane.get(index).copied().unwrap_or(false) {
                    continue;
                }
                let shape = &self.board.obstacles[terminal.pad].shape;
                let Some((x0, y0, x1, y1)) = self.grid.node_range(shape.aabb().inflated(reach))
                else {
                    continue;
                };
                work += ((x1 - x0 + 1) * (y1 - y0 + 1)) as u64;
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let distance = shape.distance_to_point(self.grid.center(x, y));
                        if distance > reach {
                            continue;
                        }
                        let share = if distance <= keep {
                            0.5
                        } else {
                            ((keep / distance).asin() / std::f64::consts::PI) as f32
                        };
                        let cell = self.grid.index(x, y);
                        if shares[cell] == 0.0 {
                            touched.push(cell as u32);
                        }
                        shares[cell] += share;
                    }
                }
            }
            let owner = crate::grid::owner16(net as NetId) as u64;
            for &cell in &touched {
                let cell = cell as usize;
                let share = ((shares[cell] * UNIT).round() as u64).min(255);
                shares[cell] = 0.0;
                if share == 0 {
                    continue;
                }
                let packed = field[cell];
                let sum = ((packed & 0xff) + share).min(255);
                let (first, second) = (packed >> 24 & 0xff, packed >> 48 & 0xff);
                // The two nets with the largest shares, the earlier net
                // first among equals.
                let nets = if share > first {
                    owner << 8 | share << 24 | (packed >> 8 & 0xff_ffff) << 32
                } else if share > second {
                    (packed & 0xffff_ff00) | owner << 32 | share << 48
                } else {
                    packed & !0xff
                };
                field[cell] = nets | sum;
            }
            touched.clear();
        }
        if field.iter().all(|packed| *packed == 0) {
            return work;
        }
        for (mark, packed) in self.via_marks.iter_mut().zip(&field) {
            if *packed != 0 {
                *mark |= VIA_MARK_PIN_FIELD;
            }
        }
        self.pin_field = field;
        work
    }

    /// The pin field at `cell` for a via of the net `own` (an `owner`), in
    /// pads: the sum of the shares less the net's own (exact where the net
    /// is one of the two with the largest shares there; a via beside its
    /// own pad takes nothing from it).
    #[inline]
    pub(super) fn pin_field_at(&self, cell: usize, own: u32) -> f32 {
        let Some(&packed) = self.pin_field.get(cell) else {
            return 0.0;
        };
        let mut sum = (packed & 0xff) as u32;
        if (packed >> 8 & 0xffff) as u32 == own {
            sum = sum.saturating_sub((packed >> 24 & 0xff) as u32);
        } else if (packed >> 32 & 0xffff) as u32 == own {
            sum = sum.saturating_sub((packed >> 48 & 0xff) as u32);
        }
        sum as f32 / UNIT
    }

    /// What a via of the net `own` at `cell` pays for the pin field: the
    /// factor on its price.
    #[inline]
    pub(super) fn pin_field_factor(&self, cell: usize, own: u32) -> f32 {
        1.0 + self.pin_field_cost * self.pin_field_at(cell, own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Net, Obstacle, ObstacleKind, RuleClass, Terminal};
    use crate::geometry::Shape;

    const BACK: u32 = 2;

    /// A pin row on the back (five pads at x = 15, 1 mm apart, the middle
    /// one the signal's, the others four nets that leave to pads at
    /// x = 19) and the signal's other pad on the front at x = 2: the
    /// signal needs one via on its way, and along the front (whose
    /// direction the way has) the cheapest place for it is at its own pad,
    /// between the row's pins.
    fn pin_row() -> Board {
        let mut obstacles = Vec::new();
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
        let mut nets = vec![Net {
            name: "S".into(),
            class: 0,
            terminals: vec![
                pad([2.0, 5.0], 0, 1, "S.0"),
                pad([15.0, 5.0], 0, BACK, "S.1"),
            ],
        }];
        for (index, y) in [3.0, 4.0, 6.0, 7.0].into_iter().enumerate() {
            let net = index as NetId + 1;
            nets.push(Net {
                name: format!("N{index}"),
                class: 0,
                terminals: vec![
                    pad([15.0, y], net, BACK, &format!("N{index}.0")),
                    pad([19.0, y], net, BACK, &format!("N{index}.1")),
                ],
            });
        }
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

    /// The field of the other nets' pads at the signal's vias.
    fn field_at_vias(router: &Router, result: &RoutingResult) -> Vec<f32> {
        result.routes[0]
            .vias
            .iter()
            .map(|via| {
                let cell = router.grid.nearest_node(via.at).unwrap();
                router.pin_field_at(cell, crate::grid::owner(0))
            })
            .collect()
    }

    #[test]
    fn the_field_is_the_share_of_the_pads_directions_a_via_takes() {
        let router = Router::new(&pin_row(), &config());
        let at = |x: f64, y: f64, net: NetId| {
            let cell = router.grid.nearest_node([x, y]).unwrap();
            router.pin_field_at(cell, crate::grid::owner(net))
        };
        // keep = 0.25 + 0.15 + 0.1 = 0.5 mm, the reach 2 mm.
        // Far from every pad: nothing.
        assert_eq!(at(8.0, 5.0, 0), 0.0);
        // 1 mm left of N1's pad (its edge at x = 14.7): asin(0.5 / 1) / pi,
        // a sixth of N1's directions; N0's pad and the signal's, 1 mm
        // above and below, are 1.28 mm from the node (0.128 each), N2's
        // is beyond the reach.
        let for_another = at(13.7, 4.0, 9);
        assert!((for_another - (1.0 / 6.0 + 2.0 * 0.128)).abs() < 0.05);
        // The signal's via pays nothing for its own pad, N1's nothing for
        // N1's.
        assert!((for_another - at(13.7, 4.0, 0) - 0.128).abs() < 0.04);
        assert!((for_another - at(13.7, 4.0, 2) - 1.0 / 6.0).abs() < 0.04);
        // Between two pins of the row the via takes half of each.
        assert!(at(15.0, 3.5, 9) >= 1.0);
    }

    #[test]
    fn a_via_stays_out_of_a_pin_field_when_a_way_around_exists() {
        let board = pin_row();
        let mut router = Router::new(&board, &config());
        let result = router.run_in_place();
        assert!(
            result
                .status
                .iter()
                .all(|status| matches!(status, NetStatus::Routed))
        );
        let fields = field_at_vias(&router, &result);
        assert_eq!(fields.len(), 1, "{:?}", result.routes[0].vias);
        // Outside the reach of the row's other pads, or all but.
        assert!(fields[0] < 0.2, "{fields:?} {:?}", result.routes[0].vias);

        // Without the price the via stands at the signal's pad, where it
        // takes more than half a pad's exits from the pins beside it.
        let mut router = Router::new(&board, &config());
        router.pin_field_cost = 0.0;
        let result = router.run_in_place();
        let fields = field_at_vias(&router, &result);
        assert_eq!(fields.len(), 1, "{:?}", result.routes[0].vias);
        assert!(fields[0] > 0.5, "{fields:?} {:?}", result.routes[0].vias);
    }
}
