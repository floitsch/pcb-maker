// Copyright (C) 2026 Toit contributors.

//! Decoupling capacitors, crystals, switch-node inductors and protectors
//! pulled to the pins they serve.

use super::*;
use pcb_placer as core;

/// Decoupling capacitors pulled to IC supply pins: every capacitor between
/// a rail and ground goes near a supply pin of an IC on that rail, whichever
/// suits; below 4.7 µF within `near_mm` (`decoupling_mm`: 1 mm with
/// `decoupling_near`, else 2.5 mm) of the pin, bulk capacitors within 5 mm.
/// With `every_pin` (`decoupling_near`) the anchors are every supply pin of
/// the rail on every IC, else each IC's first pin on it. Crystals go within
/// 3 mm of the IC pins they drive. Capacitors that a user constraint names,
/// fixed ones and ones a row carries keep to those. A fitted capacitor is
/// not pulled to an IC the board marks as not fitted (`quality::unfitted`,
/// KiCad's DNP) while a fitted IC has a supply pin on its rail: it would
/// decouple an empty footprint. A capacitor that is itself not fitted may
/// go to any of them.
pub(super) fn decoupling_relations(
    pcb: &Expr,
    problem: &core::Problem,
    near_mm: f64,
    every_pin: bool,
) -> Result<(Vec<core::constraints::Relation>, DecouplingPads), String> {
    use crate::quality::{ground, plain_capacitance, rail_name, unfitted};
    use core::constraints::{Anchor, Relation};
    struct Supply {
        part: usize,
        pin: String,
        offset: [f64; 2],
        net: String,
        fitted: bool,
        /// The IC's first supply pin on the net.
        first: bool,
    }
    let mut named_pads = DecouplingPads::default();
    let net_names = NetNames::of(pcb);
    let footprints: Vec<&Expr> = pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
        .collect();
    // A user's "near that part" leaves room for "at its supply pin";
    // anything else a user said about a capacitor stands.
    let named: BTreeSet<usize> = problem
        .constraints
        .relations
        .iter()
        .filter_map(|relation| match relation {
            Relation::Near {
                anchor: Anchor::Body(_),
                ..
            } => None,
            Relation::Near {
                anchor: Anchor::Area(_, _, _, half),
                ..
            } if *half != [0.0, 0.0] => None,
            other => other.parts()[0],
        })
        .chain(problem.constraints.edges.iter().map(|(part, _, _)| *part))
        .chain(problem.constraints.regions.iter().map(|(part, _)| *part))
        .chain(
            problem
                .constraints
                .followers
                .iter()
                .map(|follower| follower.part),
        )
        .collect();
    let prefix = |reference: &str| {
        reference
            .trim_end_matches(|c: char| c.is_ascii_digit() || c == '_')
            .to_string()
    };
    let mut supplies: Vec<Supply> = Vec::new();
    // The sheet each footprint's symbol is on (its path without the
    // symbol's own id): a capacitor drawn on an IC's sheet is that IC's.
    let sheets: Vec<&str> = footprints
        .iter()
        .map(|footprint| {
            form_atom(footprint, "path", 1)
                .and_then(|path| path.rsplit_once('/'))
                .map_or("", |(sheet, _)| sheet)
        })
        .collect();
    // Capacitors between ground and another net: decoupling when that net
    // is a rail (by name, or an IC's supply pin is on it).
    // (part, rail, bulk, fitted)
    let mut capacitors: Vec<(usize, String, bool, bool)> = Vec::new();
    // Crystals and the nets on their signal pins; IC pads by net.
    let mut crystals: Vec<(usize, Vec<String>)> = Vec::new();
    let mut ic_pads: BTreeMap<String, Vec<(usize, [f64; 2])>> = BTreeMap::new();
    // IC pads whose pin function names a switch node (`SW`, `LX`), by net.
    let mut switch_pads: BTreeMap<String, Vec<(usize, [f64; 2])>> = BTreeMap::new();
    // Inductors and their switch-node nets.
    let mut inductors: Vec<(usize, Vec<String>)> = Vec::new();
    // ESD protection and the nets it guards; connector pads by net.
    let mut protectors: Vec<(usize, Vec<String>)> = Vec::new();
    let mut connector_pads: BTreeMap<String, Vec<(usize, [f64; 2])>> = BTreeMap::new();
    for (index, footprint) in footprints.iter().enumerate() {
        let reference = footprint_reference(footprint).unwrap_or_default();
        let names: Vec<&str> = footprint
            .children()
            .iter()
            .filter(|child| child.head() == Some("pad"))
            .map(|pad| pad.children().get(1).and_then(Expr::atom).unwrap_or(""))
            .collect();
        let pads: Vec<(Option<String>, [f64; 2], bool, bool)> = footprint
            .children()
            .iter()
            .filter(|child| child.head() == Some("pad"))
            .map(|pad| {
                let at = form_at(pad).unwrap_or([0.0; 3]);
                // The pin function without KiCad's appended pin number.
                let function = form_atom(pad, "pinfunction", 1).unwrap_or("");
                let function = function
                    .rsplit_once('_')
                    .filter(|(_, number)| number.chars().all(|c| c.is_ascii_digit()))
                    .map_or(function, |(name, _)| name);
                let function = function.to_ascii_uppercase();
                let switch = matches!(
                    function.as_str(),
                    "SW" | "LX" | "SWITCH" | "PH" | "SWN" | "SWP" | "BST" | "VSW"
                ) || function.starts_with("SW")
                    && function[2..].chars().all(|c| c.is_ascii_digit())
                    || function.starts_with("LX")
                        && function[2..].chars().all(|c| c.is_ascii_digit());
                (
                    node_net(pad)
                        .filter(|raw| placer_net(raw))
                        .map(|raw| net_names.normalize(raw).to_string()),
                    [at[0], at[1]],
                    pcb_kicad_route::supply_widths::power_pin(pad),
                    switch,
                )
            })
            .collect();
        let value = footprint
            .children()
            .iter()
            .find(|item| {
                item.head() == Some("property")
                    && item.children().get(1).and_then(Expr::atom) == Some("Value")
            })
            .and_then(|item| item.children().get(2).and_then(Expr::atom))
            .unwrap_or("")
            .to_ascii_uppercase();
        let protector = crate::quality::esd_protector(&reference, &value)
            && !problem.components[index].fixed
            && !named.contains(&index);
        if matches!(
            prefix(&reference).as_str(),
            "J" | "P" | "CN" | "CON" | "USB"
        ) {
            for (net, offset, _, _) in &pads {
                if let Some(net) = net.as_ref().filter(|net| !ground(net)) {
                    connector_pads
                        .entry(net.clone())
                        .or_default()
                        .push((index, *offset));
                }
            }
        }
        if protector {
            let nets: Vec<String> = pads
                .iter()
                .filter_map(|(net, _, _, _)| net.clone())
                .filter(|net| !ground(net))
                .collect();
            protectors.push((index, nets));
            continue;
        }
        match prefix(&reference).as_str() {
            "U" | "IC" if pads.len() >= 3 => {
                let mut seen = BTreeSet::new();
                for ((net, offset, power, switch), name) in pads.iter().zip(&names) {
                    let Some(net) = net else {
                        continue;
                    };
                    ic_pads
                        .entry(net.clone())
                        .or_default()
                        .push((index, *offset));
                    if *switch {
                        switch_pads
                            .entry(net.clone())
                            .or_default()
                            .push((index, *offset));
                    }
                    // Every supply pin; the first of an IC on a rail is
                    // the one a capacitor nobody dealt is pulled to.
                    if !ground(net) && (*power || rail_name(net)) {
                        supplies.push(Supply {
                            part: index,
                            pin: (*name).to_string(),
                            offset: *offset,
                            net: net.clone(),
                            fitted: !unfitted(footprint),
                            first: seen.insert(net.clone()),
                        });
                    }
                }
            }
            _ if {
                let name = footprint
                    .children()
                    .get(1)
                    .and_then(Expr::atom)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                prefix(&reference) == "Y" || name.contains("crystal") || name.contains("resonator")
            } =>
            {
                if named.contains(&index) || problem.components[index].fixed {
                    continue;
                }
                let nets: Vec<String> = pads
                    .iter()
                    .filter_map(|(net, _, _, _)| net.clone())
                    .filter(|net| !ground(net) && !rail_name(net))
                    .collect();
                crystals.push((index, nets));
            }
            "L" if pads.len() == 2 => {
                if named.contains(&index) || problem.components[index].fixed {
                    continue;
                }
                // The switch node: the net that is neither ground nor a rail.
                let nets: Vec<String> = pads
                    .iter()
                    .filter_map(|(net, _, _, _)| net.clone())
                    .filter(|net| !ground(net) && !rail_name(net))
                    .collect();
                if nets.len() == 1 {
                    inductors.push((index, nets));
                }
            }
            "C" if pads.len() == 2 => {
                if named.contains(&index) || problem.components[index].fixed {
                    continue;
                }
                let (Some(a), Some(b)) = (&pads[0].0, &pads[1].0) else {
                    continue;
                };
                let rail = match (ground(a), ground(b)) {
                    (false, true) => a.clone(),
                    (true, false) => b.clone(),
                    _ => continue,
                };
                let value = footprint
                    .children()
                    .iter()
                    .find(|item| {
                        item.head() == Some("property")
                            && item.children().get(1).and_then(Expr::atom) == Some("Value")
                    })
                    .and_then(|item| item.children().get(2).and_then(Expr::atom))
                    .unwrap_or("");
                let bulk = plain_capacitance(value).is_some_and(|farads| farads >= 4.7e-6);
                let hot = usize::from(ground(a));
                named_pads
                    .capacitors
                    .insert(index, (names[hot].to_string(), pads[hot].1));
                capacitors.push((index, rail, bulk, !unfitted(footprint)));
            }
            _ => {}
        }
    }
    // Each capacitor near a supply pin of its rail. The netlist does not say
    // which IC a capacitor serves, so the small ones are dealt (`deal`): a
    // capacitor at every IC first, then at the further pins of the ICs
    // that have several; what is left over, and with `every_pin` every
    // capacitor, may take whichever pin the placer finds best.
    let dealt = if every_pin {
        BTreeMap::new()
    } else {
        let held: BTreeMap<usize, usize> = problem
            .constraints
            .relations
            .iter()
            .filter_map(|relation| match relation {
                Relation::Near {
                    part,
                    anchor: Anchor::Body(ic),
                    ..
                } => Some((*part, *ic)),
                _ => None,
            })
            .collect();
        let pins: Vec<DealPin> = supplies
            .iter()
            .map(|supply| DealPin {
                part: supply.part,
                offset: supply.offset,
                net: &supply.net,
                fitted: supply.fitted,
            })
            .collect();
        deal(&pins, &capacitors, &sheets, &held)
    };
    let mut relations = Vec::new();
    for (index, rail, bulk, fitted) in capacitors {
        // The rail's pins on fitted ICs for a fitted capacitor, where
        // there is one; else all of the rail's.
        let fitted_only = fitted
            && supplies
                .iter()
                .any(|supply| supply.net == rail && supply.fitted);
        let targets: Vec<&Supply> = supplies
            .iter()
            .filter(|supply| {
                supply.net == rail
                    && (supply.first || every_pin)
                    && (supply.fitted || !fitted_only)
            })
            .collect();
        let mut anchors: Vec<Anchor> = targets
            .iter()
            .map(|supply| Anchor::Point(supply.part, supply.offset))
            .collect();
        if anchors.is_empty() {
            named_pads.capacitors.remove(&index);
            continue;
        }
        for supply in targets {
            named_pads
                .pins
                .push((supply.part, supply.offset, supply.pin.clone()));
        }
        if let Some(seat) = dealt.get(&index) {
            // The report still measures against every IC of the rail: it
            // says where the capacitor ended and which IC has none.
            if let Some(supply) = supplies
                .iter()
                .find(|supply| Anchor::Point(supply.part, supply.offset) == *seat)
                && !anchors.contains(seat)
            {
                named_pads
                    .pins
                    .push((supply.part, supply.offset, supply.pin.clone()));
                anchors.push(*seat);
            }
            named_pads.candidates.insert(index, anchors);
            anchors = vec![*seat];
        }
        relations.push(Relation::NearAny {
            part: index,
            anchors,
            max: if bulk { 5.0 } else { near_mm },
        });
    }
    // A switcher's inductor at the IC's switch pin: a small hot loop. Only
    // where a pin function says the pin switches (a supply filter's
    // inductor also sits between an IC pin and a rail, and pulling it in
    // costs routability: Brushless_ESC).
    for (index, nets) in inductors {
        let anchors: Vec<Anchor> = nets
            .iter()
            .flat_map(|net| switch_pads.get(net).into_iter().flatten())
            .map(|(ic, offset)| Anchor::Point(*ic, *offset))
            .collect();
        if !anchors.is_empty() {
            relations.push(Relation::NearAny {
                part: index,
                anchors,
                max: 3.0,
            });
        }
    }
    // ESD protection at the connector pins it guards: a surge should meet
    // it before anything else.
    for (index, nets) in protectors {
        let anchors: Vec<Anchor> = nets
            .iter()
            .flat_map(|net| connector_pads.get(net).into_iter().flatten())
            .map(|(connector, offset)| Anchor::Point(*connector, *offset))
            .collect();
        if !anchors.is_empty() {
            relations.push(Relation::NearAny {
                part: index,
                anchors,
                max: 3.0,
            });
        }
    }
    // A crystal close to the IC pins it drives (short, quiet oscillator
    // traces).
    for (index, nets) in crystals {
        for net in nets {
            for (ic, offset) in ic_pads.get(&net).into_iter().flatten() {
                relations.push(Relation::Near {
                    part: index,
                    anchor: Anchor::Point(*ic, *offset),
                    max: 3.0,
                });
            }
        }
    }
    Ok((relations, named_pads))
}

/// The pads of the decoupling relations, for the report: each capacitor's
/// pad on its rail (name, centre in its own frame) and the supply pins the
/// relations name (part, centre in its frame, pad name).
#[derive(Clone, Debug, Default)]
pub struct DecouplingPads {
    pub capacitors: BTreeMap<usize, (String, [f64; 2])>,
    pub pins: Vec<(usize, [f64; 2], String)>,
    /// For a capacitor dealt to one pin: the pins of its rail the report
    /// measures it against (its own and each IC's first).
    pub candidates: BTreeMap<usize, Vec<pcb_placer::constraints::Anchor>>,
}

/// Supply pins of one IC on one rail closer together than this share a
/// capacitor: neighbours at a fine pitch, balls side by side.
const PIN_GROUP_MM: f64 = 2.0;

/// A supply pin as `deal` sees it: its IC, where it lies in the IC's frame,
/// its rail and whether the IC is fitted.
struct DealPin<'a> {
    part: usize,
    offset: [f64; 2],
    net: &'a str,
    fitted: bool,
}

/// The pin each dealt capacitor goes to. Per rail, the capacitors below
/// 4.7 uF go round by round: one to each IC with a supply pin on the rail
/// (at its first), then one to each IC with a second group of pins on it
/// (the group farthest from the first), and so on while capacitors are
/// left; in a round a capacitor of the IC's own schematic sheet goes first.
/// A capacitor the user holds near an IC's body takes a seat of that IC. A
/// bulk capacitor goes to an IC of the rail that got no small one. What
/// is not in the result (more capacitors than groups of pins, further bulk
/// capacitors, a capacitor that is not fitted) stays free. `capacitors`:
/// (part, rail, bulk, fitted); `sheets` by part; `held`: capacitor to IC.
fn deal(
    pins: &[DealPin],
    capacitors: &[(usize, String, bool, bool)],
    sheets: &[&str],
    held: &BTreeMap<usize, usize>,
) -> BTreeMap<usize, pcb_placer::constraints::Anchor> {
    use pcb_placer::constraints::Anchor;
    let gap = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut dealt = BTreeMap::new();
    let rails: BTreeSet<&str> = capacitors.iter().map(|(_, rail, _, _)| &**rail).collect();
    for rail in rails {
        let fitted_only = pins.iter().any(|pin| pin.net == rail && pin.fitted);
        // Per IC, in the board's order: its groups of pins, the first
        // pin's group first, then the group farthest from those before.
        let mut ics: Vec<(usize, Vec<[f64; 2]>)> = Vec::new();
        for pin in pins
            .iter()
            .filter(|pin| pin.net == rail && (pin.fitted || !fitted_only))
        {
            match ics.iter_mut().find(|(part, _)| *part == pin.part) {
                Some((_, groups)) => {
                    if groups
                        .iter()
                        .all(|group| gap(*group, pin.offset) > PIN_GROUP_MM)
                    {
                        groups.push(pin.offset);
                    }
                }
                None => ics.push((pin.part, vec![pin.offset])),
            }
        }
        for (_, groups) in &mut ics {
            for next in 1..groups.len() {
                let reach = |group: &[f64; 2]| {
                    groups[..next]
                        .iter()
                        .map(|before| gap(*before, *group))
                        .fold(f64::INFINITY, f64::min)
                };
                let farthest = (next..groups.len())
                    .max_by(|a, b| {
                        reach(&groups[*a])
                            .total_cmp(&reach(&groups[*b]))
                            .then(b.cmp(a))
                    })
                    .expect("the range is not empty");
                groups.swap(next, farthest);
            }
        }
        let mut free: Vec<(usize, bool)> = capacitors
            .iter()
            .filter(|(_, net, _, fitted)| net == rail && *fitted)
            .map(|(part, _, bulk, _)| (*part, *bulk))
            .collect();
        // Seats taken per IC, and whether it has a capacitor at all.
        let mut taken = vec![0usize; ics.len()];
        let mut served = vec![false; ics.len()];
        let mut seat = |taken: &mut [usize],
                        served: &mut [bool],
                        free: &mut Vec<(usize, bool)>,
                        at: usize,
                        ic: usize,
                        group: usize| {
            let (capacitor, bulk) = free.remove(at);
            dealt.insert(capacitor, Anchor::Point(ics[ic].0, ics[ic].1[group]));
            served[ic] = true;
            if !bulk {
                taken[ic] += 1;
            }
        };
        // The user's "near that IC" first.
        let mut at = 0;
        while at < free.len() {
            let (capacitor, bulk) = free[at];
            let ic = held
                .get(&capacitor)
                .and_then(|ic| ics.iter().position(|(part, _)| part == ic));
            match ic {
                Some(ic) if bulk => seat(&mut taken, &mut served, &mut free, at, ic, 0),
                Some(ic) if taken[ic] < ics[ic].1.len() => {
                    let group = taken[ic];
                    seat(&mut taken, &mut served, &mut free, at, ic, group);
                }
                Some(_) => {
                    // No pin left at its IC: free among the rail's pins.
                    free.remove(at);
                }
                None => at += 1,
            }
        }
        let rounds = ics.iter().map(|(_, groups)| groups.len()).max().unwrap_or(0);
        for round in 0..rounds {
            for own_sheet in [true, false] {
                for ic in 0..ics.len() {
                    if taken[ic] != round || ics[ic].1.len() <= round {
                        continue;
                    }
                    let sheet = sheets[ics[ic].0];
                    if let Some(at) = free.iter().position(|(capacitor, bulk)| {
                        !bulk && (!own_sheet || sheets[*capacitor] == sheet)
                    }) {
                        seat(&mut taken, &mut served, &mut free, at, ic, round);
                    }
                }
            }
        }
        for own_sheet in [true, false] {
            for ic in 0..ics.len() {
                if served[ic] {
                    continue;
                }
                let sheet = sheets[ics[ic].0];
                if let Some(at) = free.iter().position(|(capacitor, bulk)| {
                    *bulk && (!own_sheet || sheets[*capacitor] == sheet)
                }) {
                    seat(&mut taken, &mut served, &mut free, at, ic, 0);
                }
            }
        }
    }
    dealt
}

/// How far a point in a part's own frame lies inside its body: the distance
/// to the nearest face, 0 on or outside it.
fn depth(component: &core::Component, point: [f64; 2]) -> f64 {
    (0..2)
        .map(|axis| {
            component.body_size[axis] / 2.0 - (point[axis] - component.body_center[axis]).abs()
        })
        .fold(f64::INFINITY, f64::min)
        .max(0.0)
}

/// A supply pin a decoupling capacitor may sit at, and the closest its pad
/// on the rail comes to it with both parts on one side: the pin's depth in
/// its IC's body, the spacing bodies keep, the pad's depth in the
/// capacitor's body (a ball in a grid array's second row 2.5 mm from an
/// 0402's pad at best, a QFN's pin 1.2 mm).
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct KiCadDecouplingPin {
    pub pin_of: String,
    pub closest_mm: f64,
}

/// A decoupling capacitor the tool pulls to its rail's supply pins by
/// itself, as the placement left it (`board-placer.json`'s `decoupling`):
/// its pad on the rail, the supply pin of `candidates` it lies nearest to,
/// the distance between the two pad centres and the closest the footprints
/// allow there.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct KiCadDecouplingSeat {
    pub part: String,
    pub pad: String,
    pub pin_of: String,
    pub distance_mm: f64,
    pub closest_mm: f64,
    pub candidates: Vec<KiCadDecouplingPin>,
}

fn round_um(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// The capacitors of the automatic decoupling relations at `poses`.
pub fn decoupling_seats(
    lowered: &LoweredPlacement,
    poses: &[core::Pose],
) -> Vec<KiCadDecouplingSeat> {
    use core::constraints::{Anchor, Relation};
    let problem = &lowered.problem;
    let constraints = &problem.constraints;
    let pads = &lowered.decoupling_pads;
    let own = constraints.relations.len() - constraints.automatic.min(constraints.relations.len());
    let mut seats = Vec::new();
    for relation in &constraints.relations[own..] {
        let Relation::NearAny { part, anchors, .. } = relation else {
            continue;
        };
        let Some((pad, at)) = pads.capacitors.get(part) else {
            continue;
        };
        let anchors = pads.candidates.get(part).unwrap_or(anchors);
        let mut candidates = Vec::new();
        let mut nearest: Option<(f64, usize)> = None;
        for anchor in anchors {
            let Anchor::Point(ic, pin) = anchor else {
                continue;
            };
            let Some((_, _, name)) = pads
                .pins
                .iter()
                .find(|(part, offset, _)| part == ic && offset == pin)
            else {
                continue;
            };
            let distance = core::constraints::pad_near_distance(
                problem,
                poses,
                Anchor::Point(*part, *at),
                *anchor,
            );
            if nearest.is_none_or(|(least, _)| distance < least) {
                nearest = Some((distance, candidates.len()));
            }
            candidates.push(KiCadDecouplingPin {
                pin_of: format!("{}:{name}", lowered.references[*ic]),
                closest_mm: round_um(
                    depth(&problem.components[*ic], *pin)
                        + problem.spacing
                        + depth(&problem.components[*part], *at),
                ),
            });
        }
        let Some((distance, index)) = nearest else {
            continue;
        };
        seats.push(KiCadDecouplingSeat {
            part: lowered.references[*part].clone(),
            pad: pad.clone(),
            pin_of: candidates[index].pin_of.clone(),
            distance_mm: round_um(distance),
            closest_mm: candidates[index].closest_mm,
            candidates,
        });
    }
    seats
}

/// Measures the seats again on `pcb` (a layout's result: parts move after
/// the placement): each capacitor's nearest candidate pin and its distance
/// as the board has them. A seat whose pads the board does not have keeps
/// what it had.
pub fn measure_decoupling_seats(pcb: &Expr, seats: &mut [KiCadDecouplingSeat]) {
    let mut centres: BTreeMap<(String, String), [f64; 2]> = BTreeMap::new();
    for footprint in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let (Some(reference), Ok(at)) = (footprint_reference(footprint), form_at(footprint)) else {
            continue;
        };
        for pad in footprint
            .children()
            .iter()
            .filter(|child| child.head() == Some("pad"))
        {
            let (Some(name), Ok(pad_at)) =
                (pad.children().get(1).and_then(Expr::atom), form_at(pad))
            else {
                continue;
            };
            let offset = crate::geometry::rotate_vector([pad_at[0], pad_at[1]], -at[2]);
            centres
                .entry((reference.clone(), name.to_string()))
                .or_insert([at[0] + offset[0], at[1] + offset[1]]);
        }
    }
    for seat in seats {
        let Some(own) = centres.get(&(seat.part.clone(), seat.pad.clone())) else {
            continue;
        };
        let nearest = seat
            .candidates
            .iter()
            .filter_map(|candidate| {
                let (ic, pin) = candidate.pin_of.split_once(':')?;
                let at = centres.get(&(ic.to_string(), pin.to_string()))?;
                Some(((own[0] - at[0]).hypot(own[1] - at[1]), candidate))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((distance, candidate)) = nearest {
            seat.pin_of = candidate.pin_of.clone();
            seat.closest_mm = candidate.closest_mm;
            seat.distance_mm = round_um(distance);
        }
    }
}

/// `measure_decoupling_seats` on the board file at `board`; a file that
/// cannot be read or parsed leaves the seats as they are.
pub fn measure_decoupling_seats_at(board: &std::path::Path, seats: &mut [KiCadDecouplingSeat]) {
    if seats.is_empty() {
        return;
    }
    if let Some(pcb) = std::fs::read_to_string(board)
        .ok()
        .and_then(|text| parse(&text).ok())
    {
        measure_decoupling_seats(&pcb, seats);
    }
}

/// An IC's decoupling as the layout left it (the verdict's
/// `decoupling_at_pins`): how many of the capacitors the tool pulls to
/// supply pins lie nearest to this IC's, the nearest and the farthest
/// pad-to-pin distance, which capacitor and pin the farthest is, and the
/// closest the footprints allow for the seat that allows the least and the
/// one that allows the most. `capacitors` 0: the IC has a supply pin
/// (`farthest_pin`) on a rail with such capacitors and none of them lies
/// nearest to it; the distances are 0 and `farthest` is empty.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct KiCadDecouplingAtIc {
    pub ic: String,
    pub capacitors: usize,
    pub nearest_mm: f64,
    pub farthest_mm: f64,
    pub farthest: String,
    pub farthest_pin: String,
    pub closest_possible_mm: [f64; 2],
}

/// The seats by IC, in the ICs' natural order; an IC that is a candidate
/// and no capacitor's nearest gets a row with `capacitors` 0.
pub fn decoupling_at_ics(seats: &[KiCadDecouplingSeat]) -> Vec<KiCadDecouplingAtIc> {
    let ic_of = |pin: &str| pin.split_once(':').map_or(pin, |(ic, _)| ic).to_string();
    let mut by_ic: BTreeMap<String, Vec<&KiCadDecouplingSeat>> = BTreeMap::new();
    for seat in seats {
        by_ic.entry(ic_of(&seat.pin_of)).or_default().push(seat);
    }
    let least = |values: &mut dyn Iterator<Item = f64>| values.fold(f64::INFINITY, f64::min);
    let mut rows: Vec<KiCadDecouplingAtIc> = by_ic
        .iter()
        .map(|(ic, seats)| {
            let farthest = seats
                .iter()
                .max_by(|a, b| a.distance_mm.total_cmp(&b.distance_mm))
                .expect("an IC of the map has a seat");
            KiCadDecouplingAtIc {
                ic: ic.clone(),
                capacitors: seats.len(),
                nearest_mm: least(&mut seats.iter().map(|seat| seat.distance_mm)),
                farthest_mm: farthest.distance_mm,
                farthest: farthest.part.clone(),
                farthest_pin: farthest.pin_of.clone(),
                closest_possible_mm: [
                    least(&mut seats.iter().map(|seat| seat.closest_mm)),
                    -least(&mut seats.iter().map(|seat| -seat.closest_mm)),
                ],
            }
        })
        .collect();
    // ICs that are a candidate and no capacitor's nearest.
    let mut bare: BTreeMap<String, &KiCadDecouplingPin> = BTreeMap::new();
    for candidate in seats.iter().flat_map(|seat| &seat.candidates) {
        let ic = ic_of(&candidate.pin_of);
        if !by_ic.contains_key(&ic) {
            bare.entry(ic).or_insert(candidate);
        }
    }
    for (ic, pin) in bare {
        rows.push(KiCadDecouplingAtIc {
            ic,
            capacitors: 0,
            nearest_mm: 0.0,
            farthest_mm: 0.0,
            farthest: String::new(),
            farthest_pin: pin.pin_of.clone(),
            closest_possible_mm: [pin.closest_mm; 2],
        });
    }
    rows.sort_by(|a, b| crate::canonical_order::natural_cmp(&a.ic, &b.ic));
    rows
}

/// One IC's row as a printed line.
pub fn decoupling_at_ic_line(row: &KiCadDecouplingAtIc) -> String {
    let span = |[low, high]: [f64; 2]| {
        if (high - low).abs() < 0.05 {
            format!("{low:.1}")
        } else {
            format!("{low:.1} to {high:.1}")
        }
    };
    match row.capacitors {
        0 => format!(
            "decoupling {}: none of its rail's capacitors lies nearer to {} than to another IC's supply pin",
            row.ic, row.farthest_pin,
        ),
        1 => format!(
            "decoupling {}: {} is {:.1} mm from {} (pad to pad; the footprints allow {} mm)",
            row.ic,
            row.farthest,
            row.farthest_mm,
            row.farthest_pin,
            span(row.closest_possible_mm),
        ),
        _ => format!(
            "decoupling {}: {} capacitors {} mm from its supply pins (pad to pad; the footprints allow {} mm), the farthest {} from {}",
            row.ic,
            row.capacitors,
            span([row.nearest_mm, row.farthest_mm]),
            span(row.closest_possible_mm),
            row.farthest,
            row.farthest_pin,
        ),
    }
}
