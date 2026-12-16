// Copyright (C) 2026 Florian Loitsch.

//! The review's signal-integrity and EMC rules.

use super::*;

/// Why a net is fast, by its name: `usb`, `clock`, `crystal`, or `pair`
/// for a net with a partner of the other polarity.
pub(super) fn fast_net(net: &str, pairs: &[(String, String)]) -> Option<&'static str> {
    let name = own_name(net);
    let words: Vec<&str> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let data = name.ends_with("D+")
        || name.ends_with("D-")
        || ["DP", "DM", "DN"].iter().any(|end| name.ends_with(end));
    if data && (name.contains("USB") || name.len() <= 3) {
        return Some("usb");
    }
    if words.iter().any(|word| {
        word.starts_with("XTAL") || word.starts_with("OSC") || matches!(*word, "XIN" | "XOUT")
    }) {
        return Some("crystal");
    }
    if words.iter().any(|word| {
        matches!(
            *word,
            "CLK" | "SCK" | "SCLK" | "MCLK" | "BCLK" | "MCK" | "BCK"
        ) || (word.ends_with("CLK") && !word.starts_with("SW"))
    }) && !words
        .iter()
        .any(|word| word.starts_with("SW") || word.starts_with("JTAG") || *word == "TCK")
    {
        return Some("clock");
    }
    pairs
        .iter()
        .any(|(positive, negative)| positive == net || negative == net)
        .then_some("pair")
}

/// The differential pairs: those the tool recognises without being told
/// (`pair_recognition`: the nets' names or a part's pins say a
/// differential interface), which a default route couples and whose
/// skew its verdict reports (`diff_pairs.pairs[].track_skew_mm`). Two
/// nets whose names merely end like a pair's (a display's `C1P` and
/// `C1N`, a crystal's) are none.
pub(super) fn pairs_of(context: &Context) -> Vec<(String, String)> {
    crate::pair_recognition::recognised_pairs(context.pcb)
        .into_iter()
        .filter(|pair| {
            context.net_pads.contains_key(&pair.positive)
                && context.net_pads.contains_key(&pair.negative)
        })
        .map(|pair| (pair.positive, pair.negative))
        .collect()
}

/// A layer is a reference plane when its zones' stored fill covers this
/// share of the board's box.
const PLANE_SHARE: f64 = 0.35;
/// The step along a track, and the least uncovered run that is looked at.
const STEP_MM: f64 = 0.25;
/// A gap the return current passes within this distance beside the track
/// is no finding: a via's antipad, a short slot.
const BYPASS_MM: f64 = 2.5;
/// A hole's clearance in a plane reaches this far beyond its pad.
const HOLE_CLEARANCE_MM: f64 = 0.6;
/// An uncovered stretch shorter than this is not looked at.
const GAP_MM: f64 = 0.5;
/// Samples this near a via or through-hole pad of the track's own net are
/// the layer change's own clearance.
const OWN_HOLE_MM: f64 = 1.2;

/// A fast net's track over a gap in the plane on the next layer that the
/// return current cannot pass within `BYPASS_MM` on either side.
pub(super) fn plane_gap(context: &Context, out: &mut Vec<Raw>) {
    let Some(board) = context.board else {
        return;
    };
    let board_area = (board[2] - board[0]) * (board[3] - board[1]);
    let with_net = context.zones.iter().filter(|zone| zone.net.is_some());
    if with_net.clone().next().is_some() && with_net.clone().all(|zone| zone.fills.is_empty()) {
        context.skip(
            "emc.plane-gap",
            "the board's zones have no stored fill (fill them in KiCad, or run drc-kicad-board --save-filled)",
        );
        return;
    }
    // Per copper layer: the fills of a plane there.
    let planes: Vec<Vec<&Fill>> = context
        .copper
        .iter()
        .map(|layer| {
            let fills: Vec<&Fill> = with_net
                .clone()
                .flat_map(|zone| &zone.fills)
                .filter(|fill| fill.layer == *layer)
                .collect();
            let area: f64 = fills.iter().map(|fill| fill.area()).sum();
            if area >= PLANE_SHARE * board_area {
                fills
            } else {
                Vec::new()
            }
        })
        .collect();
    if planes.iter().all(Vec::is_empty) {
        return;
    }
    let pairs = pairs_of(context);
    // Every via and through-hole pad with the reach of its clearance.
    let holes: Vec<([f64; 2], f64)> = context
        .vias
        .iter()
        .map(|via| (via.at, via.size / 2.0 + HOLE_CLEARANCE_MM))
        .chain(context.parts.iter().flat_map(|part| {
            part.pads
                .iter()
                .filter(|pad| !pad.smd)
                .map(|pad| (pad.center, pad.half[0].max(pad.half[1]) + HOLE_CLEARANCE_MM))
        }))
        .collect();
    // Per net: the crossings, the longest uncovered run and its place.
    struct Crossing {
        count: usize,
        longest: f64,
        at: [f64; 2],
        layer: String,
        kind: &'static str,
    }
    let mut crossings: BTreeMap<&String, Crossing> = BTreeMap::new();
    for track in &context.tracks {
        let Some(net) = &track.net else {
            continue;
        };
        let Some(kind) = fast_net(net, &pairs) else {
            continue;
        };
        let Some(index) = context
            .copper
            .iter()
            .position(|layer| *layer == track.layer)
        else {
            continue;
        };
        let beside: Vec<&Vec<&Fill>> = [index.checked_sub(1), Some(index + 1)]
            .into_iter()
            .flatten()
            .filter_map(|layer| planes.get(layer))
            .filter(|fills| !fills.is_empty())
            .collect();
        if beside.is_empty() {
            continue;
        }
        let covered = |point: [f64; 2]| {
            beside
                .iter()
                .any(|fills| fills.iter().any(|fill| fill.contains(point)))
        };
        let own_hole = |point: [f64; 2]| {
            context
                .vias
                .iter()
                .filter(|via| via.net.as_ref() == Some(net))
                .any(|via| distance(via.at, point) <= OWN_HOLE_MM)
                || context.pads_of(net).any(|(_, pad)| {
                    !pad.smd
                        && distance(pad.center, point) <= OWN_HOLE_MM + pad.half[0].max(pad.half[1])
                })
                // Any hole's clearance in the plane: expected, and under a
                // ball grid the clearances leave no way round within reach.
                || holes
                    .iter()
                    .any(|(at, reach)| distance(*at, point) <= *reach)
        };
        let length = distance(track.start, track.end);
        if length < STEP_MM {
            continue;
        }
        let direction = [
            (track.end[0] - track.start[0]) / length,
            (track.end[1] - track.start[1]) / length,
        ];
        let normal = [-direction[1], direction[0]];
        let steps = (length / STEP_MM).floor() as usize;
        let point = |step: usize, offset: f64| {
            let along = step as f64 * STEP_MM;
            [
                track.start[0] + direction[0] * along + normal[0] * offset,
                track.start[1] + direction[1] * along + normal[1] * offset,
            ]
        };
        let mut step = 0;
        while step <= steps {
            if covered(point(step, 0.0)) || own_hole(point(step, 0.0)) {
                step += 1;
                continue;
            }
            let first = step;
            while step <= steps && !covered(point(step, 0.0)) && !own_hole(point(step, 0.0)) {
                step += 1;
            }
            let last = step - 1;
            // A way around beside the track, one step before the gap to
            // one step after it.
            let from = first.saturating_sub(1);
            let to = (last + 1).min(steps);
            let bypass = (1..=(BYPASS_MM / STEP_MM) as usize).any(|offset| {
                [1.0, -1.0].iter().any(|side| {
                    (from..=to).all(|step| covered(point(step, side * offset as f64 * STEP_MM)))
                })
            });
            if bypass {
                continue;
            }
            let run = (last - first + 1) as f64 * STEP_MM;
            if run < GAP_MM {
                continue;
            }
            let entry = crossings.entry(net).or_insert(Crossing {
                count: 0,
                longest: 0.0,
                at: point(first, 0.0),
                layer: track.layer.clone(),
                kind,
            });
            entry.count += 1;
            if run > entry.longest {
                entry.longest = run;
                entry.at = point((first + last) / 2, 0.0);
                entry.layer = track.layer.clone();
            }
        }
    }
    for (net, crossing) in crossings {
        out.push(
            Raw::new(
                "emc.plane-gap",
                WorthALook,
                net.clone(),
                format!(
                    "{net} (a {} net by its name) runs over {} gap{} in the plane beside {}, the longest stretch {} mm, with no copper to pass within {} mm on either side",
                    crossing.kind,
                    crossing.count,
                    if crossing.count == 1 { "" } else { "s" },
                    crossing.layer,
                    mm(crossing.longest),
                    mm(BYPASS_MM)
                ),
            )
            .nets([net.clone()])
            .layer(&crossing.layer)
            .at(crossing.at),
        );
    }
}

/// A board of two layers or more with an IC and a ground net and no zone
/// on a ground net.
pub(super) fn no_ground_pour(context: &Context, out: &mut Vec<Raw>) {
    if context.copper.len() < 2 || !context.fitted().any(is_ic) {
        return;
    }
    let grounds: Vec<&String> = context.net_pads.keys().filter(|net| ground(net)).collect();
    if grounds.is_empty() {
        return;
    }
    if context
        .zones
        .iter()
        .any(|zone| zone.net.as_ref().is_some_and(|net| ground(net)))
    {
        return;
    }
    out.push(
        Raw::new(
            "emc.no-ground-pour",
            WorthALook,
            "board",
            format!(
                "the board has no copper zone on a ground net ({})",
                listed(
                    &grounds
                        .iter()
                        .map(|net| net.to_string())
                        .collect::<Vec<_>>(),
                    3
                )
            ),
        )
        .nets(grounds.iter().map(|net| net.to_string())),
    );
}

/// A crystal's farthest driven pin beyond this is a finding (the
/// designers' median is 6 mm, docs/quality.md).
const CRYSTAL_FAR_MM: f64 = 12.0;

pub(super) fn crystal_far(context: &Context, out: &mut Vec<Raw>) {
    let fitted: Vec<&Part> = context.fitted().collect();
    for part in fitted.iter().filter(|part| {
        let name = part.footprint.to_ascii_lowercase();
        is_crystal(part)
            && !name.contains("oscillator")
            && (matches!(part.prefix(), "Y" | "X" | "XTAL" | "CR") || name.contains("crystal"))
    }) {
        let mut farthest: Option<(f64, &Part, &Pad, [f64; 2])> = None;
        for pad in &part.pads {
            let Some(net) = pad
                .net
                .as_ref()
                .filter(|net| !ground(net) && !context.rails.contains(*net))
            else {
                continue;
            };
            // Per crystal pad, the nearest IC pin on its net.
            let nearest = context
                .pads_of(net)
                .filter(|(other, _)| is_ic(other) && !other.unfitted)
                .map(|(other, target)| (distance(pad.center, target.center), other, target))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((gap, other, target)) = nearest
                && farthest.is_none_or(|(best, ..)| gap > best)
            {
                farthest = Some((gap, other, target, pad.center));
            }
        }
        if let Some((gap, ic, pin, at)) = farthest
            && gap > CRYSTAL_FAR_MM
        {
            out.push(
                Raw::new(
                    "emc.crystal-far",
                    WorthALook,
                    part.reference.clone(),
                    format!(
                        "{} is {} mm from the pin it drives, {}:{} (over {} mm)",
                        part.reference,
                        mm(gap),
                        ic.reference,
                        pin.name,
                        mm(CRYSTAL_FAR_MM)
                    ),
                )
                .parts([part.reference.clone(), ic.reference.clone()])
                .at(at),
            );
        }
    }
}

/// Tracks of other nets (no ground) on a crystal's own layer inside its
/// body.
pub(super) fn track_under_crystal(context: &Context, out: &mut Vec<Raw>) {
    for part in context.fitted().filter(|part| is_crystal(part)) {
        let layer = if part.back { "B.Cu" } else { "F.Cu" };
        let own: BTreeSet<&String> = part
            .pads
            .iter()
            .filter_map(|pad| pad.net.as_ref())
            .collect();
        let b = part.body;
        // Inside the body by a margin: a track that passes beside the
        // crystal's pads is not under it.
        let inner = [b[0] + 0.3, b[1] + 0.3, b[2] - 0.3, b[3] - 0.3];
        if inner[0] >= inner[2] || inner[1] >= inner[3] {
            continue;
        }
        let mut under: BTreeSet<String> = BTreeSet::new();
        for track in context.tracks.iter().filter(|track| track.layer == layer) {
            let Some(net) = &track.net else {
                continue;
            };
            if own.contains(net) || ground(net) {
                continue;
            }
            let length = distance(track.start, track.end);
            let steps = (length / 0.2).ceil().max(1.0) as usize;
            let inside = (0..=steps).any(|step| {
                let t = step as f64 / steps as f64;
                let x = track.start[0] + (track.end[0] - track.start[0]) * t;
                let y = track.start[1] + (track.end[1] - track.start[1]) * t;
                x > inner[0] && x < inner[2] && y > inner[1] && y < inner[3]
            });
            if inside {
                under.insert(net.clone());
            }
        }
        if under.is_empty() {
            continue;
        }
        let nets: Vec<String> = under.into_iter().collect();
        out.push(
            Raw::new(
                "emc.track-under-crystal",
                WorthALook,
                part.reference.clone(),
                format!(
                    "{} has {} other net{} routed under its body on {layer}: {}",
                    part.reference,
                    nets.len(),
                    if nets.len() == 1 { "" } else { "s" },
                    listed(&nets, 4)
                ),
            )
            .parts([part.reference.clone()])
            .nets(nets)
            .layer(layer)
            .at([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]),
        );
    }
}

/// A part with an antenna of its own on the board: a radio module with a
/// board or chip antenna, a chip antenna, a drawn one. Not a bare radio
/// chip, a connector for an antenna, or a module's variant with a
/// connector in place of its antenna (`-1U`, `-32U`, `-IE`).
fn board_antenna(part: &Part) -> bool {
    let name = part
        .footprint
        .rsplit(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let external = name.split(['-', '_', '.']).any(|word| {
        matches!(word, "ie" | "ue" | "u" | "ufl" | "ipex" | "sma")
            || (word.len() >= 2
                && word.ends_with('u')
                && word[..word.len() - 1].chars().all(|c| c.is_ascii_digit()))
    });
    is_antenna(part)
        && !external
        && !matches!(part.prefix(), "J" | "P" | "X")
        && !["qfn", "lga", "bga", "tqfp", "lqfp", "wlcsp", "sot", "soic"]
            .iter()
            .any(|package| name.starts_with(package))
}

/// An antenna part's body farther than this from every board edge.
const ANTENNA_EDGE_MM: f64 = 5.0;

pub(super) fn antenna_not_at_edge(context: &Context, out: &mut Vec<Raw>) {
    for part in context.fitted().filter(|part| board_antenna(part)) {
        let Some(gap) = context.box_edge_gap(part.body) else {
            continue;
        };
        if gap <= ANTENNA_EDGE_MM {
            continue;
        }
        let b = part.body;
        out.push(
            Raw::new(
                "emc.antenna-not-at-edge",
                WorthALook,
                part.reference.clone(),
                format!(
                    "{} ({}) has its nearest board edge {} mm from its body: an antenna on it is surrounded by the board",
                    part.reference,
                    part.footprint.rsplit(':').next().unwrap_or(""),
                    mm(gap)
                ),
            )
            .parts([part.reference.clone()])
            .at([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]),
        );
    }
}

/// An interface whose tolerated skew is under this is a fast one: its
/// lanes are routed as coupled pairs (HDMI, Ethernet, the gigabit lanes;
/// not USB 2.0, whose full-speed pairs on a small board run apart without
/// harm).
const FAST_TOLERANCE_MM: f64 = 1.0;

/// A recognised pair between two parts as the board has it: the
/// interface's tolerated skew and its source, the share of the lines that
/// runs side by side, and the track lengths' difference. `None` for a
/// pair that fans out to other parts, one without track on both lines,
/// and one whose interface is too slow for either to matter (CAN,
/// RS-485).
fn measured_pairs(
    context: &Context,
) -> Vec<(
    crate::pair_recognition::RecognisedPair,
    f64,
    &'static str,
    f64,
    f64,
)> {
    crate::pair_recognition::recognised_pairs(context.pcb)
        .into_iter()
        .filter_map(|pair| {
            // Both lines between the same two parts: a pair that fans out
            // to different parts is not matched as one.
            let ends = |net: &String| -> BTreeSet<&str> {
                context
                    .pads_of(net)
                    .map(|(part, _)| part.reference.as_str())
                    .collect()
            };
            if ends(&pair.positive) != ends(&pair.negative) || ends(&pair.positive).len() != 2 {
                return None;
            }
            let (tolerance, source) = crate::pair_recognition::skew_tolerance(&pair)?;
            let (_, share, skew) =
                crate::board_router::pair_measured(context.pcb, &pair.positive, &pair.negative)?;
            Some((pair, tolerance, source, share, skew))
        })
        .collect()
}

/// A pair that runs side by side (a fifth of its track or more, what the
/// route's verdict calls coupled or partly coupled) with its two track
/// lengths further apart than its interface tolerates: the tolerance the
/// route matches the pair to and reports it against
/// (`verdict.diff_pairs.pairs[].skew_within`).
pub(super) fn pair_skew(context: &Context, out: &mut Vec<Raw>) {
    for (pair, tolerance, source, share, skew) in measured_pairs(context) {
        if share < crate::board_router::PAIR_PARTLY_SHARE || skew <= tolerance + 1.0e-6 {
            continue;
        }
        out.push(
            Raw::new(
                "emc.pair-skew",
                Note,
                pair.positive.clone(),
                format!(
                    "{} and {} ({}) differ by {} mm of track, over the {} mm the interface tolerates ({source})",
                    pair.positive,
                    pair.negative,
                    pair.interface,
                    fine(round(skew)),
                    fine(tolerance),
                ),
            )
            .nets([pair.positive.clone(), pair.negative.clone()]),
        );
    }
}

/// A pair of a fast interface whose lines run apart (under a fifth of
/// their track side by side: the verdict's "single-ended").
pub(super) fn pair_apart(context: &Context, out: &mut Vec<Raw>) {
    for (pair, tolerance, _, share, skew) in measured_pairs(context) {
        if share >= crate::board_router::PAIR_PARTLY_SHARE || tolerance >= FAST_TOLERANCE_MM {
            continue;
        }
        out.push(
            Raw::new(
                "emc.pair-apart",
                WorthALook,
                pair.positive.clone(),
                format!(
                    "{} and {} ({}) run side by side for {:.0} % of their track and differ by {} mm: a pair of this interface is routed coupled and matched to {} mm",
                    pair.positive,
                    pair.negative,
                    pair.interface,
                    share * 100.0,
                    fine(round(skew)),
                    fine(tolerance),
                ),
            )
            .nets([pair.positive.clone(), pair.negative.clone()]),
        );
    }
}

/// A part that clamps a line: an ESD protector by its value, or a diode
/// or protector by its reference.
fn clamps(part: &Part) -> bool {
    esd_protector(&part.reference, &part.value)
        || matches!(part.prefix(), "D" | "TVS" | "ESD" | "Z" | "RV" | "VR")
}

/// A USB connector's data nets with no clamping part on them, nor on the
/// net behind one series part (a resistor, a ferrite, a choke).
pub(super) fn usb_no_esd(context: &Context, out: &mut Vec<Raw>) {
    for part in context.fitted().filter(|part| {
        is_connector(part)
            && format!("{} {}", part.footprint, part.value)
                .to_ascii_uppercase()
                .contains("USB")
    }) {
        let data: BTreeSet<&String> = part
            .pads
            .iter()
            .filter(|pad| {
                let function = pad.function.trim_end_matches(|c: char| c.is_ascii_digit());
                matches!(function, "D+" | "D-" | "DP" | "DM" | "DN")
            })
            .filter_map(|pad| pad.net.as_ref())
            .collect();
        let guarded = |net: &String| {
            let mut nets = vec![net.clone()];
            for (other, _) in context.pads_of(net) {
                if other.pads.len() <= 4 && matches!(other.prefix(), "R" | "L" | "FB" | "RN" | "FL")
                {
                    nets.extend(other.pads.iter().filter_map(|pad| pad.net.clone()));
                }
            }
            nets.iter().any(|net| {
                context
                    .pads_of(net)
                    .any(|(other, _)| !other.unfitted && clamps(other))
            })
        };
        let open: Vec<String> = data
            .into_iter()
            .filter(|net| {
                context
                    .pads_of(net)
                    .any(|(other, _)| other.reference != part.reference)
            })
            .filter(|net| !guarded(net))
            .cloned()
            .collect();
        if open.is_empty() {
            continue;
        }
        out.push(
            Raw::new(
                "emc.usb-no-esd",
                if context.commercial() {
                    WorthALook
                } else {
                    Note
                },
                part.reference.clone(),
                format!(
                    "{}'s data line{} {} no ESD protector",
                    part.reference,
                    if open.len() == 1 { "" } else { "s" },
                    if open.len() == 1 {
                        format!("{} has", open[0])
                    } else {
                        format!("{} have", open.join(" and "))
                    }
                ),
            )
            .parts([part.reference.clone()])
            .nets(open)
            .at([
                (part.body[0] + part.body[2]) / 2.0,
                (part.body[1] + part.body[3]) / 2.0,
            ]),
        );
    }
}

/// An ESD protector farther than this from the nearest connector pin it
/// guards.
const ESD_FAR_MM: f64 = 20.0;

pub(super) fn esd_far(context: &Context, out: &mut Vec<Raw>) {
    let fitted: Vec<&Part> = context.fitted().collect();
    for part in fitted
        .iter()
        .filter(|part| esd_protector(&part.reference, &part.value))
    {
        let mut nearest: Option<(f64, &Part, [f64; 2])> = None;
        for pad in part.pads.iter().filter(|pad| {
            pad.net
                .as_ref()
                .is_some_and(|net| !ground(net) && !context.rails.contains(net))
        }) {
            for (other, target) in context.pads_of(pad.net.as_ref().unwrap()) {
                if !is_connector(other) || other.reference == part.reference {
                    continue;
                }
                let gap = distance(pad.center, target.center);
                if nearest.is_none_or(|(best, ..)| gap < best) {
                    nearest = Some((gap, other, pad.center));
                }
            }
        }
        if let Some((gap, connector, at)) = nearest
            && gap > ESD_FAR_MM
        {
            out.push(
                Raw::new(
                    "emc.esd-far",
                    WorthALook,
                    part.reference.clone(),
                    format!(
                        "{} ({}) is {} mm from {}, the nearest connector it guards (over {} mm)",
                        part.reference,
                        part.value,
                        mm(gap),
                        connector.reference,
                        mm(ESD_FAR_MM)
                    ),
                )
                .parts([part.reference.clone(), connector.reference.clone()])
                .at(at),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use KiCadReviewProfile::{Commercial, Personal};

    fn two_pads(
        name: &str,
        reference: &str,
        value: &str,
        x: f64,
        y: f64,
        nets: [&str; 2],
    ) -> String {
        footprint(
            name,
            reference,
            value,
            x,
            y,
            &[
                ("1", "smd", -1.0, 0.0, 0.8, 0.9, nets[0], ""),
                ("2", "smd", 1.0, 0.0, 0.8, 0.9, nets[1], ""),
            ],
        )
    }

    fn mcu(x: f64, y: f64, nets: [&str; 4]) -> String {
        footprint(
            "Package_SO:SOIC-8",
            "U1",
            "MCU",
            x,
            y,
            &[
                ("1", "smd", -1.5, 0.0, 0.6, 1.5, nets[0], ""),
                ("2", "smd", -0.5, 0.0, 0.6, 1.5, nets[1], ""),
                ("3", "smd", 0.5, 0.0, 0.6, 1.5, nets[2], ""),
                ("4", "smd", 1.5, 0.0, 0.6, 1.5, nets[3], ""),
            ],
        )
    }

    #[test]
    fn fast_nets_are_told_by_name() {
        let pairs = vec![("ETH_TX_P".to_string(), "ETH_TX_N".to_string())];
        assert_eq!(fast_net("USB_D+", &[]), Some("usb"));
        assert_eq!(fast_net("/usb/USB_DM", &[]), Some("usb"));
        assert_eq!(fast_net("D-", &[]), Some("usb"));
        assert_eq!(fast_net("SPI1_SCK", &[]), Some("clock"));
        assert_eq!(fast_net("XTAL_IN", &[]), Some("crystal"));
        assert_eq!(fast_net("ETH_TX_N", &pairs), Some("pair"));
        assert_eq!(fast_net("SWCLK", &[]), None);
        assert_eq!(fast_net("SWD_CLK", &[]), None);
        assert_eq!(fast_net("LED_DN", &[]), None);
        assert_eq!(fast_net("RESET", &[]), None);
    }

    /// A clock track on F.Cu from x 105 to 135 at y 115 over a ground
    /// plane on B.Cu that `slot` (a box) splits in two fills.
    fn plane_board(slot: Option<[f64; 2]>) -> String {
        let mut items = track("CLK", "F.Cu", [105.0, 115.0], [135.0, 115.0], 0.2);
        items += &mcu(104.0, 115.0, ["CLK", "GND", "A", "B"]);
        match slot {
            // A slot from y 100 to `to` at x `at`..`at`+1.
            Some([at, to]) => {
                items += &zone("GND", "B.Cu", [100.0, 100.0, at, 130.0], "");
                items += &zone("GND", "B.Cu", [at + 1.0, 100.0, 140.0, 130.0], "");
                if to < 130.0 {
                    items += &zone("GND", "B.Cu", [at, to, at + 1.0, 130.0], "");
                }
            }
            None => items += &zone("GND", "B.Cu", [100.0, 100.0, 140.0, 130.0], ""),
        }
        board(&items)
    }

    #[test]
    fn a_clock_over_a_long_slot_is_found_and_over_a_short_one_is_not() {
        assert!(objects(&review(&plane_board(None), Personal), "emc.plane-gap").is_empty());
        // The slot runs the board's height: no way around.
        let long = review(&plane_board(Some([120.0, 130.0])), Personal);
        assert_eq!(objects(&long, "emc.plane-gap"), ["CLK"]);
        let finding = long
            .findings
            .iter()
            .find(|finding| finding.rule == "emc.plane-gap")
            .unwrap();
        assert_eq!(finding.layer.as_deref(), Some("F.Cu"));
        assert!((finding.at.unwrap()[0] - 120.5).abs() < 0.3);
        // The slot ends 1 mm below the track: the return passes beside it.
        let short = review(&plane_board(Some([120.0, 116.0])), Personal);
        assert!(objects(&short, "emc.plane-gap").is_empty());
    }

    #[test]
    fn unfilled_zones_are_said_not_judged() {
        let text = board(
            &(track("CLK", "F.Cu", [105.0, 115.0], [135.0, 115.0], 0.2)
                + "  (zone (net \"GND\") (net_name \"GND\") (layer \"B.Cu\") (polygon (pts (xy 100 100) (xy 140 100) (xy 140 130) (xy 100 130))))\n"),
        );
        let review = review(&text, Personal);
        assert!(objects(&review, "emc.plane-gap").is_empty());
        assert!(
            review
                .not_run
                .iter()
                .any(|skipped| skipped.rule == "emc.plane-gap")
        );
    }

    #[test]
    fn a_board_with_an_ic_and_no_ground_zone_is_found() {
        let bare = board(&mcu(110.0, 110.0, ["A", "GND", "B", "C"]));
        assert_eq!(
            objects(&review(&bare, Personal), "emc.no-ground-pour"),
            ["board"]
        );
        let poured = board(
            &(mcu(110.0, 110.0, ["A", "GND", "B", "C"])
                + &zone("GND", "B.Cu", [100.0, 100.0, 140.0, 130.0], "")),
        );
        assert!(objects(&review(&poured, Personal), "emc.no-ground-pour").is_empty());
    }

    fn crystal_board(x: f64, extra: &str) -> String {
        board(
            &(mcu(105.0, 110.0, ["XIN", "XOUT", "GND", "A"])
                + &two_pads(
                    "Crystal:Crystal_SMD_3225-4Pin",
                    "Y1",
                    "16MHz",
                    x,
                    114.0,
                    ["XIN", "XOUT"],
                )
                + extra),
        )
    }

    #[test]
    fn a_far_crystal_is_found() {
        assert!(
            objects(
                &review(&crystal_board(106.0, ""), Personal),
                "emc.crystal-far"
            )
            .is_empty()
        );
        assert_eq!(
            objects(
                &review(&crystal_board(130.0, ""), Personal),
                "emc.crystal-far"
            ),
            ["Y1"]
        );
    }

    #[test]
    fn a_signal_under_a_crystal_is_found_and_ground_is_not() {
        let under = track("DATA", "F.Cu", [106.0, 112.0], [106.0, 116.0], 0.2);
        let found = review(&crystal_board(106.0, &under), Personal);
        assert_eq!(objects(&found, "emc.track-under-crystal"), ["Y1"]);
        let ground = track("GND", "F.Cu", [106.0, 112.0], [106.0, 116.0], 0.2);
        assert!(
            objects(
                &review(&crystal_board(106.0, &ground), Personal),
                "emc.track-under-crystal"
            )
            .is_empty()
        );
        let other_side = track("DATA", "B.Cu", [106.0, 112.0], [106.0, 116.0], 0.2);
        assert!(
            objects(
                &review(&crystal_board(106.0, &other_side), Personal),
                "emc.track-under-crystal"
            )
            .is_empty()
        );
    }

    #[test]
    fn a_radio_module_in_the_middle_is_found() {
        let module = |x: f64| {
            board(&footprint(
                "RF_Module:ESP32-WROOM-32",
                "U1",
                "ESP32",
                x,
                115.0,
                &[
                    ("1", "smd", -4.0, 0.0, 0.9, 2.0, "GND", ""),
                    ("2", "smd", 0.0, 0.0, 0.9, 2.0, "+3V3", ""),
                    ("3", "smd", 4.0, 0.0, 0.9, 2.0, "EN", ""),
                ],
            ))
        };
        assert_eq!(
            objects(&review(&module(120.0), Personal), "emc.antenna-not-at-edge"),
            ["U1"]
        );
        assert!(objects(&review(&module(105.5), Personal), "emc.antenna-not-at-edge").is_empty());
    }

    /// A pair `positive`/`negative` from U1 to J1 over 25 mm: side by
    /// side 0.4 mm apart, or the negative line on the other layer; the
    /// negative line `extra` mm longer.
    fn pair(positive: &str, negative: &str, extra: f64, beside: bool) -> String {
        let layer = if beside { "F.Cu" } else { "B.Cu" };
        board(
            &(mcu(105.0, 110.0, [positive, negative, "GND", "A"])
                + &two_pads(
                    "Connector:Conn",
                    "J1",
                    "CONN",
                    130.0,
                    110.0,
                    [positive, negative],
                )
                + &track(positive, "F.Cu", [105.0, 111.0], [130.0, 111.0], 0.2)
                + &track(negative, layer, [105.0, 111.4], [130.0 + extra, 111.4], 0.2)),
        )
    }

    #[test]
    fn a_pair_is_judged_by_its_interfaces_tolerance() {
        let skew = |board: &str| objects(&review(board, Personal), "emc.pair-skew");
        // USB 2.0: 1.1 mm.
        assert!(skew(&pair("USB_D+", "USB_D-", 1.0, true)).is_empty());
        assert_eq!(skew(&pair("USB_D+", "USB_D-", 2.0, true)), ["USB_D+"]);
        // HDMI: 0.75 mm.
        assert!(skew(&pair("HDMI_D0_P", "HDMI_D0_N", 0.5, true)).is_empty());
        let hdmi = review(&pair("HDMI_D0_P", "HDMI_D0_N", 1.0, true), Personal);
        assert_eq!(objects(&hdmi, "emc.pair-skew"), ["HDMI_D0_P"]);
        let what = &hdmi
            .findings
            .iter()
            .find(|finding| finding.rule == "emc.pair-skew")
            .unwrap()
            .what;
        assert!(
            what.contains("(HDMI) differ by 1 mm of track, over the 0.75 mm"),
            "{what}"
        );
        // CAN: too slow for the skew to matter.
        assert!(skew(&pair("CAN_P", "CAN_N", 6.0, true)).is_empty());
    }

    #[test]
    fn a_pair_routed_apart_is_a_finding_for_a_fast_interface_only() {
        // USB 2.0 apart: neither its skew nor its running apart is named.
        let usb = review(&pair("USB_D+", "USB_D-", 6.0, false), Personal);
        assert!(objects(&usb, "emc.pair-skew").is_empty());
        assert!(objects(&usb, "emc.pair-apart").is_empty());
        // An HDMI lane apart: one finding, which carries the skew.
        let hdmi = review(&pair("HDMI_D0_P", "HDMI_D0_N", 6.0, false), Personal);
        assert!(objects(&hdmi, "emc.pair-skew").is_empty());
        assert_eq!(objects(&hdmi, "emc.pair-apart"), ["HDMI_D0_P"]);
        let side_by_side = review(&pair("HDMI_D0_P", "HDMI_D0_N", 0.0, true), Personal);
        assert!(objects(&side_by_side, "emc.pair-apart").is_empty());
    }

    fn usb_board(extra: &str) -> String {
        board(
            &(footprint(
                "Connector_USB:USB_Micro-B",
                "J1",
                "USB_B_Micro",
                101.0,
                110.0,
                &[
                    (
                        "2",
                        "smd",
                        0.0,
                        0.0,
                        0.4,
                        1.3,
                        "USB_D-",
                        "(pinfunction \"D-\")",
                    ),
                    (
                        "3",
                        "smd",
                        0.65,
                        0.0,
                        0.4,
                        1.3,
                        "USB_D+",
                        "(pinfunction \"D+\")",
                    ),
                    (
                        "5",
                        "smd",
                        1.3,
                        0.0,
                        0.4,
                        1.3,
                        "GND",
                        "(pinfunction \"GND\")",
                    ),
                ],
            ) + &mcu(120.0, 110.0, ["USB_D-", "USB_D+", "GND", "A"])
                + extra),
        )
    }

    #[test]
    fn usb_data_without_a_protector_is_a_note_and_graver_for_a_product() {
        let bare = usb_board("");
        let personal = review(&bare, Personal);
        assert_eq!(objects(&personal, "emc.usb-no-esd"), ["J1"]);
        let severity = |review: &KiCadReview| {
            review
                .findings
                .iter()
                .find(|finding| finding.rule == "emc.usb-no-esd")
                .unwrap()
                .severity
        };
        assert_eq!(severity(&personal), Note);
        assert_eq!(severity(&review(&bare, Commercial)), WorthALook);
        let protector = footprint(
            "Package_TO_SOT_SMD:SOT-23-6",
            "U2",
            "USBLC6-2SC6",
            106.0,
            112.0,
            &[
                ("1", "smd", 0.0, 0.0, 0.6, 1.0, "USB_D-", ""),
                ("3", "smd", 1.0, 0.0, 0.6, 1.0, "USB_D+", ""),
                ("2", "smd", 2.0, 0.0, 0.6, 1.0, "GND", ""),
            ],
        );
        assert!(objects(&review(&usb_board(&protector), Personal), "emc.usb-no-esd").is_empty());
    }

    #[test]
    fn a_protector_far_from_its_connector_is_found() {
        let protector = |x: f64| {
            footprint(
                "Package_TO_SOT_SMD:SOT-23-6",
                "U2",
                "USBLC6-2SC6",
                x,
                112.0,
                &[
                    ("1", "smd", 0.0, 0.0, 0.6, 1.0, "USB_D-", ""),
                    ("3", "smd", 1.0, 0.0, 0.6, 1.0, "USB_D+", ""),
                    ("2", "smd", 2.0, 0.0, 0.6, 1.0, "GND", ""),
                ],
            )
        };
        assert!(
            objects(
                &review(&usb_board(&protector(106.0)), Personal),
                "emc.esd-far"
            )
            .is_empty()
        );
        assert_eq!(
            objects(
                &review(&usb_board(&protector(130.0)), Personal),
                "emc.esd-far"
            ),
            ["U2"]
        );
    }
}
