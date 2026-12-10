// Copyright (C) 2026 Florian Loitsch.

//! Automatic nets whose generated name changed between the KiCad that
//! saved the board and the one that reads the schematic now.
//!
//! KiCad names a net without a label after one of its pins. KiCad 6 and 7
//! wrote `Net-(C3-Pad1)`; KiCad 8 and later write `Net-(U3-BST)` (the
//! pin's name, and another choice of pin). A board saved by the older
//! version carries the old names, and KiCad's parity check, which compares
//! names, reports every pad of such a net as "Pad net (Net-(C3-Pad1))
//! doesn't match net given by schematic (Net-(U3-BST))" although the board
//! joins exactly the pads the schematic joins (trial of 2026-12-10:
//! OtterPill 7 nets and 19 pads, nrfmicro 5 and 12, UPduino 23 and 61; the
//! designer's own finished OtterPill board was `incomplete` for them).
//!
//! A net is the pads it joins. A generated name says nothing else, so a
//! board net and a schematic net that both carry a generated name and join
//! the same pads are the same net. A name somebody wrote (`VBUS`, `/SDA`)
//! does say something: rules, classes and the reader go by it, so a
//! difference there stays a finding even with the same pads, as does every
//! pad that sits in another net.

use super::*;

/// A board net and the schematic net of the same pads, both with names
/// KiCad generated.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KiCadRenamedNet {
    pub pcb_net: String,
    pub schematic_net: String,
    /// The pad numbers the net joins (as KiCad's parity counts them: a
    /// number once per footprint).
    pub pads: usize,
}

/// A name KiCad generated for a net without a label: `Net-(...)`, or
/// `unconnected-(...)` for a pin alone, whatever sheet path precedes it.
fn generated(name: &str) -> bool {
    // (a pin's name inside the brackets may hold a slash: `Net-(J1-D+/D-)`)
    name.ends_with(')')
        && ["Net-(", "unconnected-("].iter().any(|prefix| {
            name.match_indices(prefix)
                .any(|(at, _)| at == 0 || name[..at].ends_with('/'))
        })
}

/// A board's nets with their pads, each pad as (reference, pad number).
type NetPads = BTreeMap<String, BTreeSet<(String, String)>>;

/// The pads of each net on `board`, as (reference, pad number), and the
/// references more than one footprint carries (their pads cannot be told
/// apart by KiCad's description of them).
fn board_nets(board: &crate::Expr) -> (NetPads, BTreeSet<String>) {
    let mut nets = NetPads::new();
    let mut seen = BTreeSet::new();
    let mut repeated = BTreeSet::new();
    for footprint in board
        .children()
        .iter()
        .filter(|item| matches!(item.head(), Some("footprint" | "module")))
    {
        let Some(reference) = crate::footprint_reference(footprint) else {
            continue;
        };
        if !seen.insert(reference.clone()) {
            repeated.insert(reference.clone());
        }
        for pad in footprint
            .children()
            .iter()
            .filter(|item| item.head() == Some("pad"))
        {
            let Some(number) = pad.children().get(1).and_then(crate::Expr::atom) else {
                continue;
            };
            // `(net 5 "name")` until KiCad 9, `(net "name")` since.
            let Some(net) = pad
                .child("net")
                .and_then(|net| net.children().last())
                .and_then(crate::Expr::atom)
                .filter(|name| !name.is_empty())
            else {
                continue;
            };
            nets.entry(net.to_string())
                .or_default()
                .insert((reference.clone(), number.to_string()));
        }
    }
    (nets, repeated)
}

/// Takes the renamed automatic nets out of the tally's net mismatches
/// (`schematic_net_mismatches`, which decide the verdict) and lists them
/// apart (`renamed_nets`). A board net X is the schematic's net Y renamed
/// when
///
/// - both names are generated,
/// - KiCad reports every pad the board has on X, each with Y, and no pad
///   of another board net (or without a net) with Y,
/// - the board has no net named Y besides.
///
/// Then X's pads on the board are Y's pads in the schematic, pad for pad
/// (a pin of Y without a pad on the board is its own finding, a missing
/// pad or footprint, and stays). Everything else stays a mismatch: a pad
/// in another net, two board nets the schematic joins, one it splits, and
/// any difference where a name is a written one.
pub(in crate::verdict) fn set_aside(tally: &mut DrcTally, board: &crate::Expr) {
    if tally.schematic_net_mismatches.is_empty() {
        return;
    }
    let (nets, repeated) = board_nets(board);
    // Per board net: the schematic nets KiCad gives its reported pads.
    let mut targets: BTreeMap<Option<&str>, BTreeSet<&str>> = BTreeMap::new();
    let mut reported: BTreeMap<&str, BTreeSet<(String, String)>> = BTreeMap::new();
    for item in &tally.schematic_net_mismatches {
        targets
            .entry(item.pcb_net.as_deref())
            .or_default()
            .insert(&item.schematic_net);
        if let Some(net) = item.pcb_net.as_deref() {
            reported
                .entry(net)
                .or_default()
                .insert((item.reference.clone(), item.pin.clone()));
        }
    }
    let mut renamed = BTreeMap::new();
    for (net, schematic_nets) in &targets {
        let (Some(net), Some(schematic)) = (*net, schematic_nets.first().copied()) else {
            continue;
        };
        let pads = &reported[net];
        if schematic_nets.len() == 1
            && generated(net)
            && generated(schematic)
            && !nets.contains_key(schematic)
            && targets
                .iter()
                .filter(|(_, schematic_nets)| schematic_nets.contains(schematic))
                .count()
                == 1
            && nets.get(net) == Some(pads)
            && !pads
                .iter()
                .any(|(reference, _)| repeated.contains(reference))
        {
            renamed.insert(net.to_string(), (schematic.to_string(), pads.len()));
        }
    }
    if renamed.is_empty() {
        return;
    }
    tally.schematic_net_mismatches.retain(|item| {
        !item
            .pcb_net
            .as_ref()
            .is_some_and(|net| renamed.contains_key(net))
    });
    tally.renamed_nets = renamed
        .into_iter()
        .map(|(pcb_net, (schematic_net, pads))| KiCadRenamedNet {
            pcb_net,
            schematic_net,
            pads,
        })
        .collect();
}

/// The verdict's line for them: what they are and that nothing is to do.
pub(super) fn action(renamed: &[KiCadRenamedNet]) -> Option<String> {
    let first = renamed.first()?;
    let labels: Vec<String> = renamed
        .iter()
        .map(|net| format!("{} is the schematic's {}", net.pcb_net, net.schematic_net))
        .collect();
    Some(format!(
        "nothing to do: {} of the board's automatic nets {} a name an older KiCad generated ({}): each joins the same pads as the schematic's net ({} pad numbers in all, {} at {}), so KiCad's net_conflict findings for them are not differences and do not count; KiCad's Update PCB from Schematic renames them. renamed_automatic_nets lists every one",
        renamed.len(),
        if renamed.len() == 1 {
            "carries"
        } else {
            "carry"
        },
        brief(&labels, 3),
        renamed.iter().map(|net| net.pads).sum::<usize>(),
        first.pads,
        first.pcb_net,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tally_drc;
    use serde_json::json;

    fn conflict(pad: &str, reference: &str, pcb: Option<&str>, schematic: &str) -> Value {
        let description = match pcb {
            Some(pcb) => {
                format!("Pad net ({pcb}) doesn't match net given by schematic ({schematic}).")
            }
            None => format!("Pad missing net given by schematic ({schematic})."),
        };
        json!({
            "type": "net_conflict", "severity": "warning", "description": description,
            "items": [{"description": format!(
                "Pad {pad} [{}] of {reference} on F.Cu", pcb.unwrap_or("<no net>")
            )}],
        })
    }

    fn board(pads: &[(&str, &str, &str)]) -> crate::Expr {
        let mut footprints: BTreeMap<&str, String> = BTreeMap::new();
        for (reference, pad, net) in pads {
            let net = if net.is_empty() {
                String::new()
            } else {
                format!(" (net 1 \"{net}\")")
            };
            footprints.entry(reference).or_default().push_str(&format!(
                "(pad \"{pad}\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\"){net})"
            ));
        }
        let text: String = footprints
            .iter()
            .map(|(reference, pads)| {
                format!("(footprint \"R\" (property \"Reference\" \"{reference}\") {pads})")
            })
            .collect();
        crate::parse(&format!("(kicad_pcb {text})")).unwrap()
    }

    fn tally(findings: Vec<Value>, board: &crate::Expr) -> DrcTally {
        let mut tally = tally_drc(&json!({"schematic_parity": findings}));
        set_aside(&mut tally, board);
        tally
    }

    /// OtterPill's `Net-(C3-Pad1)`: both of its pads reported with the
    /// schematic's `Net-(U3-BST)`.
    #[test]
    fn a_generated_name_over_the_same_pads_is_the_same_net() {
        let board = board(&[
            ("C3", "1", "Net-(C3-Pad1)"),
            ("U3", "1", "Net-(C3-Pad1)"),
            ("U3", "2", "GND"),
        ]);
        let tally = tally(
            vec![
                conflict("1", "C3", Some("Net-(C3-Pad1)"), "Net-(U3-BST)"),
                conflict("1", "U3", Some("Net-(C3-Pad1)"), "Net-(U3-BST)"),
            ],
            &board,
        );
        assert!(tally.schematic_net_mismatches.is_empty());
        assert_eq!(
            tally.renamed_nets,
            vec![KiCadRenamedNet {
                pcb_net: "Net-(C3-Pad1)".into(),
                schematic_net: "Net-(U3-BST)".into(),
                pads: 2,
            }]
        );
        assert!(problems(&tally).is_empty());
        assert!(
            action(&tally.renamed_nets)
                .unwrap()
                .starts_with("nothing to do: 1 of")
        );
    }

    #[test]
    fn real_differences_stay() {
        // A pad of the board's net that the schematic leaves where it is
        // (the schematic splits the net): not every pad is reported.
        let split = board(&[
            ("C3", "1", "Net-(C3-Pad1)"),
            ("U3", "1", "Net-(C3-Pad1)"),
            ("R1", "1", "Net-(C3-Pad1)"),
        ]);
        let findings = vec![
            conflict("1", "C3", Some("Net-(C3-Pad1)"), "Net-(U3-BST)"),
            conflict("1", "U3", Some("Net-(C3-Pad1)"), "Net-(U3-BST)"),
        ];
        let kept = tally(findings.clone(), &split);
        assert_eq!(kept.schematic_net_mismatches.len(), 2);
        assert!(kept.renamed_nets.is_empty());

        // Two board nets the schematic joins.
        let joined = board(&[
            ("C3", "1", "Net-(C3-Pad1)"),
            ("U3", "1", "Net-(C3-Pad1)"),
            ("R1", "1", "Net-(R1-Pad1)"),
        ]);
        let mut more = findings.clone();
        more.push(conflict("1", "R1", Some("Net-(R1-Pad1)"), "Net-(U3-BST)"));
        let kept = tally(more, &joined);
        assert_eq!(kept.schematic_net_mismatches.len(), 3);

        // A pad without a net that the schematic puts on the net.
        let unassigned = board(&[
            ("C3", "1", "Net-(C3-Pad1)"),
            ("U3", "1", "Net-(C3-Pad1)"),
            ("R1", "1", ""),
        ]);
        let mut more = findings.clone();
        more.push(conflict("1", "R1", None, "Net-(U3-BST)"));
        assert_eq!(tally(more, &unassigned).schematic_net_mismatches.len(), 3);

        // The board already has a net of the schematic's name.
        let both = board(&[
            ("C3", "1", "Net-(C3-Pad1)"),
            ("U3", "1", "Net-(C3-Pad1)"),
            ("R1", "1", "Net-(U3-BST)"),
        ]);
        assert_eq!(tally(findings, &both).schematic_net_mismatches.len(), 2);

        // A written name renamed by hand, the same pads: the name carries
        // meaning, so it stays a finding; and a pad moved to another net.
        let named = board(&[
            ("J1", "1", "VBUS"),
            ("C1", "1", "VBUS"),
            ("R2", "1", "Net-(R2-Pad1)"),
        ]);
        let kept = tally(
            vec![
                conflict("1", "J1", Some("VBUS"), "+5V"),
                conflict("1", "C1", Some("VBUS"), "+5V"),
                conflict("1", "R2", Some("Net-(R2-Pad1)"), "/SDA"),
            ],
            &named,
        );
        assert_eq!(kept.schematic_net_mismatches.len(), 3);
        assert!(kept.renamed_nets.is_empty());
        assert_eq!(
            problems(&kept),
            vec!["3 PCB pad numbers have different nets from the schematic"]
        );
    }

    /// One renamed net beside a real difference: the rename goes, the
    /// difference is counted alone.
    #[test]
    fn renames_and_differences_are_told_apart() {
        let board = board(&[
            ("D1", "1", "Net-(D1-Pad1)"),
            ("R3", "1", "Net-(D1-Pad1)"),
            ("R9", "2", "/SCL"),
        ]);
        let tally = tally(
            vec![
                conflict("1", "D1", Some("Net-(D1-Pad1)"), "Net-(D1-K)"),
                conflict("1", "R3", Some("Net-(D1-Pad1)"), "Net-(D1-K)"),
                conflict("2", "R9", Some("/SCL"), "/SDA"),
            ],
            &board,
        );
        assert_eq!(tally.renamed_nets.len(), 1);
        assert_eq!(
            problems(&tally),
            vec!["1 PCB pad number has a different net from the schematic"]
        );
    }
}
