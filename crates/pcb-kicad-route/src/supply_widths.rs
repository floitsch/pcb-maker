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
//!
//! A supply's current goes on through the parts in series with it
//! (`carried`, docs/experiments/power-paths.md): a sense resistor (of two
//! pads, or between the largest pads of a four-terminal one), a diode from
//! its anode, a transistor's channel from drain to source, a relay's
//! contacts, a cell of a battery, and the inductors, ferrites and fuses
//! above; a resistor of 0 Ω and a jumper are passed. A net such parts join
//! to a supply, a ground or a net on a power path is on one too where the
//! current has somewhere to go: a second such part onward, or a connector
//! or power pin on the net and no signal pin of an IC. The supply such a
//! path starts from carries its current and is on a power path too
//! (`feeds`); a ground is not.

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
    /// Whether series parts carry a supply's current to the net and on
    /// from it (`carried`).
    pub carried: bool,
    /// Whether the net is a source of a carried net's current: the supply
    /// a path starts from (`carried`'s second set).
    pub feeds: bool,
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

/// A resistor's value in ohms from its value field, where it reads as one:
/// `0.1`, `0R1`, `R010`, `100m`, `10mΩ`, `0.05R`, `4k7`; the field's first
/// word (`10mΩ SHUNT ...`).
fn ohms(value: &str) -> Option<f64> {
    let word = value.split_whitespace().next()?;
    let word = word.trim_end_matches(['Ω', '\u{2126}']);
    let lower = word.to_ascii_lowercase();
    let word = &word[..lower
        .strip_suffix("ohms")
        .or_else(|| lower.strip_suffix("ohm"))
        .map_or(word.len(), str::len)];
    let Some(at) = word.find(['m', 'R', 'r', 'k', 'K', 'M']) else {
        return word.parse().ok();
    };
    let scale = match &word[at..at + 1] {
        "m" => 1.0e-3,
        "k" | "K" => 1.0e3,
        "M" => 1.0e6,
        _ => 1.0,
    };
    let (head, tail) = (&word[..at], &word[at + 1..]);
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit());
    let number: f64 = if tail.is_empty() || (scale != 1.0 && tail.eq_ignore_ascii_case("r")) {
        head.parse().ok()?
    } else if digits(tail) && (head.is_empty() || digits(head)) {
        // The unit's letter stands where the decimal point is.
        format!("{}.{tail}", if head.is_empty() { "0" } else { head })
            .parse()
            .ok()?
    } else {
        return None;
    };
    Some(number * scale)
}

/// The most a resistor in series with a supply has, ohms: a volt lost to
/// the ampere. Above it a resistor sets a level or limits a signal; one of
/// no ohms at all is a link, set for a strap as often as for a supply.
const SENSE_OHMS: f64 = 1.0;

/// The letters before a reference's number.
fn reference_letters(reference: &str) -> &str {
    let end = reference
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(reference.len());
    &reference[..end]
}

/// A pad's pin name, in capitals, without the pad number older boards
/// append to it (`S_1`).
fn pin_name(pad: &Expr) -> String {
    let name = form_atom(pad, "pinfunction", 1)
        .unwrap_or("")
        .to_ascii_uppercase();
    let number = pad.children().get(1).and_then(Expr::atom).unwrap_or("");
    match name.strip_suffix(&format!("_{}", number.to_ascii_uppercase())) {
        Some(stripped) if !stripped.is_empty() => stripped.to_string(),
        _ => name,
    }
}

/// The parts of a board that pass a supply's current from one net to
/// another, and what ends a path (`carried`).
#[derive(Default)]
struct SeriesParts {
    /// Per net the nets a series part joins it to, with the part.
    links: BTreeMap<String, BTreeSet<(String, String)>>,
    /// Per net the nets a part of no resistance joins it to (a resistor of
    /// 0 Ω, a jumper of two pads), with the part: the current passes, the
    /// part says nothing of it.
    joins: BTreeMap<String, BTreeSet<(String, String)>>,
    /// Nets at a relay's contact.
    contacts: BTreeSet<String>,
    /// Relays whose coil the pads do not name: the reference and its pads'
    /// nets (`finish` tells the coil by the diode across it).
    relays: Vec<(String, BTreeSet<String>)>,
    /// Two-pad diodes: anode's net, cathode's net, the part.
    diodes: Vec<(String, String, String)>,
    /// Nets at a sense resistor.
    sense: BTreeSet<String>,
    /// Nets with a connector's, a battery's or a motor's pad, or a power
    /// pin: where a path's current leaves the board or enters a part.
    ends: BTreeSet<String>,
    /// Nets with a signal pin of a part that is no discrete.
    signals: BTreeSet<String>,
}

impl SeriesParts {
    fn link(&mut self, a: &str, b: &str, part: &str) {
        if a != b {
            for (from, to) in [(a, b), (b, a)] {
                self.links
                    .entry(from.to_string())
                    .or_default()
                    .insert((to.to_string(), part.to_string()));
            }
        }
    }

    fn join(&mut self, a: &str, b: &str, part: &str) {
        if a != b {
            for (from, to) in [(a, b), (b, a)] {
                self.joins
                    .entry(from.to_string())
                    .or_default()
                    .insert((to.to_string(), part.to_string()));
            }
        }
    }

    /// A relay's contacts on `nets`: each net is at a contact and passes
    /// its current to the others.
    fn contact(&mut self, nets: &BTreeSet<String>, part: &str) {
        for a in nets {
            self.contacts.insert(a.clone());
            for b in nets {
                self.link(a, b, part);
            }
        }
    }

    /// Tells the coils of the relays whose pads do not name them: the two
    /// nets of a relay that one diode joins (its flyback diode). The other
    /// nets are its contacts; a relay without such a diode is not read.
    fn finish(&mut self) {
        for (reference, nets) in std::mem::take(&mut self.relays) {
            let coil: BTreeSet<&String> = self
                .diodes
                .iter()
                .filter(|(anode, cathode, _)| nets.contains(anode) && nets.contains(cathode))
                .flat_map(|(anode, cathode, _)| [anode, cathode])
                .collect();
            if coil.len() == 2 {
                let contacts: BTreeSet<String> = nets
                    .iter()
                    .filter(|net| !coil.contains(net))
                    .cloned()
                    .collect();
                self.contact(&contacts, &reference);
            }
        }
    }

    /// Reads `footprint`, whose pads on routable nets are `pads` (number,
    /// net as the rules key it, the pad).
    fn read(&mut self, footprint: &Expr, pads: &[(&str, &str, &Expr)]) {
        let reference = footprint_reference(footprint).unwrap_or_default();
        let letters = reference_letters(&reference);
        let discrete = matches!(letters, "Q" | "T" | "D" | "R" | "C" | "L" | "FB" | "F");
        let connector = matches!(letters, "J" | "P" | "CN" | "CON" | "TB" | "BT" | "M");
        for (_, net, pad) in pads {
            let pin = form_atom(pad, "pintype", 1).unwrap_or("");
            if connector || matches!(pin, "power_in" | "power_out") {
                self.ends.insert(net.to_string());
            }
            if !discrete
                && matches!(
                    pin,
                    "input"
                        | "output"
                        | "bidirectional"
                        | "tri_state"
                        | "open_collector"
                        | "open_emitter"
                )
            {
                self.signals.insert(net.to_string());
            }
        }
        let numbers: BTreeSet<&str> = pads.iter().map(|(number, _, _)| *number).collect();
        let nets: BTreeSet<&str> = pads.iter().map(|(_, net, _)| *net).collect();
        let resistance = || {
            footprint
                .children()
                .iter()
                .find(|child| {
                    (child.head() == Some("property")
                        && child.children().get(1).and_then(Expr::atom) == Some("Value"))
                        || (child.head() == Some("fp_text")
                            && child.children().get(1).and_then(Expr::atom) == Some("value"))
                })
                .and_then(|child| child.children().get(2))
                .and_then(Expr::atom)
                .and_then(ohms)
        };
        let sense = |value: Option<f64>| value.is_some_and(|ohms| ohms > 0.0 && ohms <= SENSE_OHMS);
        // A sense resistor of four terminals (a Kelvin shunt): the current
        // passes between its largest pads, the smaller ones are taps.
        if letters == "R" && numbers.len() > 2 && nets.len() > 2 && sense(resistance()) {
            let area = |pad: &Expr| {
                let side = |index: usize| {
                    pad.child("size")
                        .and_then(|size| size.children().get(index))
                        .and_then(Expr::atom)
                        .and_then(|value| value.parse::<f64>().ok())
                        .unwrap_or(0.0)
                };
                side(1) * side(2)
            };
            let largest = pads.iter().map(|(_, _, pad)| area(pad)).fold(0.0, f64::max);
            let force: BTreeSet<&str> = pads
                .iter()
                .filter(|(_, _, pad)| area(pad) >= largest * 0.99)
                .map(|(_, net, _)| *net)
                .collect();
            let taps = pads.iter().any(|(_, _, pad)| area(pad) < largest * 0.99);
            if force.len() == 2 && taps && largest > 0.0 {
                let (a, b) = (force.first().unwrap(), force.last().unwrap());
                self.link(a, b, &reference);
                self.sense.insert(a.to_string());
                self.sense.insert(b.to_string());
            }
        }
        // A relay: its coil by the pads' names (`A1`, `A2`, a name with
        // `COIL`), else by its flyback diode (`finish`); the other pads are
        // its contacts.
        if matches!(letters, "K" | "RL" | "RLY") && nets.len() > 2 {
            let coil = |number: &str, pad: &Expr| {
                let name = pin_name(pad);
                matches!(number.to_ascii_uppercase().as_str(), "A1" | "A2")
                    || matches!(name.as_str(), "A1" | "A2")
                    || name.contains("COIL")
            };
            let named: BTreeSet<&str> = pads
                .iter()
                .filter(|(number, _, pad)| coil(number, pad))
                .map(|(_, net, _)| *net)
                .collect();
            if named.is_empty() {
                self.relays.push((
                    reference.clone(),
                    nets.iter().map(|net| net.to_string()).collect(),
                ));
            } else {
                let contacts: BTreeSet<String> = nets
                    .iter()
                    .filter(|net| !named.contains(*net))
                    .map(|net| net.to_string())
                    .collect();
                self.contact(&contacts, &reference);
            }
        }
        if numbers.len() == 2 && nets.len() == 2 {
            let (a, b) = (nets.first().unwrap(), nets.last().unwrap());
            match letters {
                // A cell of a pack passes the pack's current as a fuse
                // does.
                "L" | "FB" | "F" | "BT" => self.link(a, b, &reference),
                "JP" | "SJ" => self.join(a, b, &reference),
                "R" => {
                    let value = resistance();
                    if sense(value) {
                        self.link(a, b, &reference);
                        self.sense.insert(a.to_string());
                        self.sense.insert(b.to_string());
                    } else if value == Some(0.0) {
                        self.join(a, b, &reference);
                    }
                }
                "D" => {
                    // By the pins' names; without them by KiCad's
                    // numbering, the cathode pad 1.
                    let named = |names: &[&str]| {
                        pads.iter()
                            .find(|(_, _, pad)| names.contains(&pin_name(pad).as_str()))
                            .map(|(_, net, _)| *net)
                    };
                    let numbered = |numbers: &[&str]| {
                        pads.iter()
                            .find(|(number, _, _)| numbers.contains(number))
                            .map(|(_, net, _)| *net)
                    };
                    let ends = match (named(&["A", "ANODE"]), named(&["K", "C", "CATHODE"])) {
                        (Some(anode), Some(cathode)) => Some((anode, cathode)),
                        _ => numbered(&["2", "A"]).zip(numbered(&["1", "K", "C"])),
                    };
                    if let Some((anode, cathode)) = ends {
                        self.diodes.push((
                            anode.to_string(),
                            cathode.to_string(),
                            reference.clone(),
                        ));
                    }
                }
                _ => {}
            }
        }
        // A transistor's channel: drain and source by the pins' names (`D`
        // and `S`, `D1` and `S1` of a double one), one net each.
        if matches!(letters, "Q" | "T" | "U" | "IC" | "M") {
            let mut channels: BTreeMap<String, [BTreeSet<&str>; 2]> = BTreeMap::new();
            for (_, net, pad) in pads {
                let name = pin_name(pad);
                let side = match name.as_bytes().first() {
                    Some(b'D') => 0,
                    Some(b'S') => 1,
                    _ => continue,
                };
                if name[1..].bytes().all(|c| c.is_ascii_digit()) {
                    channels.entry(name[1..].to_string()).or_default()[side].insert(net);
                }
            }
            for [drain, source] in channels.values() {
                if drain.len() == 1 && source.len() == 1 {
                    self.link(drain.first().unwrap(), source.first().unwrap(), &reference);
                }
            }
        }
    }

    /// The nets that are no source themselves (`source`: a ground, a
    /// supply, a net with a power output or at an inductor, ferrite or
    /// fuse) to which series parts carry a source's current and from which
    /// it goes on, and the sources that current comes from. Upstream of
    /// such a net, through series parts and nets that are no sources, is a
    /// source; downstream an end other than that source: a source, or a
    /// net with a connector's or a power pin, the net itself being one
    /// with such a pin and no signal pin, or having two series parts. A
    /// diode is passed from its anode to its cathode downstream and the
    /// other way upstream, so a clamp to a rail or from a ground carries
    /// nothing. A net at a sense resistor needs the source alone; a net at
    /// a relay's contact a connector's or a power pin of its own and no
    /// signal pin, or the source. A part of no resistance (`joins`) is
    /// passed and counts as a second series part, not as the first: a net
    /// that has nothing else is on a path where the net behind the part
    /// is.
    fn carried(&self, source: &dyn Fn(&str) -> bool) -> (BTreeSet<String>, BTreeSet<String>) {
        // Per net the diodes it is the anode of (the cathode's net) and
        // the cathode of (the anode's net).
        let mut down: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut up: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut diode_parts: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (anode, cathode, part) in &self.diodes {
            // One at a signal pin's net protects that pin.
            let signal = |net: &str| !source(net) && self.signals.contains(net);
            if anode != cathode && !ground(anode) && !signal(anode) && !signal(cathode) {
                down.entry(anode).or_default().push(cathode);
                up.entry(cathode).or_default().push(anode);
                for net in [anode, cathode] {
                    diode_parts.entry(net).or_default().insert(part);
                }
            }
        }
        // The sources and the nets with an end's pin reached from `net`
        // through nets that are no sources, the diodes passed by `diodes`.
        let reach = |net: &str, diodes: &BTreeMap<&str, Vec<&str>>| -> BTreeSet<String> {
            let mut ends: BTreeSet<String> = BTreeSet::new();
            let mut seen: BTreeSet<&str> = BTreeSet::from([net]);
            let mut open = vec![net];
            while let Some(at) = open.pop() {
                let linked = [&self.links, &self.joins]
                    .into_iter()
                    .flat_map(|links| links.get(at))
                    .flatten()
                    .map(|(other, _)| other.as_str());
                for other in linked.chain(diodes.get(at).into_iter().flatten().copied()) {
                    if source(other) {
                        ends.insert(other.to_string());
                    } else if seen.insert(other) {
                        open.push(other);
                        if self.ends.contains(other) {
                            ends.insert(other.to_string());
                        }
                    }
                }
            }
            ends
        };
        let mut nets: BTreeSet<&str> = self.links.keys().map(String::as_str).collect();
        nets.extend(diode_parts.keys().copied());
        let mut carried = BTreeSet::new();
        let mut feeds = BTreeSet::new();
        for net in nets {
            if source(net) {
                continue;
            }
            let from: BTreeSet<String> = reach(net, &up)
                .into_iter()
                .filter(|end| source(end))
                .collect();
            let own = self.ends.contains(net);
            let end = own && !self.signals.contains(net);
            if from.is_empty() {
                if end && self.contacts.contains(net) {
                    carried.insert(net.to_string());
                }
                continue;
            }
            let mut to = reach(net, &down);
            if own {
                to.insert(net.to_string());
            }
            let mut parts: BTreeSet<&str> = [&self.links, &self.joins]
                .into_iter()
                .flat_map(|links| links.get(net))
                .flatten()
                .map(|(_, part)| part.as_str())
                .collect();
            parts.extend(diode_parts.get(net).into_iter().flatten().copied());
            let onward = end || parts.len() >= 2;
            // An end other than the source the current comes from.
            let through = to.iter().any(|end| from.len() > 1 || !from.contains(end));
            if through && onward {
                feeds.extend(from);
            }
            if self.sense.contains(net) || self.contacts.contains(net) || (through && onward) {
                carried.insert(net.to_string());
            }
        }
        // Behind a part of no resistance a path is the same path: a net
        // with no signal pin, or with a series part of its own.
        let mut open: Vec<String> = carried.iter().cloned().collect();
        while let Some(at) = open.pop() {
            for (other, _) in self.joins.get(&at).into_iter().flatten() {
                let more = self.links.contains_key(other)
                    || self.joins.get(other).is_some_and(|joins| joins.len() > 1);
                if !source(other)
                    && (more || !self.signals.contains(other))
                    && carried.insert(other.clone())
                {
                    open.push(other.clone());
                }
            }
        }
        (carried, feeds)
    }
}

/// Per net of `pcb` (as the rules key it) its `NetFacts`.
pub(crate) fn net_facts(pcb: &Expr) -> BTreeMap<String, NetFacts> {
    let names = NetNames::of(pcb);
    let mut facts: BTreeMap<String, NetFacts> = BTreeMap::new();
    let mut parts = SeriesParts::default();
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
        let on_nets: Vec<(&str, &str, &Expr)> = pads()
            .filter_map(|pad| {
                let net = node_net(pad).filter(|net| names.routable(net))?;
                let number = pad.children().get(1).and_then(Expr::atom)?;
                Some((number, names.normalize(net), pad))
            })
            .collect();
        parts.read(footprint, &on_nets);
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
    parts.finish();
    let (carried, feeds) = parts.carried(&|net| {
        facts
            .get(net)
            .is_some_and(|facts| supply(net, facts).is_some() || power_path(net, facts).is_some())
    });
    for net in carried {
        if let Some(entry) = facts.get_mut(&net) {
            entry.carried = true;
        }
    }
    for net in feeds {
        if let Some(entry) = facts.get_mut(&net) {
            entry.feeds = true;
        }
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
    /// pin`, `inductor or fuse`, `series path`, `feeds a power path`,
    /// joined by commas.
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
        [POWER_OUTPUT, SERIES_PART, CARRIED, FEEDS]
            .iter()
            .any(|mark| self.why.contains(mark))
    }
}

const POWER_OUTPUT: &str = "power output pin";
const SERIES_PART: &str = "inductor or fuse";
const CARRIED: &str = "series path";
const FEEDS: &str = "feeds a power path";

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
/// an inductor, ferrite or fuse in series, series parts that carry a
/// supply's current through it (`NetFacts::carried`), or being the supply
/// such a path's current comes from (`NetFacts::feeds`); never a ground
/// (the designers pour the grounds and draw their tracks at the signal
/// width, docs/experiments/power-paths.md).
pub(crate) fn power_path(net: &str, facts: &NetFacts) -> Option<&'static str> {
    if ground(net) {
        return None;
    }
    match (facts.power_outputs > 0, facts.series) {
        (true, true) => Some("power output pin, inductor or fuse"),
        (true, false) => Some(POWER_OUTPUT),
        (false, true) => Some(SERIES_PART),
        (false, false) => facts
            .carried
            .then_some(CARRIED)
            .or(facts.feeds.then_some(FEEDS)),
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

    /// The nets at a transistor's gate (a pin named `G` of a `Q`).
    fn gate_nets(pcb: &Expr) -> BTreeSet<String> {
        let names = NetNames::of(pcb);
        let mut gates = BTreeSet::new();
        for footprint in pcb
            .children()
            .iter()
            .filter(|item| item.head() == Some("footprint"))
        {
            if !footprint_reference(footprint)
                .is_some_and(|reference| reference_letters(&reference) == "Q")
            {
                continue;
            }
            for pad in footprint
                .children()
                .iter()
                .filter(|child| child.head() == Some("pad"))
            {
                if let Some(net) = node_net(pad).filter(|net| names.routable(net))
                    && pin_name(pad) == "G"
                {
                    gates.insert(names.normalize(net).to_string());
                }
            }
        }
        gates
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
            min_track_width_mm: None,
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

    #[test]
    fn a_resistors_value_reads_in_ohms() {
        for (value, expected) in [
            ("0.1", Some(0.1)),
            ("0R1", Some(0.1)),
            ("R010", Some(0.01)),
            ("100m", Some(0.1)),
            ("10mΩ SHUNT WSK2512", Some(0.01)),
            ("0.05R", Some(0.05)),
            ("120mR", Some(0.12)),
            ("1ohm", Some(1.0)),
            ("0", Some(0.0)),
            ("0R", Some(0.0)),
            ("4k7", Some(4700.0)),
            ("10k", Some(10000.0)),
            ("1M", Some(1.0e6)),
            ("DNP", None),
            ("R", None),
            ("10k/1%", None),
        ] {
            let read = ohms(value);
            assert!(
                match (read, expected) {
                    (Some(read), Some(expected)) => (read - expected).abs() <= 1.0e-9 * expected,
                    (None, None) => true,
                    _ => false,
                },
                "{value}: {read:?}"
            );
        }
    }

    #[test]
    fn series_parts_carry_a_supplys_current_to_where_it_goes_on() {
        let pad = |number: &str, net: &str, more: &str| {
            format!(
                r#"(pad "{number}" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "{net}") {more})"#
            )
        };
        let part = |reference: &str, value: &str, pads: &[String]| {
            format!(
                r#"(footprint "x" (property "Reference" "{reference}") (property "Value" "{value}") {})"#,
                pads.concat()
            )
        };
        let two = |reference: &str, value: &str, a: &str, b: &str| {
            part(reference, value, &[pad("1", a, ""), pad("2", b, "")])
        };
        let fet = |reference: &str, gate: &str, drain: &str, source: &str| {
            part(
                reference,
                "AO3400A",
                &[
                    pad("1", gate, r#"(pinfunction "G") (pintype "input")"#),
                    pad("2", source, r#"(pinfunction "S_2") (pintype "passive")"#),
                    pad("3", drain, r#"(pinfunction "D") (pintype "passive")"#),
                ],
            )
        };
        let connector = |reference: &str, nets: &[&str]| {
            let pads: Vec<String> = nets
                .iter()
                .enumerate()
                .map(|(index, net)| pad(&(index + 1).to_string(), net, ""))
                .collect();
            part(reference, "Conn", &pads)
        };
        let board = [
            // A high side: the supply, its sense resistor, the switch,
            // the output's connector.
            two("R1", "0R05", "+12V", "SENSE"),
            fet("Q1", "G1", "SENSE", "OUT"),
            // A low side: the load between the supply and the switch at
            // the ground, its flyback diode (pad 1 the cathode).
            fet("Q2", "G2", "VALVE", "GND"),
            two("D5", "SS14", "+12V", "VALVE"),
            // A signal the same switch pulls down, read by an IC.
            fet("Q3", "G3", "LEVEL", "GND"),
            part(
                "U1",
                "MCU",
                &[
                    pad("1", "LEVEL", r#"(pintype "input")"#),
                    pad("2", "DATA", r#"(pintype "bidirectional")"#),
                    pad("3", "+12V", r#"(pintype "power_in")"#),
                ],
            ),
            // A clamp from the ground; a link of no ohms to a strap; a
            // resistor that sets a level; a lamp behind its resistor.
            two("D6", "TVS", "DATA", "GND"),
            two("R2", "0", "+12V", "STRAP"),
            two("R3", "10k", "+12V", "PULL"),
            two("D7", "LED", "LAMP", "+12V"),
            two("R4", "1k", "LAMP", "GND"),
            // An output behind a diode, the anode at the supply; and a
            // connector's net with a diode into the supply, which is a
            // clamp as much as an input.
            two("D8", "SS310", "PROT", "+12V"),
            two("D9", "SS310", "+12V", "RAW"),
            connector(
                "J1",
                &[
                    "OUT", "VALVE", "LEVEL", "DATA", "STRAP", "PULL", "PROT", "RAW",
                ],
            ),
        ]
        .concat();
        let pcb = parse(&format!(
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal)) {board})"#
        ))
        .unwrap();
        let facts = net_facts(&pcb);
        let why = |net: &str| power_path(net, &facts[net]);
        for net in ["SENSE", "OUT", "VALVE", "PROT"] {
            assert_eq!(why(net), Some("series path"), "{net}");
        }
        for net in ["LEVEL", "DATA", "STRAP", "PULL", "LAMP", "RAW", "G1", "GND"] {
            assert_eq!(why(net), None, "{net}");
        }
        // The supply the paths start from carries their current; the
        // ground the low side returns to stays a ground.
        assert_eq!(why("+12V"), Some("feeds a power path"));
        let width = KiCadSupplyWidth {
            net: "OUT".into(),
            width_mm: 1.0,
            least_mm: 0.4,
            class_width_mm: 0.2,
            why: "series path".into(),
            pads: 2,
            median_pad_mm: 1.0,
        };
        assert!(width.power_path());
    }

    #[test]
    fn shunts_relays_cells_and_links_are_series_parts() {
        let pad = |number: &str, net: &str, size: &str, more: &str| {
            format!(
                r#"(pad "{number}" smd rect (at 0 0) (size {size}) (layers "F.Cu") (net "{net}") {more})"#
            )
        };
        let part = |reference: &str, value: &str, pads: &[String]| {
            format!(
                r#"(footprint "x" (property "Reference" "{reference}") (property "Value" "{value}") {})"#,
                pads.concat()
            )
        };
        let two = |reference: &str, value: &str, a: &str, b: &str| {
            part(
                reference,
                value,
                &[pad("1", a, "1 1", ""), pad("2", b, "1 1", "")],
            )
        };
        let fet = |reference: &str, gate: &str, drain: &str, source: &str| {
            part(
                reference,
                "FET",
                &[
                    pad("1", gate, "1 1", r#"(pinfunction "G")"#),
                    pad("2", source, "1 1", r#"(pinfunction "S")"#),
                    pad("3", drain, "1 1", r#"(pinfunction "D")"#),
                ],
            )
        };
        let board = [
            // A shunt of four terminals between the input and a switch:
            // the current between its two large pads, taps on the small.
            part(
                "R1",
                "10mΩ SHUNT",
                &[
                    pad("1", "VBUS", "2.3 2", ""),
                    pad("2", "TAP+", "1.4 0.8", ""),
                    pad("3", "TAP-", "1.4 0.8", ""),
                    pad("4", "SHUNTED", "2.3 2", ""),
                ],
            ),
            fet("Q1", "G1", "SHUNTED", "SWITCHED"),
            // A relay with its coil named, dry contacts at a connector;
            // one whose coil the flyback diode tells, switching a supply.
            part(
                "K1",
                "SRD-05VDC",
                &[
                    pad("A1", "+5V", "2 2", ""),
                    pad("A2", "COIL1", "2 2", ""),
                    pad("COM", "DRY1", "2 2", ""),
                    pad("NO", "DRY2", "2 2", ""),
                ],
            ),
            part(
                "K2",
                "G5LE",
                &[
                    pad("1", "+5V", "2 2", ""),
                    pad("2", "COIL2", "2 2", ""),
                    pad("3", "VBUS", "2 2", ""),
                    pad("4", "HEATER", "2 2", ""),
                ],
            ),
            two("D1", "1N4148", "+5V", "COIL2"),
            // One without anything that tells its coil is not read.
            part(
                "K3",
                "G5LE",
                &[
                    pad("1", "+5V", "2 2", ""),
                    pad("2", "COIL3", "2 2", ""),
                    pad("3", "ANY1", "2 2", ""),
                    pad("4", "ANY2", "2 2", ""),
                ],
            ),
            // Two cells in series.
            two("BT1", "Cell", "PACK", "MID"),
            two("BT2", "Cell", "MID", "GND"),
            // A link of no ohms and a jumper in a path: the supply, the
            // link, a switch, a jumper, the output.
            two("R2", "0R", "+5V", "LINKED"),
            fet("Q2", "G2", "LINKED", "BEHIND"),
            two("JP1", "Jumper", "BEHIND", "OUT"),
            // A link to a strap alone is nothing.
            two("R3", "0", "+5V", "STRAP"),
            part(
                "U1",
                "MCU",
                &[
                    pad("1", "STRAP", "0.3 1", r#"(pintype "input")"#),
                    pad("2", "+5V", "0.3 1", r#"(pintype "power_in")"#),
                    pad("3", "VBUS", "0.3 1", r#"(pintype "power_in")"#),
                ],
            ),
            part(
                "J1",
                "Conn",
                &[
                    pad("1", "SWITCHED", "1 1", ""),
                    pad("2", "DRY1", "1 1", ""),
                    pad("3", "DRY2", "1 1", ""),
                    pad("4", "HEATER", "1 1", ""),
                    pad("5", "OUT", "1 1", ""),
                    pad("6", "ANY1", "1 1", ""),
                    pad("7", "STRAP", "1 1", ""),
                ],
            ),
        ]
        .concat();
        let pcb = parse(&format!(
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal)) {board})"#
        ))
        .unwrap();
        let facts = net_facts(&pcb);
        let why = |net: &str| power_path(net, &facts[net]);
        for net in [
            "SHUNTED", "SWITCHED", "DRY1", "DRY2", "HEATER", "MID", "PACK", "LINKED", "BEHIND",
            "OUT",
        ] {
            assert_eq!(why(net), Some("series path"), "{net}");
        }
        for net in [
            "TAP+", "TAP-", "COIL1", "COIL2", "COIL3", "ANY1", "ANY2", "STRAP", "G1",
        ] {
            assert_eq!(why(net), None, "{net}");
        }
        assert_eq!(why("VBUS"), Some("feeds a power path"));
        assert_eq!(why("+5V"), Some("feeds a power path"));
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
            let gates = gate_nets(&pcb);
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
                        "supply": supply(&net, &facts),
                        "feeds": facts.feeds,
                        "gate": gates.contains(&net),
                        "power_path": power_path(&net, &facts),
                    })
                    .to_string(),
                );
                out.push('\n');
            }
        }
        fs::write(env::var("PCB_SUPPLY_CENSUS_OUT").unwrap(), out).unwrap();
    }
}
