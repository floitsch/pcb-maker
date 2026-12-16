// Copyright (C) 2026 Florian Loitsch.

//! Length matching without a rule (docs/router.md, "Length matching by
//! default"; docs/experiments/length-match.md has the measurements and the
//! judged list of interfaces).
//!
//! After the route and the pairs' pass, on the board as written:
//!
//! - **Within a pair.** A recognised pair that runs side by side (coupled
//!   or partly coupled by the copper) with its two track lengths further
//!   apart than its interface tolerates (`skew_tolerance`) gets a meander
//!   on the shorter net, on its lead outside the coupled run where one has
//!   room (that is where the two nets' lengths part), else on the run. The
//!   meanders are `lengths.rs`'s, checked against every clearance, and
//!   written as KiCad tuning patterns. KiCad then checks the board, and it
//!   replaces the routed one only where KiCad reports no more unconnected
//!   items and no more errors of any type (the pairs' pass's rule).
//! - **Between the lines of an interface.** The groups whose interface
//!   needs its lines matched (a MIPI or LVDS link's lanes against its
//!   clock, an HDMI link's lanes, an SD or eMMC bus, an RGMII direction)
//!   are recognised by name and reported with their spread and the
//!   interface's tolerance. They are not lengthened: the names say the
//!   interface, not its speed, and a bus matched to the fast mode's figure
//!   on a board that runs the slow one costs area for nothing.
//!
//! A custom `length` or `skew` rule on a net decides for it (`match_lengths`
//! does what the rule says); `"length_matching": false` leaves the report
//! and adds no meander.

use super::lengths::meander_net;
use super::pair_pass::{Tracks, adopt, length, no_worse, pass_config, tracks_of};
use super::*;
use crate::pair_recognition::{RecognisedPair, skew_tolerance};
use pcb_kicad_file::kicad_nets::{NetNames, node_net};
use pcb_kicad_file::kicad_sexpr::form_atom;
use pcb_router as core;

/// The share of each net's track beside the other from which a pair's
/// skew is matched (the pairs' pass's "partly coupled").
const MATCHED_SHARE: f64 = 0.2;
/// The KiCad checks one pass may run: the candidates together, then one
/// by one where that was refused.
const MOST_CHECKS: usize = 4;
/// The work of a check's route (every track is kept: nothing to route).
const CHECK_ROUTE_WORK: f64 = 2.0;

/// What the pass did (`match_lengths_after_route`).
pub struct KiCadLengthPass {
    /// Whether the board was replaced by one with meanders.
    pub adopted: bool,
    /// KiCad checks it ran.
    pub native_checks: usize,
}

/// A line of a matched group: a net, or a pair by its two nets.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct KiCadLengthGroupMember {
    pub nets: Vec<String>,
    /// Its track length in millimetres, vias not counted (a pair's: the
    /// mean of its two nets).
    pub length_mm: f64,
}

/// A group of lines whose interface needs them matched (the verdict's
/// `length_groups`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct KiCadLengthGroup {
    /// "MIPI lanes", "an SD or eMMC bus", ...
    pub interface: String,
    /// What names the group: the nets' common prefix.
    pub name: String,
    pub members: Vec<KiCadLengthGroupMember>,
    /// The longest member: what the others would be matched to.
    pub target_mm: f64,
    /// The longest member less the shortest.
    pub spread_mm: f64,
    pub tolerance_mm: f64,
    pub tolerance_source: String,
    pub within: bool,
    /// Whether every member has track (else the spread is of those that
    /// have).
    pub routed: bool,
    /// Always "reported": the tool does not lengthen groups.
    pub matched: String,
}

/// A net's own name in capitals, without its sheet path.
fn leaf_upper(net: &str) -> String {
    net.rsplit('/').next().unwrap_or(net).to_ascii_uppercase()
}

/// A name cut at its separators.
fn tokens(name: &str) -> Vec<&str> {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect()
}

/// The groups of the board by its nets' names. Precision first: a group
/// needs a word that says the interface and the lines that make it one.
pub fn length_groups(pcb: &Expr, pairs: &[RecognisedPair]) -> Vec<KiCadLengthGroup> {
    const GUIDE: &str = "Toradex Layout Design Guide";
    let long = |net: &str| length(&tracks_of(pcb, net));
    let mut groups = Vec::new();
    let mut push = |interface: &str,
                    name: String,
                    members: Vec<Vec<String>>,
                    tolerance: f64,
                    source: String| {
        let members: Vec<KiCadLengthGroupMember> = members
            .into_iter()
            .map(|nets| {
                let sum: f64 = nets.iter().map(|net| long(net)).sum();
                KiCadLengthGroupMember {
                    length_mm: (sum / nets.len() as f64 * 1000.0).round() / 1000.0,
                    nets,
                }
            })
            .collect();
        let with_track: Vec<f64> = members
            .iter()
            .map(|member| member.length_mm)
            .filter(|length| *length > 0.0)
            .collect();
        let longest = with_track.iter().copied().fold(0.0, f64::max);
        let shortest = with_track.iter().copied().fold(f64::INFINITY, f64::min);
        let spread = if with_track.is_empty() {
            0.0
        } else {
            ((longest - shortest) * 1000.0).round() / 1000.0
        };
        groups.push(KiCadLengthGroup {
            interface: interface.to_string(),
            name,
            routed: with_track.len() == members.len(),
            members,
            target_mm: longest,
            spread_mm: spread,
            tolerance_mm: tolerance,
            tolerance_source: source,
            within: spread <= tolerance,
            matched: "reported".to_string(),
        });
    };
    // A link's lanes: the recognised pairs of a clock-forwarded interface
    // that share their name up to the lane.
    for (interface, label, tolerance, source) in [
        (
            "MIPI",
            "MIPI lanes",
            1.5,
            format!("MIPI CSI-2/DSI, clock to data lanes 10 ps: {GUIDE}"),
        ),
        (
            "LVDS",
            "LVDS lanes",
            0.5,
            format!(
                "LVDS display, clock to data pairs 3.5 ps (the clock is not embedded; it depends on the pixel clock): {GUIDE}"
            ),
        ),
        (
            "HDMI",
            "HDMI lanes",
            22.0,
            format!("HDMI/DVI, clock to data pairs 150 ps: {GUIDE}"),
        ),
    ] {
        let mut links: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
        for pair in pairs.iter().filter(|pair| pair.interface == interface) {
            let sheet = pair
                .positive
                .rsplit_once('/')
                .map_or("", |(sheet, _)| sheet);
            let name = leaf_upper(&pair.positive);
            let mut words = tokens(&name);
            // The polarity and the lane are the last words.
            while words.len() > 1
                && words.last().is_some_and(|word| {
                    matches!(*word, "P" | "N" | "CLK" | "CK" | "CLOCK")
                        || word
                            .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                            .chars()
                            .all(|c| c.is_ascii_digit())
                            && word.len() <= 6
                            && word.chars().any(|c| c.is_ascii_digit())
                        || matches!(
                            word.trim_end_matches(['P', 'N']),
                            "D" | "CLK" | "CK" | "DATA" | "LANE"
                        )
                })
            {
                words.pop();
            }
            links
                .entry(format!("{sheet}/{}", words.join("_")))
                .or_default()
                .push(vec![pair.positive.clone(), pair.negative.clone()]);
        }
        for (name, members) in links {
            if members.len() >= 2 {
                push(label, name, members, tolerance, source.clone());
            }
        }
    }
    // The single-ended buses, by the nets' names.
    let names = NetNames::of(pcb);
    let mut nets: BTreeSet<String> = BTreeSet::new();
    for footprint in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        for pad in footprint
            .children()
            .iter()
            .filter(|item| item.head() == Some("pad"))
        {
            if let Some(net) = node_net(pad)
                && names.routable(net)
            {
                nets.insert(net.to_string());
            }
        }
    }
    // An SD or eMMC bus: a word that says it, a clock, a command line and
    // four data lines or more.
    let mut cards: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    // An RGMII direction: the word, its clock, control and four data lines.
    let mut rgmii: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for net in &nets {
        let name = leaf_upper(net);
        let words = tokens(&name);
        let sheet = net.rsplit_once('/').map_or("", |(sheet, _)| sheet);
        let Some(last) = words.last().copied() else {
            continue;
        };
        let line_of = |last: &str| -> Option<String> {
            let digits = last.trim_start_matches(|c: char| c.is_ascii_alphabetic());
            let letters = &last[..last.len() - digits.len()];
            match (letters, digits) {
                ("CLK" | "CK" | "SCK" | "SCLK", "") => Some("CLK".to_string()),
                ("CMD", "") => Some("CMD".to_string()),
                ("D" | "DAT" | "DATA", index) if !index.is_empty() && index.len() == 1 => {
                    Some(format!("D{index}"))
                }
                _ => None,
            }
        };
        let says_card = words.iter().any(|word| {
            [
                "SD", "SDIO", "SDMMC", "MMC", "EMMC", "SDHC", "USDHC", "SDCARD",
            ]
            .iter()
            .any(|known| word.trim_end_matches(|c: char| c.is_ascii_digit()) == *known)
        });
        if says_card && let Some(line) = line_of(last) {
            let bus = words[..words.len() - 1].join("_");
            cards
                .entry(format!("{sheet}/{bus}"))
                .or_default()
                .insert(line, net.clone());
        }
        if words.iter().any(|word| word.starts_with("RGMII")) {
            let rest: String = words
                .iter()
                .filter(|word| !word.starts_with("RGMII"))
                .copied()
                .collect::<Vec<_>>()
                .join("");
            let (bus, rest) = match rest.find("TX").or_else(|| rest.find("RX")) {
                Some(at) => (rest[..at].to_string(), &rest[at..]),
                None => continue,
            };
            let direction = &rest[..2];
            let line = match &rest[2..] {
                "C" | "CLK" | "CK" => "CLK".to_string(),
                "CTL" | "EN" | "DV" | "CTRL" => "CTL".to_string(),
                data if data.len() == 2 && data.starts_with('D') => data.to_string(),
                data if data.len() == 1 && data.chars().all(|c| c.is_ascii_digit()) => {
                    format!("D{data}")
                }
                _ => continue,
            };
            rgmii
                .entry(format!("{sheet}/{bus}{direction}"))
                .or_default()
                .insert(line, net.clone());
        }
    }
    for (name, lines) in cards {
        let data = lines.keys().filter(|line| line.starts_with('D')).count();
        if lines.contains_key("CLK") && lines.contains_key("CMD") && data >= 4 {
            push(
                "an SD or eMMC bus",
                name,
                lines.into_values().map(|net| vec![net]).collect(),
                15.0,
                format!(
                    "SD/MMC/SDIO, data to clock 100 ps at 52 MHz (20 ps, 3 mm, at SDR104: the names do not say the mode): {GUIDE}"
                ),
            );
        }
    }
    for (name, lines) in rgmii {
        let data = lines.keys().filter(|line| line.starts_with('D')).count();
        if lines.contains_key("CLK") && data >= 4 {
            push(
                "an RGMII direction",
                name,
                lines.into_values().map(|net| vec![net]).collect(),
                15.0,
                "RGMII, data to clock 100 ps of the +-500 ps the RGMII 2.0 specification gives the transmitter: the tool's own figure, the Toradex guide has none".to_string(),
            );
        }
    }
    groups
}

/// The parts a net's pads are on, and how many pads it has.
fn ends_of(pcb: &Expr, net: &str) -> (BTreeSet<String>, usize) {
    let mut parts = BTreeSet::new();
    let mut pads = 0;
    for (index, footprint) in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
        .enumerate()
    {
        for pad in footprint
            .children()
            .iter()
            .filter(|item| item.head() == Some("pad"))
        {
            if node_net(pad) == Some(net) {
                pads += 1;
                parts.insert(
                    form_atom(footprint, "uuid", 1)
                        .map_or_else(|| index.to_string(), str::to_string),
                );
            }
        }
    }
    (parts, pads)
}

/// A straight track of the board: its item's index, layer, ends, width.
struct Straight {
    index: usize,
    layer: usize,
    start: [f64; 2],
    end: [f64; 2],
    width: f64,
}

fn straights_of(pcb: &Expr, net: &str, layers: &[String]) -> Option<Vec<Straight>> {
    let point = |item: &Expr, head: &str| -> Option<[f64; 2]> {
        let form = item.child(head)?;
        Some([
            form.children().get(1)?.atom()?.parse().ok()?,
            form.children().get(2)?.atom()?.parse().ok()?,
        ])
    };
    let mut out = Vec::new();
    for (index, item) in pcb.children().iter().enumerate() {
        if item.head() != Some("segment") || node_net(item) != Some(net) {
            continue;
        }
        let name = form_atom(item, "layer", 1)?;
        out.push(Straight {
            index,
            layer: layers.iter().position(|layer| layer == name)?,
            start: point(item, "start")?,
            end: point(item, "end")?,
            width: form_atom(item, "width", 1)?.parse().ok()?,
        });
    }
    Some(out)
}

/// A pair whose shorter net is to be lengthened.
struct Candidate<'a> {
    pair: &'a RecognisedPair,
    /// The shorter net and the longer, by their names on the pads.
    short: &'a str,
    long: &'a str,
    skew: f64,
    tolerance: f64,
}

/// The board with the candidates' shorter nets lengthened, and per
/// candidate what its meanders added.
fn lengthened(
    pcb: &Expr,
    config: &KiCadBoardRouterConfig,
    candidates: &[&Candidate],
) -> Result<(Expr, Vec<f64>), String> {
    let layers = LayerTable::from_pcb(pcb)?.names;
    let names = NetNames::of(pcb);
    // The board without the shorter nets' straight tracks: they are the
    // routes the meanders go on, everything else is in their way.
    let mut tracks: Vec<Vec<Straight>> = Vec::new();
    let mut removed: BTreeSet<usize> = BTreeSet::new();
    for candidate in candidates {
        let straights = straights_of(pcb, candidate.short, &layers)
            .ok_or_else(|| format!("{}: a track could not be read", candidate.short))?;
        removed.extend(straights.iter().map(|track| track.index));
        tracks.push(straights);
    }
    let mut stripped = pcb.clone();
    if let Expr::List(items) = &mut stripped {
        let mut index = 0;
        items.retain(|_| {
            index += 1;
            !removed.contains(&(index - 1))
        });
    }
    let mut rules = config.clone();
    rules.bga_fanout = Some(false);
    rules.via_in_pad = Some(KiCadViaInPad::All(false));
    let mut board = lower(&stripped, &rules, false)?.board;
    keep_existing_copper(&mut board, true);
    let mut routes = vec![core::NetRoute::default(); board.nets.len()];
    let counted = vec![true; layers.len()];
    let mut added = Vec::new();
    let mut patterns = Vec::new();
    let mut candidate_pcb = pcb.clone();
    let Expr::List(items) = &mut candidate_pcb else {
        return Err("PCB root is not a list".into());
    };
    let mut dropped: BTreeSet<usize> = BTreeSet::new();
    let mut fresh: Vec<Expr> = Vec::new();
    for (candidate, straights) in candidates.iter().zip(&tracks) {
        let key = names.normalize(candidate.short);
        let Some(id) = board.nets.iter().position(|net| net.name == key) else {
            added.push(0.0);
            continue;
        };
        let id = id as core::NetId;
        routes[id as usize].segments = straights
            .iter()
            .map(|track| core::Segment {
                layer: track.layer,
                start: track.start,
                end: track.end,
                width: track.width,
            })
            .collect();
        // The lead first: a track with no track of the other net beside
        // its middle.
        let partner: Tracks = tracks_of(pcb, candidate.long);
        let lead = |segment: &core::Segment| {
            let middle = [
                (segment.start[0] + segment.end[0]) / 2.0,
                (segment.start[1] + segment.end[1]) / 2.0,
            ];
            let reach = 3.0 * segment.width + 0.3;
            !partner.iter().any(|(layer, a, b, _)| {
                layers.get(segment.layer) == Some(layer)
                    && core::geometry::point_segment_distance(middle, *a, *b) < reach
            })
        };
        let longest = length(&partner);
        let need = candidate.skew - candidate.tolerance / 2.0;
        let (gained, made) = meander_net(
            &board,
            config.net_rules.as_deref(),
            &mut routes,
            id,
            need,
            &counted,
            [
                longest - candidate.tolerance / 2.0,
                longest - candidate.tolerance,
                longest,
            ],
            Some(&lead),
        );
        added.push(gained);
        if gained <= 0.0 {
            continue;
        }
        patterns.extend(made);
        // The tracks as they are now: those the meanders left keep their
        // items, the others are written anew.
        let same = |track: &Straight, segment: &core::Segment| {
            track.layer == segment.layer && track.start == segment.start && track.end == segment.end
        };
        let route = &routes[id as usize];
        for track in straights {
            if !route.segments.iter().any(|segment| same(track, segment)) {
                dropped.insert(track.index);
            }
        }
        for segment in &route.segments {
            if !straights.iter().any(|track| same(track, segment)) {
                fresh.push(supplemental_segment_expr(&SupplementalSegment {
                    connection: key.to_string(),
                    start: nanometres(segment.start),
                    end: nanometres(segment.end),
                    width: segment.width,
                    layer: layers[segment.layer].clone(),
                }));
            }
        }
    }
    let mut index = 0;
    items.retain(|_| {
        index += 1;
        !dropped.contains(&(index - 1))
    });
    items.extend(fresh);
    write_length_patterns(&mut candidate_pcb, &board, &patterns, &layers)?;
    Ok((candidate_pcb, added))
}

fn rounded(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn skew_of(pcb: &Expr, pair: &RecognisedPair) -> Option<f64> {
    let (p, n) = (
        length(&tracks_of(pcb, &pair.positive)),
        length(&tracks_of(pcb, &pair.negative)),
    );
    (p > 0.0 && n > 0.0).then(|| (p - n).abs())
}

/// Reports the recognised pairs' skew against their interfaces'
/// tolerances and the matched groups' spread, and lengthens the shorter
/// net of a pair over its tolerance where KiCad finds the board no worse
/// for it. `checks`: the KiCad checks it may run. Returns `None` where
/// the board has neither a recognised pair nor a group: nothing is
/// written then.
pub fn match_lengths_after_route(
    directory: &Path,
    board_id: &str,
    config: &KiCadBoardRouterConfig,
    routed: &mut KiCadBoardRouterResult,
    checks: usize,
) -> Result<Option<KiCadLengthPass>, String> {
    let board_path = directory.join(format!("{board_id}.kicad_pcb"));
    let text = fs::read_to_string(&board_path)
        .map_err(|error| format!("failed to read {}: {error}", board_path.display()))?;
    let mut pcb = parse(&text)?;
    let pairs = pairs_for_pass(&pcb, config);
    let all_pairs = crate::pair_recognition::recognised_pairs(&pcb);
    let groups = length_groups(&pcb, &all_pairs);
    let reported = routed
        .diff_pairs
        .as_ref()
        .is_some_and(|report| report.default == "recognised");
    if (pairs.is_empty() || !reported) && groups.is_empty() {
        return Ok(None);
    }
    let mut pass = KiCadLengthPass {
        adopted: false,
        native_checks: 0,
    };
    let names = NetNames::of(&pcb);
    let ruled = |net: &str| {
        let key = names.normalize(net);
        config
            .length_rules
            .iter()
            .find(|rule| rule.nets.iter().any(|member| member.net == key))
            .map(|rule| rule.rule.clone())
    };
    // Per pair: its tolerance, and whether it is to be lengthened.
    let mut notes: BTreeMap<String, String> = BTreeMap::new();
    let mut tolerances: BTreeMap<String, (f64, &'static str)> = BTreeMap::new();
    let mut candidates: Vec<Candidate> = Vec::new();
    let before = native_report::read_kicad_report(&directory.join("drc.json")).ok();
    if reported {
        for pair in &pairs {
            let id = names.normalize(&pair.positive).to_string();
            if let Some(rule) = ruled(&pair.positive).or_else(|| ruled(&pair.negative)) {
                notes.insert(
                    id,
                    format!("the project's rule '{rule}' decides its lengths (verdict.lengths)"),
                );
                continue;
            }
            let Some(tolerance) = skew_tolerance(pair) else {
                continue;
            };
            tolerances.insert(id.clone(), tolerance);
            let Some(skew) = skew_of(&pcb, pair) else {
                continue;
            };
            if skew <= tolerance.0 {
                continue;
            }
            let share = routed
                .diff_pairs
                .iter()
                .flat_map(|report| &report.pairs)
                .find(|entry| entry.positive == id || entry.positive == pair.positive)
                .and_then(|entry| entry.coupled_share)
                .unwrap_or(0.0);
            let (ends_p, pads_p) = ends_of(&pcb, &pair.positive);
            let (ends_n, pads_n) = ends_of(&pcb, &pair.negative);
            let why = if share < MATCHED_SHARE {
                Some(
                    "routed single-ended: the skew of two nets that do not run side by side is the placement's and the route's, not a meander's to mend",
                )
            } else if ends_p != ends_n || ends_p.len() != 2 || pads_p != 2 || pads_n != 2 {
                Some(
                    "its nets do not each join the same two parts by two pads (a branch to a third part): their track lengths are no path lengths, so nothing was lengthened",
                )
            } else if !config.length_matching_on() {
                Some("length_matching is off")
            } else if routed.native.is_none() || before.is_none() {
                Some(
                    "KiCad did not check the board, so a lengthened net could not be judged against it",
                )
            } else if routed.route_reuse.is_some() {
                Some("the board reuses an earlier route's copper")
            } else if checks == 0 {
                Some("the budget had no work left for KiCad's check of the lengthened board")
            } else {
                None
            };
            if let Some(why) = why {
                notes.insert(id, why.to_string());
                continue;
            }
            let positive_shorter =
                length(&tracks_of(&pcb, &pair.positive)) < length(&tracks_of(&pcb, &pair.negative));
            let (short, long) = if positive_shorter {
                (pair.positive.as_str(), pair.negative.as_str())
            } else {
                (pair.negative.as_str(), pair.positive.as_str())
            };
            candidates.push(Candidate {
                pair,
                short,
                long,
                skew,
                tolerance: tolerance.0,
            });
        }
    }
    // The candidates together, then one by one where KiCad refused that.
    let mut tries: Vec<Vec<&Candidate>> = Vec::new();
    if !candidates.is_empty() {
        tries.push(candidates.iter().collect());
    }
    let mut lengthened_pairs: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    let mut singly = false;
    while let Some(set) = (!tries.is_empty()).then(|| tries.remove(0)) {
        let Some(before) = &before else {
            break;
        };
        if pass.native_checks >= checks.min(MOST_CHECKS) {
            for candidate in set {
                notes
                    .entry(names.normalize(&candidate.pair.positive).to_string())
                    .or_insert_with(|| {
                        "no KiCad check was left to try its meander alone".to_string()
                    });
            }
            continue;
        }
        let (candidate_pcb, added) = match lengthened(&pcb, config, &set) {
            Ok(made) => made,
            Err(error) => {
                for candidate in &set {
                    notes.insert(
                        names.normalize(&candidate.pair.positive).to_string(),
                        format!("the meander could not be placed: {error}"),
                    );
                }
                continue;
            }
        };
        for (candidate, added) in set.iter().zip(&added) {
            if *added <= 0.0 {
                notes.insert(
                    names.normalize(&candidate.pair.positive).to_string(),
                    format!(
                        "no straight track of {} with room for a meander: {:.2} mm are missing",
                        candidate.short,
                        candidate.skew - candidate.tolerance
                    ),
                );
            }
        }
        let placed: Vec<(&Candidate, f64)> = set
            .iter()
            .zip(&added)
            .filter(|(_, added)| **added > 0.0)
            .map(|(candidate, added)| (*candidate, *added))
            .collect();
        if placed.is_empty() {
            continue;
        }
        let stage = temporary_next_to(directory);
        let trial = temporary_next_to(&stage);
        copy_directory_tree(directory, &stage)?;
        native_report::remove_stale_board_run_reports(&stage)?;
        for name in [
            "board-router.json",
            "verdict.json",
            "review-findings.json",
            "verification.json",
        ] {
            let _ = fs::remove_file(stage.join(name));
        }
        let staged_board = stage.join(format!("{board_id}.kicad_pcb"));
        fs::write(&staged_board, format!("{}\n", encode(&candidate_pcb)))
            .map_err(|error| format!("failed to write {}: {error}", staged_board.display()))?;
        eprintln!(
            "length matching: {} pair{} lengthened to the interface's skew, KiCad checks the board; the routed board stays unless this one is no worse",
            placed.len(),
            if placed.len() == 1 { "" } else { "s" }
        );
        let check_config = KiCadBoardRouterConfig {
            diff_pairs: Some(false),
            pair_filter: None,
            length_matching: Some(false),
            ..pass_config(config, Vec::new(), CHECK_ROUTE_WORK, true)
        };
        let result = route_kicad_board(&stage, board_id, &trial, &check_config);
        let _ = fs::remove_dir_all(&stage);
        pass.native_checks += 1;
        let verdict = match &result {
            Ok(result) => no_worse(before, &trial, board_id, result).and_then(|written| {
                // The meanders are on the board as they were placed.
                for (candidate, _) in &placed {
                    let after = skew_of(&written, candidate.pair);
                    if after.is_none_or(|after| after >= candidate.skew) {
                        return Err(format!(
                            "{} and {} came out no nearer in length",
                            candidate.pair.positive, candidate.pair.negative
                        ));
                    }
                }
                Ok(written)
            }),
            Err(error) => Err(format!("the check's route failed: {error}")),
        };
        match (verdict, result) {
            (Ok(written), Ok(result)) => {
                adopt(&trial, directory, board_id)?;
                for (candidate, added) in &placed {
                    lengthened_pairs.insert(
                        names.normalize(&candidate.pair.positive).to_string(),
                        (candidate.skew, *added),
                    );
                }
                pcb = written;
                pass.adopted = true;
                routed.native = result.native;
                routed.saved_copper = result.saved_copper;
                routed.native_verification_seconds += result.native_verification_seconds;
                routed.work_seconds += result.work_seconds;
                if let Ok(copper) = pcb_kicad_file::board_stats::saved_copper(&pcb) {
                    routed.vias = copper.vias;
                    routed.length_mm = copper.track_length_mm;
                }
                if singly {
                    // The next one alone starts from this board.
                    continue;
                }
            }
            (Err(reason), _) => {
                eprintln!("length matching: the lengthened board was not kept ({reason})");
                if placed.len() > 1 && !singly {
                    singly = true;
                    tries = placed
                        .iter()
                        .map(|(candidate, _)| vec![*candidate])
                        .collect();
                } else {
                    for (candidate, _) in &placed {
                        notes.insert(
                            names.normalize(&candidate.pair.positive).to_string(),
                            format!("its meander was not kept: {reason}"),
                        );
                    }
                }
            }
            (Ok(_), Err(_)) => {}
        }
        let _ = fs::remove_dir_all(&trial);
    }
    // The report: each pair as the board kept has it.
    let mut over = 0;
    if let Some(report) = routed.diff_pairs.as_mut().filter(|_| reported) {
        for pair in &pairs {
            let id = names.normalize(&pair.positive).to_string();
            let Some(entry) = report
                .pairs
                .iter_mut()
                .find(|entry| entry.positive == id || entry.positive == pair.positive)
            else {
                continue;
            };
            let skew = skew_of(&pcb, pair);
            if let Some(skew) = skew {
                entry.track_skew_mm = Some(rounded(skew));
            }
            if let Some((before, added)) = lengthened_pairs.get(&id) {
                entry.track_skew_before_mm = Some(rounded(*before));
                entry.skew_meander_mm = Some(rounded(*added));
            }
            if let Some((tolerance, source)) = tolerances.get(&id) {
                entry.skew_tolerance_mm = Some(*tolerance);
                entry.skew_tolerance_source = source.to_string();
                entry.skew_within = skew.map(|skew| skew <= *tolerance + 1.0e-6);
            }
            if entry.skew_within == Some(false) {
                over += 1;
                entry.skew_note = notes.get(&id).cloned().unwrap_or_else(|| {
                    "the meanders that fitted left it over the tolerance".to_string()
                });
            } else if let Some(note) = notes.get(&id).filter(|_| !tolerances.contains_key(&id)) {
                entry.skew_note.clone_from(note);
            }
        }
        let matched = lengthened_pairs.len();
        if matched > 0 {
            // The summary's largest skew is the kept board's.
            let largest = report
                .pairs
                .iter()
                .filter_map(|pair| pair.track_skew_mm)
                .fold(0.0, f64::max);
            let was = lengthened_pairs
                .values()
                .map(|(before, _)| *before)
                .fold(largest, f64::max);
            report.summary = report.summary.replace(
                &format!("largest skew {was:.2} mm"),
                &format!("largest skew {largest:.2} mm"),
            );
        }
        if matched > 0 || over > 0 {
            let line = format!(
                "; skew against the interfaces' tolerances: {matched} lengthened by a meander, {over} over the tolerance (diff_pairs.pairs[].skew_note says why)"
            );
            report.summary.push_str(&line);
            eprintln!("length matching{}", line.replacen(';', ":", 1));
        }
    }
    routed.length_groups = if pass.adopted {
        length_groups(&pcb, &all_pairs)
    } else {
        groups
    };
    for group in &routed.length_groups {
        eprintln!(
            "length matching: {} {}: {} lines, {:.2} mm between the longest and the shortest, the interface tolerates {} mm ({}); reported, not lengthened",
            group.interface,
            group.name,
            group.members.len(),
            group.spread_mm,
            group.tolerance_mm,
            if group.within { "within" } else { "over" }
        );
    }
    let report_path = directory.join("board-router.json");
    if report_path.is_file() {
        write_typed_json(&report_path, routed)?;
    }
    Ok(Some(pass))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(net: &str) -> String {
        format!(
            "(footprint \"x\" (layer \"F.Cu\") (at 0 0) (pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\") (net \"{net}\")))"
        )
    }

    fn track(net: &str, a: [f64; 2], b: [f64; 2]) -> String {
        format!(
            "(segment (start {} {}) (end {} {}) (width 0.2) (layer \"F.Cu\") (net \"{net}\"))",
            a[0], a[1], b[0], b[1]
        )
    }

    #[test]
    fn a_card_bus_is_a_group_and_an_spi_bus_is_none() {
        let mut text = String::from("(kicad_pcb ");
        for (index, line) in ["CLK", "CMD", "D0", "D1", "D2", "D3"].iter().enumerate() {
            let net = format!("/SDIO_{line}");
            text += &pad(&net);
            text += &pad(&net);
            text += &track(
                &net,
                [0.0, index as f64],
                [10.0 + index as f64, index as f64],
            );
        }
        for line in ["SPI_SCK", "SPI_MOSI", "SPI_MISO", "I2C_SCL", "I2C_SDA"] {
            text += &pad(line);
            text += &pad(line);
        }
        text += ")";
        let pcb = parse(&text).unwrap();
        let groups = length_groups(&pcb, &[]);
        assert_eq!(groups.len(), 1, "{groups:?}");
        let group = &groups[0];
        assert_eq!(group.interface, "an SD or eMMC bus");
        assert_eq!(group.members.len(), 6);
        assert_eq!(group.spread_mm, 5.0);
        assert_eq!(group.target_mm, 15.0);
        assert!(group.within && group.routed);
    }

    #[test]
    fn a_links_lanes_are_a_group_by_their_pairs() {
        let pair = |name: &str| RecognisedPair {
            positive: format!("/cam/CSI0_{name}_P"),
            negative: format!("/cam/CSI0_{name}_N"),
            interface: "MIPI",
            by: "the nets' names".to_string(),
        };
        let pairs = [pair("D0"), pair("D1"), pair("CLK")];
        let mut text = String::from("(kicad_pcb ");
        for (index, pair) in pairs.iter().enumerate() {
            for net in [&pair.positive, &pair.negative] {
                text += &track(net, [0.0, 0.0], [10.0 + 2.0 * index as f64, 0.0]);
            }
        }
        text += ")";
        let pcb = parse(&text).unwrap();
        let groups = length_groups(&pcb, &pairs);
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_eq!(groups[0].interface, "MIPI lanes");
        assert_eq!(groups[0].name, "/cam/CSI0");
        assert_eq!(groups[0].spread_mm, 4.0);
        assert!(!groups[0].within);
    }

    #[test]
    fn a_slow_bus_has_no_tolerance_and_usb_a_loose_one() {
        let pair = |positive: &str, interface: &'static str| RecognisedPair {
            positive: positive.to_string(),
            negative: String::new(),
            interface,
            by: String::new(),
        };
        assert_eq!(skew_tolerance(&pair("CAN_P", "CAN")), None);
        assert_eq!(skew_tolerance(&pair("USB_D+", "USB")).unwrap().0, 1.1);
        assert_eq!(skew_tolerance(&pair("USB3_SSTX_P", "USB")).unwrap().0, 0.15);
        assert_eq!(skew_tolerance(&pair("TMDS_D0_P", "HDMI")).unwrap().0, 0.75);
    }
}
