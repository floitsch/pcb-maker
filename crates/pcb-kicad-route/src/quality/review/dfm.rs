// Copyright (C) 2026 Florian Loitsch.

//! The review's manufacturing and assembly rules. KiCad's own check
//! covers clearances, mask bridges, silkscreen over pads and courtyards
//! against the project's rules; these are the things it does not say.

use super::*;

/// Open (not filled and capped) vias in small SMD pads, per part.
pub(super) fn via_in_pad(context: &Context, out: &mut Vec<Raw>) {
    let mut by_part: BTreeMap<String, Vec<KiCadViaInPadSite>> = BTreeMap::new();
    for site in sites_of(&context.parts, &context.board_vias, false) {
        if !site.filled {
            by_part.entry(site.part.clone()).or_default().push(site);
        }
    }
    for (part, sites) in by_part {
        let mut pads: Vec<String> = sites.iter().map(|site| site.pad.clone()).collect();
        pads.dedup();
        out.push(
            Raw::new(
                "dfm.via-in-pad",
                WorthALook,
                part.clone(),
                format!(
                    "{part} has {} open via{} in its pad{} {} ({} mm drill)",
                    sites.len(),
                    if sites.len() == 1 { "" } else { "s" },
                    if pads.len() == 1 { "" } else { "s" },
                    listed(&pads, 6),
                    fine(sites[0].drill_mm)
                ),
            )
            .parts([part])
            .nets(
                sites
                    .iter()
                    .filter_map(|site| site.net.clone())
                    .collect::<BTreeSet<_>>(),
            )
            .at(sites[0].at),
        );
    }
}

/// Small two-pad parts whose pads take tracks more than twice as wide on
/// one side (`tombstone_risks`).
pub(super) fn tombstone(context: &Context, out: &mut Vec<Raw>) {
    for reference in tombstone_risks(&context.parts, &context.tracks) {
        let Some(part) = context
            .parts
            .iter()
            .find(|part| part.reference == reference)
        else {
            continue;
        };
        if part.unfitted {
            continue;
        }
        out.push(
            Raw::new(
                "dfm.tombstone",
                Note,
                reference.clone(),
                format!(
                    "{reference} ({}) takes more than twice the track width into one pad than into the other",
                    part.footprint.rsplit(':').next().unwrap_or("")
                ),
            )
            .parts([reference])
            .at([(part.body[0] + part.body[2]) / 2.0, (part.body[1] + part.body[3]) / 2.0]),
        );
    }
}

/// A pour of this area or more pulls an iron's heat away.
const HEAVY_POUR_MM2: f64 = 400.0;

/// Through-hole pads of soldered parts that join a large pour solid: the
/// zone's or the pad's own connection says solid and the stored fill
/// covers the pad's centre.
pub(super) fn solid_through_hole(context: &Context, out: &mut Vec<Raw>) {
    // The large fills with a net, with whether their zone joins pads solid.
    let fills: Vec<(&String, bool, &Fill)> = context
        .zones
        .iter()
        .filter_map(|zone| zone.net.as_ref().map(|net| (net, zone)))
        .flat_map(|(net, zone)| zone.fills.iter().map(move |fill| (net, zone.solid, fill)))
        .filter(|(_, _, fill)| fill.area() >= HEAVY_POUR_MM2)
        .collect();
    if fills.is_empty() {
        return;
    }
    for (part, footprint) in context.parts.iter().zip(&context.footprints) {
        if part.unfitted || is_mounting(part) {
            continue;
        }
        let mut pads = Vec::new();
        let mut layers: BTreeSet<&str> = BTreeSet::new();
        let mut nets: BTreeSet<&String> = BTreeSet::new();
        let pad_forms = footprint
            .children()
            .iter()
            .filter(|child| child.head() == Some("pad"));
        for (pad, form) in part.pads.iter().zip(pad_forms) {
            let Some(net) = &pad.net else {
                continue;
            };
            if pad.smd
                || !pad.copper
                || form.children().get(2).and_then(Expr::atom) != Some("thru_hole")
            {
                continue;
            }
            // The pad's own connection: 0 none, 1 thermal relief, 2 solid.
            let own = form_atom(form, "zone_connect", 1);
            let mut solid_here = false;
            for (zone_net, zone_solid, fill) in &fills {
                let solid = match own {
                    Some("2") => true,
                    Some(_) => false,
                    None => *zone_solid,
                };
                if *zone_net == net && solid && fill.contains(pad.center) {
                    layers.insert(fill.layer.as_str());
                    solid_here = true;
                }
            }
            if solid_here {
                pads.push(pad.name.clone());
                nets.insert(net);
            }
        }
        if pads.is_empty() {
            continue;
        }
        let layers: Vec<String> = layers.into_iter().map(str::to_string).collect();
        out.push(
            Raw::new(
                "dfm.solid-through-hole",
                if context.commercial() {
                    Note
                } else {
                    WorthALook
                },
                part.reference.clone(),
                format!(
                    "{}'s through-hole pad{} {} join{} the pour of {} solid on {}",
                    part.reference,
                    if pads.len() == 1 { "" } else { "s" },
                    listed(&pads, 6),
                    if pads.len() == 1 { "s" } else { "" },
                    listed(
                        &nets.iter().map(|net| net.to_string()).collect::<Vec<_>>(),
                        3
                    ),
                    layers.join(", ")
                ),
            )
            .parts([part.reference.clone()])
            .nets(nets.into_iter().cloned())
            .at([
                (part.body[0] + part.body[2]) / 2.0,
                (part.body[1] + part.body[3]) / 2.0,
            ]),
        );
    }
}

/// Under these the board is outside the standard service of at least one
/// of the common prototype fabs (docs/design-review.md has their tables).
const TRACK_MM: f64 = 0.125;
const DRILL_MM: f64 = 0.2;
const RING_MM: f64 = 0.125;

pub(super) fn fine_features(context: &Context, out: &mut Vec<Raw>) {
    let tolerance = 1e-6;
    let narrow: Vec<&Track> = context
        .tracks
        .iter()
        .filter(|track| track.width > 0.0 && track.width < TRACK_MM - tolerance)
        .collect();
    if let Some(narrowest) = narrow.iter().min_by(|a, b| a.width.total_cmp(&b.width)) {
        out.push(
            Raw::new(
                "dfm.fine-features",
                Note,
                "track-width",
                format!(
                    "{} track segment{} narrower than {} mm, the narrowest {} mm",
                    narrow.len(),
                    if narrow.len() == 1 { " is" } else { "s are" },
                    fine(TRACK_MM),
                    fine(narrowest.width)
                ),
            )
            .layer(&narrowest.layer)
            .at(narrowest.start),
        );
    }
    let small: Vec<&Via> = context
        .vias
        .iter()
        .filter(|via| via.drill > 0.0 && via.drill < DRILL_MM - tolerance)
        .collect();
    if let Some(smallest) = small.iter().min_by(|a, b| a.drill.total_cmp(&b.drill)) {
        out.push(
            Raw::new(
                "dfm.fine-features",
                Note,
                "via-drill",
                format!(
                    "{} via{} drilled under {} mm, the smallest {} mm",
                    small.len(),
                    if small.len() == 1 { " is" } else { "s are" },
                    fine(DRILL_MM),
                    fine(smallest.drill)
                ),
            )
            .at(smallest.at),
        );
    }
    let ring = |via: &Via| (via.size - via.drill) / 2.0;
    let thin: Vec<&Via> = context
        .vias
        .iter()
        .filter(|via| via.drill > 0.0 && via.size > 0.0 && ring(via) < RING_MM - tolerance)
        .collect();
    if let Some(thinnest) = thin.iter().min_by(|a, b| ring(a).total_cmp(&ring(b))) {
        out.push(
            Raw::new(
                "dfm.fine-features",
                Note,
                "annular-ring",
                format!(
                    "{} via{} an annular ring under {} mm, the thinnest {} mm ({} mm pad, {} mm drill)",
                    thin.len(),
                    if thin.len() == 1 { " has" } else { "s have" },
                    fine(RING_MM),
                    fine(ring(thinnest)),
                    fine(thinnest.size),
                    fine(thinnest.drill)
                ),
            )
            .at(thinnest.at),
        );
    }
}

fn fiducial(part: &Part) -> bool {
    part.footprint.to_ascii_lowercase().contains("fiducial") || part.prefix() == "FID"
}

/// The SMD parts of a side: fitted, with an SMD pad, no fiducial.
fn smd_parts<'a>(context: &'a Context, back: bool) -> Vec<&'a Part> {
    context
        .parts
        .iter()
        .filter(|part| {
            !part.unfitted
                && part.back == back
                && !fiducial(part)
                && part
                    .pads
                    .iter()
                    .any(|pad| pad.smd && pad.copper && pad.net.is_some())
        })
        .collect()
}

/// A side with SMD parts and fewer than two fiducials.
pub(super) fn fiducials(context: &Context, out: &mut Vec<Raw>) {
    for (back, side) in [(false, "front"), (true, "back")] {
        let parts = smd_parts(context, back);
        if parts.is_empty() {
            continue;
        }
        let marks = context
            .parts
            .iter()
            .filter(|part| fiducial(part) && part.back == back)
            .count();
        if marks >= 2 {
            continue;
        }
        // Fine pitch is where the machine needs them: pads closer than
        // 0.5 mm centre to centre.
        let fine_pitch = parts.iter().any(|part| {
            part.pads.len() >= 8
                && part.pads.iter().enumerate().any(|(index, a)| {
                    part.pads[index + 1..]
                        .iter()
                        .any(|b| a.smd && b.smd && distance(a.center, b.center) < 0.55)
                })
        });
        out.push(Raw::new(
            "dfm.fiducials",
            if fine_pitch { WorthALook } else { Note },
            side,
            format!(
                "the {side} has {} SMD part{}{} and {}",
                parts.len(),
                if parts.len() == 1 { "" } else { "s" },
                if fine_pitch {
                    ", some with pads 0.5 mm apart or closer,"
                } else {
                    ""
                },
                match marks {
                    0 => "no fiducial".to_string(),
                    _ => "one fiducial".to_string(),
                }
            ),
        ));
    }
}

/// The second side's SMD parts are few: at most this many and a tenth of
/// the board's.
const FEW_PARTS: usize = 5;

pub(super) fn few_parts_on_second_side(context: &Context, out: &mut Vec<Raw>) {
    let (front, back) = (smd_parts(context, false), smd_parts(context, true));
    let (few, many, side) = if front.len() <= back.len() {
        (front, back, "front")
    } else {
        (back, front, "back")
    };
    if few.is_empty() || few.len() > FEW_PARTS || few.len() * 10 > many.len() {
        return;
    }
    let references: Vec<String> = few.iter().map(|part| part.reference.clone()).collect();
    out.push(
        Raw::new(
            "dfm.few-parts-on-second-side",
            Note,
            side,
            format!(
                "the {side} carries {} SMD part{} ({}) against {} on the other side",
                few.len(),
                if few.len() == 1 { "" } else { "s" },
                listed(&references, 5),
                many.len()
            ),
        )
        .parts(references),
    );
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use KiCadReviewProfile::{Commercial, Personal};

    fn resistor(reference: &str, x: f64, y: f64) -> String {
        footprint(
            "Resistor_SMD:R_0603_1608Metric",
            reference,
            "10k",
            x,
            y,
            &[
                ("1", "smd", -0.8, 0.0, 0.8, 0.9, "A", ""),
                ("2", "smd", 0.8, 0.0, 0.8, 0.9, "B", ""),
            ],
        )
    }

    #[test]
    fn an_open_via_in_a_small_pad_is_found() {
        let text = board(&(resistor("R1", 110.0, 110.0) + &via("A", [109.2, 110.0])));
        assert_eq!(objects(&review(&text, Personal), "dfm.via-in-pad"), ["R1"]);
        let beside = board(&(resistor("R1", 110.0, 110.0) + &via("A", [108.0, 110.0])));
        assert!(objects(&review(&beside, Personal), "dfm.via-in-pad").is_empty());
    }

    #[test]
    fn unequal_tracks_into_a_small_part_are_noted() {
        let text = board(
            &(resistor("R1", 110.0, 110.0)
                + &track("A", "F.Cu", [109.2, 110.0], [105.0, 110.0], 0.2)
                + &track("B", "F.Cu", [110.8, 110.0], [115.0, 110.0], 0.8)),
        );
        assert_eq!(objects(&review(&text, Personal), "dfm.tombstone"), ["R1"]);
    }

    fn header(connect: &str, pad_extra: &str) -> String {
        board(
            &(footprint(
                "Connector_PinHeader_2.54mm:PinHeader_1x02",
                "J1",
                "Conn",
                110.0,
                110.0,
                &[
                    ("1", "thru_hole", 0.0, 0.0, 1.7, 1.7, "GND", pad_extra),
                    ("2", "thru_hole", 2.54, 0.0, 1.7, 1.7, "A", ""),
                ],
            ) + &zone("GND", "B.Cu", [100.0, 100.0, 140.0, 130.0], connect)),
        )
    }

    #[test]
    fn a_through_hole_pad_solid_in_a_pour_is_found() {
        let solid = review(&header("yes", ""), Personal);
        assert_eq!(objects(&solid, "dfm.solid-through-hole"), ["J1"]);
        // Thermal relief by the zone, by the pad over a solid zone, and
        // solid by the pad over a relieved zone.
        assert!(objects(&review(&header("", ""), Personal), "dfm.solid-through-hole").is_empty());
        assert!(
            objects(
                &review(&header("yes", "(zone_connect 1)"), Personal),
                "dfm.solid-through-hole"
            )
            .is_empty()
        );
        assert_eq!(
            objects(
                &review(&header("", "(zone_connect 2)"), Personal),
                "dfm.solid-through-hole"
            ),
            ["J1"]
        );
    }

    #[test]
    fn fine_tracks_and_small_vias_are_noted() {
        let text = board(
            &(track("A", "F.Cu", [105.0, 110.0], [115.0, 110.0], 0.09)
                + "  (via (at 120 120) (size 0.35) (drill 0.15) (layers \"F.Cu\" \"B.Cu\") (net \"A\"))\n"),
        );
        assert_eq!(
            objects(&review(&text, Personal), "dfm.fine-features"),
            ["annular-ring", "track-width", "via-drill"]
        );
        let usual = board(
            &(track("A", "F.Cu", [105.0, 110.0], [115.0, 110.0], 0.2) + &via("A", [120.0, 120.0])),
        );
        assert!(objects(&review(&usual, Personal), "dfm.fine-features").is_empty());
    }

    #[test]
    fn fiducials_are_asked_of_a_product_only() {
        let text = board(&resistor("R1", 110.0, 110.0));
        assert!(objects(&review(&text, Personal), "dfm.fiducials").is_empty());
        assert_eq!(
            objects(&review(&text, Commercial), "dfm.fiducials"),
            ["front"]
        );
        let mark = |reference: &str, x: f64| {
            footprint(
                "Fiducial:Fiducial_1mm_Mask2mm",
                reference,
                "Fiducial",
                x,
                103.0,
                &[("", "smd", 0.0, 0.0, 1.0, 1.0, "", "")],
            )
        };
        let marked =
            board(&(resistor("R1", 110.0, 110.0) + &mark("FID1", 103.0) + &mark("FID2", 137.0)));
        assert!(objects(&review(&marked, Commercial), "dfm.fiducials").is_empty());
    }

    #[test]
    fn a_lone_part_on_the_back_is_noted_for_a_product() {
        let mut items = String::new();
        for index in 0..12 {
            items += &resistor(
                &format!("R{}", index + 1),
                103.0 + 3.0 * index as f64,
                110.0,
            );
        }
        items += &resistor("R20", 110.0, 120.0).replace("\"F.", "\"B.");
        let review = review(&board(&items), Commercial);
        assert_eq!(objects(&review, "dfm.few-parts-on-second-side"), ["back"]);
    }
}
