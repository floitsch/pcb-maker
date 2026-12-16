// Copyright (C) 2026 Florian Loitsch.

//! Differential pairs by default: a route with nothing set couples the
//! pairs the tool recognises and says per pair what became of it;
//! `"diff_pairs": false` leaves them as routed and says nothing new. The
//! board is `tests/fixtures/diffpair` without its rules file (an LVDS and
//! a USB pair between two parts, no other net), so nothing but the names
//! says that these are pairs. Needs kicad-cli; skipped without. A few
//! seconds a run.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn scratch(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "pcb-maker-pairs-default-{}-{label}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("in")).unwrap();
    root
}

/// The verdict and the routed board of one route of the fixture with the
/// router settings `router`.
fn route(label: &str, router: &str) -> (serde_json::Value, String) {
    let root = scratch(label);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/diffpair");
    for extension in ["kicad_pcb", "kicad_pro"] {
        fs::copy(
            fixture.join(format!("diffpair.{extension}")),
            root.join(format!("in/diffpair.{extension}")),
        )
        .unwrap();
    }
    fs::write(root.join("router.json"), router).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pcb-maker"))
        .env(
            "PCB_MAKER_LEDGER",
            std::env::temp_dir().join("pcb-maker-test-ledger.json"),
        )
        .arg("route-kicad-board")
        .arg(root.join("in"))
        .arg("diffpair")
        .arg(root.join("out"))
        .arg(root.join("router.json"))
        .env("PCB_MAKER_CACHE_DIR", root.join("cache"))
        .env("PCB_ROUTER_NO_WALL_GUARD", "1")
        .env("PCB_WORK_RATE", "3.15e6,150e6")
        .env_remove("PCB_ROUTER_DIFF_PAIRS")
        .env("RAYON_NUM_THREADS", "2")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "route-kicad-board ({label}) did not complete:\n{text}"
    );
    let verdict: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("out/verdict.json")).unwrap()).unwrap();
    let board = fs::read_to_string(root.join("out/diffpair.kicad_pcb")).unwrap();
    let _ = fs::remove_dir_all(&root);
    (verdict, board)
}

#[test]
fn a_default_route_couples_the_recognised_pairs_and_says_so_per_pair() {
    if Command::new("kicad-cli").arg("version").output().is_err() {
        eprintln!("kicad-cli is not on the PATH: the route needs KiCad's check; skipped");
        return;
    }
    let (verdict, coupled_board) = route("default", r#"{"ladder_budget_seconds": 60}"#);
    let pairs = &verdict["diff_pairs"];
    assert_eq!(pairs["default"], "recognised", "{pairs}");
    assert_eq!(pairs["found"], 2, "{pairs}");
    assert_eq!(pairs["coupled"], 2, "{pairs}");
    assert!(
        pairs["summary"]
            .as_str()
            .is_some_and(|line| line.starts_with("2 recognised")
                && line.contains("2 coupled")
                && line.contains("impedance not controlled")),
        "{pairs}"
    );
    assert!(
        pairs["impedance"]
            .as_str()
            .is_some_and(|text| text.starts_with("not controlled")),
        "{pairs}"
    );
    let entries = pairs["pairs"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    for entry in entries {
        assert_eq!(entry["outcome"], "coupled", "{entry}");
        assert_eq!(entry["recognised_by"], "the nets' names", "{entry}");
        assert!(entry["coupled_share"].as_f64().unwrap() >= 0.5, "{entry}");
        assert!(entry["track_skew_mm"].as_f64().unwrap() <= 1.1, "{entry}");
        assert!(entry["width_mm"].as_f64().unwrap() > 0.0, "{entry}");
        assert!(entry["gap_mm"].as_f64().unwrap() > 0.0, "{entry}");
    }
    // Length matching without a rule: each pair is judged against its
    // interface's skew, and the LVDS pair, routed 3.2 mm apart in length,
    // has its shorter net lengthened by a tuning pattern KiCad accepts.
    for entry in entries {
        assert!(entry["skew_tolerance_mm"].as_f64().is_some(), "{entry}");
        assert_eq!(entry["skew_within"], true, "{entry}");
    }
    let lvds = &entries[0];
    assert_eq!(lvds["skew_tolerance_mm"], 0.15, "{lvds}");
    assert!(
        lvds["track_skew_before_mm"].as_f64().unwrap() > 0.15,
        "{lvds}"
    );
    assert!(lvds["skew_meander_mm"].as_f64().unwrap() > 0.0, "{lvds}");
    assert!(coupled_board.contains("(generated"), "no tuning pattern");
    assert!(verdict.get("length_groups").is_none(), "{verdict}");
    let interfaces: Vec<&str> = entries
        .iter()
        .filter_map(|entry| entry["interface"].as_str())
        .collect();
    assert_eq!(interfaces, ["LVDS", "USB"]);
    assert!(
        verdict["next_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|action| action
                .as_str()
                .is_some_and(|line| line.starts_with("differential pairs: 2 recognised"))),
        "{}",
        verdict["next_actions"]
    );

    // Off by the settings: the pairs stay as routed, the report has no
    // recognised pairs' summary, and the board differs from the coupled one.
    let (verdict, plain_board) = route(
        "off",
        r#"{"ladder_budget_seconds": 60, "diff_pairs": false}"#,
    );
    let pairs = &verdict["diff_pairs"];
    assert_eq!(pairs["default"], "explicit", "{pairs}");
    assert!(pairs.get("summary").is_none(), "{pairs}");
    assert_ne!(coupled_board, plain_board);
}
