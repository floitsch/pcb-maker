// Copyright (C) 2026 Florian Loitsch.

//! Which nets of a board are differential pairs, told without the user:
//! two nets with complementary names (KiCad's rule, or USB's `DP`/`DM`)
//! whose name says a differential interface, or two nets on a part's pins
//! whose pin names do (a receptacle's `D+` and `D-`, a controller's
//! `USB_DP` and `USB_DM`).
//!
//! Precision before recall: a false pair couples unrelated nets. KiCad's
//! name rule alone pairs a display's charge-pump capacitor nets (`C1P`,
//! `C1N`), a crystal's (`XTAL_P`, `XTAL_N`), a battery's (`PACK+`,
//! `PACK-`) and an amplifier's outputs; on 223 designers' boards about 270
//! of its 657 routed pairs are such nets (docs/experiments/pairs-default.md).
//! So a pair is recognised only where a name or a pin says what it is.

use crate::project_rules::diff_pair_of;
use pcb_kicad_file::kicad_nets::node_net;
use pcb_kicad_file::kicad_sexpr::{Expr, form_atom};
use std::collections::{BTreeMap, BTreeSet};

/// A recognised pair: the nets by their names on the board's pads.
#[derive(Clone, Debug, PartialEq)]
pub struct RecognisedPair {
    pub positive: String,
    pub negative: String,
    /// What it is ("USB", "Ethernet", "a differential clock", ...).
    pub interface: &'static str,
    /// What said so: "the nets' names" or "the pins J1.D+ and J1.D-".
    pub by: String,
}

/// The length difference within a pair that its interface tolerates, in
/// millimetres, and where the figure is from; `None` where the interface
/// runs too slowly for the skew to matter (CAN, RS-485: a bit is 100 ns
/// and more, a millimetre is 7 ps).
///
/// The figures are the Toradex Layout Design Guide's "max intra-pair
/// skew" per interface (at about 150 um/ps on FR-4). USB is USB 2.0
/// unless the nets' names say SuperSpeed. A lane or a clock of unknown
/// speed gets LVDS-class matching.
pub fn skew_tolerance(pair: &RecognisedPair) -> Option<(f64, &'static str)> {
    const GUIDE: &str = "Toradex Layout Design Guide, max intra-pair skew";
    let upper = pair.positive.to_ascii_uppercase();
    let super_speed = ["SSTX", "SSRX", "USBSS", "USB3", "SS_TX", "SS_RX"]
        .iter()
        .any(|word| upper.contains(word));
    match pair.interface {
        "CAN" | "RS-485" => None,
        // DisplayPort's auxiliary channel runs at 1 Mbit/s.
        "DisplayPort" if upper.contains("AUX") => None,
        "USB" if super_speed => Some((
            0.15,
            "USB 3 SuperSpeed, 1 ps: Toradex Layout Design Guide, max intra-pair skew",
        )),
        "USB" => Some((
            1.1,
            "USB 2.0 high speed, 7.5 ps: Toradex Layout Design Guide, max intra-pair skew",
        )),
        "HDMI" => Some((
            0.75,
            "HDMI/DVI, 5 ps: Toradex Layout Design Guide, max intra-pair skew",
        )),
        "Ethernet" if upper.contains("SGMII") => Some((
            0.15,
            "SGMII taken as a gigabit serial lane, 1 ps: Toradex Layout Design Guide, max intra-pair skew",
        )),
        "Ethernet" => Some((
            0.25,
            "Ethernet MDI, 1.6 ps: Toradex Layout Design Guide, max intra-pair skew",
        )),
        "PCI Express" | "SATA" | "MIPI" | "LVDS" => Some((0.15, GUIDE)),
        "DisplayPort" => Some((
            0.15,
            "DisplayPort taken as PCI Express and USB 3 (1 ps): Toradex Layout Design Guide, max intra-pair skew",
        )),
        _ => Some((
            0.15,
            "a lane or clock of unknown speed taken as a gigabit one (1 ps): Toradex Layout Design Guide, max intra-pair skew",
        )),
    }
}

/// The interface a name's words say (`base`: a net's or pin's name
/// without its polarity), if any. The words are the name's runs of
/// letters, in capitals.
fn interface_of(base: &str) -> Option<&'static str> {
    interface_and_word(base).map(|(interface, _)| interface)
}

/// `interface_of`, and whether a word of its own said it (not the lone
/// `D` or `DATA` of USB's data lines, which other parts' pins carry too:
/// a protection array's `D1+` and `D1-` on any two lines).
fn interface_and_word(base: &str) -> Option<(&'static str, bool)> {
    let upper = base.to_ascii_uppercase();
    let words: Vec<&str> = upper
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| !word.is_empty())
        .collect();
    // A supply or an analog line is never a pair here, whatever else
    // its name says.
    const NEVER: [&str; 16] = [
        "V", "VCC", "VDD", "VBUS", "VIN", "VOUT", "VBAT", "BAT", "PWR", "GND", "XTAL", "OSC",
        "SENSE", "SPK", "MIC", "LED",
    ];
    if words.iter().any(|word| NEVER.contains(word)) {
        return None;
    }
    if ["RS485", "RS-485", "RS_485", "RS422", "RS-422", "RS_422"]
        .iter()
        .any(|name| upper.contains(name))
    {
        return Some(("RS-485", true));
    }
    const WORDS: [(&[&str], &str); 11] = [
        (
            &["USB", "USBSS", "USBC", "USBHS", "OTG", "SSTX", "SSRX"],
            "USB",
        ),
        (
            &["ETH", "ENET", "ETHERNET", "MDI", "TRD", "SGMII", "TD", "RD"],
            "Ethernet",
        ),
        (&["HDMI", "TMDS", "DVI"], "HDMI"),
        (&["LVDS"], "LVDS"),
        (&["CSI", "DSI", "MIPI", "DPHY"], "MIPI"),
        (&["EDP", "DP", "AUX", "ML"], "DisplayPort"),
        (&["PCIE", "PCI", "PEX", "PET", "PER"], "PCI Express"),
        (&["SATA"], "SATA"),
        (&["CAN", "CANFD"], "CAN"),
        (
            &["TX", "RX", "TXD", "RXD", "LANE", "SERDES"],
            "a serial lane",
        ),
        (
            &["CLK", "CK", "REFCLK", "CLKIN", "CLKOUT", "DQS"],
            "a differential clock",
        ),
    ];
    // USB inside a word (`USBUP`, `EUSB`, `USBD`), but for a supply's.
    if words
        .iter()
        .any(|word| word.contains("USB") && !word.starts_with('V'))
    {
        return Some(("USB", true));
    }
    for (known, interface) in WORDS {
        if words.iter().any(|word| known.contains(word)) {
            return Some((interface, true));
        }
    }
    // USB's D+ and D-: the name is `D` or `DATA` alone, or ends with it.
    match words.last() {
        Some(&"D") | Some(&"DATA") => Some(("USB", false)),
        _ => None,
    }
}

/// The complements of a positive name, each with the name without its
/// polarity: KiCad's rule (`+`/`-`, `P`/`N` before digits and
/// underscores) and USB's `DP`/`DM`.
fn positive_of(name: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some((partner, base, true)) = diff_pair_of(name) {
        out.push((partner, base));
    }
    // ...D[_]P<digits> against ...D[_]M<digits>.
    let digits = name.len() - name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (head, tail) = name.split_at(name.len() - digits);
    if let Some(stem) = head.strip_suffix('P')
        && stem.strip_suffix('_').unwrap_or(stem).ends_with(['D', 'd'])
    {
        out.push((format!("{stem}M{tail}"), stem.to_string()));
    }
    out
}

/// A net's own name: the last part of its sheet path, and of a net KiCad
/// named after a pin (`Net-(U1-USB_DP)`, `Net-(J2-D+-PadA6)`) the pin's
/// name, with what stands before and after it.
fn leaf(net: &str) -> (&str, &str, &str) {
    let start = net.rfind('/').map_or(0, |slash| slash + 1);
    let name = &net[start..];
    if let Some(inner) = name
        .strip_prefix("Net-(")
        .and_then(|rest| rest.strip_suffix(')'))
        && let Some(dash) = inner.find('-')
    {
        let pin_start = start + "Net-(".len() + dash + 1;
        let pin = &inner[dash + 1..];
        let pin = pin.find("-Pad").map_or(pin, |pad| &pin[..pad]);
        return (&net[..pin_start], pin, &net[pin_start + pin.len()..]);
    }
    (&net[..start], name, "")
}

/// Whether a part is a connector, by its reference's letters.
fn connector(reference: &str) -> bool {
    let letters = reference.trim_end_matches(|c: char| !c.is_ascii_alphabetic());
    ["J", "P", "CN", "CON", "USB", "X", "XS"].contains(&letters.to_ascii_uppercase().as_str())
}

/// A pad's pin names: its `pinfunction`, each alternative of a pin with
/// several functions (`GPIO19/USB_D+`) on its own.
fn pin_names(pad: &Expr) -> Vec<&str> {
    form_atom(pad, "pinfunction", 1)
        .map(|name| name.split('/').filter(|part| !part.is_empty()).collect())
        .unwrap_or_default()
}

/// The board's recognised pairs, by the positive net's name.
pub fn recognised_pairs(pcb: &Expr) -> Vec<RecognisedPair> {
    let mut nets: BTreeSet<&str> = BTreeSet::new();
    // Per part: its pads' (pin name, net).
    let mut parts: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for footprint in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let reference = footprint
            .children()
            .iter()
            .find(|item| {
                (item.head() == Some("property")
                    && item.children().get(1).and_then(Expr::atom) == Some("Reference"))
                    || (item.head() == Some("fp_text")
                        && item.children().get(1).and_then(Expr::atom) == Some("reference"))
            })
            .and_then(|item| item.children().get(2).and_then(Expr::atom))
            .unwrap_or("");
        for pad in footprint
            .children()
            .iter()
            .filter(|item| item.head() == Some("pad"))
        {
            let Some(net) = node_net(pad).filter(|net| !net.is_empty()) else {
                continue;
            };
            nets.insert(net);
            for name in pin_names(pad) {
                parts.entry(reference).or_default().push((name, net));
            }
        }
    }
    // By the nets' names.
    let mut found: BTreeMap<String, RecognisedPair> = BTreeMap::new();
    for net in &nets {
        let (before, name, after) = leaf(net);
        for (partner, base) in positive_of(name) {
            let partner = format!("{before}{partner}{after}");
            let Some(interface) = interface_of(&base) else {
                continue;
            };
            if nets.contains(partner.as_str()) {
                found.entry(net.to_string()).or_insert(RecognisedPair {
                    positive: net.to_string(),
                    negative: partner,
                    interface,
                    by: "the nets' names".into(),
                });
            }
        }
    }
    let named: BTreeSet<String> = found
        .values()
        .flat_map(|pair| [pair.positive.clone(), pair.negative.clone()])
        .collect();
    // By a part's pins: a connector's, pins whose own word says the
    // interface, or two parts that say the same of the same two nets.
    let mut by_pins: BTreeMap<(&str, &str), (RecognisedPair, bool, BTreeSet<&str>)> =
        BTreeMap::new();
    for (reference, pads) in &parts {
        for (pin, net) in pads {
            for (partner, base) in positive_of(pin) {
                let Some((interface, word)) = interface_and_word(&base) else {
                    continue;
                };
                let nets_of = |name: &str| -> BTreeSet<&str> {
                    pads.iter()
                        .filter(|(other, _)| *other == name)
                        .map(|(_, net)| *net)
                        .collect()
                };
                // One net on the positive pins and one other on the negative.
                let (positives, negatives) = (nets_of(pin), nets_of(&partner));
                let (Some(negative), 1, 1) = (negatives.first(), negatives.len(), positives.len())
                else {
                    continue;
                };
                if negative == net {
                    continue;
                }
                let entry = by_pins.entry((net, negative)).or_insert_with(|| {
                    (
                        RecognisedPair {
                            positive: net.to_string(),
                            negative: negative.to_string(),
                            interface,
                            by: format!("the pins {reference}.{pin} and {reference}.{partner}"),
                        },
                        false,
                        BTreeSet::new(),
                    )
                });
                entry.1 |= word || connector(reference);
                entry.2.insert(reference);
            }
        }
    }
    let by_pins: Vec<RecognisedPair> = by_pins
        .into_values()
        .filter(|(_, strong, parts)| *strong || parts.len() >= 2)
        .map(|(pair, ..)| pair)
        .collect();
    // The names go first: a pair by pins that takes a net of a pair by
    // name is none, and a net in two pairs by pins is in none.
    for pair in &by_pins {
        let same = found
            .get(&pair.positive)
            .is_some_and(|known| known.negative == pair.negative);
        let clash = named.contains(&pair.positive)
            || named.contains(&pair.negative)
            || by_pins.iter().any(|other| {
                other != pair
                    && [&other.positive, &other.negative]
                        .iter()
                        .any(|net| **net == pair.positive || **net == pair.negative)
            });
        if !same && !clash {
            found.insert(pair.positive.clone(), pair.clone());
        }
    }
    found.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcb_kicad_file::kicad_sexpr::parse;

    fn board(pads: &[(&str, &str, &str)]) -> Expr {
        let mut by_part: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
        for (part, pin, net) in pads {
            by_part.entry(part).or_default().push((pin, net));
        }
        let mut text = String::from("(kicad_pcb (version 20240108)");
        for (part, pads) in by_part {
            text.push_str(&format!(
                "(footprint \"lib:part\" (layer \"F.Cu\") (at 0 0) (property \"Reference\" \"{part}\")"
            ));
            for (index, (pin, net)) in pads.iter().enumerate() {
                text.push_str(&format!(
                    "(pad \"{}\" smd rect (at {index} 0) (size 0.5 0.5) (layers \"F.Cu\") (net \"{net}\") (pinfunction \"{pin}\"))",
                    index + 1
                ));
            }
            text.push(')');
        }
        text.push(')');
        parse(&text).unwrap()
    }

    fn names(pcb: &Expr) -> Vec<(String, String, &'static str)> {
        recognised_pairs(pcb)
            .into_iter()
            .map(|pair| (pair.positive, pair.negative, pair.interface))
            .collect()
    }

    #[test]
    fn interfaces_are_told_by_the_names_words() {
        for (base, interface) in [
            ("USB_D", Some("USB")),
            ("USBUP", Some("USB")),
            ("VUSB", None),
            ("D", Some("USB")),
            ("/Left/USB/DATA", Some("USB")),
            ("ENET_TRD0_", Some("Ethernet")),
            ("TMDS_CLK_", Some("HDMI")),
            ("CSI_A_D0_", Some("MIPI")),
            ("PCIE0_TX0_", Some("PCI Express")),
            ("CAN_", Some("CAN")),
            ("RS-485", Some("RS-485")),
            ("LVDS_TX2", Some("LVDS")),
            ("REFCLK", Some("a differential clock")),
            // What KiCad's name rule pairs and no designer means as a pair.
            ("C1", None),
            ("XTAL_", None),
            ("PACK", None),
            ("V", None),
            ("USB_VBUS", None),
            ("SPK_", None),
            ("OUT", None),
            ("MCU", None),
        ] {
            assert_eq!(interface_of(base), interface, "{base}");
        }
    }

    #[test]
    fn a_pair_is_recognised_by_its_nets_names() {
        let pcb = board(&[
            ("J1", "A6", "/USB_D+"),
            ("J1", "A7", "/USB_D-"),
            ("U1", "PA12", "/USB_D+"),
            ("U1", "PA11", "/USB_D-"),
            ("U2", "C1P", "/C1P"),
            ("U2", "C1N", "/C1N"),
            ("Y1", "1", "XTAL_P"),
            ("Y1", "2", "XTAL_N"),
            ("U3", "1", "USB_DP"),
            ("U3", "2", "USB_DM"),
            ("U4", "1", "Net-(U4-TX_P)"),
            ("U4", "2", "Net-(U4-TX_N)"),
            // An op-amp's inputs and a diode's pins, as KiCad names them.
            ("U5", "1", "Net-(U5D-+)"),
            ("U5", "2", "Net-(U5D--)"),
            ("D6", "1", "Net-(D6-+)"),
            ("D6", "2", "Net-(D6--)"),
        ]);
        assert_eq!(
            names(&pcb),
            vec![
                ("/USB_D+".into(), "/USB_D-".into(), "USB"),
                (
                    "Net-(U4-TX_P)".into(),
                    "Net-(U4-TX_N)".into(),
                    "a serial lane"
                ),
                ("USB_DP".into(), "USB_DM".into(), "USB"),
            ]
        );
    }

    #[test]
    fn a_pair_is_recognised_by_a_parts_pins() {
        // The nets say nothing; the receptacle's and the controller's pins do.
        let pcb = board(&[
            ("J1", "D+", "/MCU+"),
            ("J1", "D-", "/MCU-"),
            ("J1", "VBUS", "VBUS"),
            ("U1", "GPIO19/USB_D+", "Net-(R1-Pad1)"),
            ("U1", "GPIO18/USB_D-", "Net-(R2-Pad1)"),
            ("U1", "PA1", "/MCU+"),
        ]);
        let pairs = recognised_pairs(&pcb);
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].positive, "/MCU+");
        assert_eq!(pairs[0].by, "the pins J1.D+ and J1.D-");
        assert_eq!(pairs[1].positive, "Net-(R1-Pad1)");
        assert_eq!(pairs[1].negative, "Net-(R2-Pad1)");
    }

    #[test]
    fn a_protection_arrays_pins_alone_say_nothing() {
        // An array with pins D1+ and D1- on two lines of a card socket.
        let array = [("U23", "D1+", "/SD/DET"), ("U23", "D1-", "/SD/VDD")];
        assert!(recognised_pairs(&board(&array)).is_empty());
        // A second part saying the same of the same nets makes the pair.
        let mut both = array.to_vec();
        both.extend([("U1", "D+", "/SD/DET"), ("U1", "D-", "/SD/VDD")]);
        assert_eq!(recognised_pairs(&board(&both)).len(), 1);
        // Pins never take a net from a pair by name.
        let named = [
            ("J1", "D+", "USB_D+"),
            ("J1", "D-", "OTHER"),
            ("U1", "PA12", "USB_D+"),
            ("U1", "PA11", "USB_D-"),
        ];
        assert_eq!(
            names(&board(&named)),
            vec![("USB_D+".into(), "USB_D-".into(), "USB")]
        );
    }

    #[test]
    fn a_net_in_two_pairs_is_in_none() {
        let pcb = board(&[
            ("J1", "D+", "A"),
            ("J1", "D-", "B"),
            ("J2", "D+", "A"),
            ("J2", "D-", "C"),
        ]);
        assert!(recognised_pairs(&pcb).is_empty());
    }
}
