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

/// How far the part's box (courtyard, else pads) is from the outline:
/// negative where it reaches outside.
fn edge_distance(part: &Expr, outline: &[[f64; 2]]) -> Option<f64> {
    let [x0, y0, x1, y1] = footprint_bodies::part_box(part).ok()??;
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
    let reference = footprint_reference(part).unwrap_or_default();
    let prefix = reference.trim_end_matches(|c: char| c.is_ascii_digit());
    let connector_reference = matches!(prefix, "J" | "P" | "CN" | "CON" | "X" | "USB");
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
