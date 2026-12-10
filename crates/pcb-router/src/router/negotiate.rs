// Copyright (C) 2026 Toit contributors.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! The negotiation (PathFinder style).

use super::give_up::ProbeRound;
use super::*;

impl Router {
    /// Negotiated congestion over `pending` (which grows to whatever those
    /// nets conflict with) until the board is conflict free or stalls.
    pub(super) fn negotiate(&mut self, order: &[NetId], pending: Vec<NetId>) {
        self.negotiate_from(order, pending, self.config.present_factor as f32);
    }

    /// `negotiate`, with sharing priced at `present` from the start.
    pub(super) fn negotiate_from(&mut self, order: &[NetId], pending: Vec<NetId>, present: f32) {
        let limits = PassLimits {
            started: std::time::Instant::now(),
            expansions_before: self.scratch.expansions,
            used_before: self.negotiation_used(),
        };
        if !self.negotiate_pass(order, pending, present, &limits, false) {
            return;
        }
        // The link probe gave links up (`link_probe_round`): the router is
        // back before its negotiation without them, and the route begins
        // as a fresh router's does, within the limits the probe began in.
        loop {
            let order = self.routing_order();
            let started = std::time::Instant::now();
            self.route_skeletons(&order);
            self.fix_plane_stubs(&order);
            self.profile.prepare += started.elapsed().as_secs_f64();
            let present = self.config.present_factor as f32;
            if !self.negotiate_pass(&order, order.clone(), present, &limits, true) {
                return;
            }
        }
    }

    /// One negotiation (`negotiate_from`) within `limits`; `restarted`:
    /// the route after a link probe, which negotiates at least once as a
    /// fresh router does. Returns whether the link probe asks for the
    /// route to start again (`ProbeRound::Restart`).
    fn negotiate_pass(
        &mut self,
        order: &[NetId],
        mut pending: Vec<NetId>,
        present: f32,
        limits: &PassLimits,
        restarted: bool,
    ) -> bool {
        let PassLimits {
            started,
            expansions_before,
            used_before,
        } = *limits;
        let profile_started = std::time::Instant::now();
        // The via reduction negotiates too: its time is its own phase.
        let nested = self.in_via_reduction;
        let work_before = self.work_seconds();
        let phase_mark = self.phase_mark();
        let mut restart = false;
        let mut present = present;
        let mut best_conflicted = usize::MAX;
        let mut stalled = 0;
        // A cut iteration not finished by `resume` is given up.
        self.cut_iteration = None;
        for state in &mut self.nets {
            state.hopeless_searches = 0;
            state.unreachable.clear();
        }
        // Past the caller's wall-clock deadline a router that has negotiated
        // before (a resume, a move's trial, the via reduction) keeps its
        // routes as they are and goes on to finish: an iteration of a big
        // board takes a minute or more under load, and after the deadline
        // only the result is wanted (PolyKybd left in v16: three trials of
        // 60-200 s each after the deadline, killed at 1800 s). A fresh
        // router still negotiates once: without it there is no board.
        let finishing = self.iterations > 0 && !restarted && self.past_wall_deadline();
        if !nested && !finishing {
            self.begin_link_probe();
        }
        // Why the negotiation ended (`RoutingResult::negotiation_stop`):
        // the iteration cap unless a reason below ends it sooner.
        let mut stop = if finishing {
            "past_wall_deadline"
        } else {
            "iteration_cap"
        };
        if finishing && self.config.verbose {
            eprintln!("negotiation skipped: past the deadline, the routes stay as they are");
        }
        for iteration in 0..if finishing {
            0
        } else {
            self.config.max_iterations
        } {
            self.iterations += 1;
            let growth = 1.0 + iteration as f64 / 6.0;
            let batches = self.batches(&pending, growth);
            if std::env::var_os("PCB_ROUTER_DEBUG").is_some() {
                let sizes: Vec<String> = batches
                    .iter()
                    .map(|members| members.len().to_string())
                    .collect();
                eprintln!(
                    "  {} nets in {} batches: {:?}",
                    pending.len(),
                    batches.len(),
                    sizes
                );
            }
            // The work limits bind between the batches too, from a
            // router's second iteration on (its first is done whatever its
            // limits: `first_iteration_expansions`): an iteration of a big
            // board is seconds of work, and a probe that stopped only after
            // the iteration that crossed its share searched up to that
            // much more (MSign's probes 5.1 to 5.2 s on shares of 3.75).
            // A cut iteration leaves the nets after the cut on their
            // routes of the iteration before and the history as it was;
            // the probe's `resume` routes them first, so that the leading
            // probe and its continuation search what they searched before
            // (only a probe's limit binds inside an iteration: elsewhere
            // the limits stay between iterations).
            let checkpoints = self.in_probe && self.iterations > 1;
            let mut cut = None;
            for (index, batch) in batches.iter().enumerate() {
                if checkpoints
                    && index > 0
                    && (self.negotiation_worked_out(used_before, expansions_before)
                        || self.past_work_deadline())
                {
                    cut = Some(index);
                    stop = "probe_work_limit";
                    break;
                }
                self.route_batch(batch, present, growth);
            }
            if let Some(index) = cut {
                self.cut_iteration = Some(CutIteration {
                    batches: batches[index..].to_vec(),
                    iteration,
                    growth,
                    present,
                    pending: pending.len(),
                });
                self.last_conflicted = order
                    .iter()
                    .copied()
                    .filter(|net| {
                        let state = &self.nets[*net as usize];
                        !(state.complete || state.blocked || state.released)
                            || !self.conflicts(*net).is_empty()
                    })
                    .collect();
                if self.config.verbose {
                    eprintln!(
                        "iteration {iteration}: cut by its work limit after {index} of {} batches, conflicted {}, {:.2}s ({}M expansions)",
                        batches.len(),
                        self.last_conflicted.len(),
                        started.elapsed().as_secs_f64(),
                        self.scratch.expansions / 1_000_000
                    );
                }
                break;
            }
            if self.iterations == 1 {
                // A fresh router's work up to here is done whatever its
                // work deadline (route mode's ladder projects it for the
                // attempts it starts).
                self.first_iteration_expansions = self.scratch.expansions;
            }
            let (mut conflicted, really_conflicted) =
                self.end_iteration(order, iteration, pending.len(), present, started);
            if !nested {
                self.give_up_round(order, &mut conflicted, present);
                let afford = self.affords_restart(used_before, expansions_before);
                match self.link_probe_round(present, afford) {
                    ProbeRound::Restart => {
                        restart = true;
                        stop = "link_probe";
                        break;
                    }
                    ProbeRound::Open | ProbeRound::Over => {}
                }
            }
            if conflicted.is_empty() {
                stop = "conflict_free";
                break;
            }
            if std::env::var_os("PCB_ROUTER_DEBUG").is_some() && iteration % 10 == 9 {
                // The most contested tiles: where history piled up.
                let mut tiles: Vec<(f32, usize, usize)> = Vec::new();
                for (layer, history) in self.tile_history.iter().enumerate() {
                    for (tile, value) in history.iter().enumerate() {
                        if *value > 0.0 {
                            tiles.push((*value, layer, tile));
                        }
                    }
                }
                tiles.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
                let hot: Vec<String> = tiles
                    .iter()
                    .take(8)
                    .map(|(value, layer, tile)| {
                        let x = (tile % self.tiles_x) as f64 * TILE as f64 * self.grid.pitch
                            + self.grid.origin[0];
                        let y = (tile / self.tiles_x) as f64 * TILE as f64 * self.grid.pitch
                            + self.grid.origin[1];
                        format!("L{layer}({x:.0},{y:.0}):{value:.0}")
                    })
                    .collect();
                eprintln!("  hottest tiles: {}", hot.join(" "));
                let names: Vec<String> = conflicted
                    .iter()
                    .take(24)
                    .map(|net| {
                        let state = &self.nets[*net as usize];
                        format!(
                            "{}{}",
                            self.board.nets[*net as usize].name,
                            if state.complete { "" } else { "!" }
                        )
                    })
                    .collect();
                eprintln!("  conflicted (! = incomplete): {}", names.join(" "));
                if conflicted.len() <= 4 || iteration % 10 == 9 {
                    for net in conflicted.iter().take(4) {
                        let terminals: Vec<String> = self.board.nets[*net as usize]
                            .terminals
                            .iter()
                            .map(|t| format!("({:.2},{:.2})", t.anchor[0], t.anchor[1]))
                            .collect();
                        eprintln!(
                            "    {} terminals {}",
                            self.board.nets[*net as usize].name,
                            terminals.join(" ")
                        );
                    }
                    self.dump_region(&conflicted);
                }
            }
            let at_cap = present >= self.config.present_cap as f32;
            let progress =
                if at_cap && self.config.stall_drop > 0.0 && best_conflicted != usize::MAX {
                    let needed =
                        ((best_conflicted as f64 * self.config.stall_drop).ceil() as usize).max(2);
                    really_conflicted + needed <= best_conflicted
                } else {
                    really_conflicted < best_conflicted
                };
            if progress {
                best_conflicted = really_conflicted;
                stalled = 0;
            } else {
                // The low to beat stays where progress was last made: small
                // steps add up until they make a real drop.
                stalled += 1;
            }
            pending = conflicted;
            present =
                (present * self.config.present_growth as f32).min(self.config.present_cap as f32);
            // At the price cap only history still moves anything: give up
            // sooner there.
            let patience = if present >= self.config.present_cap as f32 {
                self.config.stall_at_cap
            } else {
                self.config.stall_patience
            };
            // Work, not seconds, when the caller gives it: the same board
            // then routes the same way however busy the machine is; the
            // seconds stay as the last guard.
            let worked_out = self.negotiation_worked_out(used_before, expansions_before);
            if stalled > patience || worked_out || self.past_work_deadline() {
                stop = if stalled > patience {
                    "stalled"
                } else if worked_out {
                    "negotiation_work_limit"
                } else {
                    "work_deadline"
                };
                break;
            }
            if self.wall_guard()
                && started.elapsed().as_secs_f64() > self.config.negotiation_seconds
            {
                note_wall_cut(
                    "negotiation guard",
                    format_args!(
                        "{:.0} s of wall clock, {:.0} s of work",
                        started.elapsed().as_secs_f64(),
                        (self.scratch.expansions - expansions_before) as f64
                            / expansions_per_second()
                    ),
                );
                stop = "wall_guard";
                break;
            }
            if self.past_wall_deadline() {
                stop = "past_wall_deadline";
                break;
            }
            // Nets without any path are not congestion; when a quarter of
            // the board has none after the first iterations, this rung of
            // the ladder cannot succeed and the next one should get the
            // time (video's exclusive-plane rung: 275 open searches from
            // iteration 0, 895 s).
            if iteration >= 1 && self.config.abandon_hopeless {
                let (routable, pathless) = self.nets.iter().filter(|state| state.routable).fold(
                    (0usize, 0usize),
                    |(routable, pathless), state| {
                        (
                            routable + 1,
                            pathless + usize::from(!state.complete && state.blocked),
                        )
                    },
                );
                if pathless * 4 > routable {
                    if self.config.verbose {
                        eprintln!("hopeless: {pathless} of {routable} nets have no path at all");
                    }
                    self.hopeless = true;
                    stop = "hopeless";
                    break;
                }
            }
        }
        // In work seconds: the budgets of the repair, the clean-up and the
        // via reduction follow from it.
        self.negotiation_seconds = self.work_seconds() - work_before;
        self.present_reached = present;
        if !nested {
            if !restart {
                self.end_link_probe();
            }
            self.negotiation_stop = stop;
            self.profile.negotiation += profile_started.elapsed().as_secs_f64();
            self.phase_charge(0, phase_mark);
        }
        restart
    }

    /// Whether the negotiation that began at `used_before` and
    /// `expansions_before` has the work left to start again after the
    /// link probe (`link_probe_round`): as much again as it has spent,
    /// within its own limit and the router's work deadline, and the wall
    /// deadline not passed. A caller's probe (`in_probe`) is a slice of a
    /// route its `resume` continues: its limit does not count.
    fn affords_restart(&self, used_before: f64, expansions_before: u64) -> bool {
        if self.link_probe.is_none() {
            return false;
        }
        if self
            .config
            .deadline
            .is_some_and(|deadline| std::time::Instant::now() >= deadline)
        {
            return false;
        }
        let spent = self.negotiation_used() - used_before;
        if let Some(limit) = self.config.deadline_work
            && limit - self.deadline_used() < spent
        {
            return false;
        }
        if self.in_probe || self.config.negotiation_expansions == 0 {
            return true;
        }
        let limit = self.config.negotiation_expansions as f64 / expansions_per_second();
        let used = if self.config.limits_count_all {
            spent
        } else {
            (self.scratch.expansions - expansions_before) as f64 / expansions_per_second()
        };
        limit - used >= used
    }

    /// Routes the rest of the iteration a probe's limit cut and ends it
    /// as that iteration would have ended (`end_iteration`, the price
    /// of sharing grown), so that a resumed probe goes on as one
    /// that stopped after that iteration. Nothing without a cut.
    pub(super) fn finish_cut_iteration(&mut self, order: &[NetId]) {
        let Some(cut) = self.cut_iteration.take() else {
            return;
        };
        let started = std::time::Instant::now();
        let phase_mark = self.phase_mark();
        for batch in &cut.batches {
            self.route_batch(batch, cut.present, cut.growth);
        }
        let (mut conflicted, _) =
            self.end_iteration(order, cut.iteration, cut.pending, cut.present, started);
        if !self.in_via_reduction {
            self.give_up_round(order, &mut conflicted, cut.present);
        }
        if !conflicted.is_empty() {
            self.present_reached = (cut.present * self.config.present_growth as f32)
                .min(self.config.present_cap as f32);
        }
        if !self.in_via_reduction {
            self.profile.negotiation += started.elapsed().as_secs_f64();
            self.phase_charge(0, phase_mark);
        }
    }

    /// An iteration's end: the conflicts raise the history where they
    /// are, the pour pads the signals cut off are routed from the next
    /// iteration on, and `last_conflicted` is what is left. Returns the
    /// conflicted nets (with those pour nets) and their number without
    /// them.
    fn end_iteration(
        &mut self,
        order: &[NetId],
        iteration: usize,
        pending: usize,
        present: f32,
        started: std::time::Instant,
    ) -> (Vec<NetId>, usize) {
        let conflicts_started = std::time::Instant::now();
        let mut conflicted = Vec::new();
        // The nets left in conflict or incomplete, with their conflicts'
        // nodes: whose pads are contested (`mark_pin_field`).
        let mut contested: Vec<(NetId, Vec<u32>)> = Vec::new();
        for net in order {
            let conflicts = self.conflicts(*net);
            if std::env::var_os("PCB_ROUTER_DEBUG").is_some()
                && (order.len() <= 3 || iteration % 10 == 9)
                && !conflicts.is_empty()
            {
                let spots: Vec<String> = conflicts
                    .iter()
                    .take(8)
                    .map(|(layer, cell)| {
                        let at = self.grid.center_of(*cell as usize);
                        let map = self.map_index(self.node_class(*net, *cell), *layer) as u32;
                        let others: Vec<&str> = (0..self.nets.len())
                            .filter(|other| *other != *net as usize)
                            .filter(|other| self.nets[*other].stamped.contains((map, *cell)))
                            .map(|other| self.board.nets[other].name.as_str())
                            .collect();
                        format!(
                            "L{layer}({:.2},{:.2})x{}[{}]",
                            at[0],
                            at[1],
                            self.occupancy.get(map as usize, *cell as usize),
                            others.join(",")
                        )
                    })
                    .collect();
                eprintln!(
                    "  {} conflicts at {}",
                    self.board.nets[*net as usize].name,
                    spots.join(" ")
                );
            }
            if conflicts.is_empty() {
                self.nets[*net as usize].stuck = 0;
            } else {
                self.nets[*net as usize].stuck += 1;
            }
            if conflicts.is_empty()
                && (self.nets[*net as usize].complete
                    || self.nets[*net as usize].blocked
                    || self.nets[*net as usize].released)
            {
                continue;
            }
            let mut tiles_hit: HashSet<(usize, usize)> = HashSet::new();
            let layers = self.board.layer_count;
            contested.push((*net, conflicts.iter().map(|(_, cell)| *cell).collect()));
            for (layer, cell) in conflicts {
                self.history[layer][cell as usize] += self.config.history_increment as f32;
                if layer < layers {
                    for set in 0..self.hot.len() / layers {
                        if let Some(hot) = self.hot[set * layers + layer].get_mut(cell as usize) {
                            hot.history += self.config.history_increment as f32;
                        }
                    }
                }
                let cell = cell as usize;
                tiles_hit.insert((
                    layer,
                    (cell / self.grid.nx / TILE) * self.tiles_x + (cell % self.grid.nx) / TILE,
                ));
            }
            for (layer, tile) in tiles_hit {
                self.tile_history[layer][tile] += self.config.history_increment as f32;
            }
            conflicted.push(*net);
        }
        // On the work clock as the pin rows' marks: eight nodes a search
        // expansion.
        let work = self.mark_pin_field(&contested).div_ceil(8);
        self.scratch.expansions += work;
        super::note_live_expansions(work);
        self.profile.conflicts += conflicts_started.elapsed().as_secs_f64();
        if link_trace() {
            self.trace_links(order, "iteration");
        }
        self.mem_update();
        if let Some(hook) = self.frame_hook.clone() {
            hook(self.iterations, &self.snapshot());
        }
        if self.config.verbose {
            eprintln!(
                "iteration {iteration}: rerouted {}, conflicted {}, present {present:.2}, {:.2}s (search {:.2}s, stamp {:.2}s, {} searches, {}M expansions; {} open searches with {}M, {} failed)",
                pending,
                conflicted.len(),
                started.elapsed().as_secs_f64(),
                self.search_seconds,
                self.stamp_seconds,
                self.scratch.searches,
                self.scratch.expansions / 1_000_000,
                self.scratch.open_searches,
                self.scratch.open_expansions / 1_000_000,
                self.scratch.failed_searches
            );
        }
        // Pads of a pour net that the signals cut off from the main
        // piece this iteration are routed to it from the next one on.
        // Progress is measured without them: the pads come and go with
        // the signals, and a new low by their count kept ESC mini's
        // connect rung negotiating 80 iterations instead of 53.
        let really_conflicted = conflicted.len();
        if self.config.pour_islands && iteration >= 2 {
            let refresh_started = std::time::Instant::now();
            let mut stranded = 0;
            for net in order {
                let newly = self.refresh_pour(*net);
                stranded += newly;
                if newly > 0 && !conflicted.contains(net) {
                    conflicted.push(*net);
                }
            }
            self.profile.refresh_pour += refresh_started.elapsed().as_secs_f64();
            if self.config.verbose && stranded > 0 {
                eprintln!(
                    "  {stranded} pour pads cut off from their main piece, routed from now on ({:.2}s)",
                    refresh_started.elapsed().as_secs_f64()
                );
            }
        }
        self.last_conflicted = conflicted.clone();
        (conflicted, really_conflicted)
    }

    /// Whether this negotiation has spent its work limit
    /// (`negotiation_expansions`; 0: none) since `used_before` (the work
    /// `negotiation_used` counts) and `expansions_before`.
    fn negotiation_worked_out(&self, used_before: f64, expansions_before: u64) -> bool {
        self.config.negotiation_expansions > 0
            && if self.config.limits_count_all {
                self.negotiation_used() - used_before
                    > self.config.negotiation_expansions as f64 / expansions_per_second()
            } else {
                self.scratch.expansions - expansions_before > self.config.negotiation_expansions
            }
    }
}

/// What a negotiation's limits count from (`negotiate_from`): its start
/// on the wall clock and in work. A route started again after the link
/// probe keeps the probe's.
#[derive(Clone, Copy)]
struct PassLimits {
    started: std::time::Instant,
    expansions_before: u64,
    used_before: f64,
}

/// Whether the pairs' links are traced (`PCB_ROUTER_LINK_TRACE`): per
/// negotiation iteration and after the hard repair, each link's state and
/// the search work it took (a diagnosis's, docs/router.md "Giving up on a
/// link").
pub(super) fn link_trace() -> bool {
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TRACE.get_or_init(|| std::env::var_os("PCB_ROUTER_LINK_TRACE").is_some())
}

impl Router {
    /// Whether `net` is a differential pair's link (pcb-kicad's net whose
    /// terminals are "pair launch" ones, route mode's `diff_pairs`).
    pub(super) fn is_link(&self, net: NetId) -> bool {
        self.board.nets[net as usize]
            .terminals
            .first()
            .is_some_and(|terminal| terminal.label.starts_with("pair launch"))
    }

    /// The links' trace (`link_trace`) at `what`: per link its state and
    /// its search work so far, and the links' share of the router's work.
    pub(super) fn trace_links(&self, order: &[NetId], what: &str) {
        let mut links = 0;
        let mut settled = 0;
        let mut work = 0u64;
        for &net in order {
            if !self.is_link(net) {
                continue;
            }
            let state = &self.nets[net as usize];
            let conflicts = self.conflicts(net).len();
            links += 1;
            settled += usize::from(state.complete && conflicts == 0);
            work += state.expansions;
            eprintln!(
                "link trace: {what} {} {}: complete {} blocked {} routable {} conflicts {} stuck {} reroutes {} work {:.2} s",
                self.iterations,
                self.board.nets[net as usize].name,
                state.complete,
                state.blocked,
                state.routable,
                conflicts,
                state.stuck,
                state.reroutes,
                state.expansions as f64 / expansions_per_second()
            );
        }
        if links > 0 {
            eprintln!(
                "link trace: {what} {} summary: {settled} of {links} links settled, links' work {:.2} s of {:.2} s",
                self.iterations,
                work as f64 / expansions_per_second(),
                self.work_seconds()
            );
        }
    }
}

/// The rest of an iteration a probe's work limit cut: its batches still to
/// route, its index in the probe's negotiation, the windows' growth and
/// the price of sharing it routed at, and how many nets it reroutes.
#[derive(Clone, Debug)]
pub(super) struct CutIteration {
    batches: Vec<Vec<NetId>>,
    iteration: usize,
    growth: f64,
    present: f32,
    pending: usize,
}
