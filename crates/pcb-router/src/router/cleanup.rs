// Copyright (C) 2026 Toit contributors.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! The clean-up: each net rerouted alone, kept when cheaper.

use super::*;

impl Router {
    /// Length plus via cost of a net's branches, in millimetres.
    pub(super) fn geometric_cost(&self, net: NetId) -> f64 {
        self.geometric_cost_of(net, &self.nets[net as usize].branches)
    }

    /// `geometric_cost` of `net` with these branches.
    pub(super) fn geometric_cost_of(&self, net: NetId, branches: &[Branch]) -> f64 {
        let nx = self.grid.nx as i64;
        let mut cost = 0.0;
        let row_costs = if self.cleanup_rows {
            &self.pin_row_cleanup_costs
        } else {
            &self.pin_row_costs
        };
        for branch in branches {
            // The search's pin-row cost, a node in another net's gap
            // (`cleanup_only` gaps too where the search charges them).
            if !self.pin_row_nets.is_empty() {
                cost += branch
                    .nodes
                    .iter()
                    .filter_map(|node| {
                        self.pin_row_foreign_entry(net, node.layer as usize, node.cell as usize)
                    })
                    .map(|gap| row_costs[gap] as f64)
                    .sum::<f64>();
            }
            for pair in branch.nodes.windows(2) {
                if pair[0].cell == pair[1].cell {
                    cost += if self.nets[net as usize].plane.is_empty() {
                        self.config.cleanup_via_cost
                    } else {
                        self.config.plane_via_cost
                    };
                } else {
                    let dx = (pair[0].cell as i64 % nx - pair[1].cell as i64 % nx).abs();
                    let dy = (pair[0].cell as i64 / nx - pair[1].cell as i64 / nx).abs();
                    cost += self.grid.pitch * ((dx * dx + dy * dy) as f64).sqrt();
                }
            }
        }
        cost
    }

    /// Reroutes each complete net alone against all other copper and keeps
    /// the result when it is strictly cheaper. Returns the improvements.
    pub(super) fn clean_up(&mut self, order: &[NetId]) -> usize {
        self.cleanup = true;
        // Not in the via reduction's clean-up: there the wider gaps' charge
        // changed which reroutes were kept and the later rounds' vias
        // (CyberKeeb2040: 134 to 147 after round 1).
        self.cleanup_rows = !self.in_via_reduction;
        let mut improvements = 0;
        let mut pour_stranded = self
            .config
            .pour_aware_polish
            .then(|| self.pour_stranded())
            .filter(|counts| !counts.is_empty());
        let mut pour_check_seconds = 0.0;
        let mut pour_rejected = 0;
        let mut pour_analyses = 0usize;
        let (pour_nets, pour_bounds) = if pour_stranded.is_some() {
            let nets = self.pour_net_ids();
            let bounds: Vec<_> = nets
                .iter()
                .map(|net| self.plane_layer_bounds(*net))
                .collect();
            (nets, bounds)
        } else {
            (Vec::new(), Vec::new())
        };
        // How far a stamp reaches from its node, generously: the widest
        // via and track of any class with the largest clearances, twice.
        let pour_reach = {
            let widest = self
                .board
                .classes
                .iter()
                .map(|class| class.via_diameter + class.trace_width + class.clearance)
                .fold(0.0f64, f64::max)
                + self.board.hole_clearance.max(self.board.hole_to_hole);
            (2.0 * widest / self.grid.steps().0).ceil() as usize + 3
        };
        let started = self.clock();
        let pour_work_before = self.pour_work_seconds();
        let budget = self
            .config
            .cleanup_seconds
            .min((2.5 * self.negotiation_seconds).max(15.0));
        'passes: for _ in 0..self.config.cleanup_passes {
            let mut improved = false;
            let complete: Vec<NetId> = order
                .iter()
                .copied()
                .filter(|net| self.nets[*net as usize].complete)
                .collect();
            // Nets whose windows do not overlap are cleaned up at once; a
            // new route that leaves its window is not kept.
            let batches: Vec<Vec<NetId>> = if self.config.parallel {
                self.batches(&complete, 1.0)
            } else {
                complete.iter().map(|net| vec![*net]).collect()
            };
            for batch in batches {
                if self.spent(&started, budget) {
                    if self.config.verbose {
                        eprintln!("clean-up budget of {budget:.0} s used");
                    }
                    break 'passes;
                }
                let before: Vec<f64> = batch.iter().map(|net| self.geometric_cost(*net)).collect();
                let saved: Vec<Vec<Branch>> = batch
                    .iter()
                    .map(|net| self.nets[*net as usize].branches.clone())
                    .collect();
                for net in &batch {
                    self.rip_up(*net);
                }
                self.refresh_sever();
                let mut inside = vec![true; batch.len()];
                if batch.len() == 1 {
                    self.route_net_seq(batch[0], 0.0, true, 1.0);
                } else {
                    let pool = self.lend_scratches();
                    let this: &Self = self;
                    let routed: Vec<(NetState, bool, u64)> = batch
                        .par_iter()
                        .map(|net| {
                            pool.with(|scratch| {
                                let mut net_state = this.nets[*net as usize].clone();
                                if !net_state.stamped.is_empty() {
                                    this.mask_own(scratch, *net, &net_state);
                                }
                                let before = scratch.expansions;
                                this.route_net(scratch, *net, &mut net_state, 0.0, true, 1.0);
                                let expansions = scratch.expansions - before;
                                scratch.unmask_own();
                                // Batch windows are kept two tiles apart:
                                // routes inside their own window stay clear
                                // of each other.
                                let window = this.window(*net, 1.0);
                                let within = net_state
                                    .branches
                                    .iter()
                                    .flat_map(|branch| &branch.nodes)
                                    .all(|node| {
                                        let (x, y) = this.grid.xy(node.cell as usize);
                                        x >= window.0
                                            && x <= window.2
                                            && y >= window.1
                                            && y <= window.3
                                    });
                                (net_state, within, expansions)
                            })
                        })
                        .collect();
                    self.return_scratches(pool);
                    for (index, (net_state, within, expansions)) in routed.into_iter().enumerate() {
                        self.nets[batch[index] as usize] = net_state;
                        inside[index] = within;
                        // The work of the threads counts on the shared clock.
                        self.scratch.expansions += expansions;
                    }
                }
                let mut accepted: Vec<bool> = Vec::with_capacity(batch.len());
                for (index, net) in batch.iter().enumerate() {
                    let state = &self.nets[*net as usize];
                    let better = inside[index]
                        && state.complete
                        && self.geometric_cost(*net) < before[index] - 1.0e-6;
                    if !better {
                        let state = &mut self.nets[*net as usize];
                        state.branches = saved[index].clone();
                        state.connected.fill(true);
                        state.complete = true;
                    }
                    accepted.push(better);
                    self.stamp(*net);
                }
                // A shorter route that cuts a pour's pad off its main piece
                // is no improvement (k30's +5V: 54 pads stranded at the
                // stitching after the polish, 3 without it).
                if let Some(stranded) = pour_stranded.as_mut()
                    && accepted.iter().any(|kept| *kept)
                {
                    let checked = std::time::Instant::now();
                    // Only pour nets whose planes on a changed layer come
                    // within a stamp's reach of copper that changed (track
                    // nodes on their own layer, or changed vias on all
                    // layers) can count otherwise than before; the others
                    // keep their count.
                    let layers = self.board.layer_count;
                    let mut changed: Vec<Option<(usize, usize, usize, usize)>> = vec![None; layers];
                    let expand =
                        |slot: &mut Option<(usize, usize, usize, usize)>, x: usize, y: usize| {
                            *slot = Some(slot.map_or((x, y, x, y), |(x0, y0, x1, y1)| {
                                (x0.min(x), y0.min(y), x1.max(x), y1.max(y))
                            }));
                        };
                    let collect_vias = |branches: &[Branch]| -> Vec<(u32, u8, u8)> {
                        let mut vias: Vec<(u32, u8, u8)> = branches
                            .iter()
                            .flat_map(|branch| branch.nodes.windows(2))
                            .filter(|pair| pair[0].cell == pair[1].cell)
                            .map(|pair| {
                                (
                                    pair[0].cell,
                                    pair[0].layer.min(pair[1].layer),
                                    pair[0].layer.max(pair[1].layer),
                                )
                            })
                            .collect();
                        vias.sort_unstable();
                        vias.dedup();
                        vias
                    };
                    for (index, net) in batch.iter().enumerate() {
                        if !accepted[index] {
                            continue;
                        }
                        let new_branches = &self.nets[*net as usize].branches;
                        for node in saved[index]
                            .iter()
                            .chain(new_branches)
                            .flat_map(|branch| &branch.nodes)
                        {
                            let (x, y) = self.grid.xy(node.cell as usize);
                            expand(&mut changed[node.layer as usize], x, y);
                        }
                        // A via that moved, appeared or disappeared can
                        // punch through every copper layer (through-hole
                        // or blind/buried spans). Unchanged vias leave
                        // inner planes untouched.
                        let old_vias = collect_vias(&saved[index]);
                        let new_vias = collect_vias(new_branches);
                        if old_vias != new_vias {
                            let (mut i, mut j) = (0, 0);
                            while i < old_vias.len() || j < new_vias.len() {
                                let cell = match (old_vias.get(i), new_vias.get(j)) {
                                    (Some(a), Some(b)) if a == b => {
                                        i += 1;
                                        j += 1;
                                        continue;
                                    }
                                    (Some(a), Some(b)) if a < b => {
                                        i += 1;
                                        a.0
                                    }
                                    (_, Some(b)) => {
                                        j += 1;
                                        b.0
                                    }
                                    (Some(a), None) => {
                                        i += 1;
                                        a.0
                                    }
                                    (None, None) => break,
                                };
                                let (x, y) = self.grid.xy(cell as usize);
                                for slot in &mut changed {
                                    expand(slot, x, y);
                                }
                            }
                        }
                    }
                    let now: Vec<usize> = pour_nets
                        .iter()
                        .zip(&pour_bounds)
                        .zip(stranded.iter())
                        .map(|((net, layer_bounds), before)| {
                            let near = batch
                                .iter()
                                .enumerate()
                                .any(|(index, other)| accepted[index] && other == net)
                                || changed.iter().zip(layer_bounds.iter()).any(
                                    |(layer_changed, plane_box)| match (layer_changed, plane_box) {
                                        (Some((x0, y0, x1, y1)), Some((px0, py0, px1, py1))) => {
                                            *x0 <= *px1 + pour_reach
                                                && *px0 <= *x1 + pour_reach
                                                && *y0 <= *py1 + pour_reach
                                                && *py0 <= *y1 + pour_reach
                                        }
                                        _ => false,
                                    },
                                );
                            if near {
                                pour_analyses += 1;
                                self.pour_stranded_of(*net)
                            } else {
                                *before
                            }
                        })
                        .collect();
                    pour_check_seconds += checked.elapsed().as_secs_f64();
                    if now
                        .iter()
                        .zip(stranded.iter())
                        .any(|(now, before)| now > before)
                    {
                        for (index, net) in batch.iter().enumerate() {
                            if accepted[index] {
                                self.unstamp(*net);
                                let state = &mut self.nets[*net as usize];
                                state.branches = saved[index].clone();
                                state.connected.fill(true);
                                state.complete = true;
                                self.stamp(*net);
                                accepted[index] = false;
                            }
                        }
                        pour_rejected += 1;
                    } else {
                        *stranded = now;
                    }
                }
                for kept in accepted {
                    if kept {
                        improved = true;
                        improvements += 1;
                    }
                }
            }
            if !improved {
                break;
            }
        }
        self.cleanup = false;
        self.cleanup_rows = false;
        if self.config.verbose && pour_stranded.is_some() {
            eprintln!(
                "clean-up: {pour_rejected} batches kept out for stranding pour pads, {pour_check_seconds:.1} s of pour checks ({pour_analyses} analyses); {:.1} s of work of a budget of {budget:.0} s, {:.1} s of it pour analyses, in {:.1} s of wall clock",
                self.budget_work() - started.0,
                self.pour_work_seconds() - pour_work_before,
                started.1.elapsed().as_secs_f64()
            );
        }
        improvements
    }
}
