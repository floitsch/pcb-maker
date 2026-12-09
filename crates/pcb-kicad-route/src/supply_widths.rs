// Copyright (C) 2026 Florian Loitsch.

//! Supply nets and the track width they get where the project gives them
//! none of their own (docs/router.md, "Supply widths"): which nets and
//! which width. `board_router/supply_widen.rs` widens their routed copper.
//!
//! A supply net is told as the decoupling pull tells a rail
//! (`board_placer/decoupling.rs`): by its name (`quality::rail_name`) or by
//! a power-input pin on it (`power_pin`); a ground (`quality::ground`) is
//! one too. The factor is the designers' on the 109 harvested boards
//! (docs/experiments/supply-widths.md).
//!
//! A net on a power path is told by its parts, whatever its name
//! (`power_path`): a power-output pin on it, or an inductor, a ferrite or a
//! fuse of two pads in series with it (a converter's switch node, a motor
//! driver's filtered output, the input before its fuse). Such a net is
//! widened as far as its median pad, in steps (`KiCadSupplyWidth::steps`):
//! the designers draw these at 1.8 times the signal width at the median
//! and pour a part of them, where a supply without such a part is drawn at
//! the signal width (docs/experiments/power-copper.md).

use super::*;
use crate::quality::{ground, rail_name};

/// Whether a pad is a power input by its schematic pin type, as the
/// decoupling pull reads it.
pub fn power_pin(pad: &Expr) -> bool {
    form_atom(pad, "pintype", 1) == Some("power_in")
}

/// What a net's pads say of it (`net_facts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NetFacts {
    /// Pads on the net, and those that are power inputs (`power_pin`).
    pub pads: usize,
    pub power_pins: usize,
    /// The narrower sides of the net's copper pads, ascending, millimetres.
    pub sides: Vec<f64>,
    /// Whether a zone of the board is on the net.
    pub poured: bool,
    /// Pads on the net that are power outputs by their pin type.
    pub power_outputs: usize,
    /// Whether a part of two pads that passes the net's current (an
    /// inductor, a ferrite or a fuse by its reference: `L`, `FB`, `F`) has
    /// a pad on the net.
    pub series: bool,
}

impl NetFacts {
    /// The narrower side of the net's median pad (0 without a sized pad).
    pub fn median_pad_mm(&self) -> f64 {
        self.sides.get(self.sides.len() / 2).copied().unwrap_or(0.0)
    }
}

/// Whether a part with this reference passes a supply's current from one
/// pad to the other: an inductor (`L`), a ferrite (`FB`) or a fuse (`F`),
/// the letters before the reference's number.
fn series_reference(reference: &str) -> bool {
    let letters = reference.trim_end_matches(|c: char| !c.is_ascii_alphabetic());
    matches!(letters, "L" | "FB" | "F")
}

/// Per net of `pcb` (as the rules key it) its `NetFacts`.
pub(crate) fn net_facts(pcb: &Expr) -> BTreeMap<String, NetFacts> {
    let names = NetNames::of(pcb);
    let mut facts: BTreeMap<String, NetFacts> = BTreeMap::new();
    for footprint in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let pads = || {
            footprint
                .children()
                .iter()
                .filter(|child| child.head() == Some("pad"))
        };
        // A series part: two pad numbers, each on a net.
        let numbers: BTreeSet<&str> = pads()
            .filter(|pad| node_net(pad).is_some_and(|net| names.routable(net)))
            .filter_map(|pad| pad.children().get(1).and_then(Expr::atom))
            .collect();
        let series = numbers.len() == 2
            && footprint_reference(footprint).is_some_and(|name| series_reference(&name));
        for pad in pads() {
            let Some(net) = node_net(pad).filter(|net| names.routable(net)) else {
                continue;
            };
            let entry = facts.entry(names.normalize(net).to_string()).or_default();
            entry.pads += 1;
            entry.power_pins += power_pin(pad) as usize;
            entry.power_outputs += (form_atom(pad, "pintype", 1) == Some("power_out")) as usize;
            entry.series |= series;
            if let Some(size) = pad.child("size") {
                let side = |index: usize| {
                    size.children()
                        .get(index)
                        .and_then(Expr::atom)
                        .and_then(|value| value.parse::<f64>().ok())
                };
                if let (Some(width), Some(height)) = (side(1), side(2))
                    && width > 0.0
                    && height > 0.0
                {
                    entry.sides.push(width.min(height));
                }
            }
        }
    }
    let codes = kicad_nets::net_codes(pcb);
    for zone in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("zone"))
    {
        if let Some(net) = kicad_nets::item_net(zone, &codes)
            && let Some(entry) = facts.get_mut(names.normalize(net))
        {
            entry.poured = true;
        }
    }
    for entry in facts.values_mut() {
        entry.sides.sort_by(f64::total_cmp);
    }
    facts
}

/// A supply net whose routed track is widened beyond its class's width
/// (`KiCadProjectRulesReport::supply_widths`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KiCadSupplyWidth {
    pub net: String,
    /// The width its track is widened to where it has the room; a net on
    /// a power path takes the narrower `steps` where it has not.
    pub width_mm: f64,
    /// The narrowest width it is widened to (`steps`); 0 (an older report)
    /// reads as `width_mm`.
    #[serde(default)]
    pub least_mm: f64,
    /// The width its class gives it (no class of the project with a width
    /// of its own names it).
    pub class_width_mm: f64,
    /// Why it is a supply: `ground`, `name`, `power pins`, `power output
    /// pin`, `inductor or fuse`, joined by commas.
    pub why: String,
    pub pads: usize,
    /// The narrower side of the net's median pad: the width's bound.
    pub median_pad_mm: f64,
}

impl KiCadSupplyWidth {
    /// The widths its track is tried at, widest first: `width_mm`, then
    /// half of the one before while that stays a fifth over `least_mm`,
    /// then `least_mm`; on 0.05 mm steps down.
    pub fn steps(&self) -> Vec<f64> {
        let least = if self.least_mm > 0.0 {
            self.least_mm.min(self.width_mm)
        } else {
            self.width_mm
        };
        let mut steps = vec![self.width_mm];
        let mut width = self.width_mm;
        loop {
            width = ((width / 2.0) * 20.0 + 1.0e-6).floor() / 20.0;
            if width < least * 1.2 - 1.0e-9 {
                break;
            }
            steps.push(width);
        }
        if least < steps[steps.len() - 1] - 1.0e-9 {
            steps.push(least);
        }
        steps
    }

    /// Whether a track `width` wide has one of its widths.
    pub fn has_width(&self, width: f64) -> bool {
        self.steps()
            .iter()
            .any(|step| (width - step).abs() < 1.0e-4)
    }

    /// Whether the net is on a power path (`power_path`), not only a
    /// supply by its name or its power-input pins.
    pub fn power_path(&self) -> bool {
        self.why.contains(POWER_OUTPUT) || self.why.contains(SERIES_PART)
    }
}

const POWER_OUTPUT: &str = "power output pin";
const SERIES_PART: &str = "inductor or fuse";

/// A supply's width over its class's.
pub(crate) const SUPPLY_FACTOR: f64 = 2.0;
/// Pads a supply net has at least: two pads are a link, however named.
pub(crate) const SUPPLY_PADS: usize = 3;

/// The width of a supply net of a class `class_width` wide whose median
/// pad is `median_pad` on its narrower side: `SUPPLY_FACTOR` times the
/// class, at most the pad, on 0.05 mm steps down; `None` where that is not
/// a fifth and 0.05 mm over the class.
pub(crate) fn supply_width(class_width: f64, median_pad: f64) -> Option<f64> {
    let width = ((class_width * SUPPLY_FACTOR).min(median_pad) * 20.0 + 1.0e-6).floor() / 20.0;
    (width >= class_width * 1.2 - 1.0e-9 && width >= class_width + 0.05 - 1.0e-9).then_some(width)
}

/// Why `net` is a supply, if it is one: a ground, its name, a
/// power-input pin.
pub(crate) fn supply(net: &str, facts: &NetFacts) -> Option<&'static str> {
    if ground(net) {
        return Some("ground");
    }
    match (rail_name(net), facts.power_pins > 0) {
        (true, true) => Some("name, power pins"),
        (true, false) => Some("name"),
        (false, true) => Some("power pins"),
        (false, false) => None,
    }
}

/// Why `net` is on a power path, if its parts say so: a power-output pin,
/// an inductor, ferrite or fuse in series; never a ground.
pub(crate) fn power_path(net: &str, facts: &NetFacts) -> Option<&'static str> {
    if ground(net) {
        return None;
    }
    match (facts.power_outputs > 0, facts.series) {
        (true, true) => Some("power output pin, inductor or fuse"),
        (true, false) => Some(POWER_OUTPUT),
        (false, true) => Some(SERIES_PART),
        (false, false) => None,
    }
}

/// The width a net on a power path is widened to at most: the narrower
/// side of its median pad (the designers' tracks stay under it on nine
/// supplies in ten), on 0.05 mm steps down; `None` where that is not a
/// fifth and 0.05 mm over the class.
pub(crate) fn power_width(class_width: f64, median_pad: f64) -> Option<f64> {
    let width = (median_pad * 20.0 + 1.0e-6).floor() / 20.0;
    (width >= class_width * 1.2 - 1.0e-9 && width >= class_width + 0.05 - 1.0e-9).then_some(width)
}

/// The supply nets of `pcb` that no class of the project gives a width
/// and no custom rule sizes (`ruled`, per-layer widths), each with its
/// `supply_width` (under a custom rule's maximum for the net).
pub(crate) fn supply_widths(
    pcb: &Expr,
    report: &project_rules::KiCadProjectRulesReport,
    connection_rules: &BTreeMap<String, KiCadConnectionRoutingRules>,
    ruled: &BTreeSet<String>,
) -> Vec<KiCadSupplyWidth> {
    let mut widths = Vec::new();
    for (net, facts) in net_facts(pcb) {
        let supply = supply(&net, &facts).filter(|_| facts.pads >= SUPPLY_PADS);
        // A net on a power path is one from two pads on.
        let power = power_path(&net, &facts).filter(|_| facts.pads >= 2);
        let why = match (supply, power) {
            (Some(supply), Some(power)) => format!("{supply}, {power}"),
            (Some(why), None) | (None, Some(why)) => why.to_string(),
            (None, None) => continue,
        };
        if ruled.contains(&net)
            || report.layer_track_widths.contains_key(&net)
            || project_rules::width_class(report.net_classes.get(&net), &report.class_values)
                != "Default"
        {
            continue;
        }
        let Some(class_width) = connection_rules.get(&net).map(|rules| rules.trace_width_mm) else {
            continue;
        };
        let median_pad = facts.median_pad_mm();
        // A custom rule's maximum for the net bounds the width as the pad
        // does.
        let bound = report
            .track_width_max
            .get(&net)
            .map_or(median_pad, |max| max.min(median_pad));
        let least = supply_width(class_width, bound);
        let width = if power.is_some() {
            power_width(class_width, bound)
        } else {
            least
        };
        if let Some(width) = width {
            widths.push(KiCadSupplyWidth {
                net,
                width_mm: width,
                least_mm: least.unwrap_or(width).min(width),
                class_width_mm: class_width,
                why,
                pads: facts.pads,
                median_pad_mm: median_pad,
            });
        }
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Per net of `pcb`, its tracks' length per width (micrometres).
    fn track_widths(pcb: &Expr) -> BTreeMap<String, BTreeMap<i64, f64>> {
        let names = NetNames::of(pcb);
        let codes = kicad_nets::net_codes(pcb);
        let point = |item: &Expr, key: &str| -> Option<[f64; 2]> {
            let form = item.child(key)?;
            Some([
                form.children().get(1)?.atom()?.parse().ok()?,
                form.children().get(2)?.atom()?.parse().ok()?,
            ])
        };
        let mut widths: BTreeMap<String, BTreeMap<i64, f64>> = BTreeMap::new();
        for item in pcb.children() {
            if !matches!(item.head(), Some("segment" | "arc")) {
                continue;
            }
            let (Some(net), Some(width), Some(start), Some(end)) = (
                kicad_nets::item_net(item, &codes).filter(|net| names.routable(net)),
                form_atom(item, "width", 1).and_then(|width| width.parse::<f64>().ok()),
                point(item, "start"),
                point(item, "end"),
            ) else {
                continue;
            };
            *widths
                .entry(names.normalize(net).to_string())
                .or_default()
                .entry((width * 1000.0).round() as i64)
                .or_default() += (start[0] - end[0]).hypot(start[1] - end[1]);
        }
        widths
    }

    /// The width at half the length of `widths`, millimetres, and the
    /// length.
    fn median_width(widths: &BTreeMap<i64, f64>) -> (f64, f64) {
        let total: f64 = widths.values().sum();
        let mut seen = 0.0;
        for (width, length) in widths {
            seen += length;
            if seen >= total / 2.0 {
                return (*width as f64 / 1000.0, total);
            }
        }
        (0.0, total)
    }

    #[test]
    fn a_supplys_width_is_twice_its_class_bounded_by_its_median_pad() {
        assert_eq!(supply_width(0.2, 1.0), Some(0.4));
        assert_eq!(supply_width(0.1, 1.0), Some(0.2));
        // 0.05 mm steps down, the median pad's narrower side at most.
        assert_eq!(supply_width(0.127, 1.0), Some(0.25));
        assert_eq!(supply_width(0.2, 0.33), Some(0.3));
        // Not a fifth and 0.05 mm over the class: none.
        assert_eq!(supply_width(0.2, 0.23), None);
        assert_eq!(supply_width(0.25, 0.25), None);
    }

    #[test]
    fn supplies_without_a_class_width_are_listed_and_a_files_class_takes_its_net() {
        let directory =
            env::temp_dir().join(format!("pcb-maker-supply-widths-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let pcb_path = directory.join("board.kicad_pcb");
        let pads = |net: &str, count: usize, size: &str, pintype: &str| -> String {
            (0..count)
                .map(|index| {
                    format!(
                        r#"(pad "{index}" smd rect (at {index} 0) (size {size}) (layers "F.Cu") (net "{net}") {pintype})"#
                    )
                })
                .collect()
        };
        fs::write(
            &pcb_path,
            format!(
                r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
                  (footprint "a" (at 0 0) {} {} {} {} {} {} {} {}))"#,
                // A rail by its name, one by a power input, a ground.
                pads("+3V3", 3, "0.6 1", ""),
                pads("Net-(U1-VDD)", 3, "0.6 1", "(pintype \"power_in\")"),
                pads("GND", 4, "0.6 1", ""),
                // A rail bounded by its pads, one too narrow for any.
                pads("+1V2", 3, "0.3 1", ""),
                pads("+1V0", 3, "0.22 1", ""),
                // Two pads are a link; a signal; a rail in a class.
                pads("VBUS", 2, "0.6 1", ""),
                pads("/SIG", 3, "0.6 1", ""),
                pads("+5V", 3, "0.6 1", ""),
            ),
        )
        .unwrap();
        let project_path = directory.join("board.kicad_pro");
        fs::write(
            &project_path,
            r#"{"board": {"design_settings": {"rules": {"min_track_width": 0.1}}},
                "net_settings": {"classes": [
                    {"name": "Default", "track_width": 0.2, "clearance": 0.2, "via_diameter": 0.6, "via_drill": 0.3},
                    {"name": "Power", "track_width": 0.5, "clearance": 0.2, "via_diameter": 0.6, "via_drill": 0.3}],
                  "netclass_patterns": [{"netclass": "Power", "pattern": "+5V"}]}}"#,
        )
        .unwrap();
        let config = project_rules::resolve_project_rules(&project_path, &pcb_path).unwrap();
        let listed = |config: &KiCadBoardRouterConfig| -> Vec<(String, f64, String)> {
            config
                .project_rules
                .as_ref()
                .unwrap()
                .supply_widths
                .iter()
                .map(|supply| (supply.net.clone(), supply.width_mm, supply.why.clone()))
                .collect()
        };
        assert_eq!(
            listed(&config),
            vec![
                ("+1V2".to_string(), 0.3, "name".to_string()),
                ("+3V3".to_string(), 0.4, "name".to_string()),
                ("GND".to_string(), 0.4, "ground".to_string()),
                ("Net-(U1-VDD)".to_string(), 0.4, "power pins".to_string()),
            ]
        );
        // The nets route at their class's width: the copper is widened.
        assert_eq!(config.connection_rules["+3V3"].trace_width_mm, 0.2);
        // A class of the router file with a width takes its net.
        let pcb = parse(&fs::read_to_string(&pcb_path).unwrap()).unwrap();
        let mut file = config.clone();
        file.net_classes = vec![crate::KiCadNetClassRequest {
            name: "Rail".into(),
            nets: vec!["+3V3".into()],
            track_width_mm: Some(0.25),
            clearance_mm: None,
            via_diameter_mm: None,
            via_drill_mm: None,
        }];
        let file = crate::net_classes::with_net_classes(&file, &pcb).unwrap();
        assert_eq!(file.connection_rules["+3V3"].trace_width_mm, 0.25);
        assert_eq!(listed(&file).len(), 3);
        assert!(listed(&file).iter().all(|(net, _, _)| net != "+3V3"));
        // A custom rule's maximum bounds its net's width.
        fs::write(
            directory.join("board.kicad_dru"),
            r#"(version 1)
(rule "rail" (condition "A.NetName == '+3V3'") (constraint track_width (max 0.3)))"#,
        )
        .unwrap();
        let ruled = project_rules::resolve_project_rules(&project_path, &pcb_path).unwrap();
        assert_eq!(
            listed(&ruled)[1],
            ("+3V3".to_string(), 0.3, "name".to_string())
        );
        // A file with the classes' geometry of its own has no supplies.
        let own = project_rules::router_config_over_project(
            serde_json::json!({"default_rules": {"trace_width_mm": 0.2, "clearance_mm": 0.2,
                "via_size_mm": 0.6, "via_drill_mm": 0.3}}),
            Ok(config),
        )
        .unwrap();
        assert!(listed(&own).is_empty());
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_power_path_is_told_by_its_parts_and_widened_in_steps() {
        // A converter: its switch node between the IC and the inductor,
        // its output behind the inductor (a power output by its pin too),
        // the input before a fuse; a signal through a resistor.
        let pcb = parse(
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal))
              (footprint "ic" (property "Reference" "U1")
                (pad "1" smd rect (at 0 0) (size 0.3 1) (layers "F.Cu") (net "SW") (pintype "output"))
                (pad "2" smd rect (at 1 0) (size 0.3 1) (layers "F.Cu") (net "FB") (pintype "power_out"))
                (pad "3" smd rect (at 2 0) (size 0.3 1) (layers "F.Cu") (net "SIG") (pintype "output")))
              (footprint "l" (property "Reference" "L1")
                (pad "1" smd rect (at 0 3) (size 2 3) (layers "F.Cu") (net "SW"))
                (pad "2" smd rect (at 4 3) (size 2 3) (layers "F.Cu") (net "OUT")))
              (footprint "c" (property "Reference" "C1")
                (pad "1" smd rect (at 0 6) (size 1 1.4) (layers "F.Cu") (net "OUT"))
                (pad "2" smd rect (at 2 6) (size 1 1.4) (layers "F.Cu") (net "GND")))
              (footprint "f" (property "Reference" "F1")
                (pad "1" smd rect (at 0 9) (size 2 2) (layers "F.Cu") (net "RAW"))
                (pad "2" smd rect (at 4 9) (size 2 2) (layers "F.Cu") (net "FB")))
              (footprint "j" (property "Reference" "J1")
                (pad "1" thru_hole circle (at 0 12) (size 1.7 1.7) (layers "*.Cu") (net "RAW"))
                (pad "2" thru_hole circle (at 3 12) (size 1.7 1.7) (layers "*.Cu") (net "SIG")))
              (footprint "r" (property "Reference" "R1")
                (pad "1" smd rect (at 0 15) (size 1 1.4) (layers "F.Cu") (net "SIG"))
                (pad "2" smd rect (at 2 15) (size 1 1.4) (layers "F.Cu") (net "OUT"))))"#,
        )
        .unwrap();
        let facts = net_facts(&pcb);
        let why = |net: &str| power_path(net, &facts[net]);
        assert_eq!(why("SW"), Some("inductor or fuse"));
        assert_eq!(why("OUT"), Some("inductor or fuse"));
        assert_eq!(why("FB"), Some("power output pin, inductor or fuse"));
        assert_eq!(why("RAW"), Some("inductor or fuse"));
        assert_eq!(why("SIG"), None);
        assert_eq!(why("GND"), None);
        // As wide as the median pad, then by halves down to twice the
        // class.
        let supply = |width_mm: f64, least_mm: f64| KiCadSupplyWidth {
            net: "SW".into(),
            width_mm,
            least_mm,
            class_width_mm: least_mm / 2.0,
            why: "inductor or fuse".into(),
            pads: 2,
            median_pad_mm: width_mm,
        };
        assert_eq!(power_width(0.25, 1.0), Some(1.0));
        assert_eq!(power_width(0.25, 0.27), None);
        assert_eq!(supply(1.0, 0.5).steps(), vec![1.0, 0.5]);
        assert_eq!(supply(2.0, 0.5).steps(), vec![2.0, 1.0, 0.5]);
        assert_eq!(supply(1.0, 0.2).steps(), vec![1.0, 0.5, 0.25, 0.2]);
        assert_eq!(supply(0.4, 0.4).steps(), vec![0.4]);
        assert!(supply(2.0, 0.5).has_width(1.0));
        assert!(!supply(2.0, 0.5).has_width(0.25));
        assert!(supply(2.0, 0.5).power_path());
    }

    /// The census behind the rule (docs/experiments/supply-widths.md): a
    /// line per net of every board of `PCB_SUPPLY_CENSUS` (a tasks file)
    /// with the designer's tracks, into `PCB_SUPPLY_CENSUS_OUT`; the
    /// tables are `experiments/supply-widths/census.py`'s.
    #[test]
    #[ignore]
    fn census() {
        let tasks: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(env::var("PCB_SUPPLY_CENSUS").unwrap()).unwrap(),
        )
        .unwrap();
        let root = env::var("PCB_SUPPLY_CENSUS_ROOT").unwrap_or_default();
        let mut out = String::new();
        for task in tasks["tasks"].as_array().unwrap() {
            let directory = Path::new(&root).join(task["directory"].as_str().unwrap());
            let board_id = task["board_id"].as_str().unwrap();
            let pcb_path = directory.join(format!("{board_id}.kicad_pcb"));
            let project_path = directory.join(format!("{board_id}.kicad_pro"));
            let Ok(text) = fs::read_to_string(&pcb_path) else {
                eprintln!("{}: no board", task["name"]);
                continue;
            };
            let pcb = parse(&text).unwrap();
            let config = match project_rules::resolve_project_rules(&project_path, &pcb_path) {
                Ok(config) => config,
                Err(error) => {
                    eprintln!("{}: {error}", task["name"]);
                    continue;
                }
            };
            let report = config.project_rules.clone().unwrap_or_default();
            let widths = track_widths(&pcb);
            let mut all: BTreeMap<i64, f64> = BTreeMap::new();
            for net in widths.values() {
                for (width, length) in net {
                    *all.entry(*width).or_default() += length;
                }
            }
            let (signal, _) = median_width(&all);
            let layers = project_rules::copper_layer_names(&pcb).len();
            let default_width = config
                .default_rules
                .as_ref()
                .map_or(0.0, |rules| rules.trace_width_mm);
            for (net, facts) in net_facts(&pcb) {
                let (designer, length) = widths.get(&net).map_or((0.0, 0.0), median_width);
                let widest = widths
                    .get(&net)
                    .and_then(|widths| widths.keys().next_back())
                    .map_or(0.0, |width| *width as f64 / 1000.0);
                let chosen = report.supply_widths.iter().find(|width| width.net == net);
                let class_width = chosen.map(|width| width.class_width_mm).or_else(|| {
                    config
                        .connection_rules
                        .get(&net)
                        .map(|rules| rules.trace_width_mm)
                });
                out.push_str(
                    &serde_json::json!({
                        "board": task["name"],
                        "layers": layers,
                        "net": net,
                        "ground": ground(&net),
                        "rail_name": rail_name(&net),
                        "pads": facts.pads,
                        "power_pins": facts.power_pins,
                        "median_pad_mm": facts.median_pad_mm(),
                        "smallest_pad_mm": facts.sides.first().copied().unwrap_or(0.0),
                        "largest_pad_mm": facts.sides.last().copied().unwrap_or(0.0),
                        "poured": facts.poured,
                        "class": project_rules::width_class(
                            report.net_classes.get(&net),
                            &report.class_values,
                        ),
                        "ruled": config.ruled_widths.contains(&net)
                            || report.layer_track_widths.contains_key(&net),
                        "class_width_mm": class_width,
                        "default_width_mm": default_width,
                        "neck_width_mm": config.neck_width_mm,
                        "signal_width_mm": signal,
                        "designer_width_mm": designer,
                        "designer_widest_mm": widest,
                        "designer_length_mm": length,
                        "supply_width_mm": chosen.map(|width| width.width_mm),
                    })
                    .to_string(),
                );
                out.push('\n');
            }
        }
        fs::write(env::var("PCB_SUPPLY_CENSUS_OUT").unwrap(), out).unwrap();
    }
}
