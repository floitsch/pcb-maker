// Copyright (C) 2026 Florian Loitsch.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! The pin field: what a via takes from the contested pads around it.
//!
//! A via is copper on every layer it pierces, so beside a pad of another
//! net it closes a part of that pad's ways out on all of them at once. A
//! track there takes one layer, and the negotiation's present price and
//! history tell the two nets apart; but a via and a short link among the
//! pins of a part pay the same for the node they share, and the link has
//! no other way while the via has the board. A via among pins was priced
//! only by the pours it happened to pierce
//! (docs/experiments/supply-planes.md, "The fifth round"). The field gives
//! that price a source of its own, on top of the negotiation: where a pad's
//! way out is contested, the vias around it pay for what they take of it.
//!
//! A pad is contested when its net ended the negotiation's last iteration
//! with the terminal open, or in conflict within the pad's reach. For such
//! a pad at the distance `d` (the via's centre to the pad's copper) a via
//! keeps another net's track centre `keep` away from its own centre (its
//! ring, the clearance and half a track, of the pad's class); seen from
//! the pad that disc covers the angle `2 asin(keep / d)`, and the share of
//! the pad's directions it takes is `asin(keep / d) / pi` (a half when the
//! disc reaches the pad). A node's field is the sum of the shares over the
//! contested pads, and a via of another net there costs
//! `1 + PIN_FIELD_COST * field` times its price. Nothing is contested
//! before the first iteration ends, and nothing once a negotiation ends
//! without conflicts: a board that routes without a fight around its pins
//! routes as without the field.

use super::*;

/// What a via pays per contested pad whose exits it takes completely, in
/// vias: the pad's net then needs a via of its own to leave on another
/// layer, and the room for it beside the pad, which is one more via's
/// worth.
pub(super) const PIN_FIELD_COST: f32 = 2.0;

/// The field's reach around a pad, in keep-out radii. At four the share
/// is `asin(1/4) / pi`, a twelfth of the pad's directions: beyond it a
/// via is one obstacle among the board's others. Also how near a pad a
/// conflict of its net contests it.
const PIN_FIELD_REACH: f64 = 4.0;

/// The field's unit: a 32nd of a pad's directions.
const UNIT: f32 = 32.0;

/// The bit of `Router::via_marks` for a node in the pin field.
pub(super) const VIA_MARK_PIN_FIELD: u8 = 4;

impl Router {
    /// Empties the pin field (its nodes' bit of `via_marks` too).
    pub(super) fn clear_pin_field(&mut self) {
        for cell in std::mem::take(&mut self.pin_field_cells) {
            self.pin_field[cell as usize] = 0;
            if let Some(mark) = self.via_marks.get_mut(cell as usize) {
                *mark &= !VIA_MARK_PIN_FIELD;
            }
        }
    }

    /// Sets the pin field from the nets an iteration left in conflict or
    /// incomplete, each with the nodes of its conflicts (`end_iteration`):
    /// the pads of their open terminals and the pads within reach of one
    /// of the net's conflicts, without those that join a pour. Nothing on
    /// a single layer (no vias). Returns the nodes visited.
    pub(super) fn mark_pin_field(&mut self, contested: &[(NetId, Vec<u32>)]) -> u64 {
        self.clear_pin_field();
        if self.board.layer_count < 2 || self.pin_field_cost <= 0.0 {
            return 0;
        }
        let mut work = 0u64;
        // One net's shares by node.
        let mut shares: HashMap<u32, f32> = HashMap::new();
        for (net, conflicts) in contested {
            let net = *net as usize;
            let description = &self.board.nets[net];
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
            let points: Vec<crate::geometry::Point> = conflicts
                .iter()
                .map(|cell| self.grid.center_of(*cell as usize))
                .collect();
            for (index, terminal) in description.terminals.iter().enumerate() {
                if state.on_plane.get(index).copied().unwrap_or(false) {
                    continue;
                }
                let shape = &self.board.obstacles[terminal.pad].shape;
                let bounds = shape.aabb().inflated(reach);
                work += points.len() as u64;
                let open = !state.connected.get(index).copied().unwrap_or(true);
                if !open
                    && !points.iter().any(|point| {
                        point[0] >= bounds.minimum[0]
                            && point[0] <= bounds.maximum[0]
                            && point[1] >= bounds.minimum[1]
                            && point[1] <= bounds.maximum[1]
                            && shape.distance_to_point(*point) <= reach
                    })
                {
                    continue;
                }
                let Some((x0, y0, x1, y1)) = self.grid.node_range(bounds) else {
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
                        *shares.entry(self.grid.index(x, y) as u32).or_insert(0.0) += share;
                    }
                }
            }
            if shares.is_empty() {
                continue;
            }
            if self.pin_field.is_empty() {
                self.pin_field = vec![0u64; self.grid.cells()];
            }
            let owner = crate::grid::owner16(net as NetId) as u64;
            for (cell, share) in shares.drain() {
                let share = ((share * UNIT).round() as u64).min(255);
                if share == 0 {
                    continue;
                }
                let packed = self.pin_field[cell as usize];
                if packed == 0 {
                    self.pin_field_cells.push(cell);
                }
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
                self.pin_field[cell as usize] = nets | sum;
                if let Some(mark) = self.via_marks.get_mut(cell as usize) {
                    *mark |= VIA_MARK_PIN_FIELD;
                }
            }
        }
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

    /// The row's four nets, each with a conflict at its pin: what an
    /// iteration that left them fighting there hands `mark_pin_field`.
    fn row_contested(router: &Router) -> Vec<(NetId, Vec<u32>)> {
        [3.0, 4.0, 6.0, 7.0]
            .into_iter()
            .enumerate()
            .map(|(index, y)| {
                let cell = router.grid.nearest_node([15.5, y]).unwrap() as u32;
                (index as NetId + 1, vec![cell])
            })
            .collect()
    }

    #[test]
    fn the_field_is_the_share_of_the_contested_pads_directions_a_via_takes() {
        let mut router = Router::new(&pin_row(), &config());
        // Routed: no terminal is open.
        router.run_in_place();
        let at = |router: &Router, x: f64, y: f64, net: NetId| {
            let cell = router.grid.nearest_node([x, y]).unwrap();
            router.pin_field_at(cell, crate::grid::owner(net))
        };
        // Nothing is contested after a negotiation without conflicts.
        assert_eq!(at(&router, 15.0, 3.5, 9), 0.0);
        // keep = 0.25 + 0.15 + 0.1 = 0.5 mm, the reach 2 mm. N1 (the pin
        // at y = 4) in conflict 0.2 mm beside its pin and N0 2.5 mm from
        // its own: N1's pin is contested, its far pad and N0's are not.
        let beside = router.grid.nearest_node([15.5, 4.0]).unwrap() as u32;
        let far = router.grid.nearest_node([17.0, 0.5]).unwrap() as u32;
        router.mark_pin_field(&[(1, vec![far]), (2, vec![beside])]);
        // 1 mm left of the pin (its edge at x = 14.7): asin(0.5 / 1) / pi,
        // a sixth of its directions.
        assert!((at(&router, 13.7, 4.0, 9) - 1.0 / 6.0).abs() < 0.02);
        // A via whose keep-out reaches the pad takes half.
        assert_eq!(at(&router, 15.0, 3.5, 9), 0.5);
        // Nothing for the pad's own net, nothing beyond the reach, nothing
        // at the pad the conflict is far from.
        assert_eq!(at(&router, 15.0, 3.5, 2), 0.0);
        assert_eq!(at(&router, 12.6, 4.0, 9), 0.0);
        assert_eq!(at(&router, 19.0, 4.6, 9), 0.0);
        // With N0 in conflict at its pin too, a via between the two pins
        // takes half of each; N0's own pays for N1's half.
        let beside_first = router.grid.nearest_node([15.5, 3.0]).unwrap() as u32;
        router.mark_pin_field(&[(1, vec![beside_first]), (2, vec![beside])]);
        assert_eq!(at(&router, 15.0, 3.5, 9), 1.0);
        assert_eq!(at(&router, 15.0, 3.5, 1), 0.5);
        // The next iteration's end without them: nothing.
        router.mark_pin_field(&[]);
        assert_eq!(at(&router, 15.0, 3.5, 9), 0.0);
        assert!(router.via_marks.iter().all(|mark| mark & VIA_MARK_PIN_FIELD == 0));
    }

    /// The field of the row's contested pins at the signal's vias.
    fn field_at_vias(router: &mut Router, result: &RoutingResult) -> Vec<f32> {
        let contested = row_contested(router);
        router.mark_pin_field(&contested);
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
    fn a_via_stays_out_of_a_contested_pin_field_when_a_way_around_exists() {
        let board = pin_row();
        // The row's nets contested (before anything is routed every
        // terminal is open, so all their pads are): the signal's via stays
        // outside the reach of the row's pins, or all but.
        let mut router = Router::new(&board, &config());
        let contested = row_contested(&router);
        router.mark_pin_field(&contested);
        let result = router.run_in_place();
        assert!(
            result
                .status
                .iter()
                .all(|status| matches!(status, NetStatus::Routed))
        );
        let fields = field_at_vias(&mut router, &result);
        assert_eq!(fields.len(), 1, "{:?}", result.routes[0].vias);
        assert!(fields[0] < 0.2, "{fields:?} {:?}", result.routes[0].vias);

        // Nothing contested (the board routes without a conflict): the via
        // stands at the signal's pad, between the row's pins, where it
        // would take more than half a pad's exits from them.
        let mut router = Router::new(&board, &config());
        let result = router.run_in_place();
        let fields = field_at_vias(&mut router, &result);
        assert_eq!(fields.len(), 1, "{:?}", result.routes[0].vias);
        assert!(fields[0] > 0.5, "{fields:?} {:?}", result.routes[0].vias);
    }
}
