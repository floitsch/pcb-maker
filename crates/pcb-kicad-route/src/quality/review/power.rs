// Copyright (C) 2026 Florian Loitsch.

//! The review's electrical and power rules.

use super::*;

/// An IC's supply pins on one rail farther than this from every capacitor
/// of the rail: a finding. The designers' boards have their median pin at
/// 5.6 mm (docs/quality.md); the rule asks for one capacitor per IC and
/// rail, not per pin, and at 10 mm it still fired on half of the 109
/// designers' boards (docs/design-review.md).
const DECOUPLING_FAR_MM: f64 = 15.0;

/// The capacitors between a rail and a ground, per rail: reference and
/// the rail pad's centre.
fn rail_capacitors(context: &Context) -> BTreeMap<String, Vec<(String, [f64; 2])>> {
    let mut capacitors: BTreeMap<String, Vec<(String, [f64; 2])>> = BTreeMap::new();
    for part in context
        .fitted()
        .filter(|part| part.prefix() == "C" && part.pads.len() == 2)
    {
        let (Some(a), Some(b)) = (&part.pads[0].net, &part.pads[1].net) else {
            continue;
        };
        let rail = match (
            context.rails.contains(a) && ground(b),
            context.rails.contains(b) && ground(a),
        ) {
            (true, _) => 0,
            (_, true) => 1,
            _ => continue,
        };
        capacitors
            .entry(part.pads[rail].net.clone().unwrap())
            .or_default()
            .push((part.reference.clone(), part.pads[rail].center));
    }
    capacitors
}

/// An IC's supply pins on a rail and the rail's capacitor nearest to
/// any of them (distance, capacitor, pin).
struct Supplied<'a> {
    part: &'a Part,
    pads: Vec<&'a Pad>,
    nearest: Option<(f64, &'a str, &'a Pad)>,
}

/// Per rail, from its ICs with no capacitor of the rail within
/// `DECOUPLING_FAR_MM` of any supply pin (pad centre to pad centre):
///
/// - the rail has a capacitor per IC or more: a finding per such IC, a
///   fault of the layout (a capacitor could stand at it);
/// - the rail has fewer capacitors than ICs: one finding for the rail
///   that says so, a fact of the schematic that no placement repairs;
/// - the rail has no capacitor at all: one note for the rail.
pub(super) fn decoupling_far(context: &Context, out: &mut Vec<Raw>) {
    let capacitors = rail_capacitors(context);
    let mut rails: BTreeMap<&String, Vec<Supplied>> = BTreeMap::new();
    for part in context.fitted().filter(|part| is_ic(part)) {
        let mut pins: BTreeMap<&String, Vec<&Pad>> = BTreeMap::new();
        for pad in &part.pads {
            if let Some(net) = &pad.net
                && context.rails.contains(net)
                && (pad.power_pin || rail_name(net))
            {
                pins.entry(net).or_default().push(pad);
            }
        }
        for (rail, pads) in pins {
            let nearest = capacitors
                .get(rail)
                .into_iter()
                .flatten()
                .flat_map(|(reference, center)| {
                    pads.iter()
                        .map(move |pad| (distance(pad.center, *center), reference.as_str(), *pad))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            rails.entry(rail).or_default().push(Supplied {
                part,
                pads,
                nearest,
            });
        }
    }
    let plural = |count: usize| if count == 1 { "" } else { "s" };
    for (rail, ics) in rails {
        let count = capacitors.get(rail).map_or(0, Vec::len);
        if count == 0 {
            // No capacitor at all: only for pins the schematic calls
            // power inputs (a rail by its name alone may be a sense or an
            // enable pin's net).
            let bare: Vec<&Supplied> = ics
                .iter()
                .filter(|ic| ic.pads.iter().any(|pad| pad.power_pin))
                .collect();
            let Some(first) = bare.first() else {
                continue;
            };
            let references: Vec<String> = bare.iter().map(|ic| ic.part.reference.clone()).collect();
            out.push(
                Raw::new(
                    "power.decoupling-far",
                    Note,
                    rail.clone(),
                    format!(
                        "{rail} supplies {} IC{} ({}) and no capacitor on the board joins it to ground: a fact of the schematic",
                        bare.len(),
                        plural(bare.len()),
                        listed(&references, 4),
                    ),
                )
                .parts(references)
                .nets([rail.clone()])
                .at(first.pads[0].center),
            );
            continue;
        }
        let far: Vec<&Supplied> = ics
            .iter()
            .filter(|ic| {
                ic.nearest
                    .is_some_and(|(gap, _, _)| gap > DECOUPLING_FAR_MM)
            })
            .collect();
        if far.is_empty() {
            continue;
        }
        if count >= ics.len() {
            for ic in far {
                let (gap, capacitor, pad) = ic.nearest.expect("far has a nearest");
                out.push(
                    Raw::new(
                        "power.decoupling-far",
                        WorthALook,
                        format!("{} {rail}", ic.part.reference),
                        format!(
                            "{}'s supply pin {} on {rail} has its nearest capacitor, {capacitor}, {} mm away (over {} mm); {rail} has {count} capacitor{} for {} IC{}",
                            ic.part.reference,
                            pad.name,
                            mm(gap),
                            mm(DECOUPLING_FAR_MM),
                            plural(count),
                            ics.len(),
                            plural(ics.len()),
                        ),
                    )
                    .parts([ic.part.reference.clone(), capacitor.to_string()])
                    .nets([rail.clone()])
                    .at(pad.center),
                );
            }
            continue;
        }
        let references: Vec<String> = far.iter().map(|ic| ic.part.reference.clone()).collect();
        let worst = far
            .iter()
            .filter_map(|ic| ic.nearest)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .expect("far has a nearest");
        out.push(
            Raw::new(
                "power.decoupling-far",
                Note,
                rail.clone(),
                format!(
                    "{rail} has {count} decoupling capacitor{} for {} ICs, so {} of them ({}) {} none within {} mm (the farthest {} mm): a fact of the schematic, which no placement repairs",
                    plural(count),
                    ics.len(),
                    far.len(),
                    listed(&references, 4),
                    if far.len() == 1 { "has" } else { "have" },
                    mm(DECOUPLING_FAR_MM),
                    mm(worst.0),
                ),
            )
            .parts(references)
            .nets([rail.clone()])
            .at(worst.2.center),
        );
    }
}

/// Whether a part is a USB-C receptacle or plug, by footprint or value.
fn usb_c(part: &Part) -> bool {
    let text = format!("{} {}", part.footprint, part.value).to_ascii_uppercase();
    ["USB_C", "USB-C", "USBC", "TYPE-C", "TYPE_C", "TYPEC"]
        .iter()
        .any(|name| text.contains(name))
}

/// A USB-C connector's CC pins: joined to one net, or open while the
/// connector's VBUS is used.
pub(super) fn usb_c_cc(context: &Context, out: &mut Vec<Raw>) {
    for part in context
        .fitted()
        .filter(|part| is_connector(part) && usb_c(part))
    {
        let cc = |number: &str| -> Vec<&Pad> {
            let named: Vec<&Pad> = part
                .pads
                .iter()
                .filter(|pad| pad.function == format!("CC{number}"))
                .collect();
            if !named.is_empty() {
                return named;
            }
            // The receptacle's own pad names: A5 is CC1, B5 is CC2.
            let pad_name = if number == "1" { "A5" } else { "B5" };
            part.pads
                .iter()
                .filter(|pad| pad.function.is_empty() && pad.name == pad_name)
                .collect()
        };
        let (cc1, cc2) = (cc("1"), cc("2"));
        if cc1.is_empty() || cc2.is_empty() {
            continue;
        }
        let net = |pads: &[&Pad]| pads.iter().find_map(|pad| pad.net.clone());
        let connected = |net: &Option<String>| {
            net.as_ref().is_some_and(|net| {
                context
                    .pads_of(net)
                    .any(|(other, _)| other.reference != part.reference)
            })
        };
        let (net1, net2) = (net(&cc1), net(&cc2));
        // Both on a ground or a supply: the connector carries something
        // else than USB (a link between two halves of a keyboard).
        if net1
            .as_ref()
            .is_some_and(|net| ground(net) || context.rails.contains(net))
            && net1 == net2
        {
            continue;
        }
        if net1.is_some() && net1 == net2 {
            out.push(
                Raw::new(
                    "power.usb-c-cc",
                    LikelyProblem,
                    part.reference.clone(),
                    format!(
                        "{}'s CC1 and CC2 are joined on {}: with one resistor for both, a cable with a marker chip pulls the pair down to about 0.4 V and the source never supplies power",
                        part.reference,
                        net1.as_deref().unwrap_or("")
                    ),
                )
                .parts([part.reference.clone()])
                .nets(net1.clone())
                .at(cc1[0].center),
            );
            continue;
        }
        let vbus_used = part.pads.iter().any(|pad| {
            pad.net.as_ref().is_some_and(|net| {
                (pad.function.contains("VBUS") || own_name(net).contains("VBUS") || rail_name(net))
                    && context
                        .pads_of(net)
                        .any(|(other, _)| other.reference != part.reference)
            })
        });
        let open: Vec<&str> = [("CC1", &net1), ("CC2", &net2)]
            .into_iter()
            .filter(|(_, net)| !connected(net))
            .map(|(name, _)| name)
            .collect();
        if !open.is_empty() && vbus_used {
            out.push(
                Raw::new(
                    "power.usb-c-cc",
                    WorthALook,
                    part.reference.clone(),
                    format!(
                        "{}'s {} {} connected to nothing while its VBUS is used: a USB-C source supplies power only after it sees a resistor on CC (an A-to-C cable hides this)",
                        part.reference,
                        open.join(" and "),
                        if open.len() == 1 { "is" } else { "are" }
                    ),
                )
                .parts([part.reference.clone()])
                .at(cc1[0].center),
            );
        }
    }
}

/// Whether a net is an I2C line by its name: its last word is SDA or SCL
/// (`I2C1_SDA`, `/sensors/SCL`, `SDA0`).
fn i2c_line(net: &str) -> bool {
    let name = own_name(net);
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| {
            let word = word.trim_end_matches(|c: char| c.is_ascii_digit());
            word == "SDA" || word == "SCL"
        })
}

/// An I2C line (by name, two pads or more, one of them an IC's) without a
/// resistor on it.
pub(super) fn i2c_pull_up(context: &Context, out: &mut Vec<Raw>) {
    for (net, pads) in &context.net_pads {
        if !i2c_line(net) || pads.len() < 2 {
            continue;
        }
        let parts: Vec<&Part> = context
            .pads_of(net)
            .map(|(part, _)| part)
            .filter(|part| !part.unfitted)
            .collect();
        if !parts.iter().any(|part| is_ic(part)) {
            continue;
        }
        if parts
            .iter()
            .any(|part| matches!(part.prefix(), "R" | "RN" | "RP" | "RA"))
        {
            continue;
        }
        let at = context.pads_of(net).next().map(|(_, pad)| pad.center);
        let mut finding = Raw::new(
            "power.i2c-pull-up",
            Note,
            net.clone(),
            format!(
                "{net} reaches {} part{} and no resistor: the line has no pull-up on this board",
                parts.len(),
                if parts.len() == 1 { "" } else { "s" }
            ),
        )
        .nets([net.clone()]);
        if let Some(at) = at {
            finding = finding.at(at);
        }
        out.push(finding);
    }
}

/// A switching inductor (one pad on a node that is no rail and no ground,
/// with an IC pin on it) farther than this from that pin.
const SWITCH_NODE_FAR_MM: f64 = 8.0;

pub(super) fn switch_inductor_far(context: &Context, out: &mut Vec<Raw>) {
    let fitted: Vec<&Part> = context.fitted().collect();
    for part in fitted
        .iter()
        .filter(|part| part.prefix() == "L" && part.pads.len() == 2)
    {
        let switch: Vec<&Pad> = part
            .pads
            .iter()
            .filter(|pad| {
                pad.net
                    .as_ref()
                    .is_some_and(|net| !ground(net) && !context.rails.contains(net))
            })
            .collect();
        let [node] = switch.as_slice() else {
            continue;
        };
        let net = node.net.as_ref().unwrap();
        // A switch pin by its name; an inductor on a signal (a filter, an
        // antenna match) is no converter's.
        let nearest = context
            .pads_of(net)
            .filter(|(other, pad)| {
                is_ic(other)
                    && ["SW", "LX", "PH", "BST", "BOOT"]
                        .iter()
                        .any(|name| pad.function.starts_with(name))
            })
            .map(|(other, pad)| (distance(pad.center, node.center), other, pad))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((gap, ic, pad)) = nearest
            && gap > SWITCH_NODE_FAR_MM
        {
            out.push(
                Raw::new(
                    "power.switch-inductor-far",
                    WorthALook,
                    part.reference.clone(),
                    format!(
                        "{} is {} mm from the switch pin {}:{} on {net} (over {} mm)",
                        part.reference,
                        mm(gap),
                        ic.reference,
                        pad.name,
                        mm(SWITCH_NODE_FAR_MM)
                    ),
                )
                .parts([part.reference.clone(), ic.reference.clone()])
                .nets([net.clone()])
                .at(node.center),
            );
        }
    }
}

/// An exposed pad of this area or more is a thermal one.
const EXPOSED_PAD_MM2: f64 = 4.0;

/// An exposed pad (a QFN's, a power SO's) of a part on a board of two
/// layers or more with no via and no through-hole pad in it.
pub(super) fn exposed_pad_no_vias(context: &Context, out: &mut Vec<Raw>) {
    if context.copper.len() < 2 {
        return;
    }
    for part in context.fitted().filter(|part| is_ic(part)) {
        let exposed = exposed_pad(part);
        let Some(first) = exposed.first().map(|index| &part.pads[*index]) else {
            continue;
        };
        let Some(net) = &first.net else {
            continue;
        };
        let bounds = exposed.iter().map(|index| &part.pads[*index]).fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, pad| {
                [
                    b[0].min(pad.center[0] - pad.half[0]),
                    b[1].min(pad.center[1] - pad.half[1]),
                    b[2].max(pad.center[0] + pad.half[0]),
                    b[3].max(pad.center[1] + pad.half[1]),
                ]
            },
        );
        let area = (bounds[2] - bounds[0]) * (bounds[3] - bounds[1]);
        if area < EXPOSED_PAD_MM2 {
            continue;
        }
        let inside = |at: [f64; 2]| {
            at[0] >= bounds[0] && at[0] <= bounds[2] && at[1] >= bounds[1] && at[1] <= bounds[3]
        };
        let vias = context.vias.iter().filter(|via| inside(via.at)).count();
        let holes = part
            .pads
            .iter()
            .filter(|pad| !pad.smd && pad.copper && inside(pad.center))
            .count();
        if vias + holes > 0 {
            continue;
        }
        // Only a pad that carries heat somewhere: on a ground or a supply.
        if !ground(net) && !context.rails.contains(net) {
            continue;
        }
        let asked = if context.no_vias_in_pads {
            ", as the router config asks (via_in_pad: false keeps vias out of pads)"
        } else {
            ""
        };
        let mut finding = Raw::new(
            "power.exposed-pad-no-vias",
            // Whether the part runs warm is not on the board.
            Note,
            part.reference.clone(),
            format!(
                "{}'s exposed pad ({} mm2, {net}) has no via in it{asked}: its heat stays on one layer",
                part.reference,
                mm(area)
            ),
        )
        .parts([part.reference.clone()])
        .nets([net.clone()])
        .at(first.center);
        if context.no_vias_in_pads {
            finding = finding.fix("Nothing for a part that stays cool. For one that runs warm, give the pad more copper on its own layer with vias beside the part, or let vias into the pad: leave via_in_pad unset for open ones, or true where the fab fills and caps them.");
        }
        out.push(finding);
    }
}

/// Whether a net is a mains conductor by its name.
fn mains(net: &str) -> bool {
    let name = own_name(net);
    let words: Vec<&str> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let any = |names: &[&str]| words.iter().any(|word| names.contains(word));
    any(&[
        "MAINS", "NEUTRAL", "LIVE", "230V", "240V", "120V", "110V", "115V", "230VAC", "240VAC",
        "120VAC", "110VAC", "VAC", "HVDC",
    ]) || (any(&["AC"]) && any(&["L", "N", "L1", "L2", "L3", "LINE"]))
        || matches!(
            name.as_str(),
            "AC_L" | "AC_N" | "ACL" | "ACN" | "L_IN" | "N_IN"
        )
}

/// The gap under which mains copper beside other copper is a finding: the
/// common rule of thumb for 230 V mains to other circuits (the creepage of
/// IEC 60664-1 at 250 V for pollution degree 2 on ordinary FR-4, as the
/// tables are usually read; the product's own standard decides, and
/// reinforced insulation to touchable parts is twice that).
const MAINS_BASIC_MM: f64 = 2.5;

/// The smallest gap between the copper of a mains net (pads, tracks) and
/// any other net that is not mains itself, per mains net.
pub(super) fn mains_clearance(context: &Context, out: &mut Vec<Raw>) {
    let mains_nets: BTreeSet<&String> = context
        .net_pads
        .keys()
        .filter(|net| mains(net) && !ground(net))
        .collect();
    if mains_nets.is_empty() {
        return;
    }
    // Copper as boxes with a net: pads, and tracks as their segment's
    // box grown by half the width (exact for the usual axis-parallel
    // track, generous for a diagonal one, which is the safe side).
    struct Copper<'a> {
        bounds: [f64; 4],
        net: &'a String,
        name: String,
    }
    let mut copper: Vec<Copper> = Vec::new();
    for part in &context.parts {
        for pad in part.pads.iter().filter(|pad| pad.copper) {
            if let Some(net) = &pad.net {
                copper.push(Copper {
                    bounds: [
                        pad.center[0] - pad.half[0],
                        pad.center[1] - pad.half[1],
                        pad.center[0] + pad.half[0],
                        pad.center[1] + pad.half[1],
                    ],
                    net,
                    name: format!("{}:{}", part.reference, pad.name),
                });
            }
        }
    }
    for track in &context.tracks {
        if let Some(net) = &track.net {
            let half = track.width / 2.0;
            copper.push(Copper {
                bounds: [
                    track.start[0].min(track.end[0]) - half,
                    track.start[1].min(track.end[1]) - half,
                    track.start[0].max(track.end[0]) + half,
                    track.start[1].max(track.end[1]) + half,
                ],
                net,
                name: format!("a track on {}", track.layer),
            });
        }
    }
    for net in mains_nets {
        let mut closest: Option<(f64, &Copper, &Copper)> = None;
        for own in copper.iter().filter(|item| item.net == net) {
            for other in copper
                .iter()
                .filter(|item| item.net != net && !mains(item.net))
            {
                let gap = box_gap(own.bounds, other.bounds);
                if gap < MAINS_BASIC_MM && closest.is_none_or(|(best, ..)| gap < best) {
                    closest = Some((gap, own, other));
                }
            }
        }
        if let Some((gap, own, other)) = closest {
            let b = own.bounds;
            out.push(
                Raw::new(
                    "power.mains-clearance",
                    if context.commercial() {
                        LikelyProblem
                    } else {
                        WorthALook
                    },
                    net.clone(),
                    format!(
                        "{net} (a mains net by its name) comes within {} mm of {} at {} ({}): under the {} mm usually kept around mains",
                        fine(round(gap)),
                        other.net,
                        own.name,
                        other.name,
                        mm(MAINS_BASIC_MM)
                    ),
                )
                .nets([net.clone(), other.net.clone()])
                .at([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use KiCadReviewProfile::Personal;

    fn ic(x: f64, extra: &str) -> String {
        footprint(
            "Package_SO:SOIC-8",
            "U1",
            "MCU",
            x,
            110.0,
            &[
                (
                    "1",
                    "smd",
                    -2.0,
                    0.0,
                    0.6,
                    1.5,
                    "+3V3",
                    "(pintype \"power_in\")",
                ),
                ("2", "smd", -1.0, 0.0, 0.6, 1.5, "GND", ""),
                ("3", "smd", 0.0, 0.0, 0.6, 1.5, "SDA", extra),
                ("4", "smd", 1.0, 0.0, 0.6, 1.5, "SCL", ""),
            ],
        )
    }

    fn capacitor(reference: &str, x: f64, net: &str) -> String {
        footprint(
            "Capacitor_SMD:C_0603_1608Metric",
            reference,
            "100n",
            x,
            110.0,
            &[
                ("1", "smd", -0.8, 0.0, 0.8, 0.9, net, ""),
                ("2", "smd", 0.8, 0.0, 0.8, 0.9, "GND", ""),
            ],
        )
    }

    #[test]
    fn decoupling_far_asks_for_one_capacitor_of_the_rail_near_the_ic() {
        // 3 mm away: fine. 25 mm away: far. None on the rail: named so,
        // for the rail.
        let near = review(
            &board(&(ic(110.0, "") + &capacitor("C1", 105.8, "+3V3"))),
            Personal,
        );
        assert!(objects(&near, "power.decoupling-far").is_empty());
        let far = review(
            &board(&(ic(110.0, "") + &capacitor("C1", 134.0, "+3V3"))),
            Personal,
        );
        assert_eq!(objects(&far, "power.decoupling-far"), ["U1 +3V3"]);
        assert!(far.findings.iter().any(|finding| {
            finding.severity == WorthALook
                && finding.what.contains("C1")
                && finding.what.contains("+3V3 has 1 capacitor for 1 IC")
        }));
        let none = review(
            &board(&(ic(110.0, "") + &capacitor("C1", 105.8, "+5V"))),
            Personal,
        );
        assert_eq!(objects(&none, "power.decoupling-far"), ["+3V3"]);
        assert!(
            none.findings
                .iter()
                .any(|finding| finding.rule == "power.decoupling-far"
                    && finding.severity == Note
                    && finding.what.contains("no capacitor on the board"))
        );
    }

    #[test]
    fn a_rail_with_fewer_capacitors_than_ics_is_one_finding_of_the_schematic() {
        // Two ICs 26 mm apart on one rail with one capacitor, at the
        // first: the second has none near, and no placement gives it one.
        let second = |x: f64| ic(x, "").replace("\"U1\"", "\"U2\"");
        let shared = review(
            &board(&(ic(106.0, "") + &second(132.0) + &capacitor("C1", 101.8, "+3V3"))),
            Personal,
        );
        assert_eq!(objects(&shared, "power.decoupling-far"), ["+3V3"]);
        let finding = shared
            .findings
            .iter()
            .find(|finding| finding.rule == "power.decoupling-far")
            .unwrap();
        assert_eq!(finding.severity, Note);
        assert!(
            finding.what.starts_with(
                "+3V3 has 1 decoupling capacitor for 2 ICs, so 1 of them (U2) has none within 15 mm"
            ),
            "{}",
            finding.what
        );
        assert_eq!(finding.parts, ["U2"]);
        // Both within reach of the one capacitor: nothing to say.
        let close = review(
            &board(&(ic(106.0, "") + &second(116.0) + &capacitor("C1", 110.0, "+3V3"))),
            Personal,
        );
        assert!(objects(&close, "power.decoupling-far").is_empty());
        // A capacitor each, one IC's far from it: the layout's, per IC.
        let each = review(
            &board(
                &(ic(104.0, "")
                    + &second(132.0)
                    + &capacitor("C1", 108.0, "+3V3")
                    + &capacitor("C2", 111.0, "+3V3")),
            ),
            Personal,
        );
        assert_eq!(objects(&each, "power.decoupling-far"), ["U2 +3V3"]);
    }

    #[test]
    fn accepted_entries_match_an_ic_and_a_rail() {
        let second = |x: f64| ic(x, "").replace("\"U1\"", "\"U2\"");
        // An entry for an IC on a rail with a capacitor per IC: as before.
        let far = board(&(ic(110.0, "") + &capacitor("C1", 134.0, "+3V3")));
        let accepted = review_with(
            &far,
            Personal,
            &settings(&[], &[("power.decoupling-far", Some("U1 +3V3"))]),
        );
        assert!(objects(&accepted, "power.decoupling-far").is_empty());
        assert_eq!(accepted.accepted["power.decoupling-far"], 1);
        assert!(accepted.stale.is_empty());
        // On a rail with fewer capacitors than ICs the rail is the
        // object: the entry for the IC is stale, one for the rail matches.
        let shared = board(&(ic(106.0, "") + &second(132.0) + &capacitor("C1", 101.8, "+3V3")));
        let old = review_with(
            &shared,
            Personal,
            &settings(&[], &[("power.decoupling-far", Some("U2 +3V3"))]),
        );
        assert_eq!(objects(&old, "power.decoupling-far"), ["+3V3"]);
        assert_eq!(old.stale.len(), 1);
        let rail = review_with(
            &shared,
            Personal,
            &settings(&[], &[("power.decoupling-far", Some("+3V3"))]),
        );
        assert!(objects(&rail, "power.decoupling-far").is_empty());
        assert!(rail.stale.is_empty());
    }

    fn usb_c_board(cc1: &str, cc2: &str, with_resistors: bool) -> String {
        let mut items = footprint(
            "Connector_USB:USB_C_Receptacle_GCT_USB4105",
            "J1",
            "USB_C_Receptacle",
            101.0,
            110.0,
            &[
                (
                    "A5",
                    "smd",
                    0.0,
                    0.0,
                    0.3,
                    1.0,
                    cc1,
                    "(pinfunction \"CC1\")",
                ),
                (
                    "B5",
                    "smd",
                    1.0,
                    0.0,
                    0.3,
                    1.0,
                    cc2,
                    "(pinfunction \"CC2\")",
                ),
                (
                    "A4",
                    "smd",
                    2.0,
                    0.0,
                    0.3,
                    1.0,
                    "VBUS",
                    "(pinfunction \"VBUS\")",
                ),
                (
                    "A1",
                    "smd",
                    3.0,
                    0.0,
                    0.3,
                    1.0,
                    "GND",
                    "(pinfunction \"GND\")",
                ),
            ],
        );
        items += &capacitor("C1", 110.0, "VBUS");
        if with_resistors {
            for (reference, net, x) in [("R1", cc1, 115.0), ("R2", cc2, 120.0)] {
                items += &footprint(
                    "Resistor_SMD:R_0603_1608Metric",
                    reference,
                    "5k1",
                    x,
                    110.0,
                    &[
                        ("1", "smd", -0.8, 0.0, 0.8, 0.9, net, ""),
                        ("2", "smd", 0.8, 0.0, 0.8, 0.9, "GND", ""),
                    ],
                );
            }
        }
        board(&items)
    }

    #[test]
    fn usb_c_cc_pins_need_a_resistor_each() {
        let good = review(&usb_c_board("CC1", "CC2", true), Personal);
        assert!(objects(&good, "power.usb-c-cc").is_empty());
        let joined = review(&usb_c_board("CC", "CC", true), Personal);
        assert_eq!(objects(&joined, "power.usb-c-cc"), ["J1"]);
        assert_eq!(joined.findings[0].severity, LikelyProblem);
        let open = review(&usb_c_board("CC1", "CC2", false), Personal);
        assert_eq!(objects(&open, "power.usb-c-cc"), ["J1"]);
        assert!(open.findings.iter().any(|finding| {
            finding
                .what
                .contains("CC1 and CC2 are connected to nothing")
        }));
    }

    #[test]
    fn an_i2c_line_without_a_resistor_is_noted() {
        let sensor = footprint(
            "Package_SO:SOIC-8",
            "U2",
            "SENSOR",
            125.0,
            110.0,
            &[
                ("1", "smd", 0.0, 0.0, 0.6, 1.5, "SDA", ""),
                ("2", "smd", 1.0, 0.0, 0.6, 1.5, "SCL", ""),
                ("3", "smd", 2.0, 0.0, 0.6, 1.5, "GND", ""),
            ],
        );
        let pull_up = footprint(
            "Resistor_SMD:R_0603_1608Metric",
            "R1",
            "4k7",
            118.0,
            115.0,
            &[
                ("1", "smd", -0.8, 0.0, 0.8, 0.9, "SDA", ""),
                ("2", "smd", 0.8, 0.0, 0.8, 0.9, "+3V3", ""),
            ],
        );
        let bare = review(
            &board(&(ic(110.0, "") + &sensor + &capacitor("C1", 105.8, "+3V3"))),
            Personal,
        );
        assert_eq!(objects(&bare, "power.i2c-pull-up"), ["SCL", "SDA"]);
        let pulled = review(
            &board(&(ic(110.0, "") + &sensor + &pull_up + &capacitor("C1", 105.8, "+3V3"))),
            Personal,
        );
        assert_eq!(objects(&pulled, "power.i2c-pull-up"), ["SCL"]);
        assert!(
            i2c_line("/bus/I2C1_SDA")
                && i2c_line("SCL0")
                && !i2c_line("SCLK")
                && !i2c_line("MISDA")
        );
    }

    #[test]
    fn a_switch_inductor_far_from_its_pin_is_found() {
        let converter = |x: f64| {
            footprint(
                "Package_TO_SOT_SMD:SOT-23-5",
                "U1",
                "BUCK",
                110.0,
                110.0,
                &[
                    ("1", "smd", 0.0, 0.0, 0.6, 1.0, "SW", "(pinfunction \"SW\")"),
                    ("2", "smd", 1.0, 0.0, 0.6, 1.0, "GND", ""),
                    (
                        "3",
                        "smd",
                        2.0,
                        0.0,
                        0.6,
                        1.0,
                        "VIN",
                        "(pintype \"power_in\")",
                    ),
                ],
            ) + &footprint(
                "Inductor_SMD:L_1210",
                "L1",
                "4u7",
                x,
                110.0,
                &[
                    ("1", "smd", -1.0, 0.0, 1.0, 2.0, "SW", ""),
                    ("2", "smd", 1.0, 0.0, 1.0, 2.0, "+3V3", ""),
                ],
            ) + &capacitor("C1", 112.0, "VIN")
        };
        assert!(
            objects(
                &review(&board(&converter(114.0)), Personal),
                "power.switch-inductor-far"
            )
            .is_empty()
        );
        assert_eq!(
            objects(
                &review(&board(&converter(130.0)), Personal),
                "power.switch-inductor-far"
            ),
            ["L1"]
        );
    }

    #[test]
    fn an_exposed_pad_without_vias_is_noted() {
        let qfn = footprint(
            "Package_DFN_QFN:QFN-16",
            "U1",
            "DRIVER",
            120.0,
            115.0,
            &[
                ("1", "smd", -2.0, -2.0, 0.3, 0.8, "A", ""),
                ("2", "smd", 2.0, -2.0, 0.3, 0.8, "B", ""),
                ("3", "smd", 2.0, 2.0, 0.3, 0.8, "C", ""),
                ("4", "smd", -2.0, 2.0, 0.3, 0.8, "D", ""),
                ("17", "smd", 0.0, 0.0, 2.6, 2.6, "GND", ""),
            ],
        );
        let bare = review(&board(&qfn), Personal);
        assert_eq!(objects(&bare, "power.exposed-pad-no-vias"), ["U1"]);
        // Where the config keeps vias out, the finding says it was asked.
        let asked = review_without_vias_in_pads(&board(&qfn));
        let finding = asked
            .findings
            .iter()
            .find(|finding| finding.rule == "power.exposed-pad-no-vias")
            .expect("still noted");
        assert!(
            finding.what.contains("via_in_pad: false"),
            "{}",
            finding.what
        );
        assert!(
            finding
                .fix
                .starts_with("Nothing for a part that stays cool")
        );
        let with_via = review(&board(&(qfn + &via("GND", [120.5, 115.5]))), Personal);
        assert!(objects(&with_via, "power.exposed-pad-no-vias").is_empty());
    }

    #[test]
    fn mains_copper_close_to_low_voltage_is_found() {
        let relay = |gap: f64| {
            board(&footprint(
                "Relay_THT:Relay",
                "K1",
                "RELAY",
                110.0,
                110.0,
                &[
                    ("1", "thru_hole", 0.0, 0.0, 2.0, 2.0, "AC_L", ""),
                    ("2", "thru_hole", 2.0 + gap, 0.0, 2.0, 2.0, "COIL", ""),
                ],
            ))
        };
        assert_eq!(
            objects(&review(&relay(1.0), Personal), "power.mains-clearance"),
            ["AC_L"]
        );
        assert!(objects(&review(&relay(3.0), Personal), "power.mains-clearance").is_empty());
        assert!(mains("/psu/AC_LINE") && mains("AC_N") && mains("230V") && mains("MAINS_L"));
        assert!(!mains("SCL") && !mains("LED_N") && !mains("LINE_OUT_L") && !mains("AC_IN"));
    }
}
