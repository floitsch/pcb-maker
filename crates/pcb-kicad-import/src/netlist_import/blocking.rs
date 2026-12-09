// Copyright (C) 2026 Florian Loitsch.

//! What the import already knows will keep a layout from ending
//! `complete`, or a later `--reuse-routes` from continuing the board:
//! said here, on stderr and in the report, not after the layout (trial
//! 2026-11-30: a USB-C symbol with shield pins S1 to S4 on a footprint
//! whose four shield pads are all S1 was said after a 427 s layout).
//! The source project's own findings count: they block all the same.

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct KiCadImportBlocking {
    /// Symbol pins on a named net that the footprint has no pad for, by
    /// part: the board lacks those connections, so no layout of it is
    /// `complete` (`J1: symbol pins S2, S3, S4 (GND) have no pad in <footprint>
    /// (its pads: A1, ..., S1)`). With entries here the import exits 1.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub completion: Vec<String>,
    /// KiCad's schematic parity findings that keep `--reuse-routes` from
    /// continuing a board laid out from this project (a layout can still
    /// be `complete`), without the ones `completion` and `missing` say.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reuse: Vec<String>,
    /// What to change.
    pub fix: String,
    /// The fix for `completion` as stderr says it.
    #[serde(skip)]
    completion_fix: String,
    /// With a board beside the schematic: whether that project has every
    /// one of these findings itself (the designer's defect, not the
    /// import's or the chosen footprints').
    #[serde(skip_serializing_if = "Option::is_none")]
    pub all_in_source_project: Option<bool>,
}

const COMPLETION_FIX: &str = "in the schematic (or its symbol library), give those pins numbers of pads the footprint has (pins that share one pad: one pin with that pad's number), or assign a footprint that has a pad for each pin; then import again";
const REUSE_FIX: &str = "correct the schematic or the footprint KiCad names until `schematic_parity.findings` is 0, then import again";

/// A footprint's distinct pad numbers in their order on the footprint.
fn pad_numbers(footprint: &Expr) -> Vec<&str> {
    let mut numbers = Vec::new();
    for number in footprint
        .children()
        .iter()
        .filter(|item| item.head() == Some("pad"))
        .filter_map(|pad| pad.children().get(1).and_then(Expr::atom))
        .filter(|number| !number.is_empty())
    {
        if !numbers.contains(&number) {
            numbers.push(number);
        }
    }
    numbers
}

fn shown(items: &[&str], limit: usize) -> String {
    if items.len() > limit {
        format!(
            "{}, ... ({} in all)",
            items[..limit].join(", "),
            items.len()
        )
    } else {
        items.join(", ")
    }
}

/// The completion lines: the named-net pins without a pad, by part.
fn completion_lines(board: &Expr, unmatched: &[KiCadUnmatchedPin]) -> Vec<String> {
    let mut parts: Vec<(&str, &str, Vec<&KiCadUnmatchedPin>)> = Vec::new();
    for pin in unmatched
        .iter()
        .filter(|pin| pin.connection == KiCadUnmatchedPinConnection::NamedNet)
    {
        match parts
            .iter_mut()
            .find(|(reference, _, _)| *reference == pin.reference)
        {
            Some((_, _, pins)) => pins.push(pin),
            None => parts.push((&pin.reference, &pin.footprint, vec![pin])),
        }
    }
    parts
        .into_iter()
        .map(|(reference, footprint, pins)| {
            let mut nets: Vec<&str> = pins.iter().map(|pin| pin.net.as_str()).collect();
            nets.dedup();
            let one_net = nets.len() == 1;
            let names: Vec<String> = pins
                .iter()
                .map(|pin| {
                    if one_net {
                        pin.pin.clone()
                    } else {
                        format!("{} ({})", pin.pin, pin.net)
                    }
                })
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let pads = board
                .children()
                .iter()
                .filter(|item| item.head() == Some("footprint"))
                .find(|item| footprint_reference(item).as_deref() == Some(reference))
                .map(pad_numbers)
                .unwrap_or_default();
            format!(
                "{reference}: symbol pin{} {}{} {} no pad in {footprint} (its pads: {})",
                if pins.len() == 1 { "" } else { "s" },
                shown(&names, 12),
                if one_net {
                    format!(" ({})", nets[0])
                } else {
                    String::new()
                },
                if pins.len() == 1 { "has" } else { "have" },
                shown(&pads, 40),
            )
        })
        .collect()
}

/// What blocks, from the pins the import could not bind and KiCad's
/// parity check on the imported project; `None` when nothing does.
pub(super) fn find(
    board: &Expr,
    unmatched: &[KiCadUnmatchedPin],
    parity: Option<&parity::KiCadImportParity>,
    board_hint: &str,
) -> Option<KiCadImportBlocking> {
    let completion = completion_lines(board, unmatched);
    let lost: BTreeSet<&str> = unmatched
        .iter()
        .filter(|pin| pin.connection == KiCadUnmatchedPinConnection::NamedNet)
        .map(|pin| pin.reference.as_str())
        .collect();
    let reuse: Vec<&(String, String, String)> = parity
        .iter()
        .flat_map(|parity| &parity.blocks_reuse)
        // A part left out is in `missing`; a part's lost pins are above.
        .filter(|(kind, subject, _)| {
            kind != "missing_footprint"
                && !(kind == "net_conflict" && lost.contains(subject.as_str()))
        })
        .collect();
    if completion.is_empty() && reuse.is_empty() {
        return None;
    }
    let mut fixes = Vec::new();
    let completion_fix = format!("{COMPLETION_FIX}{board_hint}");
    if !completion.is_empty() {
        fixes.push(format!(
            "for the pins without a pad: {completion_fix} (`unmatched_pin_details` has each pin's evidence)"
        ));
    }
    if !reuse.is_empty() {
        fixes.push(format!("for the parity findings: {REUSE_FIX}"));
    }
    let all_in_source_project =
        parity
            .filter(|parity| parity.compared_with.is_some())
            .map(|parity| {
                let introduced: BTreeSet<&str> =
                    parity.introduced.iter().map(String::as_str).collect();
                !parity.blocks_reuse.iter().any(|(kind, _, line)| {
                    kind != "missing_footprint" && introduced.contains(line.as_str())
                })
            });
    Some(KiCadImportBlocking {
        completion,
        reuse: reuse.into_iter().map(|(_, _, line)| line.clone()).collect(),
        fix: fixes.join("; "),
        completion_fix,
        all_in_source_project,
    })
}

impl KiCadImportBlocking {
    /// The stderr lines: what blocks, the parts and pins named, the fix.
    pub(super) fn lines(&self) -> Vec<String> {
        let source = match self.all_in_source_project {
            Some(true) => " The source project's own board has the same findings.",
            _ => "",
        };
        let mut lines = Vec::new();
        if !self.completion.is_empty() {
            lines.push(format!(
                "import: no layout of this project can be complete (blocking.completion; the import exits 1): {}. Fix: {}.{source}",
                self.completion.join("; "),
                self.completion_fix
            ));
        }
        if !self.reuse.is_empty() {
            let first: Vec<&str> = self.reuse.iter().take(5).map(String::as_str).collect();
            lines.push(format!(
                "import: {} schematic parity finding{} will keep --reuse-routes from continuing a board laid out from this project (blocking.reuse; a layout can still be complete): {}{}. Fix: {REUSE_FIX}.{source}",
                self.reuse.len(),
                if self.reuse.len() == 1 { "" } else { "s" },
                first.join("; "),
                if self.reuse.len() > first.len() { "; ..." } else { "" },
            ));
        }
        lines
    }

    pub(super) fn say(&self) {
        for line in self.lines() {
            eprintln!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(
        reference: &str,
        pin: &str,
        net: &str,
        connection: KiCadUnmatchedPinConnection,
    ) -> KiCadUnmatchedPin {
        KiCadUnmatchedPin {
            reference: reference.into(),
            footprint: "lib:USB_C".into(),
            pin: pin.into(),
            net: net.into(),
            pin_function: None,
            pin_type: None,
            connection,
            donor_pin_numbering: None,
            next_action: "",
        }
    }

    fn board() -> Expr {
        parse(
            r#"(kicad_pcb (footprint "lib:USB_C" (property "Reference" "J1")
              (pad "A1" smd rect) (pad "S1" thru_hole oval) (pad "S1" thru_hole oval)))"#,
        )
        .unwrap()
    }

    #[test]
    fn named_net_pins_without_a_pad_block_completion_and_are_named() {
        use KiCadUnmatchedPinConnection::*;
        let unmatched = [
            pin("J1", "S2", "GND", NamedNet),
            pin("J1", "S3", "GND", NamedNet),
            pin("J1", "B5", "unconnected-(J1-B5)", Unwired),
        ];
        let parity = parity::KiCadImportParity {
            checked: true,
            findings: 4,
            compared_with: Some("source.kicad_pcb".into()),
            blocks_reuse: vec![
                (
                    "net_conflict".into(),
                    "J1".into(),
                    "J1: net_conflict (S2)".into(),
                ),
                (
                    "net_conflict".into(),
                    "J1".into(),
                    "J1: net_conflict (S3)".into(),
                ),
                (
                    "missing_footprint".into(),
                    "R9".into(),
                    "R9: missing_footprint (x)".into(),
                ),
                (
                    "footprint_symbol_mismatch".into(),
                    "U1".into(),
                    "U1: footprint_symbol_mismatch (a)".into(),
                ),
            ],
            ..Default::default()
        };
        let blocking = find(&board(), &unmatched, Some(&parity), ". Or X").unwrap();
        assert_eq!(
            blocking.completion,
            ["J1: symbol pins S2, S3 (GND) have no pad in lib:USB_C (its pads: A1, S1)"]
        );
        // The lost pins' own findings and the missing part are not said twice.
        assert_eq!(blocking.reuse, ["U1: footprint_symbol_mismatch (a)"]);
        assert_eq!(blocking.all_in_source_project, Some(true));
        let lines = blocking.lines();
        assert!(lines[0].starts_with("import: no layout of this project can be complete"));
        assert!(lines[0].contains("J1: symbol pins S2, S3 (GND)"));
        assert!(lines[0].contains("then import again. Or X."));
        assert!(blocking.fix.contains("then import again. Or X ("));
        assert!(lines[0].ends_with("The source project's own board has the same findings."));
        assert!(
            lines[1].starts_with("import: 1 schematic parity finding will keep --reuse-routes")
        );
    }

    #[test]
    fn pins_on_no_net_block_nothing_by_themselves() {
        use KiCadUnmatchedPinConnection::*;
        let unmatched = [pin("J1", "B5", "unconnected-(J1-B5)", NoConnect)];
        assert_eq!(find(&board(), &unmatched, None, ""), None);
        let parity = parity::KiCadImportParity {
            checked: true,
            findings: 1,
            blocks_reuse: vec![(
                "net_conflict".into(),
                "J1".into(),
                "J1: net_conflict (B5)".into(),
            )],
            introduced: vec!["J1: net_conflict (B5)".into()],
            compared_with: Some("source.kicad_pcb".into()),
            ..Default::default()
        };
        // KiCad's finding for it still blocks reuse.
        let blocking = find(&board(), &unmatched, Some(&parity), "").unwrap();
        assert!(blocking.completion.is_empty());
        assert_eq!(blocking.reuse.len(), 1);
        assert_eq!(blocking.all_in_source_project, Some(false));
    }
}
