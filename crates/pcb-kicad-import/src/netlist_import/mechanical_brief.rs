// Copyright (C) 2026 Florian Loitsch.

//! Which parts of a donor board a mechanical brief means, by what the
//! footprint is and where the designer put it: mounting holes and spacers,
//! parts that reach over the board edge, connectors, controls and
//! indicators. `--mechanical-from` holds these at the donor's poses beside
//! the parts the donor locks (hdmi-mipi-bridge: the two BGAs were the only
//! locked parts, the three connectors and four spacers were not).

use super::*;

/// A hole at least this wide on a part with at most one net is for a
/// screw, a spacer or a post (M2 clears 2.2 mm).
const MOUNTING_DRILL_MM: f64 = 2.0;
/// A part's box this far outside the outline hangs over the edge. A small
/// part set flush with the edge has its courtyard margin (0.25 mm) outside.
const OVERHANG_MM: f64 = 0.3;
/// A part with a connector's reference this near the outline is at the edge.
const AT_EDGE_MM: f64 = 2.0;

fn words(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What a footprint ID and the symbol's library say the part is. A test
/// point is in KiCad's `Connector` library and meets a probe, not the
/// enclosure.
fn class(footprint_id: &str, symbol_library: Option<&str>) -> Option<&'static str> {
    let footprint = words(footprint_id);
    if footprint.iter().any(|word| {
        matches!(word.as_str(), "tp" | "probe" | "fiducial") || word.starts_with("testpoint")
    }) {
        return None;
    }
    let symbol = symbol_library.map(words).unwrap_or_default();
    let any = |keys: &[&str]| {
        footprint
            .iter()
            .chain(&symbol)
            .any(|word| keys.contains(&word.as_str()))
    };
    if footprint_bodies::edge_connector(footprint_id)
        || footprint
            .iter()
            .chain(&symbol)
            .any(|word| word.starts_with("conn"))
        || any(&[
            "receptacle",
            "plug",
            "header",
            "pinheader",
            "pinsocket",
            "terminal",
            "ffc",
            "fpc",
        ])
    {
        Some("a connector")
    } else if any(&[
        "switch",
        "button",
        "sw",
        "tactile",
        "encoder",
        "potentiometer",
        "keyswitch",
    ]) {
        Some("a switch or control")
    } else if any(&["led", "display", "lcd", "oled", "buzzer"]) {
        Some("an indicator")
    } else {
        None
    }
}

/// A round drill of the pad, in mm.
fn round_drill(pad: &Expr) -> Option<f64> {
    pad.child("drill")?
        .children()
        .get(1)?
        .atom()?
        .parse()
        .ok()
        .filter(|drill: &f64| drill.is_finite())
}

fn pad_net(pad: &Expr) -> Option<&str> {
    pad.child("net")?
        .children()
        .last()?
        .atom()
        .filter(|name| !name.is_empty() && name.parse::<u32>().is_err())
}

fn mounting(part: &Expr, footprint_id: &str) -> Option<String> {
    let pads: Vec<_> = part
        .children()
        .iter()
        .filter(|item| item.head() == Some("pad"))
        .collect();
    let nets: BTreeSet<_> = pads.iter().filter_map(|pad| pad_net(pad)).collect();
    if nets.len() > 1 {
        return None;
    }
    let drill = pads
        .iter()
        .filter_map(|pad| round_drill(pad))
        .fold(0.0, f64::max);
    if drill >= MOUNTING_DRILL_MM {
        return Some(format!(
            "a mounting hole or spacer ({drill} mm hole, {})",
            if nets.is_empty() { "no net" } else { "one net" }
        ));
    }
    let named = words(footprint_id).iter().any(|word| {
        matches!(
            word.as_str(),
            "mountinghole" | "mounting" | "spacer" | "standoff"
        )
    });
    (named && !pads.is_empty()).then(|| "a mounting part by its footprint name".to_string())
}

/// The part's box on the board: its courtyard's; without a courtyard its
/// pads' together with its fabrication outline, which is the body where
/// nothing else draws it (trial 2026-11-30: a microSD socket without a
/// courtyard stands at the edge by its shell, its pads 2.6 mm inside).
fn brief_box(part: &Expr) -> Option<[f64; 4]> {
    let pads = footprint_bodies::part_box(part).ok()??;
    if footprint_bodies::courtyard_box(part).ok()?.is_some() {
        return Some(pads);
    }
    let at = form_at(part).ok()?;
    let (center, size, _, outlined) = footprint_bodies::body_on_side(part, ".Fab", None).ok()?;
    if outlined == 0 {
        return Some(pads);
    }
    // The outline's box in the part's own frame, turned onto the board.
    let (sin, cos) = at[2].to_radians().sin_cos();
    let mut bounds = pads;
    for (dx, dy) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
        let (x, y) = (center[0] + dx * size[0], center[1] + dy * size[1]);
        let point = [at[0] + x * cos + y * sin, at[1] - x * sin + y * cos];
        bounds = [
            bounds[0].min(point[0]),
            bounds[1].min(point[1]),
            bounds[2].max(point[0]),
            bounds[3].max(point[1]),
        ];
    }
    Some(bounds)
}

/// How far the part's box (`brief_box`) is from the outline: negative
/// where it reaches outside.
fn edge_distance(part: &Expr, outline: &[[f64; 2]]) -> Option<f64> {
    let [x0, y0, x1, y1] = brief_box(part)?;
    let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let probes = [
        [x0, y0],
        [x1, y0],
        [x1, y1],
        [x0, y1],
        [xm, y0],
        [xm, y1],
        [x0, ym],
        [x1, ym],
    ];
    let to_outline = |point: [f64; 2]| {
        let distance = (0..outline.len())
            .map(|index| {
                point_segment_distance_squared(
                    point,
                    outline[index],
                    outline[(index + 1) % outline.len()],
                )
            })
            .fold(f64::INFINITY, f64::min)
            .sqrt();
        if point_in_polygon(point, outline) {
            distance
        } else {
            -distance
        }
    };
    (outline.len() >= 3).then(|| {
        probes
            .into_iter()
            .map(to_outline)
            .fold(f64::INFINITY, f64::min)
    })
}

/// Whether the part's reference is a connector's (`J1`, `P2`, `CN3`).
pub(super) fn connector_reference(part: &Expr) -> bool {
    let reference = footprint_reference(part).unwrap_or_default();
    let prefix = reference.trim_end_matches(|c: char| c.is_ascii_digit());
    matches!(prefix, "J" | "P" | "CN" | "CON" | "X" | "USB")
}

/// For a part `reason` gives none: why a part with a connector's
/// reference is left free all the same, for the report's `not_held` (a
/// connector the rule does not see is the part an agent finds mid-board
/// after the layout).
pub(super) fn connector_left_free(part: &Expr, outline: Option<&[[f64; 2]]>) -> Option<String> {
    if !connector_reference(part)
        || !part
            .children()
            .iter()
            .any(|item| item.head() == Some("pad"))
    {
        return None;
    }
    let reference = footprint_reference(part).unwrap_or_default();
    let courtyard = if footprint_bodies::courtyard_box(part).ok()?.is_some() {
        "its courtyard"
    } else {
        "its pads and fabrication outline (the footprint has no courtyard)"
    };
    Some(
        match outline.and_then(|outline| edge_distance(part, outline)) {
            Some(distance) => format!(
                "a connector by its reference alone (the footprint and the symbol's library do not name one), {distance:.2} mm from the board edge by {courtyard}, more than the {AT_EDGE_MM} mm that count as at the edge: left free; --mechanical-hold {reference} holds it at this pose"
            ),
            None => format!(
                "a connector by its reference alone (the footprint and the symbol's library do not name one) on a board whose outline could not be read: left free; --mechanical-hold {reference} holds it at this pose"
            ),
        },
    )
}

/// Why the donor's `part` belongs to the mechanical brief, if it does.
pub(super) fn reason(
    part: &Expr,
    outline: Option<&[[f64; 2]]>,
    symbol_library: Option<&str>,
) -> Option<String> {
    let footprint_id = part.children().get(1).and_then(Expr::atom).unwrap_or("");
    if let Some(mounting) = mounting(part, footprint_id) {
        return Some(mounting);
    }
    let has_pads = part
        .children()
        .iter()
        .any(|item| item.head() == Some("pad"));
    if !has_pads {
        // Artwork: a logo near the edge holds nothing in place.
        return None;
    }
    let distance = outline.and_then(|outline| edge_distance(part, outline));
    if let Some(over) = distance.filter(|distance| *distance < -OVERHANG_MM) {
        return Some(format!("it reaches {:.2} mm over the board edge", -over));
    }
    if let Some(class) = class(footprint_id, symbol_library) {
        return Some(format!("{class} by its footprint or symbol library"));
    }
    let connector_reference = connector_reference(part);
    distance
        .filter(|distance| connector_reference && *distance <= AT_EDGE_MM)
        .map(|distance| {
            format!(
                "a connector {:.2} mm from the board edge",
                distance.max(0.0)
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTLINE: [[f64; 2]; 4] = [[0.0, 0.0], [50.0, 0.0], [50.0, 30.0], [0.0, 30.0]];

    fn part(id: &str, reference: &str, at: &str, body: &str) -> Expr {
        parse(&format!(
            r#"(footprint "{id}" (layer "F.Cu") (at {at})
              (property "Reference" "{reference}")
              (fp_rect (start -2 -1) (end 2 1) (layer "F.CrtYd")) {body})"#
        ))
        .unwrap()
    }

    const PADS: &str = r#"(pad "1" smd rect (at -1 0) (size 1 1) (layers "F.Cu") (net 1 "A"))
        (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu") (net 2 "B"))"#;

    /// A connector by its reference that is not at the edge is listed
    /// with why; a courtless footprint's fabrication outline counts as its
    /// body for the distance.
    #[test]
    fn a_connector_left_free_is_said_and_a_courtless_body_reaches_by_its_outline() {
        let courtless = |at: &str, body: &str| {
            parse(&format!(
                r#"(footprint "lib:SDCARD" (layer "F.Cu") (at {at})
                  (property "Reference" "J3") {PADS} {body})"#
            ))
            .unwrap()
        };
        // Pads 2.5 mm from the right edge, nothing else: left free, said.
        let inside = courtless("46 15", "");
        assert_eq!(reason(&inside, Some(&OUTLINE), None), None);
        let why = connector_left_free(&inside, Some(&OUTLINE)).unwrap();
        assert!(
            why.starts_with("a connector by its reference alone")
                && why.contains("2.50 mm from the board edge by its pads and fabrication outline (the footprint has no courtyard)")
                && why.ends_with("--mechanical-hold J3 holds it at this pose"),
            "{why}"
        );
        // Its fabrication outline reaches the edge: at the edge, held;
        // turned by 90 degrees the outline reaches down instead.
        let outline = r#"(fp_line (start 1 -1) (end 3.5 -1) (layer "F.Fab") (width 0.1))"#;
        let held = reason(&courtless("46 15", outline), Some(&OUTLINE), None).unwrap();
        assert!(
            held.starts_with("a connector 0.50 mm from the board edge"),
            "{held}"
        );
        assert_eq!(
            reason(&courtless("46 15 90", outline), Some(&OUTLINE), None),
            None
        );
        // No connector's reference: nothing to say.
        assert_eq!(
            connector_left_free(&part("lib:Thing", "U3", "25 15", PADS), Some(&OUTLINE)),
            None
        );
    }

    #[test]
    fn the_brief_is_told_by_shape_place_and_library_not_by_the_reference() {
        let why = |part: &Expr, symbol| reason(part, Some(&OUTLINE), symbol);
        // A spacer: one wide hole, one net; a plain hole: no net.
        let spacer = part(
            "lib:Thing",
            "SP1",
            "25 15",
            r#"(pad "1" thru_hole circle (at 0 0) (size 6 6) (drill 3.7) (layers "*.Cu") (net 1 "GND"))
               (pad "1" smd rect (at 2 0) (size 1 1) (layers "F.Cu") (net 1 "GND"))"#,
        );
        assert!(why(&spacer, None).unwrap().contains("3.7 mm hole, one net"));
        let hole = part(
            "lib:Thing",
            "H1",
            "25 15",
            r#"(pad "" np_thru_hole circle (at 0 0) (size 3.2 3.2) (drill 3.2) (layers "*.Cu"))"#,
        );
        assert!(why(&hole, None).unwrap().contains("no net"));
        // A two-net part with a wide hole is a connector's peg, not a mount.
        let pegged = format!(
            r#"{PADS} (pad "" np_thru_hole circle (at 0 0) (size 2.5 2.5) (drill 2.5) (layers "*.Cu"))"#
        );
        assert_eq!(why(&part("lib:Thing", "U1", "25 15", &pegged), None), None);
        // Over the edge, whatever it is called.
        let over = why(&part("lib:Thing", "U9", "25 0.5", PADS), None).unwrap();
        assert!(over.contains("0.50 mm over the board edge"), "{over}");
        // A courtyard margin over the edge is a part set flush with it.
        assert_eq!(why(&part("lib:Thing", "R9", "25 0.8", PADS), None), None);
        // Inside the board: the library says what it is.
        for (id, symbol, expected) in [
            ("lib:Conn_FFC_50", None, Some("a connector")),
            ("lib:Thing", Some("Connector_Generic"), Some("a connector")),
            (
                "Button_Switch_SMD:SW_SPST",
                None,
                Some("a switch or control"),
            ),
            ("LED_SMD:LED_0603_1608Metric", None, Some("an indicator")),
            ("Capacitor_SMD:C_0402_1005Metric", Some("Device"), None),
            ("Package_BGA:BGA-64", Some("Interface"), None),
            ("TestPoint:TestPoint_Pad_D1.0mm", Some("Connector"), None),
            // An IC in a socket is no connector.
            ("Package_DIP:DIP-40_W15.24mm_Socket", Some("CPU"), None),
            ("lib:TP_SMD_0.75mm", Some("Connector"), None),
        ] {
            let found = why(&part(id, "U2", "25 15", PADS), symbol);
            assert_eq!(
                found
                    .as_deref()
                    .map(|why| why.starts_with(expected.unwrap_or("?"))),
                expected.map(|_| true),
                "{id}: {found:?}"
            );
        }
        // A connector's reference counts only together with the edge.
        assert!(
            why(&part("lib:68715014", "J6", "25 28", PADS), None)
                .unwrap()
                .starts_with("a connector 1.00 mm from the board edge")
        );
        assert_eq!(why(&part("lib:68715014", "J6", "25 15", PADS), None), None);
        assert_eq!(why(&part("lib:68715014", "C6", "25 28", PADS), None), None);
        // Artwork without pads is never held.
        assert_eq!(why(&part("lib:Logo", "N1", "25 0", ""), None), None);
    }
}
