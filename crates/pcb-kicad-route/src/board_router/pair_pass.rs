// Copyright (C) 2026 Florian Loitsch.

//! The differential pairs coupled by default: a pass after the route.
//!
//! Coupled links negotiated with every other net cost connections on
//! dense boards (docs/experiments/pairs-default.md has the judges), so
//! the default keeps the board the ordinary route made and tries the
//! recognised pairs (`pair_recognition`) on it: their copper is taken off
//! a copy, the pair router routes them coupled with all other copper kept,
//! KiCad checks the result, and it replaces the board only where nothing
//! got worse (no more unconnected items, no more errors of any type). A
//! pair that does not couple keeps the copper it had: the fallback is per
//! pair and the tool's own. `diff_pairs` true or false in the settings
//! still decides for the whole route as before.

use super::path_skew::path_skew;
use super::*;
use crate::pair_recognition::{RecognisedPair, recognised_pairs};
use pcb_kicad_file::kicad_nets::{NetNames, node_net};
use serde_json::Value;

/// The least work a route of the pass is started with, in seconds.
const LEAST_WORK: f64 = 4.0;
/// The pass's reserve: the work its probe and its commit of the pairs the
/// probe coupled may use whatever the route left of the budget, as a share
/// of the budget and in seconds of work at most. The probe has half of it,
/// the commit what the probe left and at least the other half.
const RESERVE_SHARE: f64 = 0.05;
const RESERVE_MOST_WORK: f64 = 40.0;
/// The least work the board is routed again with.
const WHOLE_LEAST_WORK: f64 = 30.0;
/// The most work of the probe.
const PROBE_MOST_WORK: f64 = 30.0;
/// The share of each net's track beside the other from which a pair
/// counts as coupled, and as partly coupled.
const COUPLED_SHARE: f64 = 0.5;
pub(crate) const PARTLY_SHARE: f64 = 0.2;
/// What a coupled route must add to that share to replace the pair's
/// route.
const GAIN: f64 = 0.25;
/// The track lengths' difference a coupled pair may have where it had
/// less before (the review's `emc.pair-skew` limit until it took the
/// interfaces' tolerances).
const SKEW_LIMIT: f64 = 3.8;
/// The pair router's word for a pair without a link, and what helps.
const SIDE_BY_SIDE: &str = "fewer than two parts with the pair's pads side by side";
const SIDE_BY_SIDE_LEVER: &str = " (its series parts stand apart, or its pins at one part do): \"pair_rows\": true in the layout's placer config places a pair's series parts side by side";
/// The planner's words for a link that fails at the pair's own pads
/// (`diff_pairs/plan_link.rs`): it fails so in any route of the placement.
const AT_THE_PADS: [&str; 4] = [
    "no launch clear of the pads",
    "the launches are too close for a coupled run",
    "a launch leads away from the link's other end",
    "would be walled in by its stubs",
];
/// Why the route with the recognised pairs planned ends before it began
/// on a large multilayer board (`Ladder::probes`).
pub(super) const PROBED_LADDER: &str = "a large multilayer board's ladder probes its rungs: the recognised pairs' coupled runs race the leading rung there, and are routed with the board where their probe leaves fewer nets unfinished, or none";
/// What the report says of the width and gap.
const IMPEDANCE: &str = "not controlled: the width and gap are the project's (a custom rule, the net class's pair values, else the net's track width and clearance); the tool has no stackup solver";

/// What the pass did (`couple_pairs_after_route`).
pub struct KiCadPairPass {
    /// Whether the board was replaced by one with coupled pairs.
    pub adopted: bool,
    /// The work of its routes, in seconds.
    pub work_seconds: f64,
    /// KiCad checks it ran.
    pub native_checks: usize,
}

/// One net's tracks: (layer, start, end, width).
pub(super) type Tracks = Vec<(String, [f64; 2], [f64; 2], f64)>;

pub(super) fn tracks_of(pcb: &Expr, net: &str) -> Tracks {
    let point = |item: &Expr, head: &str| -> Option<[f64; 2]> {
        let form = item.child(head)?;
        Some([
            form.children().get(1)?.atom()?.parse().ok()?,
            form.children().get(2)?.atom()?.parse().ok()?,
        ])
    };
    let mut out = Vec::new();
    for item in pcb.children() {
        if !matches!(item.head(), Some("segment" | "arc")) || node_net(item) != Some(net) {
            continue;
        }
        let (Some(start), Some(end)) = (point(item, "start"), point(item, "end")) else {
            continue;
        };
        let layer = form_atom(item, "layer", 1).unwrap_or("").to_string();
        let width = form_atom(item, "width", 1)
            .and_then(|width| width.parse().ok())
            .unwrap_or(0.0);
        match point(item, "mid") {
            Some(mid) => {
                out.push((layer.clone(), start, mid, width));
                out.push((layer, mid, end, width));
            }
            None => out.push((layer, start, end, width)),
        }
    }
    out
}

pub(super) fn length(tracks: &Tracks) -> f64 {
    tracks
        .iter()
        .map(|(_, a, b, _)| (b[0] - a[0]).hypot(b[1] - a[1]))
        .sum()
}

/// The length of `of` that runs beside `other`: on the same layer, within
/// 20 degrees of parallel, the copper no further apart than the larger of
/// 0.3 mm and 1.5 track widths. Sampled every 0.2 mm.
fn beside(of: &Tracks, other: &Tracks) -> f64 {
    let mut coupled = 0.0;
    for (layer, a, b, width) in of {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy);
        if long < 1.0e-6 {
            continue;
        }
        let steps = (long / 0.2).round().max(1.0) as usize;
        for step in 0..steps {
            let t = (step as f64 + 0.5) / steps as f64;
            let (x, y) = (a[0] + dx * t, a[1] + dy * t);
            let near = other.iter().any(|(other_layer, c, d, other_width)| {
                if other_layer != layer {
                    return false;
                }
                let (ex, ey) = (d[0] - c[0], d[1] - c[1]);
                let squared = ex * ex + ey * ey;
                if squared < 1.0e-9 {
                    return false;
                }
                let s = (((x - c[0]) * ex + (y - c[1]) * ey) / squared).clamp(0.0, 1.0);
                let gap =
                    (x - c[0] - s * ex).hypot(y - c[1] - s * ey) - (width + other_width) / 2.0;
                let sine = (dx * ey - dy * ex).abs() / (long * squared.sqrt());
                gap <= (1.5 * width.max(*other_width)).max(0.3) && sine <= 0.342
            });
            if near {
                coupled += long / steps as f64;
            }
        }
    }
    coupled
}

/// A pair as the board has it: (coupled length, the share of each net's
/// track beside the other (the smaller), the track lengths' difference).
pub(crate) fn measured(pcb: &Expr, positive: &str, negative: &str) -> Option<(f64, f64, f64)> {
    let (p, n) = (tracks_of(pcb, positive), tracks_of(pcb, negative));
    let (long_p, long_n) = (length(&p), length(&n));
    if long_p <= 0.0 || long_n <= 0.0 {
        return None;
    }
    let (beside_p, beside_n) = (beside(&p, &n), beside(&n, &p));
    Some((
        beside_p.min(beside_n),
        (beside_p / long_p).min(beside_n / long_n),
        (long_p - long_n).abs(),
    ))
}

/// Why the coupled route of a pair is not worth having, if so: it runs
/// little more of the nets' track side by side than the board had
/// (`GAIN`), or it leaves the nets further apart in length than before
/// and than the review allows. A coupled link with a long way round to it
/// is no pair.
fn not_worth(before: &Expr, after: &Expr, pair: &RecognisedPair) -> Option<String> {
    let Some((_, share, _)) = measured(after, &pair.positive, &pair.negative) else {
        return Some("its coupled route left a net without track".to_string());
    };
    let share_before =
        measured(before, &pair.positive, &pair.negative).map_or(0.0, |(_, share, _)| share);
    if share < share_before + GAIN {
        return Some(format!(
            "its coupled route had {:.0} % of a net's track beside the other, as routed it has {:.0} % (the pair's pads at one end are apart, or a third part is on it); kept as routed",
            share * 100.0,
            share_before * 100.0
        ));
    }
    skew_worse(before, after, pair)
}

/// How far apart a pair's lengths are on the board routed again, and how
/// far on the board it had: from part to part where both boards' tracks
/// can be followed (`path_skew`: a branch to a receptacle's second row is
/// no skew), else the nets' whole track.
fn skews(before: &Expr, after: &Expr, pair: &RecognisedPair) -> Option<(f64, Option<f64>)> {
    let whole = |pcb| measured(pcb, &pair.positive, &pair.negative).map(|(.., skew)| skew);
    let path = |pcb| path_skew(pcb, &pair.positive, &pair.negative);
    let (skew, skew_before) = (whole(after)?, whole(before));
    Some(match (path(after), path(before)) {
        (Some(skew), Some(before)) => (skew, Some(before)),
        (Some(skew), None) if skew_before.is_none() => (skew, None),
        _ => (skew, skew_before),
    })
}

/// Why a coupled pair's lengths are too far apart, if so: further than
/// before and than the review allows (`SKEW_LIMIT`).
fn skew_worse(before: &Expr, after: &Expr, pair: &RecognisedPair) -> Option<String> {
    let (skew, skew_before) = skews(before, after, pair)?;
    (skew > SKEW_LIMIT.max(skew_before.unwrap_or(0.0))).then(|| {
        format!(
            "its coupled route left the nets {skew:.1} mm apart in length{}; kept as routed",
            skew_before.map_or(String::new(), |before| format!(
                " (routed singly: {before:.1} mm)"
            ))
        )
    })
}

/// The shares of the recognised pairs' track that runs side by side,
/// summed: what a board routed again must not lose.
fn shares(pcb: &Expr, pairs: &[RecognisedPair]) -> f64 {
    pairs
        .iter()
        .filter_map(|pair| measured(pcb, &pair.positive, &pair.negative))
        .map(|(_, share, _)| share)
        .sum()
}

/// The recognised pairs a default route couples after routing: none where
/// the settings or the project's rules decide (`diff_pairs_choice`), and
/// not the pairs the settings exclude.
pub fn pairs_for_pass(pcb: &Expr, config: &KiCadBoardRouterConfig) -> Vec<RecognisedPair> {
    let choice = config.diff_pairs_choice();
    if choice.default == "explicit" || choice.on {
        return Vec::new();
    }
    let names = NetNames::of(pcb);
    recognised_pairs(pcb)
        .into_iter()
        .filter(|pair| {
            names.routable(&pair.positive)
                && names.routable(&pair.negative)
                && !config.excludes_diff_pair(
                    names.normalize(&pair.positive),
                    names.normalize(&pair.negative),
                )
        })
        .collect()
}

/// The settings of a default route with its recognised pairs planned from
/// the start (`KiCadBoardRouterConfig::pairs_first`): where the settings
/// and the project's rules leave the pairs to the default (`pairs_for_pass`),
/// the caller asks for it (route mode) and the board has a recognised pair. `None`: the route as it is.
pub(super) fn pairs_first(
    source_directory: &Path,
    board_id: &str,
    config: &KiCadBoardRouterConfig,
) -> Option<KiCadBoardRouterConfig> {
    if !config.pairs_first
        || config.pair_pass
        || config.pair_filter.is_some()
        || config.skip_native_verification
        || config.pin_swaps.is_some()
        || config.tuning.engine.as_deref() == Some("topological")
    {
        return None;
    }
    let text = fs::read_to_string(source_directory.join(format!("{board_id}.kicad_pcb"))).ok()?;
    let pcb = parse(&text).ok()?;
    // A route from nothing only: beside copper that is kept (a repair's
    // route, a board with its own tracks) the pass after the route is the
    // pairs' chance.
    if matches!(config.existing_tracks, KiCadExistingTracks::Keep)
        && pcb
            .children()
            .iter()
            .any(|item| matches!(item.head(), Some("segment" | "arc" | "via")))
    {
        return None;
    }
    let pairs = pairs_for_pass(&pcb, config);
    if pairs.is_empty() {
        return None;
    }
    let names = NetNames::of(&pcb);
    Some(KiCadBoardRouterConfig {
        pair_filter: Some(
            pairs
                .iter()
                .map(|pair| {
                    [
                        names.normalize(&pair.positive).to_string(),
                        names.normalize(&pair.negative).to_string(),
                    ]
                })
                .collect(),
        ),
        ..config.clone()
    })
}

/// The route of `first` (the recognised pairs planned, `pairs_first`),
/// or, where the board's ladder probes its rungs, the route of `plain` in
/// which the pairs race the leading rung: one ladder decides there, the
/// leading rung's probe with the pairs against its probe without
/// (`Ladder::pairs_probe`). Also returns whether it raced.
fn first_or_race(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    first: &KiCadBoardRouterConfig,
    plain: &KiCadBoardRouterConfig,
) -> (Result<KiCadBoardRouterResult, String>, bool) {
    match route_kicad_board(source_directory, board_id, output_directory, first) {
        Err(error) if error == PROBED_LADDER => {
            eprintln!("differential pairs: {error}");
            let _ = fs::remove_dir_all(output_directory);
            let raced = route_kicad_board(
                source_directory,
                board_id,
                output_directory,
                &KiCadBoardRouterConfig {
                    pair_race: first.pair_filter.clone(),
                    ..plain.clone()
                },
            );
            (raced, true)
        }
        routed => (routed, false),
    }
}

/// Route mode's default route of a board with recognised pairs
/// (docs/router.md, "Pairs first"). `first` (`pairs_first`) plans the
/// pairs' coupled runs with the board; its ladder ends with its first
/// attempt where KiCad finds that one with unconnected items
/// (`Ladder::pair_gate`). Then the board is routed as it was before the
/// pairs were planned, with the work that is left, and that board is kept
/// unless it has more unconnected items than the first: a board that
/// completes without the pairs completes, at the cost of the first
/// attempt's work.
pub(super) fn route_pairs_first(
    source_directory: &Path,
    board_id: &str,
    output_directory: &Path,
    config: &KiCadBoardRouterConfig,
    first: &KiCadBoardRouterConfig,
) -> Result<KiCadBoardRouterResult, String> {
    let plain = KiCadBoardRouterConfig {
        pairs_first: false,
        ..config.clone()
    };
    let unconnected = |directory: &Path| {
        native_report::read_kicad_report(&directory.join("drc.json"))
            .ok()
            .map(|report| errors_of(&report).0)
    };
    let (routed, raced) =
        first_or_race(source_directory, board_id, output_directory, first, &plain);
    if raced {
        return routed;
    }
    let routed = match routed {
        Ok(routed) => routed,
        Err(error) => {
            eprintln!(
                "differential pairs: the route with the recognised pairs' coupled runs failed ({error}); the board is routed without them"
            );
            let _ = fs::remove_dir_all(output_directory);
            return route_kicad_board(source_directory, board_id, output_directory, &plain);
        }
    };
    let Some(open) = unconnected(output_directory).filter(|open| *open > 0) else {
        return Ok(routed);
    };
    let left = config.ladder_budget() - routed.work_seconds;
    if left < WHOLE_LEAST_WORK {
        eprintln!(
            "differential pairs: the route with the recognised pairs' coupled runs left {open} unconnected items and {left:.0} s of work: it stays"
        );
        return Ok(routed);
    }
    eprintln!(
        "differential pairs: the route with the recognised pairs' coupled runs left {open} unconnected items: the board is routed without them ({left:.0} s of work), and that board is kept unless it leaves more"
    );
    let trial = temporary_next_to(output_directory);
    let again = route_kicad_board(
        source_directory,
        board_id,
        &trial,
        &KiCadBoardRouterConfig {
            ladder_budget_seconds: Some(left),
            ..plain
        },
    );
    match again {
        Ok(mut again) if unconnected(&trial).is_some_and(|plain_open| plain_open <= open) => {
            fs::remove_dir_all(output_directory)
                .and_then(|()| fs::rename(&trial, output_directory))
                .map_err(|error| {
                    format!(
                        "failed to move {} to {}: {error}",
                        trial.display(),
                        output_directory.display()
                    )
                })?;
            again.work_seconds += routed.work_seconds;
            again.native_verification_seconds += routed.native_verification_seconds;
            again.kicad_checks_charged += routed.kicad_checks_charged;
            again.skipped.push(format!(
                "the recognised pairs' coupled runs were not routed with the board: that route's first attempt left {open} unconnected items, and the board routed without them is kept"
            ));
            let report = output_directory.join("board-router.json");
            if report.is_file() {
                write_typed_json(&report, &again)?;
            }
            Ok(again)
        }
        other => {
            if let Err(error) = &other {
                eprintln!("differential pairs: the route without the pairs failed ({error})");
            }
            let _ = fs::remove_dir_all(&trial);
            let mut routed = routed;
            if let Ok(again) = other {
                routed.work_seconds += again.work_seconds;
                routed.native_verification_seconds += again.native_verification_seconds;
                routed.kicad_checks_charged += again.kicad_checks_charged;
                let report = output_directory.join("board-router.json");
                if report.is_file() {
                    write_typed_json(&report, &routed)?;
                }
            }
            Ok(routed)
        }
    }
}

/// Whether routing the board again can change what the probe found of a
/// pair: it has a link, and it coupled or its coupled run failed between
/// the other tracks. A link that fails at the pair's own pads
/// (`AT_THE_PADS`; not at a track that is there) fails again.
fn open_to_another_route(found: &KiCadDiffPair) -> bool {
    found.links > 0
        && (found.links_coupled > 0
            || found.why.is_empty()
            || found.why.iter().any(|why| {
                why.contains("existing track") || !AT_THE_PADS.iter().any(|text| why.contains(text))
            }))
}

/// The settings of the pass's route of the whole board: a route from
/// nothing with the pairs planned as route mode plans them
/// (`pairs_first`), and without them (the rungs they race on a probed
/// board, `first_or_race`).
fn whole_configs(
    config: &KiCadBoardRouterConfig,
    pairs: Vec<[String; 2]>,
    budget: f64,
    target: KiCadPairTarget,
) -> [KiCadBoardRouterConfig; 2] {
    let plain = KiCadBoardRouterConfig {
        diff_pairs: config.diff_pairs,
        diff_pairs_by_need: config.diff_pairs_by_need,
        pair_filter: None,
        pair_pass: false,
        pair_target: Some(target),
        ..pass_config(config, Vec::new(), budget, true)
    };
    let first = KiCadBoardRouterConfig {
        pairs_first: true,
        pair_filter: Some(pairs),
        ..plain.clone()
    };
    [first, plain]
}

/// Whether a length pattern of the board names a track that is there. The
/// patterns of a source whose tracks were taken off (a layout starts from
/// one) tune nothing.
fn tuned(pcb: &Expr) -> bool {
    let tracks: BTreeSet<&str> = pcb
        .children()
        .iter()
        .filter(|item| matches!(item.head(), Some("segment" | "arc" | "via")))
        .filter_map(|item| form_atom(item, "uuid", 1))
        .collect();
    pcb.children()
        .iter()
        .filter(|item| item.head() == Some("generated"))
        .filter_map(|item| item.child("members"))
        .flat_map(|members| members.children().iter().skip(1))
        .filter_map(Expr::atom)
        .any(|member| tracks.contains(member))
}

/// The report's entry of a recognised pair as the board has it.
fn entry(pcb: &Expr, pair: &RecognisedPair, routed: Option<&KiCadDiffPair>) -> KiCadDiffPair {
    let mut entry = routed.cloned().unwrap_or_default();
    entry.positive.clone_from(&pair.positive);
    entry.negative.clone_from(&pair.negative);
    entry.interface = pair.interface.to_string();
    entry.recognised_by.clone_from(&pair.by);
    if let Some((coupled_mm, share, skew)) = measured(pcb, &pair.positive, &pair.negative) {
        entry.coupled_share = Some((share * 100.0).round() / 100.0);
        entry.track_skew_mm = Some((skew * 1000.0).round() / 1000.0);
        if routed.is_none() {
            entry.coupled_mm = (coupled_mm * 100.0).round() / 100.0;
        }
    }
    entry
}

/// The errors of a KiCad report by type, and its unconnected items.
pub(super) fn errors_of(report: &Value) -> (usize, BTreeMap<String, usize>) {
    let mut errors = BTreeMap::new();
    for field in ["violations", "schematic_parity"] {
        for finding in report[field].as_array().into_iter().flatten() {
            if finding["severity"] == "error" {
                *errors
                    .entry(finding["type"].as_str().unwrap_or("unknown").to_string())
                    .or_default() += 1;
            }
        }
    }
    (
        report["unconnected_items"].as_array().map_or(0, Vec::len),
        errors,
    )
}

/// Whether KiCad's report names a net of `pair` in an unconnected item or
/// an error.
fn named_in(report: &Value, pair: &RecognisedPair) -> bool {
    let names = [
        format!("[{}]", pair.positive),
        format!("[{}]", pair.negative),
    ];
    ["unconnected_items", "violations"].iter().any(|field| {
        report[*field]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|finding| finding["severity"] == "error")
            .flat_map(|finding| finding["items"].as_array().into_iter().flatten())
            .filter_map(|item| item["description"].as_str())
            .any(|text| names.iter().any(|name| text.contains(name.as_str())))
    })
}

/// A copy of the project in `from` without its reports and without the
/// tracks and vias of `nets` (`None`: of every net).
fn staged(
    from: &Path,
    to: &Path,
    board_id: &str,
    nets: Option<&BTreeSet<&str>>,
) -> Result<(), String> {
    copy_directory_tree(from, to)?;
    native_report::remove_stale_board_run_reports(to)?;
    for name in [
        "board-router.json",
        "verdict.json",
        "review-findings.json",
        "verification.json",
    ] {
        let _ = fs::remove_file(to.join(name));
    }
    let board = to.join(format!("{board_id}.kicad_pcb"));
    let text = fs::read_to_string(&board)
        .map_err(|error| format!("failed to read {}: {error}", board.display()))?;
    let mut pcb = crate::canonical_order::parse_board(&text)?;
    if let Expr::List(items) = &mut pcb {
        items.retain(|item| {
            !(matches!(item.head(), Some("segment" | "arc" | "via"))
                && nets.is_none_or(|nets| node_net(item).is_some_and(|net| nets.contains(net))))
        });
    }
    fs::write(&board, format!("{}\n", encode(&pcb)))
        .map_err(|error| format!("failed to write {}: {error}", board.display()))
}

/// The settings of a pass's route: the caller's, with the pairs named,
/// the board's copper kept and nothing added to the project again.
pub(super) fn pass_config(
    config: &KiCadBoardRouterConfig,
    pairs: Vec<[String; 2]>,
    budget: f64,
    native: bool,
) -> KiCadBoardRouterConfig {
    KiCadBoardRouterConfig {
        diff_pairs: Some(true),
        diff_pairs_by_need: false,
        pair_filter: Some(pairs),
        pairs_first: false,
        pair_pass: true,
        pair_target: None,
        existing_tracks: KiCadExistingTracks::Keep,
        ladder_budget_seconds: Some(budget),
        deadline_seconds: None,
        seeds: None,
        add_pours: Vec::new(),
        automatic_planes: Some(false),
        net_classes: Vec::new(),
        pin_swaps: None,
        prepared_row_escape_pads: Vec::new(),
        retained_pad_tips: Vec::new(),
        kicad_kept: None,
        kicad_check_top: None,
        native_candidate_ranker: None,
        provisional_native_check_limit: None,
        skip_native_verification: !native,
        ..config.clone()
    }
}

/// The one line on the pairs (`KiCadDiffPairs::summary`).
fn summary(pairs: &[KiCadDiffPair], note: &str) -> String {
    let coupled = pairs
        .iter()
        .filter(|pair| pair.outcome == "coupled")
        .count();
    let partly = pairs
        .iter()
        .filter(|pair| pair.outcome == "partly coupled")
        .count();
    let single = pairs.len() - coupled - partly;
    let first = pairs.first().map_or(String::new(), |pair| {
        format!(
            " ({}: {} and {}{})",
            pair.interface,
            pair.positive,
            pair.negative,
            if pairs.len() > 1 { ", ..." } else { "" }
        )
    });
    let skew = pairs
        .iter()
        .filter_map(|pair| pair.track_skew_mm)
        .fold(0.0, f64::max);
    let why = pairs
        .iter()
        .filter(|pair| pair.outcome != "coupled")
        .find_map(|pair| pair.why.first())
        .map_or(String::new(), |why| format!("; first reason: {why}"));
    format!(
        "{} recognised{first}: {coupled} coupled, {partly} partly, {single} routed single-ended{why}; largest skew {skew:.2} mm; impedance not controlled{note} (verdict.json diff_pairs.pairs has each pair's share, skew and reason; \"diff_pairs\": false in the router config leaves them as routed)",
        pairs.len()
    )
}

/// Whether KiCad finds the route in `trial` no worse than the board had
/// (`before`: its report): no more unconnected items and no more errors of
/// any type. Returns the board written.
pub(super) fn no_worse(
    before: &Value,
    trial: &Path,
    board_id: &str,
    result: &KiCadBoardRouterResult,
) -> Result<Expr, String> {
    let after = native_report::read_kicad_report(&trial.join("drc.json")).ok();
    let (Some(_), Some(after)) = (&result.native, &after) else {
        return Err("KiCad's check of it gave no report".to_string());
    };
    let (opens_before, errors_before) = errors_of(before);
    let (opens_after, errors_after) = errors_of(after);
    if opens_after > opens_before {
        return Err(format!(
            "it left {opens_after} unconnected items where the board had {opens_before}"
        ));
    }
    let worse: Vec<String> = errors_after
        .iter()
        .filter(|(kind, count)| **count > errors_before.get(*kind).copied().unwrap_or(0))
        .map(|(kind, count)| {
            format!(
                "{kind} {} -> {count}",
                errors_before.get(kind).copied().unwrap_or(0)
            )
        })
        .collect();
    if !worse.is_empty() {
        return Err(format!(
            "KiCad found more errors on it ({})",
            worse.join(", ")
        ));
    }
    fs::read_to_string(trial.join(format!("{board_id}.kicad_pcb")))
        .ok()
        .and_then(|text| parse(&text).ok())
        .ok_or_else(|| "it wrote no board".to_string())
}

/// The board, its lock table and KiCad's reports of `trial` replace the
/// routed ones; everything else in the directory stays.
pub(super) fn adopt(trial: &Path, directory: &Path, board_id: &str) -> Result<(), String> {
    for name in [
        format!("{board_id}.kicad_pcb"),
        format!("{board_id}.kicad_prl"),
        "drc.json".to_string(),
        "erc.json".to_string(),
        "verification.json".to_string(),
    ] {
        let from = trial.join(&name);
        if from.is_file() {
            fs::copy(&from, directory.join(&name))
                .map_err(|error| format!("failed to adopt {}: {error}", from.display()))?;
        }
    }
    Ok(())
}

/// The work the pass's probe and commit may use on a budget of `total`
/// seconds of work, whatever the route left of it (`RESERVE_SHARE`).
fn pair_reserve(total: f64) -> f64 {
    (RESERVE_SHARE * total).clamp(2.0 * LEAST_WORK, RESERVE_MOST_WORK)
}

/// Couples the recognised pairs of the routed board in `directory` where
/// that makes nothing worse, and says in `routed.diff_pairs` what became
/// of each. `left` is the work the budget of `total` has left for it, in
/// seconds: the board is routed again only out of that, the probe and the
/// commit of the pairs it coupled have the reserve (`pair_reserve`) where
/// less is left. `route_work` is what the board's route from nothing took,
/// where the caller knows (the board is not routed again with less than
/// that). Returns `None` where the board has no recognised pair or the
/// settings decide the pairs: nothing is written then.
pub fn couple_pairs_after_route(
    directory: &Path,
    board_id: &str,
    config: &KiCadBoardRouterConfig,
    routed: &mut KiCadBoardRouterResult,
    left: f64,
    total: f64,
    route_work: Option<f64>,
) -> Result<Option<KiCadPairPass>, String> {
    let board = directory.join(format!("{board_id}.kicad_pcb"));
    let text = fs::read_to_string(&board)
        .map_err(|error| format!("failed to read {}: {error}", board.display()))?;
    let pcb = parse(&text)?;
    let pairs = pairs_for_pass(&pcb, config);
    if pairs.is_empty() {
        return Ok(None);
    }
    let names = NetNames::of(&pcb);
    let ids = |pair: &RecognisedPair| {
        [
            names.normalize(&pair.positive).to_string(),
            names.normalize(&pair.negative).to_string(),
        ]
    };
    let mut pass = KiCadPairPass {
        adopted: false,
        work_seconds: 0.0,
        native_checks: 0,
    };
    // Why nothing is tried, if so.
    let before = native_report::read_kicad_report(&directory.join("drc.json")).ok();
    let blocked = if routed.native.is_none() || before.is_none() {
        Some("KiCad did not check the board, so a coupled route could not be judged against it")
    } else if routed.route_reuse.is_some() {
        Some("the board reuses an earlier route's copper")
    } else {
        None
    };
    // The probe and the commit: what is left, the reserve at least.
    let reserve = pair_reserve(total);
    let cheap = left.max(reserve);
    let mut probe_entries: BTreeMap<String, KiCadDiffPair> = BTreeMap::new();
    // Pairs the probe coupled that are no pair by the board's geometry.
    let mut unworthy: BTreeMap<String, String> = BTreeMap::new();
    let mut rejected = None;
    let mut whole_rejected = None;
    let mut adopted: Option<(KiCadBoardRouterResult, bool)> = None;
    let stage = temporary_next_to(directory);
    let trial = temporary_next_to(&stage);
    let all_ids: Vec<[String; 2]> = pairs.iter().map(ids).collect();
    let coupled_in = |result: &KiCadBoardRouterResult, pair: &RecognisedPair| {
        result
            .diff_pairs
            .iter()
            .flat_map(|report| &report.pairs)
            .any(|found| found.positive == ids(pair)[0] && found.links_coupled > 0)
    };
    // First a probe: the recognised pairs' copper off a copy, the pairs
    // routed coupled between the other tracks, no KiCad check. It says
    // which pairs can couple on this board at all (a pair without two
    // parts that hold its pads side by side cannot), and which do so
    // between the tracks that are there.
    let mut coupling: Vec<&RecognisedPair> = Vec::new();
    // The board is routed again only where that can gain
    // (docs/experiments/pair-rows.md): a pair has a link that does not fail
    // at its own pads, and the routed board has no unconnected item (pairs
    // negotiated with every net cost connections: of nine boards routed
    // again with items open none was kept).
    let mut any_link = false;
    let mut whole_skipped = None;
    if blocked.is_none() {
        let left = (cheap / 2.0).clamp(LEAST_WORK, PROBE_MOST_WORK);
        let nets: BTreeSet<&str> = pairs
            .iter()
            .flat_map(|pair| [pair.positive.as_str(), pair.negative.as_str()])
            .collect();
        eprintln!(
            "differential pairs: {} recognised, trying them coupled on the routed board ({left:.0} s of work at most)",
            pairs.len()
        );
        staged(directory, &stage, board_id, Some(&nets))?;
        let probe = route_kicad_board(
            &stage,
            board_id,
            &trial,
            &pass_config(config, all_ids.clone(), left, false),
        );
        let _ = fs::remove_dir_all(&stage);
        let probed = fs::read_to_string(trial.join(format!("{board_id}.kicad_pcb")))
            .ok()
            .and_then(|text| parse(&text).ok());
        let _ = fs::remove_dir_all(&trial);
        let probe = probe?;
        pass.work_seconds += probe.work_seconds;
        for found in probe.diff_pairs.iter().flat_map(|report| &report.pairs) {
            probe_entries.insert(found.positive.clone(), found.clone());
        }
        // The pairs worth committing: coupled by the pair router, and a
        // pair by the board's geometry too.
        any_link = probe_entries.values().any(open_to_another_route);
        let linked = probe_entries.values().any(|found| found.links > 0);
        let open = before.as_ref().map_or(0, |before| errors_of(before).0);
        if linked && !any_link {
            whole_skipped = Some(
                "every pair with its pads side by side at two parts fails at its own pads"
                    .to_string(),
            );
        } else if any_link && open > 0 {
            any_link = false;
            whole_skipped = Some(format!(
                "the routed board has {open} unconnected items, and pairs negotiated with every net cost connections"
            ));
        }
        coupling = pairs
            .iter()
            .filter(|pair| {
                if !coupled_in(&probe, pair) {
                    return false;
                }
                let why = match &probed {
                    Some(probed) => not_worth(&pcb, probed, pair),
                    None => Some("the probe wrote no board".to_string()),
                };
                match why {
                    Some(why) => {
                        unworthy.insert(ids(pair)[0].clone(), why);
                        false
                    }
                    None => true,
                }
            })
            .collect();
    }
    // Then the whole board again, the pairs negotiated with every other
    // net: where the board has room for that it couples the most. Not
    // with length patterns that tune the board's tracks.
    let patterns = tuned(&pcb);
    // The pairs it plans: all recognised ones, then (once) without those
    // that came out coupled with their lengths further apart, which are
    // ordinary nets of the second try.
    let mut planned: Vec<&RecognisedPair> = pairs.iter().collect();
    let mut dropped: Vec<String> = Vec::new();
    for attempt in 0..2 {
        let left = left - pass.work_seconds;
        let (None, Some(before), false, true) = (blocked, &before, patterns, any_link) else {
            break;
        };
        if left < WHOLE_LEAST_WORK
            || route_work.is_some_and(|work| work > left - 2.0 * LEAST_WORK)
            || planned.is_empty()
        {
            break;
        }
        eprintln!(
            "differential pairs: {} recognised, routing the board again with {} of them coupled ({:.0} s of work at most); the routed board stays unless this one is no worse",
            pairs.len(),
            planned.len(),
            left - 2.0 * LEAST_WORK
        );
        staged(directory, &stage, board_id, None)?;
        // What this route must reach: its ladder ends at the first
        // attempt that does, and at the probes of a large board where the
        // pairs lose them (`Ladder::pairs_lost`).
        let (open, errors) = errors_of(before);
        let target = KiCadPairTarget {
            open,
            errors,
            ..Default::default()
        };
        let lost = target.lost.clone();
        let [first, plain] = whole_configs(
            config,
            planned.iter().map(|pair| ids(pair)).collect(),
            left - 2.0 * LEAST_WORK,
            target,
        );
        let (result, _) = first_or_race(&stage, board_id, &trial, &first, &plain);
        let lost = lost.lock().ok().and_then(|mut lost| lost.take());
        let _ = fs::remove_dir_all(&stage);
        let mut skewed: Vec<&RecognisedPair> = Vec::new();
        whole_rejected = None;
        match result {
            Ok(result) => {
                pass.work_seconds += result.work_seconds;
                pass.native_checks += result.kicad_checks_charged.max(1);
                let verdict = no_worse(before, &trial, board_id, &result).and_then(|written| {
                    let worth = pairs
                        .iter()
                        .filter(|pair| {
                            coupled_in(&result, pair) && not_worth(&pcb, &written, pair).is_none()
                        })
                        .count();
                    if worth == 0 {
                        return Err(
                            "no pair came out running more side by side than it did".to_string()
                        );
                    }
                    if shares(&written, &pairs) < shares(&pcb, &pairs) {
                        return Err(
                            "the pairs ran less side by side in all than they did".to_string()
                        );
                    }
                    // No coupled pair with its lengths further apart.
                    let mut first = None;
                    for pair in pairs.iter().filter(|pair| coupled_in(&result, pair)) {
                        if let Some(why) = skew_worse(&pcb, &written, pair) {
                            first.get_or_insert_with(|| {
                                format!("{} and {}: {why}", pair.positive, pair.negative)
                            });
                            skewed.push(pair);
                        }
                    }
                    first.map_or(Ok(()), Err)
                });
                match verdict {
                    Ok(()) => {
                        adopt(&trial, directory, board_id)?;
                        // The reasons are this route's from here on.
                        unworthy.clear();
                        probe_entries.clear();
                        for found in result.diff_pairs.iter().flat_map(|report| &report.pairs) {
                            probe_entries.insert(found.positive.clone(), found.clone());
                        }
                        adopted = Some((result, true));
                    }
                    Err(reason) => whole_rejected = Some(reason),
                }
            }
            Err(error) => {
                whole_rejected = Some(match lost {
                    Some(lost) => {
                        pass.work_seconds += lost.work_seconds;
                        lost.why
                    }
                    None => format!("the route failed: {error}"),
                });
            }
        }
        let _ = fs::remove_dir_all(&trial);
        if let Some(reason) = &whole_rejected {
            eprintln!(
                "differential pairs: the board routed again with the pairs coupled was not kept ({reason})"
            );
        }
        if adopted.is_some() || attempt > 0 || skewed.is_empty() {
            break;
        }
        for pair in &skewed {
            dropped.push(ids(pair)[0].clone());
        }
        planned.retain(|pair| !skewed.contains(pair));
    }
    if adopted.is_some() {
        for id in dropped {
            unworthy.insert(
                id,
                "routed coupled with the whole board its lengths ended too far apart, so the board kept has it as two ordinary nets".to_string(),
            );
        }
    }
    // Else the pairs that coupled in the probe, between the tracks that
    // are there: only they lose their copper, and KiCad checks the result.
    // Twice at most: a commit KiCad finds worse is tried once more without
    // the pairs its report names (`named_in`), one with a pair that gained
    // too little without that pair.
    let mut committing = coupling.clone();
    for round in 0..2 {
        let (None, None, Some(before)) = (blocked, &adopted, &before) else {
            break;
        };
        if committing.is_empty() {
            break;
        }
        let left = (cheap - pass.work_seconds).max(reserve / 2.0);
        // The commit: only the pairs that coupled lose their copper;
        // KiCad checks the result.
        let nets: BTreeSet<&str> = committing
            .iter()
            .flat_map(|pair| [pair.positive.as_str(), pair.negative.as_str()])
            .collect();
        staged(directory, &stage, board_id, Some(&nets))?;
        let result = route_kicad_board(
            &stage,
            board_id,
            &trial,
            &pass_config(
                config,
                committing.iter().map(|pair| ids(pair)).collect(),
                left,
                true,
            ),
        );
        let _ = fs::remove_dir_all(&stage);
        // The pairs a rejected commit is tried again without.
        let mut blamed: Vec<&RecognisedPair> = Vec::new();
        rejected = None;
        match result {
            Ok(result) => {
                pass.work_seconds += result.work_seconds;
                pass.native_checks += result.kicad_checks_charged.max(1);
                let verdict = match no_worse(before, &trial, board_id, &result) {
                    Err(reason) => {
                        let report = native_report::read_kicad_report(&trial.join("drc.json")).ok();
                        blamed = committing
                            .iter()
                            .filter(|pair| {
                                report.as_ref().is_some_and(|report| named_in(report, pair))
                            })
                            .copied()
                            .collect();
                        Err(reason)
                    }
                    Ok(written) => {
                        if !committing.iter().any(|pair| coupled_in(&result, pair)) {
                            Err("no pair coupled once the other pairs kept their copper"
                                .to_string())
                        } else {
                            let mut first = None;
                            for pair in &committing {
                                if let Some(why) = not_worth(&pcb, &written, pair) {
                                    first.get_or_insert(why);
                                    blamed.push(pair);
                                }
                            }
                            first.map_or(Ok(()), Err)
                        }
                    }
                };
                match verdict {
                    Ok(()) => {
                        adopt(&trial, directory, board_id)?;
                        adopted = Some((result, false));
                    }
                    Err(reason) => rejected = Some(reason),
                }
            }
            Err(error) => rejected = Some(format!("the coupled route failed: {error}")),
        }
        let _ = fs::remove_dir_all(&trial);
        let Some(reason) = &rejected else {
            break;
        };
        if round > 0 || blamed.is_empty() || blamed.len() == committing.len() {
            break;
        }
        eprintln!(
            "differential pairs: the {} pairs committed together were not kept ({reason}); once more without the {} of them it names",
            committing.len(),
            blamed.len()
        );
        for pair in &blamed {
            unworthy.insert(
                ids(pair)[0].clone(),
                format!("committed with the other coupled pairs it was not kept ({reason}); kept as routed"),
            );
        }
        committing.retain(|pair| !blamed.contains(pair));
    }
    let whole = adopted.as_ref().is_some_and(|(_, whole)| *whole);
    let adopted = adopted.map(|(result, _)| result);
    // The report: each recognised pair as the board kept has it.
    let kept_text;
    let kept_pcb = if adopted.is_some() {
        kept_text = fs::read_to_string(&board)
            .map_err(|error| format!("failed to read {}: {error}", board.display()))?;
        parse(&kept_text)?
    } else {
        pcb
    };
    let mut report = adopted
        .as_ref()
        .and_then(|result| result.diff_pairs.clone())
        .unwrap_or_default();
    let mut routed_entries: BTreeMap<String, KiCadDiffPair> = std::mem::take(&mut report.pairs)
        .into_iter()
        .map(|pair| (pair.positive.clone(), pair))
        .collect();
    // The route's own pairs (`pairs_first`): what it coupled stands on the
    // board unless the pass routed the board again, and of a pair it did
    // not couple its reason comes first.
    let mut in_the_route: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if !whole {
        let first = routed.diff_pairs.take().unwrap_or_default();
        if adopted.is_none() {
            report = KiCadDiffPairs {
                pairs: Vec::new(),
                ..first.clone()
            };
        }
        for pair in first.pairs {
            if pair.links_coupled > 0 {
                routed_entries.entry(pair.positive.clone()).or_insert(pair);
            } else if !pair.why.is_empty() {
                in_the_route.insert(pair.positive.clone(), pair.why);
            }
        }
    }
    for pair in &pairs {
        let id = ids(pair)[0].clone();
        let mut entry = entry(&kept_pcb, pair, routed_entries.get(&id));
        let coupled_now = routed_entries
            .get(&id)
            .is_some_and(|found| found.links_coupled > 0);
        let share = entry.coupled_share.unwrap_or(0.0);
        // The outcome is the copper's, whoever routed it: two nets from
        // neighbouring pins to neighbouring pins often run side by side
        // as ordinary nets.
        entry.outcome = if share >= COUPLED_SHARE {
            "coupled"
        } else if share >= PARTLY_SHARE {
            "partly coupled"
        } else {
            "single-ended"
        }
        .to_string();
        if !coupled_now {
            // Why it stayed as routed: what kept the pass from trying,
            // the pair router's own word, or what the judgement refused.
            let probed = probe_entries.get(&id);
            entry.why = match (blocked, probed) {
                (Some(blocked), _) => vec![blocked.to_string()],
                (None, _) if unworthy.contains_key(&id) => vec![unworthy[&id].clone()],
                (None, Some(found)) if found.links_coupled == 0 => {
                    if found.why.is_empty() {
                        vec![if found.links == 0 {
                            SIDE_BY_SIDE.to_string()
                        } else {
                            "the coupled run found no room on the routed board".to_string()
                        }]
                    } else {
                        found.why.clone()
                    }
                }
                (None, Some(_)) => vec![rejected.clone().unwrap_or_else(|| {
                    "it coupled only with other pairs' copper off the board".to_string()
                })],
                (None, None) => vec!["the pair router found no pair on these nets".to_string()],
            };
            if let Some(found) = probed {
                entry.width_mm = found.width_mm;
                entry.gap_mm = found.gap_mm;
                entry.source.clone_from(&found.source);
                entry.links = found.links;
            }
            entry.links_coupled = 0;
            if let Some(first) = in_the_route.get(&id).filter(|first| **first != entry.why) {
                let after = std::mem::take(&mut entry.why);
                entry.why = first
                    .iter()
                    .map(|why| format!("in the route: {why}"))
                    .chain(
                        after
                            .into_iter()
                            .map(|why| format!("after the route: {why}")),
                    )
                    .collect();
            }
        }
        // What the user can do about the commonest reason.
        for why in &mut entry.why {
            if why.ends_with(SIDE_BY_SIDE) {
                why.push_str(SIDE_BY_SIDE_LEVER);
            }
        }
        report.pairs.push(entry);
    }
    report.on = adopted.is_some() || report.pairs.iter().any(|pair| pair.links_coupled > 0);
    report.default = "recognised".into();
    report.reason = format!(
        "{} pairs recognised by name or pin; their coupled runs are tried after the route and kept where the board gets no worse (route-kicad-board also plans them with the board it routes from nothing)",
        pairs.len()
    );
    report.found = pairs.len();
    report.coupled = report
        .pairs
        .iter()
        .filter(|pair| pair.outcome == "coupled")
        .count();
    report.partly_coupled = report
        .pairs
        .iter()
        .filter(|pair| pair.outcome == "partly coupled")
        .count();
    report.fallen_back = report.found - report.coupled - report.partly_coupled;
    report.impedance = IMPEDANCE.to_string();
    let note = match (&whole_rejected, whole) {
        (_, true) => "; the board was routed again with the pairs coupled".to_string(),
        (Some(reason), false) => {
            format!("; the board routed again with the pairs coupled was not kept ({reason})")
        }
        (None, false) if whole_skipped.is_some() => format!(
            "; the board was not routed again with the pairs ({})",
            whole_skipped.as_deref().unwrap_or_default()
        ),
        (None, false) => String::new(),
    };
    report.summary = summary(&report.pairs, &note);
    eprintln!("differential pairs: {}", report.summary);
    if let (Some(result), true) = (&adopted, whole) {
        // The whole board is this route's: its numbers are the board's.
        let mut result = result.clone();
        result.work_seconds = routed.work_seconds;
        result.native_verification_seconds += routed.native_verification_seconds;
        result.diff_pairs = None;
        *routed = result;
        pass.adopted = true;
    } else if let Some(result) = adopted {
        pass.adopted = true;
        routed.native = result.native;
        routed.saved_copper = result.saved_copper;
        routed.native_verification_seconds += result.native_verification_seconds;
        if let Ok(copper) = pcb_kicad_file::board_stats::saved_copper(&kept_pcb) {
            routed.vias = copper.vias;
            routed.length_mm = copper.track_length_mm;
        }
    }
    routed.diff_pairs = Some(report);
    routed.work_seconds += pass.work_seconds;
    let report_path = directory.join("board-router.json");
    if report_path.is_file() {
        write_typed_json(&report_path, routed)?;
    }
    Ok(Some(pass))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(net: &str, layer: &str, a: [f64; 2], b: [f64; 2]) -> String {
        format!(
            "(segment (start {} {}) (end {} {}) (width 0.2) (layer \"{layer}\") (net \"{net}\"))",
            a[0], a[1], b[0], b[1]
        )
    }

    #[test]
    fn the_board_is_routed_again_for_a_link_that_does_not_fail_at_its_pads() {
        let pair = |links: usize, coupled: usize, why: &[&str]| KiCadDiffPair {
            links,
            links_coupled: coupled,
            why: why.iter().map(|why| why.to_string()).collect(),
            ..Default::default()
        };
        // No link: no two parts hold its pads side by side.
        assert!(!open_to_another_route(&pair(0, 0, &[])));
        assert!(open_to_another_route(&pair(1, 1, &[])));
        assert!(open_to_another_route(&pair(
            1,
            0,
            &["link 1: the coupled run was not routed (given up in the negotiation: no path)"]
        )));
        assert!(open_to_another_route(&pair(
            1,
            0,
            &["link 1: its copper is 0.039 mm from GND (needs 0.200)"]
        )));
        for at_the_pads in [
            "link 1: no launch clear of the pads",
            "link 2: the launches are too close for a coupled run",
            "link 1: a launch leads away from the link's other end",
            "link 1: the pin between its pads (ESD1.2) would be walled in by its stubs",
        ] {
            assert!(!open_to_another_route(&pair(1, 0, &[at_the_pads])));
            // One link at the pads, another between the tracks.
            assert!(open_to_another_route(&pair(
                2,
                0,
                &[at_the_pads, "link 2: a pad's stub does not reach the run"]
            )));
        }
        // A track that is there is not there in another route.
        assert!(open_to_another_route(&pair(
            1,
            0,
            &["link 1: the pin between its pads (existing track) would be walled in by its stubs"]
        )));
    }

    #[test]
    fn a_report_names_a_pair_by_a_net_in_an_error_or_an_unconnected_item() {
        let pair = |positive: &str, negative: &str| RecognisedPair {
            positive: positive.into(),
            negative: negative.into(),
            interface: "MIPI",
            by: "the nets' names".into(),
        };
        let report: Value = serde_json::from_str(
            r#"{"unconnected_items": [{"severity": "error", "items": [{"description": "Pad 2 [/CSI/A_N] of J1 on F.Cu"}]}],
                "violations": [{"severity": "warning", "items": [{"description": "Track [/B_P] on F.Cu"}]},
                               {"severity": "error", "items": [{"description": "Track [/C_P] on F.Cu"}]}]}"#,
        )
        .unwrap();
        assert!(named_in(&report, &pair("/CSI/A_P", "/CSI/A_N")));
        assert!(named_in(&report, &pair("/C_P", "/C_N")));
        // A warning does not count, nor a net whose name merely starts so.
        assert!(!named_in(&report, &pair("/B_P", "/B_N")));
        assert!(!named_in(&report, &pair("/CSI/A", "/CSI/B")));
    }

    #[test]
    fn the_reserve_is_a_share_of_the_budget_within_its_bounds() {
        assert_eq!(pair_reserve(30.0), 8.0);
        assert_eq!(pair_reserve(400.0), 20.0);
        assert_eq!(pair_reserve(1500.0), 40.0);
    }

    #[test]
    fn a_pair_side_by_side_measures_coupled_and_one_apart_does_not() {
        let beside = parse(&format!(
            "(kicad_pcb {} {} {})",
            track("D+", "F.Cu", [0.0, 0.0], [10.0, 0.0]),
            track("D-", "F.Cu", [0.0, 0.4], [10.0, 0.4]),
            track("D-", "F.Cu", [10.0, 0.4], [10.0, 2.4]),
        ))
        .unwrap();
        let (coupled, share, skew) = measured(&beside, "D+", "D-").unwrap();
        assert!((coupled - 10.0).abs() < 0.3, "{coupled}");
        assert!((share - 10.0 / 12.0).abs() < 0.03, "{share}");
        assert!((skew - 2.0).abs() < 1.0e-9);
        // Another layer, or far apart: not coupled.
        for other in [
            track("D-", "B.Cu", [0.0, 0.4], [10.0, 0.4]),
            track("D-", "F.Cu", [0.0, 3.0], [10.0, 3.0]),
            track("D-", "F.Cu", [5.0, -5.0], [5.2, 5.0]),
        ] {
            let apart = parse(&format!(
                "(kicad_pcb {} {other})",
                track("D+", "F.Cu", [0.0, 0.0], [10.0, 0.0])
            ))
            .unwrap();
            let (coupled, ..) = measured(&apart, "D+", "D-").unwrap();
            assert!(coupled < 0.5, "{other}: {coupled}");
        }
    }

    #[test]
    fn the_settings_and_exclusions_decide_before_the_pass() {
        let pcb = parse(
            "(kicad_pcb (footprint \"a\" (property \"Reference\" \"J1\") (pad \"1\" smd rect (net \"USB_D+\")) (pad \"2\" smd rect (net \"USB_D-\"))))",
        )
        .unwrap();
        let mut config = KiCadBoardRouterConfig::default();
        assert_eq!(pairs_for_pass(&pcb, &config).len(), 1);
        config.diff_pairs = Some(false);
        assert!(pairs_for_pass(&pcb, &config).is_empty());
        config.diff_pairs = Some(true);
        assert!(pairs_for_pass(&pcb, &config).is_empty());
        config.diff_pairs = None;
        config.excluded_pair_connections = vec![["USB_D+".into(), "USB_D-".into()]];
        assert!(pairs_for_pass(&pcb, &config).is_empty());
    }

    #[test]
    fn the_default_route_plans_the_recognised_pairs_only_from_nothing() {
        if std::env::var_os("PCB_ROUTER_DIFF_PAIRS").is_some() {
            return;
        }
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-pairs-first-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let board = |extra: &str| {
            fs::write(
                directory.join("b.kicad_pcb"),
                format!(
                    "(kicad_pcb (footprint \"a\" (property \"Reference\" \"J1\") (pad \"1\" smd rect (net \"USB_D+\")) (pad \"2\" smd rect (net \"USB_D-\"))){extra})"
                ),
            )
            .unwrap();
        };
        board("");
        let mut config = KiCadBoardRouterConfig::default();
        // Only where the caller asks (route mode).
        assert!(pairs_first(&directory, "b", &config).is_none());
        config.pairs_first = true;
        assert!(!config.pairs_first_on() && !config.diff_pairs_on());
        let first = pairs_first(&directory, "b", &config).expect("the pair is planned");
        assert_eq!(
            first.pair_filter,
            Some(vec![["USB_D+".to_string(), "USB_D-".to_string()]])
        );
        assert!(first.pairs_first_on() && first.diff_pairs_on());
        assert_eq!(first.diff_pairs_choice().default, "recognised");
        // That route is not wrapped again, and the pass's routes are not.
        assert!(pairs_first(&directory, "b", &first).is_none());
        let pass = pass_config(&config, Vec::new(), 10.0, true);
        assert!(!pass.pairs_first_on());
        assert!(pairs_first(&directory, "b", &pass).is_none());
        // The settings decide before it, and kept copper leaves the pairs
        // to the pass after the route.
        for explicit in [true, false] {
            let settings = KiCadBoardRouterConfig {
                diff_pairs: Some(explicit),
                ..config.clone()
            };
            assert!(pairs_first(&directory, "b", &settings).is_none());
        }
        board(" (segment (start 0 0) (end 1 0) (width 0.2) (layer \"F.Cu\") (net \"USB_D+\"))");
        assert!(pairs_first(&directory, "b", &config).is_none());
        let strip = KiCadBoardRouterConfig {
            existing_tracks: KiCadExistingTracks::Strip,
            ..config.clone()
        };
        assert!(pairs_first(&directory, "b", &strip).is_some());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_board_routed_again_follows_route_modes_rules() {
        let pairs = vec![["USB_D+".to_string(), "USB_D-".to_string()]];
        let target = KiCadPairTarget::default();
        let config = KiCadBoardRouterConfig::default();
        let [first, plain] = whole_configs(&config, pairs.clone(), 100.0, target);
        assert!(first.pairs_first_on());
        assert_eq!(first.pair_filter, Some(pairs));
        assert!(first.pair_target.is_some() && plain.pair_target.is_some());
        assert_eq!(first.ladder_budget_seconds, Some(100.0));
        // The race's other rungs know nothing of the pairs.
        assert!(!plain.pairs_first_on() && plain.pair_filter.is_none());
        assert_eq!(plain.diff_pairs, None);
        assert!(!plain.skip_native_verification);
    }

    #[test]
    fn a_pattern_without_its_tracks_tunes_nothing() {
        let board = |uuid: &str| {
            parse(&format!(
                "(kicad_pcb (segment (start 0 0) (end 1 0) (width 0.2) (layer \"F.Cu\") (net \"A\") (uuid \"{uuid}\")) (generated (uuid \"g\") (type tuning_pattern) (members \"t1\" \"t2\")))"
            ))
            .unwrap()
        };
        assert!(tuned(&board("t2")));
        assert!(!tuned(&board("other")));
    }

    #[test]
    fn the_summary_counts_and_names_the_first_reason() {
        let pair = |outcome: &str, why: &[&str]| KiCadDiffPair {
            positive: "D+".into(),
            negative: "D-".into(),
            interface: "USB".into(),
            outcome: outcome.into(),
            track_skew_mm: Some(1.25),
            why: why.iter().map(|why| why.to_string()).collect(),
            ..Default::default()
        };
        let line = summary(
            &[pair("coupled", &[]), pair("single-ended", &["no room"])],
            "",
        );
        assert!(
            line.starts_with("2 recognised (USB: D+ and D-, ...): 1 coupled, 0 partly, 1 routed single-ended; first reason: no room; largest skew 1.25 mm; impedance not controlled"),
            "{line}"
        );
    }
}
