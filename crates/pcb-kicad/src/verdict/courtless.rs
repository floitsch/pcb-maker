// Copyright (C) 2026 Florian Loitsch.

//! Parts a layout put inside a footprint that has no courtyard and no
//! rows of pins. The placer gives a footprint without a courtyard the
//! box of its pads as its body where its pads stand in rows of pins or
//! hold a row of four contacts of a part drawn that large (a QFP, a header, a
//! card socket, a shielded connector; `footprint_pads_in_pin_rows`);
//! any other keeps
//! other parts off its copper and holes only (a keyboard's hotswap
//! socket has its key's diode between its pads on purpose), so nothing
//! reserves the room under a battery clip or a shield frame drawn
//! without a courtyard: the verdict says where a part went there.

use crate::Expr;

/// A footprint's pads as one box per side it has copper on (`[front,
/// back]`), with its reference.
struct Part {
    reference: String,
    /// Whether nothing reserves the room between its pads: no courtyard
    /// and no rows of pins.
    open: bool,
    pads: usize,
    sides: [Option<[f64; 4]>; 2],
}

fn union(a: Option<[f64; 4]>, b: [f64; 4]) -> Option<[f64; 4]> {
    Some(match a {
        Some(a) => [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ],
        None => b,
    })
}

fn parts(board: &Expr) -> Vec<Part> {
    board
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
        .filter_map(|footprint| {
            let reference = crate::footprint_reference(footprint)?;
            let pads = crate::footprint_bodies::pad_boxes(footprint).ok()?;
            let mut sides = [None, None];
            for (bounds, layers, ..) in &pads {
                let on = |side: &str| {
                    layers
                        .iter()
                        .any(|layer| layer == side || layer == "*.Cu" || layer == "F&B.Cu")
                };
                if on("F.Cu") {
                    sides[0] = union(sides[0], *bounds);
                }
                if on("B.Cu") {
                    sides[1] = union(sides[1], *bounds);
                }
            }
            Some(Part {
                reference,
                open: crate::footprint_bodies::courtyard_box(footprint)
                    .ok()?
                    .is_none()
                    && !pcb_kicad_place::footprint_pads_in_pin_rows(footprint),
                pads: pads.len(),
                sides,
            })
        })
        .collect()
}

/// A footprint of fewer pads has no room between them that a body covers
/// (a passive's two pads; `pin_lines::MIN_PART_PADS`).
const MIN_HOST_PADS: usize = 4;

/// A part inside the pads of a footprint without a courtyard.
#[derive(Clone, Debug, PartialEq)]
pub struct Inside {
    pub part: String,
    pub host: String,
    /// The box of the host's pads on the board, `[x0, y0, x1, y1]` in mm,
    /// over the sides the host has copper on.
    pub room: [f64; 4],
    /// `front`, `back` or `both`: the host's sides with copper.
    pub side: &'static str,
}

/// The parts whose pads' box has its centre inside the pads' box of a
/// footprint without a courtyard whose pads stand in no rows of pins, on
/// a side both have copper on; sorted by host, then part.
pub(super) fn parts_inside(board: &Expr) -> Vec<Inside> {
    let parts = parts(board);
    let mut inside = Vec::new();
    for host in parts
        .iter()
        .filter(|part| part.open && part.pads >= MIN_HOST_PADS)
    {
        let Some(room) = host.sides.iter().flatten().copied().reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        }) else {
            continue;
        };
        let side = match (host.sides[0].is_some(), host.sides[1].is_some()) {
            (true, false) => "front",
            (false, true) => "back",
            _ => "both",
        };
        for guest in parts.iter().filter(|part| !std::ptr::eq(*part, host)) {
            let within = (0..2).any(|side| {
                let (Some(room), Some(pads)) = (host.sides[side], guest.sides[side]) else {
                    return false;
                };
                let centre = [(pads[0] + pads[2]) / 2.0, (pads[1] + pads[3]) / 2.0];
                centre[0] > room[0]
                    && centre[0] < room[2]
                    && centre[1] > room[1]
                    && centre[1] < room[3]
            });
            if within {
                inside.push(Inside {
                    part: guest.reference.clone(),
                    host: host.reference.clone(),
                    room,
                    side,
                });
            }
        }
    }
    inside.sort_by(|a, b| (&a.host, &a.part).cmp(&(&b.host, &b.part)));
    inside.dedup();
    inside
}

/// How the action starts (`next_lines` ranks it with what a complete
/// board can still have).
pub(crate) const LINE: &str = "parts sit inside footprints without a courtyard: ";

/// The action for `inside` (`parts_inside`), none without any: the parts
/// and their hosts, what the tool knows of such a footprint, and the
/// `keepout` entry per host that keeps parts out of its pads' box (trial
/// 2026-12-09, OpenTendo: three parts inside an RF modulator's can, a
/// footprint of nine pads and no drawing; the line named no edit).
pub(super) fn action(inside: &[Inside]) -> Option<String> {
    if inside.is_empty() {
        return None;
    }
    let shown: Vec<String> = inside
        .iter()
        .take(5)
        .map(|inside| format!("{} inside {}'s pads", inside.part, inside.host))
        .collect();
    let more = if inside.len() > shown.len() {
        format!(", and {} more", inside.len() - shown.len())
    } else {
        String::new()
    };
    let mut hosts: Vec<&Inside> = Vec::new();
    for entry in inside {
        if hosts.iter().all(|host| host.host != entry.host) {
            hosts.push(entry);
        }
    }
    let mm = |value: f64| (value * 10.0).round() / 10.0;
    let entries: Vec<String> = hosts
        .iter()
        .take(3)
        .map(|host| {
            format!(
                "{{\"x\": [{}, {}], \"y\": [{}, {}], \"origin\": \"absolute\", \"side\": \"{}\"}} ({})",
                mm(host.room[0]),
                mm(host.room[2]),
                mm(host.room[1]),
                mm(host.room[3]),
                host.side,
                host.host
            )
        })
        .collect();
    Some(format!(
        "{LINE}{}{more}. The tool knows such a footprint by its pads alone: without a courtyard, and with pads that stand in no rows of pins, it keeps other parts off its copper and holes only, and KiCad's DRC checks no courtyard there either, so the board is complete and nothing reserved the room between its pads. Decide what the part is. A body covers that room (a shield can, a module, a battery holder): keep parts out with a keepout entry in constraints.json over its pads' box, {}, and run again (the box is in board coordinates and holds while the part stays where it is; for a part the placer moves, draw a courtyard in the footprint instead). Parts under it are meant (a key switch's diode): nothing to do",
        shown.join(", "),
        entries.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_inside_a_courtless_footprints_pads_is_named() {
        let socket = |courtyard: &str| {
            format!(
                r#"(footprint "lib:SDCARD" (layer "F.Cu") (at 20 20)
              (property "Reference" "J3") {courtyard}
              (pad "1" smd rect (at -8 -6) (size 1 1) (layers "F.Cu"))
              (pad "2" smd rect (at 8 -6) (size 1 1) (layers "F.Cu"))
              (pad "3" smd rect (at -8 6) (size 1 1) (layers "F.Cu"))
              (pad "4" smd rect (at 8 6) (size 1 1) (layers "F.Cu")))"#
            )
        };
        let others = r#"(footprint "lib:Hole" (layer "F.Cu") (at 21 19)
              (property "Reference" "H1")
              (pad "1" thru_hole circle (at 0 0) (size 6 6) (drill 3) (layers "*.Cu")))
            (footprint "lib:R" (layer "B.Cu") (at 20 22)
              (property "Reference" "R1")
              (pad "1" smd rect (at -1 0) (size 1 1) (layers "B.Cu"))
              (pad "2" smd rect (at 1 0) (size 1 1) (layers "B.Cu")))
            (footprint "lib:R" (layer "F.Cu") (at 40 20)
              (property "Reference" "R2")
              (pad "1" smd rect (at -1 0) (size 1 1) (layers "F.Cu"))
              (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu")))"#;
        let board = |courtyard: &str| {
            crate::parse(&format!("(kicad_pcb {} {others})", socket(courtyard))).unwrap()
        };
        // The hole is inside on the front; R1 is on the back, where the
        // socket has no copper; R2 is elsewhere.
        let inside = parts_inside(&board(""));
        assert_eq!(
            inside,
            [Inside {
                part: "H1".into(),
                host: "J3".into(),
                room: [11.5, 13.5, 28.5, 26.5],
                side: "front",
            }]
        );
        let line = action(&inside).unwrap();
        assert!(
            line.contains(
                r#"{"x": [11.5, 28.5], "y": [13.5, 26.5], "origin": "absolute", "side": "front"} (J3)"#
            ),
            "{line}"
        );
        assert!(
            line.starts_with(
                "parts sit inside footprints without a courtyard: H1 inside J3's pads. "
            ),
            "{line}"
        );
        // With a courtyard the placer keeps the room: nothing to say.
        let courtyard = r#"(fp_rect (start -9 -7) (end 9 7) (layer "F.CrtYd"))"#;
        assert!(parts_inside(&board(courtyard)).is_empty());
        // Nor with a row of four contacts: its pads' box is its body.
        let contacts = r#"(fp_line (start -9 -7) (end 9 -7) (layer "F.SilkS"))
              (pad "5" smd rect (at -1.65 -6) (size 0.6 1) (layers "F.Cu"))
              (pad "6" smd rect (at -0.55 -6) (size 0.6 1) (layers "F.Cu"))
              (pad "7" smd rect (at 0.55 -6) (size 0.6 1) (layers "F.Cu"))
              (pad "8" smd rect (at 1.65 -6) (size 0.6 1) (layers "F.Cu"))"#;
        assert!(parts_inside(&board(contacts)).is_empty());
        assert_eq!(action(&[]), None);
    }
}
