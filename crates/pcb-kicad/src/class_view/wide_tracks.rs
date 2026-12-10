// Copyright (C) 2026 Florian Loitsch.

use super::KiCadProjectRulesReport;
use crate::designer_pours::{
    KiCadPourTerminal, KiCadPourTrack, RoutedCopper, routed_copper, terminals,
};
use crate::kicad_nets::net_codes;
use crate::project_rules::width_class;
use crate::{DrcTally, Expr, NetNames};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KiCadClassTrackWidths {
    pub net: String,
    pub class: String,
    /// The preferred width in the saved project's net class.
    pub class_width_mm: f64,
    pub tracks: Vec<KiCadPourTrack>,
    /// Length measured below the class's preferred width.
    pub below_class_width_mm: f64,
    /// Active native width errors naming this net, when DRC was run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_width_errors: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<KiCadReferenceTrackWidths>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KiCadReferenceTrackWidths {
    pub board: PathBuf,
    pub terminals: Vec<KiCadPourTerminal>,
    pub tracks: Vec<KiCadPourTrack>,
}

fn width_lengths(copper: RoutedCopper) -> Vec<KiCadPourTrack> {
    copper
        .tracks
        .into_iter()
        .map(|((layer, nanometres), length_mm)| KiCadPourTrack {
            layer,
            width_mm: nanometres as f64 / 1_000_000.0,
            length_mm,
        })
        .collect()
}

pub(super) fn matching_terminals(
    candidate: &Expr,
    reference: &Expr,
) -> BTreeMap<String, BTreeSet<KiCadPourTerminal>> {
    let mut groups = terminals(candidate, &net_codes(candidate));
    let reference = terminals(reference, &net_codes(reference));
    groups.retain(|name, group| reference.get(name) == Some(group));
    groups
}

pub(crate) fn class_track_widths(
    rules: &KiCadProjectRulesReport,
    board: &Expr,
    native: Option<&DrcTally>,
) -> Vec<KiCadClassTrackWidths> {
    let Some(default_width) = rules.class_values.get("Default").and_then(|width| width[0]) else {
        return Vec::new();
    };
    let names = NetNames::of(board);
    let wide_class = |net: &str| {
        let class = width_class(
            rules.net_classes.get(names.normalize(net)),
            &rules.class_values,
        );
        let width = rules.class_values.get(class)?[0]?;
        (width > default_width + 1.0e-6).then_some((class, width))
    };
    let Ok(copper) = routed_copper(board, &net_codes(board), |net| wide_class(net).is_some())
    else {
        return Vec::new();
    };
    copper
        .into_iter()
        .filter_map(|(net, copper)| {
            let (class, class_width_mm) = wide_class(&net)?;
            let tracks = width_lengths(copper);
            if tracks.is_empty() {
                return None;
            }
            let below_class_width_mm = tracks
                .iter()
                .filter(|track| track.width_mm + 1.0e-6 < class_width_mm)
                .fold(0.0, |length, track| length + track.length_mm);
            let native_width_errors = native.map(|drc| {
                drc.findings
                    .iter()
                    .filter(|finding| {
                        matches!(finding.kind.as_str(), "track_width" | "connection_width")
                            && finding
                                .nets
                                .iter()
                                .any(|name| names.normalize(name) == names.normalize(&net))
                    })
                    .count()
            });
            Some(KiCadClassTrackWidths {
                net,
                class: class.into(),
                class_width_mm,
                tracks,
                below_class_width_mm,
                native_width_errors,
                reference: None,
            })
        })
        .collect()
}

pub(super) fn add_reference_track_widths(
    widths: &mut [KiCadClassTrackWidths],
    path: &Path,
    reference: &Expr,
    matching: &BTreeMap<String, BTreeSet<KiCadPourTerminal>>,
) {
    if widths.is_empty() {
        return;
    }
    let nets: BTreeSet<_> = widths.iter().map(|width| width.net.as_str()).collect();
    let Ok(mut copper) = routed_copper(reference, &net_codes(reference), |name| {
        nets.contains(name) && matching.contains_key(name)
    }) else {
        return;
    };
    for width in widths {
        let Some(reference_copper) = copper.remove(&width.net) else {
            continue;
        };
        let tracks = width_lengths(reference_copper);
        if !tracks.is_empty() {
            width.reference = Some(KiCadReferenceTrackWidths {
                board: path.into(),
                terminals: matching[&width.net].iter().cloned().collect(),
                tracks,
            });
        }
    }
}

/// A supply net widened on the routed copper, measured on the written
/// board (`KiCadVerdict::supply_widths`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KiCadSupplyTrackWidths {
    pub net: String,
    /// The width the router gave it at most and its class's.
    pub width_mm: f64,
    pub class_width_mm: f64,
    /// Its tracks' length, and of it what runs narrower than the least
    /// width it is widened to (its class's width where the wider track had
    /// no room, the necks).
    pub length_mm: f64,
    pub necked_mm: f64,
    /// The least width it is widened to (a net on a power path takes steps
    /// between this and `width_mm`).
    pub least_mm: f64,
    /// Whether its parts put it on a power path (a power-output pin, an
    /// inductor, ferrite or fuse in series, or a sense resistor, a diode
    /// or a transistor's channel that carries a supply's current to it),
    /// whatever its name.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub power_path: bool,
    /// The longest run of connected track at its class's width or
    /// narrower, and the narrowest track in that run.
    pub narrow_run_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub narrow_run_width_mm: Option<f64>,
}

/// A straight track: its ends and its width.
type Track = ([f64; 2], [f64; 2], f64);

/// The tracks of one net at its class's width or narrower: the longest
/// run of them joined end to end (through vias too: ends at one place are
/// joined), as its length and its narrowest width.
fn longest_narrow_run(tracks: &[Track]) -> Option<(f64, f64)> {
    // Ends to a micrometre.
    let key = |point: [f64; 2]| {
        (
            (point[0] * 1000.0).round() as i64,
            (point[1] * 1000.0).round() as i64,
        )
    };
    let mut group: Vec<usize> = (0..tracks.len()).collect();
    fn root(group: &mut [usize], mut at: usize) -> usize {
        while group[at] != at {
            group[at] = group[group[at]];
            at = group[at];
        }
        at
    }
    let mut ends: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    for (index, (start, end, _)) in tracks.iter().enumerate() {
        for point in [*start, *end] {
            if let Some(&other) = ends.get(&key(point)) {
                let (a, b) = (root(&mut group, index), root(&mut group, other));
                group[a] = b;
            } else {
                ends.insert(key(point), index);
            }
        }
    }
    let mut runs: BTreeMap<usize, (f64, f64)> = BTreeMap::new();
    for (index, (start, end, width)) in tracks.iter().enumerate() {
        let run = runs
            .entry(root(&mut group, index))
            .or_insert((0.0, f64::INFINITY));
        run.0 += (end[0] - start[0]).hypot(end[1] - start[1]);
        run.1 = run.1.min(*width);
    }
    runs.into_values().max_by(|a, b| a.0.total_cmp(&b.0))
}

/// `supplies` (the router's `rules.supply_widths`) measured on `board`:
/// the nets with tracks.
pub(crate) fn supply_track_widths(
    supplies: &[crate::KiCadSupplyWidth],
    board: &Expr,
) -> Vec<KiCadSupplyTrackWidths> {
    if supplies.is_empty() {
        return Vec::new();
    }
    let names = NetNames::of(board);
    let chosen: BTreeMap<&str, &crate::KiCadSupplyWidth> = supplies
        .iter()
        .map(|supply| (supply.net.as_str(), supply))
        .collect();
    let codes = net_codes(board);
    let Ok(copper) = routed_copper(board, &codes, |net| {
        chosen.contains_key(names.normalize(net))
    }) else {
        return Vec::new();
    };
    let least = |supply: &crate::KiCadSupplyWidth| {
        supply.steps().last().copied().unwrap_or(supply.width_mm)
    };
    let mut widths: BTreeMap<&str, KiCadSupplyTrackWidths> = BTreeMap::new();
    for (net, copper) in copper {
        let supply = chosen[names.normalize(&net)];
        let entry = widths
            .entry(supply.net.as_str())
            .or_insert(KiCadSupplyTrackWidths {
                net: supply.net.clone(),
                width_mm: supply.width_mm,
                class_width_mm: supply.class_width_mm,
                length_mm: 0.0,
                necked_mm: 0.0,
                least_mm: least(supply),
                power_path: supply.power_path(),
                narrow_run_mm: 0.0,
                narrow_run_width_mm: None,
            });
        for track in width_lengths(copper) {
            entry.length_mm += track.length_mm;
            if track.width_mm + 1.0e-6 < entry.least_mm {
                entry.necked_mm += track.length_mm;
            }
        }
    }
    // The straight tracks at the class's width or narrower, per net.
    let mut narrow: BTreeMap<&str, Vec<Track>> = BTreeMap::new();
    for item in board
        .children()
        .iter()
        .filter(|item| item.head() == Some("segment"))
    {
        let Some(supply) = pcb_kicad_file::kicad_nets::item_net(item, &codes)
            .and_then(|net| chosen.get(names.normalize(net)))
        else {
            continue;
        };
        if let (Ok(width), Ok(start), Ok(end)) = (
            pcb_kicad_file::kicad_sexpr::form_f64(item, "width", 1),
            pcb_kicad_file::kicad_sexpr::form_xy(item, "start"),
            pcb_kicad_file::kicad_sexpr::form_xy(item, "end"),
        ) && width <= supply.class_width_mm + 1.0e-6
        {
            narrow
                .entry(supply.net.as_str())
                .or_default()
                .push((start, end, width));
        }
    }
    for (net, tracks) in narrow {
        if let (Some(entry), Some((length, width))) =
            (widths.get_mut(net), longest_narrow_run(&tracks))
        {
            entry.narrow_run_mm = (length * 1000.0).round() / 1000.0;
            entry.narrow_run_width_mm = Some((width * 1.0e6).round() / 1.0e6);
        }
    }
    widths
        .into_values()
        .filter(|width| width.length_mm > 0.0)
        .map(|mut width| {
            width.length_mm = (width.length_mm * 1000.0).round() / 1000.0;
            width.necked_mm = (width.necked_mm * 1000.0).round() / 1000.0;
            width
        })
        .collect()
}

/// A run of track at its class's width or narrower this long on a net on
/// a power path is named in the verdict (`power_widths_action`).
const LONG_RUN_MM: f64 = 10.0;

/// The verdict's line for the nets on a power path (a power-output pin, an
/// inductor, ferrite or fuse in series) that keep their class's width or
/// a neck's over `LONG_RUN_MM` of connected track: the nets with the
/// length and the width, the longest first, and what gives them a width.
pub(crate) fn power_widths_action(widths: &[KiCadSupplyTrackWidths]) -> Option<String> {
    let mut narrow: Vec<&KiCadSupplyTrackWidths> = widths
        .iter()
        .filter(|width| width.power_path && width.narrow_run_mm >= LONG_RUN_MM)
        .collect();
    if narrow.is_empty() {
        return None;
    }
    narrow.sort_by(|a, b| {
        b.narrow_run_mm
            .total_cmp(&a.narrow_run_mm)
            .then_with(|| a.net.cmp(&b.net))
    });
    let mm = |value: f64| {
        let text = format!("{value:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    const NAMED: usize = 4;
    let listed: Vec<String> = narrow
        .iter()
        .take(NAMED)
        .map(|width| {
            format!(
                "{} {:.0} mm at {} mm (its pads take {} mm)",
                width.net,
                width.narrow_run_mm,
                mm(width.narrow_run_width_mm.unwrap_or(width.class_width_mm)),
                mm(width.width_mm),
            )
        })
        .collect();
    let more = narrow.len().saturating_sub(NAMED);
    let example: Vec<String> = narrow
        .iter()
        .take(NAMED)
        .map(|width| format!("{:?}", width.net))
        .collect();
    Some(format!(
        "{} net{} on a power path keep{} a signal's width over a long run: {}{}. A power-output pin, an inductor, a ferrite or a fuse on them, or a sense resistor, a diode or a transistor between them and a supply, says they carry a supply's current; the tool widens such a net only where the wider track keeps every clearance, and these runs had no room. Check the current they carry; a net class with a width routes them at it from the start and makes the room, in the router config: {{\"net_classes\": [{{\"name\": \"Power\", \"nets\": [{}], \"track_width_mm\": {}}}]}} (supply_widths has every net's narrow_run_mm)",
        narrow.len(),
        if narrow.len() == 1 { "" } else { "s" },
        if narrow.len() == 1 { "s" } else { "" },
        listed.join(", "),
        if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        },
        example.join(", "),
        mm(narrow[0]
            .width_mm
            .min(narrow[0].least_mm.max(narrow[0].class_width_mm * 2.0))),
    ))
}

/// How the verdict's line on the widened supplies starts.
pub(crate) const SUPPLY_WIDTHS_LINE: &str =
    "supply nets without a class width were widened where their track had room";

/// The verdict's line for the supply nets widened on the routed copper:
/// how many to which width, how much of their track took it, the net with
/// the most left narrower, and how to set another width.
pub(crate) fn supply_widths_action(widths: &[KiCadSupplyTrackWidths]) -> Option<String> {
    if widths.is_empty() {
        return None;
    }
    let mm = |value: f64| {
        let text = format!("{value:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    // Per least width and class width (micrometres): the nets.
    let mut groups: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    for width in widths {
        *groups
            .entry((
                (width.least_mm * 1000.0).round() as i64,
                (width.class_width_mm * 1000.0).round() as i64,
            ))
            .or_default() += 1;
    }
    let mut listed: Vec<String> = groups
        .iter()
        .rev()
        .map(|((width, class), nets)| {
            format!(
                "{nets} at {} mm (class {} mm)",
                mm(*width as f64 / 1000.0),
                mm(*class as f64 / 1000.0)
            )
        })
        .collect();
    // The nets on a power path take more where they have the room.
    let power: Vec<&KiCadSupplyTrackWidths> = widths
        .iter()
        .filter(|width| width.power_path && width.width_mm > width.least_mm + 1.0e-6)
        .collect();
    if let Some(widest) = power
        .iter()
        .map(|width| width.width_mm)
        .max_by(f64::total_cmp)
    {
        listed.push(format!(
            "{} of them on a power path up to their pads' width ({} mm at most)",
            power.len(),
            mm(widest)
        ));
    }
    let length: f64 = widths.iter().map(|width| width.length_mm).sum();
    let necked: f64 = widths.iter().map(|width| width.necked_mm).sum();
    let narrow = widths
        .iter()
        .filter(|width| width.necked_mm > 0.001)
        .max_by(|a, b| a.necked_mm.total_cmp(&b.necked_mm));
    let narrow = narrow.map_or(String::new(), |narrow| {
        format!(
            "; most left narrower on {} ({:.1} of {:.1} mm)",
            narrow.net, narrow.necked_mm, narrow.length_mm
        )
    });
    Some(format!(
        "{SUPPLY_WIDTHS_LINE}: {}, {:.0} % of their {:.0} mm{narrow}. A track keeps its class's width beside other copper, at another net's thermal spokes and at narrow pads; a net_classes entry sets a net's width (supply_widths)",
        listed.join(", "),
        100.0 * (length - necked) / length.max(1.0e-9),
        length,
    ))
}

pub(crate) fn wide_track_actions(widths: &[KiCadClassTrackWidths]) -> Vec<String> {
    widths.iter().filter(|width| width.below_class_width_mm > 0.001).take(4).map(|width| {
        let native = width.native_width_errors.map_or(String::new(), |errors| {
                format!(" KiCad reported {errors} active width {} naming this net.",
                    if errors == 1 { "error" } else { "errors" })
        });
            let reference = if width.reference.is_some() {
                " and the reference route for the same terminals"
            } else {
                ""
            };
        format!(
                "{} uses {:.3} mm of track below its class {} preferred width of {} mm. See class_track_widths for the measured widths by layer{reference}.{native}",
            width.net, width.below_class_width_mm, width.class, width.class_width_mm,
        )
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, tally_drc};
    use serde_json::json;

    fn fixture() -> Expr {
        parse(
            r#"(kicad_pcb
            (footprint "J" (property "Reference" "J6") (pad "1" smd rect (net "/bat_+")))
            (footprint "Q" (property "Reference" "Q2") (pad "3" smd rect (net "/bat_+")))
            (segment (start 1 0) (end 1.5 0) (width 0.127) (layer "B.Cu") (net "/bat_+"))
            (segment (start 1.5 0) (end 11.5 0) (width 1) (layer "F.Cu") (net "/bat_+")))"#,
        )
        .unwrap()
    }

    #[test]
    fn widened_supplies_are_measured_and_named_in_one_line() {
        let board = fixture();
        let supplies = vec![crate::KiCadSupplyWidth {
            net: "bat_+".into(),
            width_mm: 1.0,
            least_mm: 1.0,
            class_width_mm: 0.5,
            why: "name".into(),
            pads: 2,
            median_pad_mm: 1.0,
        }];
        let widths = supply_track_widths(&supplies, &board);
        assert_eq!(
            widths,
            vec![KiCadSupplyTrackWidths {
                net: "bat_+".into(),
                width_mm: 1.0,
                class_width_mm: 0.5,
                length_mm: 10.5,
                necked_mm: 0.5,
                least_mm: 1.0,
                power_path: false,
                narrow_run_mm: 0.5,
                narrow_run_width_mm: Some(0.127),
            }]
        );
        let line = supply_widths_action(&widths).unwrap();
        assert!(
            line.starts_with(
                "supply nets without a class width were widened where their track had room: 1 at 1 mm (class 0.5 mm), 95 % of their 10 mm; most left narrower on bat_+ (0.5 of 10.5 mm). "
            ),
            "{line}"
        );
        assert!(supply_widths_action(&[]).is_none());
        assert!(power_widths_action(&widths).is_none());
    }

    #[test]
    fn a_power_path_left_narrow_over_a_long_run_is_named_with_what_gives_it_a_width() {
        // A switch node: 12 mm at the class's width through a via (two
        // tracks that meet), 2 mm apart from them, 5 mm widened.
        let board = parse(
            r#"(kicad_pcb
            (footprint "L" (property "Reference" "L1") (pad "1" smd rect (net "/SW")))
            (segment (start 0 0) (end 7 0) (width 0.25) (layer "F.Cu") (net "/SW"))
            (segment (start 7 0) (end 12 0) (width 0.127) (layer "B.Cu") (net "/SW"))
            (segment (start 12 0) (end 17 0) (width 1) (layer "B.Cu") (net "/SW"))
            (segment (start 17 0) (end 19 0) (width 0.25) (layer "B.Cu") (net "/SW"))
            (segment (start 0 5) (end 30 5) (width 0.25) (layer "F.Cu") (net "/+5V")))"#,
        )
        .unwrap();
        let supply = |net: &str, width_mm: f64, why: &str| crate::KiCadSupplyWidth {
            net: net.into(),
            width_mm,
            least_mm: 0.5,
            class_width_mm: 0.25,
            why: why.into(),
            pads: 3,
            median_pad_mm: width_mm,
        };
        // A rail by its name alone is not on a power path.
        let supplies = vec![
            supply("SW", 2.0, "inductor or fuse"),
            supply("+5V", 0.5, "name"),
        ];
        let widths = supply_track_widths(&supplies, &board);
        let node = widths.iter().find(|width| width.net == "SW").unwrap();
        assert!(node.power_path);
        assert_eq!(node.narrow_run_mm, 12.0);
        assert_eq!(node.narrow_run_width_mm, Some(0.127));
        assert_eq!(node.necked_mm, 14.0);
        let line = power_widths_action(&widths).unwrap();
        assert!(
            line.starts_with(
                "1 net on a power path keeps a signal's width over a long run: SW 12 mm at 0.127 mm (its pads take 2 mm). "
            ),
            "{line}"
        );
        assert!(
            line.contains(
                r#"{"net_classes": [{"name": "Power", "nets": ["SW"], "track_width_mm": 0.5}]}"#
            ),
            "{line}"
        );
        let all = supply_widths_action(&widths).unwrap();
        assert!(
            all.contains("2 at 0.5 mm (class 0.25 mm), 1 of them on a power path up to their pads' width (2 mm at most)"),
            "{all}"
        );
    }

    #[test]
    fn wide_classes_report_both_track_widths_and_separate_native_errors() {
        let rules = KiCadProjectRulesReport {
            net_classes: [(
                "bat_+".into(),
                vec!["ClearanceOnly".into(), "BatteryFeed".into()],
            )]
            .into(),
            class_values: [
                ("BatteryFeed".into(), [Some(1.0), None]),
                ("ClearanceOnly".into(), [None, Some(0.35)]),
                ("Default".into(), [Some(0.2), None]),
            ]
            .into(),
            ..Default::default()
        };
        let board = fixture();
        let report = tally_drc(&json!({"violations":[
            {"type":"track_width", "severity":"error", "items":[{"description":"Track [/bat_+] on B.Cu"}]},
            {"type":"track_width", "severity":"error", "items":[{"description":"Track [different] on B.Cu"}]},
            {"type":"track_width", "severity":"warning", "items":[{"description":"Track [/bat_+] on B.Cu"}]}
        ]}));
        let mut widths = class_track_widths(&rules, &board, Some(&report));
        assert_eq!(widths.len(), 1);
        assert_eq!(widths[0].class, "BatteryFeed");
        assert_eq!(widths[0].tracks.len(), 2);
        assert_eq!(widths[0].below_class_width_mm, 0.5);
        assert_eq!(widths[0].native_width_errors, Some(1));
        assert_eq!(
            class_track_widths(&rules, &board, None)[0].native_width_errors,
            None
        );
        let wrong_pad = parse(&crate::encode(&board).replace("(pad \"3\"", "(pad \"4\"")).unwrap();
        for reference in [&wrong_pad, &board] {
            add_reference_track_widths(
                &mut widths,
                Path::new("source.kicad_pcb"),
                reference,
                &matching_terminals(&board, reference),
            );
            assert_eq!(widths[0].reference.is_some(), reference == &board);
        }
        assert!(wide_track_actions(&widths)[0].contains("KiCad reported 1 active width error"));
    }
}
