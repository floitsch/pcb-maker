// Copyright (C) 2026 Florian Loitsch.

//! The review's test, service and documentation rules.

use super::*;

/// A part to probe at: a test point by reference or footprint.
pub(super) fn test_point(part: &Part) -> bool {
    let name = part.footprint.to_ascii_lowercase();
    matches!(part.prefix(), "TP" | "TEST")
        || name.contains("testpoint")
        || name.contains("test_point")
        || name.contains("testpad")
        || name.contains("tag-connect")
        || name.contains("tag_connect")
}

/// Whether a net can be reached with a probe or a cable: a pad of a
/// connector or a test point, or a through-hole pad of any part.
fn reachable(context: &Context, net: &str) -> bool {
    context.pads_of(net).any(|(part, pad)| {
        !part.unfitted || is_connector(part) || test_point(part)
    } && (is_connector(part) || test_point(part) || (!pad.smd && pad.copper)))
}

/// The pin functions that are a debug or programming port's.
fn debug_pin(function: &str) -> bool {
    function
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| {
            matches!(
                word,
                "SWDIO"
                    | "SWCLK"
                    | "SWDCLK"
                    | "SWDCK"
                    | "SWD"
                    | "UPDI"
                    | "JTMS"
                    | "JTCK"
                    | "TMS"
                    | "TCK"
            )
        })
}

/// An IC whose debug pins (by their pin functions) end at ICs only: no
/// connector, test point or through-hole pad on their nets, nor behind
/// one series part.
pub(super) fn debug_access(context: &Context, out: &mut Vec<Raw>) {
    for part in context.fitted().filter(|part| is_ic(part)) {
        let pins: Vec<&Pad> = part
            .pads
            .iter()
            .filter(|pad| debug_pin(&pad.function))
            .collect();
        if pins.is_empty() {
            continue;
        }
        let reached = |pad: &Pad| {
            let Some(net) = &pad.net else {
                return false;
            };
            if reachable(context, net) {
                return true;
            }
            // Through one series resistor or ferrite.
            context.pads_of(net).any(|(other, _)| {
                other.pads.len() == 2
                    && matches!(other.prefix(), "R" | "L" | "FB")
                    && other
                        .pads
                        .iter()
                        .filter_map(|pad| pad.net.as_ref())
                        .any(|behind| behind != net && reachable(context, behind))
            })
        };
        let lost: Vec<&Pad> = pins.iter().copied().filter(|pad| !reached(pad)).collect();
        // All of them: a part with one of two ports brought out is served.
        if lost.len() < pins.len() || lost.is_empty() {
            continue;
        }
        let names: Vec<String> = lost
            .iter()
            .map(|pad| format!("{} ({})", pad.name, pad.function))
            .collect();
        out.push(
            Raw::new(
                "test.debug-access",
                WorthALook,
                part.reference.clone(),
                format!(
                    "{}'s debug pin{} {} reach{} no connector, test point or through-hole pad",
                    part.reference,
                    if names.len() == 1 { "" } else { "s" },
                    listed(&names, 4),
                    if names.len() == 1 { "es" } else { "" }
                ),
            )
            .parts([part.reference.clone()])
            .nets(lost.iter().filter_map(|pad| pad.net.clone()))
            .at(lost[0].center),
        );
    }
}

/// Above this share of nets without a place to probe the board is a
/// finding.
const UNPROBED_SHARE: f64 = 0.5;

/// A product's nets (of two pads or more) without a test point,
/// connector pad or through-hole pad.
pub(super) fn probe_access(context: &Context, out: &mut Vec<Raw>) {
    let nets: Vec<&String> = context
        .net_pads
        .iter()
        .filter(|(_, pads)| pads.len() >= 2)
        .map(|(net, _)| net)
        .collect();
    if nets.len() < 4 {
        return;
    }
    let lost: Vec<&String> = nets
        .iter()
        .copied()
        .filter(|net| !reachable(context, net))
        .collect();
    let test_points = context.parts.iter().filter(|part| test_point(part)).count();
    if (lost.len() as f64) <= UNPROBED_SHARE * nets.len() as f64 {
        return;
    }
    let supplies: Vec<String> = lost
        .iter()
        .filter(|net| ground(net) || context.rails.contains(**net))
        .map(|net| net.to_string())
        .collect();
    out.push(
        Raw::new(
            "test.probe-access",
            if test_points == 0 { WorthALook } else { Note },
            "board",
            format!(
                "{} of {} nets have no test point, connector pad or through-hole pad ({} test point{} on the board){}",
                lost.len(),
                nets.len(),
                test_points,
                if test_points == 1 { "" } else { "s" },
                if supplies.is_empty() {
                    String::new()
                } else {
                    format!("; among them the supplies {}", listed(&supplies, 5))
                }
            ),
        )
        .nets(supplies),
    );
}

/// Whether a text names a revision, a version or a date: `rev B`,
/// `REV:2`, `v1.2`, `2024`, or a title-block variable that holds one.
pub(super) fn names_revision(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    if ["${REVISION}", "${ISSUE_DATE}", "${CURRENT_DATE}"]
        .iter()
        .any(|variable| upper.contains(variable))
    {
        return true;
    }
    let bytes = upper.as_bytes();
    let word_start = |index: usize| index == 0 || !bytes[index - 1].is_ascii_alphanumeric();
    for index in 0..bytes.len() {
        if !word_start(index) || !upper.is_char_boundary(index) {
            continue;
        }
        let rest = &upper[index..];
        let rest_bytes = &bytes[index..];
        // REV / REVISION / VER / VERSION followed by something.
        for word in ["REVISION", "REV", "VERSION", "VER"] {
            if let Some(after) = rest.strip_prefix(word) {
                // `REV B`, `REV.2`, `REV2`, and `REVB` alone: not a longer
                // word that starts the same (`REVERSE`, `VERY`).
                let value = after.trim_start_matches([' ', '.', ':', '_', '-', '#']);
                let run = value
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .count();
                let separated = value.len() < after.len() && run > 0;
                let digit = value.starts_with(|c: char| c.is_ascii_digit());
                if separated || digit || (word == "REV" && run == 1) {
                    return true;
                }
            }
        }
        // R3.5 (a revision as hardware people write it).
        if rest_bytes[0] == b'R'
            && rest_bytes.get(1).is_some_and(u8::is_ascii_digit)
            && rest_bytes.get(2) == Some(&b'.')
            && rest_bytes.get(3).is_some_and(u8::is_ascii_digit)
        {
            return true;
        }
        // V1, V0.3.
        if rest_bytes[0] == b'V' && rest_bytes.get(1).is_some_and(u8::is_ascii_digit) {
            return true;
        }
        // A year: 20xx.
        if rest_bytes.len() >= 4
            && rest_bytes.starts_with(b"20")
            && rest_bytes[2..4].iter().all(u8::is_ascii_digit)
            && !rest_bytes.get(4).is_some_and(u8::is_ascii_alphanumeric)
        {
            return true;
        }
    }
    false
}

/// The board's own texts on silkscreen and copper, and its footprints'
/// free texts there.
fn marked_texts(pcb: &Expr) -> Vec<&str> {
    let visible = |item: &Expr| {
        let layer = form_atom(item, "layer", 1).unwrap_or("");
        layer.ends_with(".SilkS") || layer.ends_with(".Silkscreen") || layer.ends_with(".Cu")
    };
    let mut texts = Vec::new();
    for item in pcb.children() {
        match item.head() {
            Some("gr_text") if visible(item) => {
                texts.extend(item.children().get(1).and_then(Expr::atom));
            }
            Some("footprint") => {
                for child in item.children() {
                    if child.head() == Some("fp_text")
                        && child.children().get(1).and_then(Expr::atom) == Some("user")
                        && visible(child)
                    {
                        texts.extend(child.children().get(2).and_then(Expr::atom));
                    }
                }
            }
            _ => {}
        }
    }
    texts
}

/// No text on silkscreen or copper names a revision, version or date.
pub(super) fn no_revision(context: &Context, out: &mut Vec<Raw>) {
    if context.fitted().count() < 3 {
        return;
    }
    let texts = marked_texts(context.pcb);
    if texts.iter().any(|text| names_revision(text)) {
        return;
    }
    let revision = context
        .pcb
        .child("title_block")
        .and_then(|block| form_atom(block, "rev", 1))
        .filter(|revision| !revision.is_empty());
    out.push(Raw::new(
        "doc.no-revision",
        Note,
        "board",
        format!(
            "none of the board's {} text{} on silkscreen or copper names a revision, version or date{}",
            texts.len(),
            if texts.len() == 1 { "" } else { "s" },
            revision.map_or(String::new(), |revision| format!(
                " (the title block has revision {revision:?})"
            ))
        ),
    ));
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use KiCadReviewProfile::{Commercial, Personal};

    fn mcu() -> String {
        footprint(
            "Package_DFN_QFN:QFN-32",
            "U1",
            "nRF52",
            110.0,
            110.0,
            &[
                (
                    "1",
                    "smd",
                    -1.5,
                    0.0,
                    0.3,
                    0.8,
                    "SWDIO",
                    "(pinfunction \"SWDIO\")",
                ),
                (
                    "2",
                    "smd",
                    -0.5,
                    0.0,
                    0.3,
                    0.8,
                    "SWCLK",
                    "(pinfunction \"SWDCLK\")",
                ),
                ("3", "smd", 0.5, 0.0, 0.3, 0.8, "GND", ""),
                ("4", "smd", 1.5, 0.0, 0.3, 0.8, "+3V3", ""),
            ],
        )
    }

    fn header(nets: [&str; 2]) -> String {
        footprint(
            "Connector_PinHeader_2.54mm:PinHeader_1x02",
            "J1",
            "SWD",
            125.0,
            110.0,
            &[
                ("1", "thru_hole", 0.0, 0.0, 1.7, 1.7, nets[0], ""),
                ("2", "thru_hole", 2.54, 0.0, 1.7, 1.7, nets[1], ""),
            ],
        )
    }

    #[test]
    fn debug_pins_that_reach_nothing_are_found() {
        let lost = review(&board(&(mcu() + &header(["GND", "+3V3"]))), Personal);
        assert_eq!(objects(&lost, "test.debug-access"), ["U1"]);
        let reached = review(&board(&(mcu() + &header(["SWDIO", "SWCLK"]))), Personal);
        assert!(objects(&reached, "test.debug-access").is_empty());
        assert!(
            debug_pin("PA13/SWDIO")
                && debug_pin("UPDI")
                && !debug_pin("PA13")
                && !debug_pin("STMS")
        );
    }

    #[test]
    fn a_product_without_probe_access_is_found() {
        let mut items = mcu();
        items += &footprint(
            "Package_SO:SOIC-8",
            "U2",
            "FLASH",
            120.0,
            120.0,
            &[
                ("1", "smd", -1.5, 0.0, 0.6, 1.5, "SWDIO", ""),
                ("2", "smd", -0.5, 0.0, 0.6, 1.5, "SWCLK", ""),
                ("3", "smd", 0.5, 0.0, 0.6, 1.5, "GND", ""),
                ("4", "smd", 1.5, 0.0, 0.6, 1.5, "+3V3", ""),
            ],
        );
        let text = board(&items);
        assert!(objects(&review(&text, Personal), "test.probe-access").is_empty());
        let product = review(&text, Commercial);
        assert_eq!(objects(&product, "test.probe-access"), ["board"]);
        assert!(
            product
                .findings
                .iter()
                .any(|finding| finding.what.contains("4 of 4 nets"))
        );
        let with_header = board(&(items + &header(["GND", "+3V3"])));
        assert!(objects(&review(&with_header, Commercial), "test.probe-access").is_empty());
    }

    #[test]
    fn a_board_without_a_revision_text_is_noted() {
        let parts =
            mcu() + &header(["SWDIO", "SWCLK"]) + &header(["GND", "+3V3"]).replace("J1", "J2");
        let bare =
            board(&(parts.clone() + "  (gr_text \"hello\" (at 110 120) (layer \"F.SilkS\"))\n"));
        assert_eq!(
            objects(&review(&bare, Personal), "doc.no-revision"),
            ["board"]
        );
        let marked =
            board(&(parts + "  (gr_text \"widget rev B\" (at 110 120) (layer \"F.SilkS\"))\n"));
        assert!(objects(&review(&marked, Personal), "doc.no-revision").is_empty());
        for text in [
            "Rev. 2",
            "REV:A",
            "v1.2",
            "board V3",
            "(c) 2024",
            "${REVISION}",
            "ver 1",
            "HW R3.5",
        ] {
            assert!(names_revision(text), "{text}");
        }
        for text in [
            "5V",
            "VBUS",
            "3V3",
            "REVERSE",
            "GND",
            "20000",
            "OVER 9",
            "R35",
            "R3",
            "10 kΩ ±1 %",
            "µVERY",
        ] {
            assert!(!names_revision(text), "{text}");
        }
    }
}
