// Copyright (C) 2026 Florian Loitsch.

//! The project's own board as the supplier of footprints the libraries
//! cannot give, without `--footprints-from`.
//!
//! A schematic's board (`<schematic>.kicad_pcb` beside it) holds the
//! footprints the designer drew the symbols for. Libraries change after a
//! board is made (KiCad 10 names a USB connector's shield pad `SH` where
//! the symbol says `S1`) and personal libraries do not travel with the
//! project, so an import from the libraries alone left parts out or pins
//! without a pad, and stopped: 4 of the 7 unseen projects of the trial of
//! 2026-12-09, each cured by `--footprints-from <that board>`.
//!
//! The rule: a part takes the project board's footprint where the
//! libraries have none for it, or where the library's has no pad for a
//! symbol pin on a named net, and the board's does better. Every other
//! part uses the libraries, as without a board: the schematic decides and
//! the board supplies, and a project that imported cleanly imports the
//! same. `--footprints-from` remains the way to take every part's
//! footprint from a board.
//!
//! By the same reasoning the board gives the copper layer count where the
//! command line gives none (`own`): a four-layer design imported on two
//! layers fails for no reason its user can see. Its outline is not taken
//! without asking (it would bind a user who wants a board of their own,
//! and a dense board need not fit it with this placement): the import
//! names the option that takes it (`KiCadOutlineCandidate`).

use super::*;
use crate::board_footprints::BoardFootprints;

/// The parts that took the project board's footprint, for the report.
#[derive(Clone, Debug, Serialize)]
pub struct KiCadProjectBoardFootprints {
    /// The project's own board.
    pub board: PathBuf,
    /// One line per part: `J8: <footprint> (<why the library's was not used>)`.
    pub parts: Vec<String>,
}

/// Without `--mechanical-from` and `--outline-from`: the project's own
/// board has an outline, which `--outline-from <board>` keeps.
#[derive(Clone, Debug, Serialize)]
pub struct KiCadOutlineCandidate {
    pub board: PathBuf,
    /// The outline's extent.
    pub width_mm: f64,
    pub height_mm: f64,
}

impl KiCadOutlineCandidate {
    pub(super) fn say(&self) {
        eprintln!(
            "import: the project's board {} has an outline of {} x {} mm: add --outline-from {} to keep it (outline_from_candidate); without it the board is sized from the parts",
            self.board.display(),
            self.width_mm,
            self.height_mm,
            self.board.display()
        );
    }
}

pub(super) struct ProjectBoard<'a> {
    pub input: &'a Path,
    /// The board this import writes (never a supplier).
    pub written: &'a Path,
    /// The board before any footprint.
    pub blank: &'a Expr,
    pub components: &'a [Expr],
    pub from_schematic: bool,
}

#[derive(Default)]
pub(super) struct Supplied {
    /// The board, where it supplied a footprint.
    pub donor: Option<BoardFootprints>,
    /// The project board that was read for the parts in need, whether or
    /// not it helped.
    pub tried: Option<PathBuf>,
    pub report: Option<KiCadProjectBoardFootprints>,
}

/// The board of the input's project: the file of its name beside it.
fn beside(input: &Path, written: &Path) -> Option<PathBuf> {
    let board = input.with_extension("kicad_pcb");
    let canonical = |path: &Path| pcb_kicad_file::fs_util::canonical_path(path).ok();
    (board.is_file() && canonical(&board) != canonical(written)).then_some(board)
}

/// What the project's own board says of the board to make.
pub(super) struct Own {
    pub board: PathBuf,
    /// Its copper layers, where their count is one a board can have (even,
    /// two or more).
    pub copper_layers: Option<usize>,
    /// Its outline's extent, where it has an outline the tool reads.
    pub outline: Option<KiCadOutlineCandidate>,
}

/// The project's own board, read for what it says of the board to make;
/// `None` without one, or with one that does not parse (the import then
/// goes on as without a board).
pub(super) fn own(input: &Path, written: &Path) -> Option<Own> {
    let board = beside(input, written)?;
    let pcb = parse(&fs::read_to_string(&board).ok()?).ok()?;
    if pcb.head() != Some("kicad_pcb") {
        return None;
    }
    let copper_layers = pcb
        .child("layers")
        .map(|layers| {
            layers
                .children()
                .iter()
                .filter_map(|layer| layer.children().get(1).and_then(Expr::atom))
                .filter(|name| name.ends_with(".Cu"))
                .count()
        })
        .filter(|count| *count >= 2 && count % 2 == 0);
    let round = |value: f64| (value * 100.0).round() / 100.0;
    let outline = pcb_kicad_file::outline::board_loops(&pcb)
        .ok()
        .and_then(|loops| {
            let extent = |axis: usize| {
                let along = loops.outline.iter().map(|point| point[axis]);
                along.clone().fold(f64::NEG_INFINITY, f64::max)
                    - along.fold(f64::INFINITY, f64::min)
            };
            let (width, height) = (extent(0), extent(1));
            (width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()).then(|| {
                KiCadOutlineCandidate {
                    board: board.clone(),
                    width_mm: round(width),
                    height_mm: round(height),
                }
            })
        });
    Some(Own {
        board,
        copper_layers,
        outline,
    })
}

/// What is wrong with a part's footprint: it has none (`None`), or it lacks
/// pads for this many symbol pins on named nets.
type Defects = BTreeMap<String, Option<usize>>;

fn defects(board: &Expr, findings: &Findings) -> Defects {
    let placed: BTreeSet<String> = board
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
        .filter_map(footprint_reference)
        .collect();
    let mut defects: Defects = findings
        .matrix_parts
        .iter()
        .filter(|part| !placed.contains(&part.reference))
        .map(|part| (part.reference.clone(), None))
        .collect();
    for pin in findings
        .unmatched_pin_details
        .iter()
        .filter(|pin| pin.connection == KiCadUnmatchedPinConnection::NamedNet)
    {
        if let Some(count) = defects.entry(pin.reference.clone()).or_insert(Some(0)) {
            *count += 1;
        }
    }
    defects
}

/// Whether a part's footprint got better: found at all, or with fewer
/// pins without a pad.
fn better(before: Option<usize>, after: Option<&Option<usize>>) -> bool {
    match (before, after) {
        (_, None) => true,
        (None, Some(Some(_))) => true,
        (Some(before), Some(Some(after))) => *after < before,
        (_, Some(None)) => false,
    }
}

/// Why the libraries did not do for `reference`, which now has the
/// footprint `used`, from the import without the board.
fn why(reference: &str, used: &str, findings: &Findings) -> String {
    let pins: Vec<&KiCadUnmatchedPin> = findings
        .unmatched_pin_details
        .iter()
        .filter(|pin| {
            pin.reference == reference && pin.connection == KiCadUnmatchedPinConnection::NamedNet
        })
        .collect();
    match pins.first() {
        Some(first) => format!(
            "the library's {} has no pad for symbol pin{} {}",
            if first.footprint == used {
                "version"
            } else {
                &first.footprint
            },
            if pins.len() == 1 { "" } else { "s" },
            pins.iter()
                .map(|pin| pin.pin.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        None => "no library has the schematic's footprint".into(),
    }
}

/// Gives the parts that the libraries leave without a footprint, or with
/// one that lacks pads for their pins, the project board's footprint where
/// that is better; `board` and `findings` are then the import with them.
pub(super) fn supply(
    project: ProjectBoard,
    lookup: &Lookup,
    board: &mut Expr,
    findings: &mut Findings,
) -> Supplied {
    let before = defects(board, findings);
    if before.is_empty() {
        return Supplied::default();
    }
    let Some(file) = beside(project.input, project.written) else {
        return Supplied::default();
    };
    let donor = match BoardFootprints::read(&file) {
        Ok(donor) => donor,
        Err(error) => {
            eprintln!(
                "import: the project's board {} could not supply footprints ({error})",
                file.display()
            );
            return Supplied::default();
        }
    };
    let mut only: BTreeSet<String> = before.keys().cloned().collect();
    // Each round keeps the parts the board helped; a part it did not help
    // goes back to the libraries.
    let (with_board, with_findings) = loop {
        let mut trial = project.blank.clone();
        let mut trial_findings = Findings::default();
        let placed = place_symbols(
            &mut trial,
            project.components,
            &Lookup {
                designer: Some(&donor),
                donor_only: Some(&only),
                ..*lookup
            },
            &mut trial_findings,
            project.from_schematic,
        );
        if let Err(error) = placed {
            eprintln!(
                "import: the project's board {} could not supply footprints ({error})",
                file.display()
            );
            return Supplied {
                tried: Some(file),
                ..Default::default()
            };
        }
        let after = defects(&trial, &trial_findings);
        let helped: BTreeSet<String> = only
            .iter()
            .filter(|reference| better(before[*reference], after.get(*reference)))
            .cloned()
            .collect();
        if helped.is_empty() {
            return Supplied {
                tried: Some(file),
                ..Default::default()
            };
        }
        if helped.len() == only.len() {
            break (trial, trial_findings);
        }
        only = helped;
    };
    let parts: Vec<String> = with_board
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
        .filter_map(|item| {
            let reference = footprint_reference(item)?;
            only.contains(&reference).then(|| {
                let used = item.children().get(1).and_then(Expr::atom).unwrap_or("");
                format!("{reference}: {used} ({})", why(&reference, used, findings))
            })
        })
        .collect();
    let shown = &parts[..parts.len().min(5)];
    eprintln!(
        "import: {} part{} took the footprint of the project's own board {} (footprints_from_project_board), the other parts use the libraries: {}{}. --footprints-from {} takes every part's footprint from that board",
        parts.len(),
        if parts.len() == 1 { "" } else { "s" },
        file.display(),
        shown.join("; "),
        if parts.len() > shown.len() {
            "; ..."
        } else {
            ""
        },
        file.display()
    );
    *board = with_board;
    *findings = with_findings;
    Supplied {
        donor: Some(donor),
        tried: Some(file.clone()),
        report: Some(KiCadProjectBoardFootprints { board: file, parts }),
    }
}

/// What the fix for pins without a pad adds about boards: the option that
/// takes the footprints of a board made from this schematic, with the
/// board named where one is known.
pub(super) fn completion_hint(named: bool, tried: Option<&Path>, other: Option<&Path>) -> String {
    if named {
        return String::new();
    }
    match (tried, other) {
        (Some(tried), _) => format!(
            ". The project's own board {} has no better footprint for these parts",
            tried.display()
        ),
        (None, Some(other)) => format!(
            ". Or import again with --footprints-from {}, the board beside the schematic, when it was made from this schematic: its footprints are the ones the symbols were drawn for",
            other.display()
        ),
        (None, None) => ". Or, with a board made from this schematic (the designer's, an older revision), import again with --footprints-from <that board.kicad_pcb>: its footprints are the ones the symbols were drawn for".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_board_supplies_only_what_the_libraries_cannot() {
        let directory =
            std::env::temp_dir().join(format!("project-board-supply-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        let library = directory.join("Lib.pretty");
        fs::create_dir_all(&library).unwrap();
        let pad = |name: &str, x: i32| {
            format!(r#"(pad "{name}" smd rect (at {x} 0) (size 0.8 1) (layers "F.Cu" "F.Mask"))"#)
        };
        let model = |name: &str, pads: &str, mark: &str| {
            format!(
                r#"(footprint "{name}" (layer "F.Cu")
                  (property "Reference" "REF**" (at 0 -1 0) (layer "F.SilkS"))
                  (property "Value" "{name}" (at 0 1 0) (layer "F.Fab"))
                  {mark} {pads})"#
            )
        };
        // Today's library: the connector's shield pad is SH, the resistor
        // has a new silkscreen line.
        fs::write(
            library.join("USB.kicad_mod"),
            model("USB", &(pad("1", 0) + &pad("SH", 2)), ""),
        )
        .unwrap();
        let line = r#"(fp_line (start -1 -1) (end 1 -1) (layer "F.SilkS"))"#;
        fs::write(
            library.join("R.kicad_mod"),
            model("R", &(pad("1", 0) + &pad("2", 2)), line),
        )
        .unwrap();
        // The designer's board: the connector with shield pad S1, the
        // resistor without the line, a capacitor of a library that did not
        // travel, and a diode whose footprint lacks the pin there too.
        let on_board = |reference: &str, id: &str, pads: &str| {
            model(id, pads, "").replace("REF**", reference).replacen(
                "(layer \"F.Cu\")",
                &format!("(layer \"F.Cu\") (at 10 10) (path \"/{reference}\")"),
                1,
            )
        };
        let input = directory.join("p.kicad_sch");
        fs::write(
            input.with_extension("kicad_pcb"),
            format!(
                "(kicad_pcb (layers (0 \"F.Cu\" signal) (2 \"B.Cu\" signal)) {} {} {} {})",
                on_board("J1", "Lib:USB", &(pad("1", 0) + &pad("S1", 2))),
                on_board("R1", "Lib:R", &(pad("1", 0) + &pad("2", 2))),
                on_board("C1", "Mine:C", &(pad("1", 0) + &pad("2", 2))),
                on_board("D1", "Lib:USB", &(pad("1", 0) + &pad("SH", 2))),
            ),
        )
        .unwrap();
        let symbols = parse(
            r#"(components
            (comp (ref "J1") (value "USB") (footprint "Lib:USB") (tstamps "J1"))
            (comp (ref "R1") (value "10k") (footprint "Lib:R") (tstamps "R1"))
            (comp (ref "C1") (value "1u") (footprint "Mine:C") (tstamps "C1"))
            (comp (ref "D1") (value "D") (footprint "Lib:USB") (tstamps "D1")))"#,
        )
        .unwrap();
        let mut pins = PinNets::new();
        for (reference, pin, net) in [
            ("J1", "1", "VBUS"),
            ("J1", "S1", "GND"),
            ("R1", "1", "VBUS"),
            ("R1", "2", "GND"),
            ("C1", "1", "VBUS"),
            ("C1", "2", "GND"),
            ("D1", "1", "VBUS"),
            ("D1", "K", "GND"),
        ] {
            pins.insert(
                (reference.into(), pin.into()),
                vec![(net.into(), None, None)],
            );
        }
        let libraries = BTreeMap::from([("Lib".to_string(), library.clone())]);
        let notes = LibraryNotes::default();
        let lookup = Lookup {
            libraries: &libraries,
            notes: &notes,
            designer: None,
            donor_only: None,
            pins: &pins,
            library_parts: &[],
            verified_fields: None,
        };
        let blank = parse("(kicad_pcb)").unwrap();
        let mut board = blank.clone();
        let mut findings = Findings::default();
        place_symbols(&mut board, symbols.children(), &lookup, &mut findings, true).unwrap();
        assert_eq!(findings.footprints, 3);
        assert_eq!(
            defects(&board, &findings),
            Defects::from([
                ("C1".into(), None),
                ("D1".into(), Some(1)),
                ("J1".into(), Some(1))
            ])
        );
        let supplied = supply(
            ProjectBoard {
                input: &input,
                written: &directory.join("out/p.kicad_pcb"),
                blank: &blank,
                components: symbols.children(),
                from_schematic: true,
            },
            &lookup,
            &mut board,
            &mut findings,
        );
        let report = supplied.report.unwrap();
        assert_eq!(
            report.parts,
            [
                "J1: Lib:USB (the library's version has no pad for symbol pin S1)",
                "C1: Mine:C (no library has the schematic's footprint)"
            ]
        );
        assert_eq!(findings.footprints, 4);
        // D1 is as wrong on the board: it stays the library's and blocks.
        assert_eq!(
            defects(&board, &findings),
            Defects::from([("D1".into(), Some(1))])
        );
        let part = |reference: &str| {
            encode(
                board
                    .children()
                    .iter()
                    .find(|item| footprint_reference(item).as_deref() == Some(reference))
                    .unwrap(),
            )
        };
        assert!(part("J1").contains(r#"(pad "S1""#));
        // R1 fits its symbol: the library's version, with its line.
        assert!(part("R1").contains("fp_line"));
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_fix_names_the_board_option_where_no_board_was_named() {
        assert_eq!(completion_hint(true, None, None), "");
        assert!(completion_hint(false, None, None).contains("--footprints-from <that board"));
        assert!(
            completion_hint(false, None, Some(Path::new("a/b.kicad_pcb")))
                .contains("--footprints-from a/b.kicad_pcb")
        );
        assert!(
            completion_hint(false, Some(Path::new("a/p.kicad_pcb")), None)
                .contains("a/p.kicad_pcb has no better footprint")
        );
    }
}
