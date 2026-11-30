// Copyright (C) 2026 Florian Loitsch.

//! Parts a layout put inside a footprint that has no courtyard. The
//! placer keeps other parts off such a footprint's copper and holes
//! only (a keyboard's hotswap socket has its key's diode between its
//! pads on purpose), so nothing reserves the body of a socket or a
//! shielded connector drawn without a courtyard: the verdict says where
//! that happened (trial 2026-11-30: a mounting hole inside a microSD
//! socket's pads, without a word).

use crate::Expr;

/// A footprint's pads as one box per side it has copper on (`[front,
/// back]`), with its reference.
struct Part {
    reference: String,
    courtyard: bool,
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
                courtyard: crate::footprint_bodies::courtyard_box(footprint)
                    .ok()?
                    .is_some(),
                pads: pads.len(),
                sides,
            })
        })
        .collect()
}

/// A footprint of fewer pads has no room between them that a body covers
/// (a passive's two pads; `pin_lines::MIN_PART_PADS`).
const MIN_HOST_PADS: usize = 4;

/// `(part, host)`: the parts whose pads' box has its centre inside the
/// pads' box of a footprint without a courtyard, on a side both have
/// copper on; sorted by host, then part.
pub(super) fn parts_inside(board: &Expr) -> Vec<(String, String)> {
    let parts = parts(board);
    let mut inside = Vec::new();
    for host in parts
        .iter()
        .filter(|part| !part.courtyard && part.pads >= MIN_HOST_PADS)
    {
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
                inside.push((guest.reference.clone(), host.reference.clone()));
            }
        }
    }
    inside.sort_by(|a, b| (&a.1, &a.0).cmp(&(&b.1, &b.0)));
    inside.dedup();
    inside
}

/// How the action starts (`next_lines` ranks it with what a complete
/// board can still have).
pub(crate) const LINE: &str = "parts sit inside footprints without a courtyard: ";

/// The action for `inside` (`parts_inside`), none without any.
pub(super) fn action(inside: &[(String, String)]) -> Option<String> {
    if inside.is_empty() {
        return None;
    }
    let shown: Vec<String> = inside
        .iter()
        .take(5)
        .map(|(part, host)| format!("{part} inside {host}'s pads"))
        .collect();
    let more = if inside.len() > shown.len() {
        format!(", and {} more", inside.len() - shown.len())
    } else {
        String::new()
    };
    Some(format!(
        "{LINE}{}{more}. A footprint without a courtyard keeps other parts off its copper and holes only, so nothing reserved the room between its pads. Where a body covers that room (a card socket, a shielded connector), draw a courtyard in the footprint, or keep the parts out with a keepout or an apart entry in constraints.json; where parts under it are meant (a key switch's diode), there is nothing to do",
        shown.join(", ")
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
        assert_eq!(inside, [("H1".to_string(), "J3".to_string())]);
        let line = action(&inside).unwrap();
        assert!(
            line.starts_with(
                "parts sit inside footprints without a courtyard: H1 inside J3's pads. "
            ),
            "{line}"
        );
        // With a courtyard the placer keeps the room: nothing to say.
        let courtyard = r#"(fp_rect (start -9 -7) (end 9 7) (layer "F.CrtYd"))"#;
        assert!(parts_inside(&board(courtyard)).is_empty());
        assert_eq!(action(&[]), None);
    }
}
