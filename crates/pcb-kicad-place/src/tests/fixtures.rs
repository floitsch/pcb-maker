// Copyright (C) 2026 Toit contributors.

//! The fixture test of the placement that needs the crate's insides, on
//! the committed fixture board F1 (`tests/fixtures/f1`; docs/handover.md,
//! "The fixture boards"): the order test without the race (test 9). The
//! lowering's fixture tests are pcb-kicad-route's.

use super::*;

/// The repository's `tests/fixtures`.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn f1_text() -> String {
    fs::read_to_string(fixtures().join("f1/f1.kicad_pcb")).unwrap()
}

/// F1 with its footprints, and each footprint's pads and graphics, in the
/// other order.
fn reversed_f1() -> String {
    let mut pcb = parse(&f1_text()).unwrap();
    let Expr::List(items) = &mut pcb else {
        panic!("a list")
    };
    let places: Vec<usize> = (0..items.len())
        .filter(|index| items[*index].head() == Some("footprint"))
        .collect();
    let mut footprints: Vec<Expr> = places.iter().map(|index| items[*index].clone()).collect();
    footprints.reverse();
    for (place, mut footprint) in places.into_iter().zip(footprints) {
        if let Expr::List(parts) = &mut footprint {
            for kind in ["pad", "fp_"] {
                let slots: Vec<usize> = (0..parts.len())
                    .filter(|index| {
                        parts[*index]
                            .head()
                            .is_some_and(|head| head.starts_with(kind))
                    })
                    .collect();
                let mut moved: Vec<Expr> =
                    slots.iter().map(|index| parts[*index].clone()).collect();
                moved.reverse();
                for (slot, part) in slots.into_iter().zip(moved) {
                    parts[slot] = part;
                }
            }
        }
        items[place] = footprint;
    }
    encode(&pcb)
}

#[test]
#[ignore = "until fence-report-placer's fix of canonical_order's SOURCE_ORDERS lands (review 2026-10-21, fixture test 9)"]
fn f1_places_the_same_in_either_order_of_the_file() {
    // Fixture test 9: the order test without the race.
    // board_placer's a_placement_does_not_depend_on_the_order_of_the_file
    // compares the written files, whose footprint graphics the writer
    // puts back in the order of the file read last by any thread
    // (`canonical_order::SOURCE_ORDERS`); here the placements of F1 and
    // of F1 reversed run one after the other and their boards are
    // compared as `parse_board` reads them back (canonical order), with
    // the poses and wirelengths.
    let forward = f1_text();
    let backward = reversed_f1();
    assert_ne!(forward, backward);
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("pcb-maker-f1-order-{}-{nonce}", std::process::id()));
    let config = KiCadBoardPlacerConfig {
        fixed: vec!["J1".into(), "H1".into()],
        tuning: crate::KiCadPlacerTuning {
            placement_seeds: 2,
            ..Default::default()
        },
        ..KiCadBoardPlacerConfig::default()
    };
    let mut placed = Vec::new();
    for (name, text) in [("forward", &forward), ("backward", &backward)] {
        let source = root.join(format!("{name}-source"));
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("f1.kicad_pcb"), text).unwrap();
        fs::copy(
            fixtures().join("f1/f1.kicad_pro"),
            source.join("f1.kicad_pro"),
        )
        .unwrap();
        let output = root.join(format!("{name}-placed"));
        let result = place_kicad_board(&source, "f1", &output, &config).unwrap();
        let written = fs::read_to_string(output.join("f1.kicad_pcb")).unwrap();
        let canonical = encode(&crate::canonical_order::parse_board(&written).unwrap());
        placed.push((
            result.wirelength_final_mm,
            result.unplaced.clone(),
            result.illegal.clone(),
            canonical,
        ));
    }
    let _ = fs::remove_dir_all(&root);
    assert_eq!(placed[0].0, placed[1].0, "the wirelengths differ");
    assert_eq!(placed[0].1, placed[1].1);
    assert_eq!(placed[0].2, placed[1].2);
    assert!(
        placed[0].3 == placed[1].3,
        "the placed boards differ as parse_board reads them"
    );
}

/// An outline the tool sizes (`"outline": {}`) is the project's: the same
/// at two seeds and two budgets (a place check and a layout differ in
/// those), reported with the entry that pins it, and that entry gives the
/// same placement.
#[test]
fn the_sized_outline_is_the_same_at_every_seed_and_its_pin_repeats_it() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("pcb-maker-f1-sized-{}-{nonce}", std::process::id()));
    let source = root.join("source");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("f1.kicad_pcb"), f1_text()).unwrap();
    fs::copy(
        fixtures().join("f1/f1.kicad_pro"),
        source.join("f1.kicad_pro"),
    )
    .unwrap();
    let place = |name: &str, outline: &str, seed: u64, work: f64| {
        let constraints = serde_json::from_str(&format!(
            r#"{{"version": 1, "move_all": true, "outline": {outline}}}"#
        ))
        .unwrap();
        let config = KiCadBoardPlacerConfig {
            constraints: Some(KiCadConstraintsSource::Inline(constraints)),
            work_seconds: Some(work),
            tuning: crate::KiCadPlacerTuning {
                placement_seeds: 1,
                seed,
                ..Default::default()
            },
            ..KiCadBoardPlacerConfig::default()
        };
        let output = root.join(name);
        let result = place_kicad_board(&source, "f1", &output, &config).unwrap();
        (
            result,
            fs::read_to_string(output.join("f1.kicad_pcb")).unwrap(),
        )
    };
    let (first, first_board) = place("first", "{}", 1, 2.0);
    let (second, _) = place("second", "{}", 7, 4.0);
    let sized = first.sized_outline.clone().expect("the tool sized it");
    assert_eq!(first.outline_mm, Some(sized.size_mm));
    assert_eq!(second.outline_mm, first.outline_mm);
    assert_eq!(second.sized_outline, first.sized_outline);
    assert_eq!(sized.area_size_mm, sized.size_mm, "{sized:?}");
    assert!(sized.raised_for.is_empty(), "{sized:?}");
    assert!(sized.summary.contains("pins it"), "{}", sized.summary);
    // The pin: the same rectangle and the same placement, and no report
    // of a size the tool chose.
    let (pinned, pinned_board) = place("pinned", &sized.pin["outline"].to_string(), 1, 2.0);
    assert_eq!(pinned.outline_mm, first.outline_mm);
    assert!(pinned.sized_outline.is_none());
    assert!(
        pinned_board == first_board,
        "the pinned outline's board differs"
    );
    // A factor of the user's is theirs: nothing is settled or reported.
    let (factored, _) = place("factored", r#"{"area_factor": 4}"#, 1, 2.0);
    assert!(factored.sized_outline.is_none());
    let _ = fs::remove_dir_all(&root);
}

/// The compact size of an outline the tool sizes: `COMPACT_AREA_FACTOR`
/// times the parts' area, known before any placement (`compact_outline`),
/// placed on by the place check's placement where the parts find a place,
/// and never a size the user gave.
#[test]
fn the_tools_outline_is_tried_at_the_compact_size_first() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "pcb-maker-f1-compact-{}-{nonce}",
        std::process::id()
    ));
    let source = root.join("source");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("f1.kicad_pcb"), f1_text()).unwrap();
    fs::copy(
        fixtures().join("f1/f1.kicad_pro"),
        source.join("f1.kicad_pro"),
    )
    .unwrap();
    let config = |outline: &str| {
        let constraints = serde_json::from_str(&format!(
            r#"{{"version": 1, "move_all": true, "outline": {outline}}}"#
        ))
        .unwrap();
        KiCadBoardPlacerConfig {
            constraints: Some(KiCadConstraintsSource::Inline(constraints)),
            work_seconds: Some(2.0),
            tuning: crate::KiCadPlacerTuning {
                placement_seeds: 1,
                ..Default::default()
            },
            ..KiCadBoardPlacerConfig::default()
        }
    };
    let sizes = crate::compact_outline(&source, "f1", &config("{}"))
        .unwrap()
        .expect("the tool sizes it");
    assert_eq!(sizes.factor, crate::COMPACT_AREA_FACTOR);
    let area = |size: [f64; 2]| size[0] * size[1];
    assert!(
        area(sizes.size_mm) < 0.9 * area(sizes.designers_size_mm),
        "{sizes:?}"
    );
    let placed = crate::place_kicad_board_compact_first(
        &source,
        "f1",
        &root.join("compact"),
        &config("{}"),
        None,
    )
    .unwrap();
    assert!(placed.unplaced.is_empty() && placed.illegal.is_empty());
    let sized = placed.sized_outline.expect("the tool sized it");
    assert!(sized.compact, "{sized:?}");
    assert_eq!(sized.size_mm, sizes.size_mm);
    assert!(sized.compact_attempt.is_none());
    assert!(
        sized.summary.contains("the compact size"),
        "{}",
        sized.summary
    );
    // On the compact size every part stays on the front first, although
    // the front is over the room's target there; the attempt that follows
    // (`compact_both_sides`) and a user's `allow_back` choose sides.
    assert!(placed.back_side_assignments.is_empty());
    let sides = placed.sides.expect("the front is over the target");
    assert!(sides.given[0] > sides.target, "{sides:?}");
    let mut both = config("{}");
    both.compact_outline = Some(sizes.factor);
    both.compact_both_sides = true;
    let both = place_kicad_board(&source, "f1", &root.join("both"), &both).unwrap();
    assert!(!both.back_side_assignments.is_empty());
    assert_eq!(sides.kept_on_front, both.back_side_assignments.len());
    assert_eq!(
        both.sized_outline.expect("the tool sized it").size_mm,
        sizes.size_mm
    );
    let mut allowed = config("{}");
    allowed.compact_outline = Some(sizes.factor);
    allowed.allow_back = vec!["*".into()];
    let allowed = place_kicad_board(&source, "f1", &root.join("allowed"), &allowed).unwrap();
    assert!(!allowed.back_side_assignments.is_empty());
    // The designers' size, as a placement without the compact factor
    // settles it.
    let designers = place_kicad_board(&source, "f1", &root.join("designers"), &config("{}"))
        .unwrap()
        .sized_outline
        .expect("the tool sized it");
    assert!(!designers.compact);
    assert_eq!(designers.size_mm, sizes.designers_size_mm);
    // A size or a factor of the user's is theirs.
    for outline in [
        r#"{"width": 60, "height": 40}"#,
        r#"{"area_factor": 4}"#,
        r#"{"shrink": true}"#,
    ] {
        assert_eq!(
            crate::compact_outline(&source, "f1", &config(outline)).unwrap(),
            None,
            "{outline}"
        );
    }
    let _ = fs::remove_dir_all(&root);
}
