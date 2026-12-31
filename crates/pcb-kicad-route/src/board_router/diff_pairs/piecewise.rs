// Copyright (C) 2026 Toit contributors.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! Post-route piecewise offset-and-stitch coupling for differential pairs whose
//! end-to-end coupled link planning fell back to two independent nets.
//!
//! For each completely routed uncoupled pair, offsets the lead net's straight
//! segments sideways by `width + gap`, keeps every clearance-checked
//! contiguous run of at least `MIN_RUN_MM`, strips the follower's old copper,
//! and routes only the follower net to join those runs and its pads. Both
//! directions (`P -> N` and `N -> P`) and both offset sides are tried; a
//! candidate is kept only if connectivity stays complete, zero clearance
//! violations are introduced, and coupled length improves.

use super::check::refused_groups_with_rules;
use super::*;
use pcb_router as core;

/// Length of each clearance-probed piece along an offset segment (mm).
const PIECE_MM: f64 = 0.2;
/// Minimum contiguous clear coupled run worth keeping (mm).
const MIN_RUN_MM: f64 = 0.6;
/// Minimum coupled-length gain to accept a piecewise coupling change (mm).
const MIN_GAIN_MM: f64 = 0.6;
/// Work budget cap per candidate follower bridge route (work seconds).
const BRIDGE_WORK_SECONDS: f64 = 1.5;

/// Attempts piecewise post-route coupling on every pair in `pairs` that
/// currently has zero coupled length and both nets completely routed.
/// Returns the total router work spent (seconds).
pub(super) fn couple_uncoupled_pairs(
    restored: &core::Board,
    result: &mut core::RoutingResult,
    pairs: &[Pair],
    entries: &mut [KiCadDiffPair],
    config: &KiCadBoardRouterConfig,
    heights: &[f64],
) -> f64 {
    let mut work = 0.0;
    let split_rules = config
        .net_rules
        .as_deref()
        .map(|rules| core::rules::ClassRules::split(restored, rules));
    let (check_board, rules) = match &split_rules {
        Some((board, rules)) => (board, Some(rules)),
        None => (restored, None),
    };

    for (index, pair) in pairs.iter().enumerate() {
        let Some(entry) = entries.get_mut(index) else {
            continue;
        };
        if entry.coupled_mm > 0.0 {
            continue;
        }
        let pos = pair.positive as usize;
        let neg = pair.negative as usize;
        if result.status.get(pos) != Some(&core::NetStatus::Routed)
            || result.status.get(neg) != Some(&core::NetStatus::Routed)
        {
            continue;
        }
        if restored
            .planes
            .iter()
            .any(|p| p.net == pair.positive || p.net == pair.negative)
        {
            continue;
        }

        let mut best: Option<(core::NetId, core::NetRoute, f64, f64)> = None;
        for (lead, follow, follow_polarity) in [
            (pair.positive, pair.negative, 1usize),
            (pair.negative, pair.positive, 0usize),
        ] {
            for side in [1.0_f64, -1.0_f64] {
                let runs = clear_offset_runs(
                    check_board,
                    &result.routes,
                    pairs,
                    index,
                    lead,
                    follow,
                    follow_polarity,
                    side,
                    rules,
                );
                let coupled_len: f64 = runs
                    .iter()
                    .map(|&(_, a, b)| core::geometry::distance(a, b))
                    .sum();
                if coupled_len < MIN_GAIN_MM {
                    continue;
                }
                let (candidate_route, w) = match bridge_follower(
                    restored,
                    check_board,
                    &result.routes,
                    pairs,
                    index,
                    follow,
                    follow_polarity,
                    &runs,
                    config,
                    rules,
                ) {
                    Some((route, w)) => (route, w),
                    None => continue,
                };
                work += w;
                let lead_len = route_length(&result.routes[lead as usize], heights);
                let follow_len = route_length(&candidate_route, heights);
                let score = coupled_len - 0.5 * (lead_len - follow_len).abs();
                if best.as_ref().is_none_or(|b| score > b.2) {
                    best = Some((follow, candidate_route, score, coupled_len));
                }
            }
        }

        if let Some((follow, new_route, _, coupled_len)) = best {
            result.routes[follow as usize] = new_route;
            entry.coupled_mm = (coupled_len * 100.0).round() / 100.0;
            if debug() {
                eprintln!(
                    "diff pairs piecewise: {}/{} coupled {:.2} mm",
                    entry.positive, entry.negative, coupled_len
                );
            }
        }
    }
    work
}

/// Offsets each straight segment of `lead` sideways by `width + gap` towards
/// `side` (`+1.0` or `-1.0`), clearance-checks `PIECE_MM` slices against all
/// copper except `follow`'s old route, and returns merged contiguous clear
/// runs at least `MIN_RUN_MM` long.
#[allow(clippy::too_many_arguments)]
fn clear_offset_runs(
    restored: &core::Board,
    routes: &[core::NetRoute],
    pairs: &[Pair],
    pair_index: usize,
    lead: core::NetId,
    follow: core::NetId,
    follow_polarity: usize,
    side: f64,
    rules: Option<&core::rules::ClassRules>,
) -> Vec<(usize, Point, Point)> {
    let pair = &pairs[pair_index];
    let offset = pair.width + pair.gap;
    let lead_route = &routes[lead as usize];
    if lead_route.segments.is_empty() {
        return Vec::new();
    }

    // Check against all other nets (including `lead`), with `follow`'s old
    // copper stripped because it will be replaced.
    let mut without_follow = routes.to_vec();
    without_follow[follow as usize] = core::NetRoute::default();

    let mut runs = Vec::new();
    for seg in &lead_route.segments {
        let len = core::geometry::distance(seg.start, seg.end);
        if len < MIN_RUN_MM {
            continue;
        }
        let dx = (seg.end[0] - seg.start[0]) / len;
        let dy = (seg.end[1] - seg.start[1]) / len;
        let nx = -dy * side * offset;
        let ny = dx * side * offset;
        let o_start = [seg.start[0] + nx, seg.start[1] + ny];
        let o_end = [seg.end[0] + nx, seg.end[1] + ny];

        let pieces = ((len / PIECE_MM).ceil() as usize).max(1);
        let mut groups = Vec::with_capacity(pieces);
        let mut coords = Vec::with_capacity(pieces);
        for i in 0..pieces {
            let t0 = i as f64 / pieces as f64;
            let t1 = (i + 1) as f64 / pieces as f64;
            let a = [
                o_start[0] + (o_end[0] - o_start[0]) * t0,
                o_start[1] + (o_end[1] - o_start[1]) * t0,
            ];
            let b = [
                o_start[0] + (o_end[0] - o_start[0]) * t1,
                o_start[1] + (o_end[1] - o_start[1]) * t1,
            ];
            coords.push((a, b));
            let mut segs = [Vec::new(), Vec::new()];
            segs[follow_polarity].push((seg.layer, a, b));
            groups.push(Group {
                pair: pair_index,
                segments: segs,
                vias: [Vec::new(), Vec::new()],
                run: [0..0, 0..0],
                moved: false,
            });
        }
        let refused =
            refused_groups_with_rules(restored, &without_follow, pairs, &groups, pair.width, rules);
        let mut run_start: Option<Point> = None;
        let mut run_end: Point = o_start;
        for ((a, b), bad) in coords.into_iter().zip(refused) {
            if bad.is_none() {
                if run_start.is_none() {
                    run_start = Some(a);
                }
                run_end = b;
            } else if let Some(s) = run_start.take()
                && core::geometry::distance(s, run_end) >= MIN_RUN_MM
            {
                runs.push((seg.layer, s, run_end));
            }
        }
        if let Some(s) = run_start
            && core::geometry::distance(s, run_end) >= MIN_RUN_MM
        {
            runs.push((seg.layer, s, run_end));
        }
    }
    runs
}

/// Strips `follow`'s old copper, places `runs` as kept copper + terminals of
/// `follow`, routes ONLY `follow` to bridge the gaps and pads, and verifies
/// complete connectivity and zero clearance violations.
#[allow(clippy::too_many_arguments)]
fn bridge_follower(
    restored: &core::Board,
    check_board: &core::Board,
    routes: &[core::NetRoute],
    pairs: &[Pair],
    pair_index: usize,
    follow: core::NetId,
    follow_polarity: usize,
    runs: &[(usize, Point, Point)],
    config: &KiCadBoardRouterConfig,
    rules: Option<&core::rules::ClassRules>,
) -> Option<(core::NetRoute, f64)> {
    let pair = &pairs[pair_index];
    let mut without_follow = routes.to_vec();
    without_follow[follow as usize] = core::NetRoute::default();

    let mut board = with_routes(restored, &without_follow);
    // Keep the coupled runs as copper of `follow` and expose each run as a
    // terminal so the router joins the follower's pads through them.
    for (run_idx, &(layer, a, b)) in runs.iter().enumerate() {
        let obs_idx = board.obstacles.len();
        board.obstacles.push(core::Obstacle {
            shape: core::Shape::Capsule {
                start: a,
                end: b,
                radius: pair.width / 2.0,
            },
            layers: 1 << layer,
            kind: core::ObstacleKind::Copper,
            net: Some(follow),
            clearance: 0.0,
            clearance_override: None,
            plated: false,
            blocks_tracks: true,
            blocks_vias: true,
            label: "piecewise coupled run".into(),
        });
        board.nets[follow as usize].terminals.push(core::Terminal {
            anchor: a,
            layers: 1 << layer,
            pad: obs_idx,
            contact: None,
            label: format!("pair-run-{run_idx}"),
        });
    }
    // Allow `follow` to come within `pair.gap` of its partner `lead`.
    let lead = if follow == pair.positive {
        pair.negative
    } else {
        pair.positive
    };
    let mates = (lead.min(follow), lead.max(follow));
    board
        .attachment
        .verified_pair_track_gaps
        .insert(mates, pair.gap);

    keep_existing_copper(&mut board, true);
    let active: BTreeSet<core::NetId> = [follow].into_iter().collect();
    for (idx, net) in board.nets.iter_mut().enumerate() {
        if idx as core::NetId != follow {
            net.terminals.clear();
        }
    }
    let mut router_config = core_config(config);
    keep_planes_off(&mut board, &router_config, &active);
    router_config.verbose = false;
    router_config.via_reduction_rounds = 0;
    router_config.cleanup_passes = 1;
    router_config.deadline_work = Some(BRIDGE_WORK_SECONDS);
    router_config.run_work = None;

    let routed = core::route(&board, &router_config);
    let work = routed.expansions as f64 / core::router::expansions_per_second()
        + routed.build_work
        + routed.pour_work;
    if routed.status.get(follow as usize) != Some(&core::NetStatus::Routed) {
        return None;
    }

    let mut combined = routed.routes[follow as usize].clone();
    // Split each coupled run at any bridge segment endpoint that touches its
    // interior so `prune_dangling` trims unused overhangs cleanly to the
    // exact tap points instead of leaving dangling tips.
    for &(layer, start, end) in runs {
        let len = core::geometry::distance(start, end);
        if len < EPSILON {
            continue;
        }
        let ux = (end[0] - start[0]) / len;
        let uy = (end[1] - start[1]) / len;
        let mut ts = vec![0.0_f64, len];
        for seg in &routed.routes[follow as usize].segments {
            if seg.layer != layer {
                continue;
            }
            for pt in [seg.start, seg.end] {
                let dx = pt[0] - start[0];
                let dy = pt[1] - start[1];
                let proj = dx * ux + dy * uy;
                if proj > EPSILON && proj < len - EPSILON {
                    let perp = (dx * uy - dy * ux).abs();
                    if perp <= pair.width + 1.0e-3 {
                        ts.push(proj);
                    }
                }
            }
        }
        for via in &routed.routes[follow as usize].vias {
            let dx = via.at[0] - start[0];
            let dy = via.at[1] - start[1];
            let proj = dx * ux + dy * uy;
            if proj > EPSILON && proj < len - EPSILON {
                let perp = (dx * uy - dy * ux).abs();
                if perp <= via.diameter / 2.0 + pair.width / 2.0 + 1.0e-3 {
                    ts.push(proj);
                }
            }
        }
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() <= 1.0e-4);
        for window in ts.windows(2) {
            let a = [start[0] + ux * window[0], start[1] + uy * window[0]];
            let b = [start[0] + ux * window[1], start[1] + uy * window[1]];
            if core::geometry::distance(a, b) > 1.0e-4 {
                combined.segments.push(core::Segment {
                    layer,
                    start: a,
                    end: b,
                    width: pair.width,
                });
            }
        }
    }
    prune_dangling(restored, &mut combined, follow);

    // Verify complete connectivity of the original follower terminals.
    let components = core::verify::copper_components(restored, follow, &combined);
    let first = *components.first()?;
    if components.iter().any(|&c| c != first) {
        return None;
    }

    // Verify zero dangling copper remains after pruning.
    let mut check_prune = combined.clone();
    prune_dangling(restored, &mut check_prune, follow);
    if check_prune.segments.len() != combined.segments.len()
        || check_prune.vias.len() != combined.vias.len()
    {
        return None;
    }

    // Verify zero clearance violations against the entire board + routes.
    let mut segs = [Vec::new(), Vec::new()];
    segs[follow_polarity] = combined
        .segments
        .iter()
        .map(|s| (s.layer, s.start, s.end))
        .collect();
    let mut vias = [Vec::new(), Vec::new()];
    vias[follow_polarity] = combined.vias.iter().map(|v| v.at).collect();
    let group = Group {
        pair: pair_index,
        segments: segs,
        vias,
        run: [0..0, 0..0],
        moved: false,
    };
    let refused = refused_groups_with_rules(
        check_board,
        &without_follow,
        pairs,
        &[group],
        pair.width,
        rules,
    );
    if refused.first().and_then(|r| r.as_ref()).is_some() {
        return None;
    }

    Some((combined, work))
}

fn route_length(route: &core::NetRoute, heights: &[f64]) -> f64 {
    let tracks: Vec<(usize, Point, Point)> = route
        .segments
        .iter()
        .map(|s| (s.layer, s.start, s.end))
        .collect();
    let vias: Vec<Point> = route.vias.iter().map(|v| v.at).collect();
    copper_length(&tracks, &vias, heights)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piecewise_coupler_brings_uncoupled_follower_beside_lead_net() {
        let text = r#"(kicad_pcb (version 20241229) (generator "pcbnew")
  (general (thickness 1.6)) (paper "A4")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
  (gr_rect (start 0 0) (end 24 14) (stroke (width 0.05) (type default)) (layer "Edge.Cuts"))
  (footprint "test" (layer "F.Cu") (at 3 5)
    (property "Reference" "J1" (at 0 -2) (layer "F.SilkS"))
    (pad "1" smd rect (at 0 0) (size 0.6 0.6) (layers "F.Cu") (net "/USB_D+"))
    (pad "2" smd rect (at 0 1.2) (size 0.6 0.6) (layers "F.Cu") (net "/USB_D-")))
  (footprint "test" (layer "F.Cu") (at 21 5)
    (property "Reference" "U1" (at 0 -2) (layer "F.SilkS"))
    (pad "1" smd rect (at 0 0) (size 0.6 0.6) (layers "F.Cu") (net "/USB_D+"))
    (pad "2" smd rect (at 0 1.2) (size 0.6 0.6) (layers "F.Cu") (net "/USB_D-"))))"#;
        let pcb = parse(text).unwrap();
        let config = KiCadBoardRouterConfig {
            default_rules: Some(KiCadConnectionRoutingRules {
                trace_width_mm: 0.2,
                clearance_mm: 0.15,
                via_size_mm: 0.6,
                via_drill_mm: 0.3,
            }),
            ..KiCadBoardRouterConfig::default()
        };
        let board = lower(&pcb, &config, false).unwrap().board;
        let pos = board.nets.iter().position(|n| n.name == "USB_D+").unwrap() as core::NetId;
        let neg = board.nets.iter().position(|n| n.name == "USB_D-").unwrap() as core::NetId;
        let mut result = core::route(&board, &core_config(&config));
        // Overwrite with an uncoupled initial route: P straight at y=5, N wide detour at y=11.
        result.routes[pos as usize] = core::NetRoute {
            segments: vec![core::Segment {
                layer: 0,
                start: [3.0, 5.0],
                end: [21.0, 5.0],
                width: 0.2,
            }],
            vias: Vec::new(),
        };
        result.routes[neg as usize] = core::NetRoute {
            segments: vec![
                core::Segment {
                    layer: 0,
                    start: [3.0, 6.2],
                    end: [3.0, 11.0],
                    width: 0.2,
                },
                core::Segment {
                    layer: 0,
                    start: [3.0, 11.0],
                    end: [21.0, 11.0],
                    width: 0.2,
                },
                core::Segment {
                    layer: 0,
                    start: [21.0, 11.0],
                    end: [21.0, 6.2],
                    width: 0.2,
                },
            ],
            vias: Vec::new(),
        };
        result.status[pos as usize] = core::NetStatus::Routed;
        result.status[neg as usize] = core::NetStatus::Routed;

        let pairs = vec![Pair {
            positive: pos,
            negative: neg,
            width: 0.2,
            gap: 0.15,
            layers: 0b11,
            source: "test".into(),
            clearance: 0.15,
            via_diameter: 0.6,
            via_drill: 0.3,
            hole_clearance: 0.2,
            hole_to_hole: 0.2,
            points: Vec::new(),
            kinds: Vec::new(),
            links: Vec::new(),
            max_skew: Some(0.2),
            length: None,
        }];
        let mut entries = vec![KiCadDiffPair {
            positive: "USB_D+".into(),
            negative: "USB_D-".into(),
            links: 1,
            ..Default::default()
        }];
        couple_uncoupled_pairs(
            &board,
            &mut result,
            &pairs,
            &mut entries,
            &config,
            &[0.0, 1.6],
        );

        assert!(
            entries[0].coupled_mm > 10.0,
            "expected >10 mm coupled length, got {}",
            entries[0].coupled_mm
        );
        let comps = core::verify::copper_components(&board, neg, &result.routes[neg as usize]);
        assert!(comps.iter().all(|&c| c == comps[0]));
    }
}
