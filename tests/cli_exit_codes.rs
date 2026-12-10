// Copyright (C) 2026 Toit contributors.

//! The command line's exit codes and verdicts (`pcb-maker --help`, "Exit
//! codes"): 0 complete, 1 incomplete, 2 usage or input error, 3 cut by the
//! wall clock, 4 internal error or panic.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

fn binary() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pcb-maker"));
    command
        .env("RAYON_NUM_THREADS", "2")
        // A ledger of the tests' own, not the machine's.
        .env(
            "PCB_MAKER_LEDGER",
            std::env::temp_dir().join("pcb-maker-test-ledger.json"),
        )
        .env_remove("PCB_MAKER_TEST_PANIC")
        .env_remove("PCB_WORK_RATE");
    command
}

fn scratch(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "pcb-maker-cli-{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&directory).unwrap();
    directory
}

/// A project with the three-pad test board as `t.kicad_pcb`.
fn project(root: &Path) -> PathBuf {
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/pcb-kicad-route/tests/fixtures/plated-branch.kicad_pcb");
    fs::copy(fixture, project.join("t.kicad_pcb")).unwrap();
    project
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("exited")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn verdict(report: &Path) -> serde_json::Value {
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(report).unwrap()).unwrap();
    report["verdict"].clone()
}

#[test]
fn help_lists_the_agent_commands_and_the_exit_codes() {
    let output = binary().arg("--help").output().unwrap();
    assert_eq!(code(&output), 0);
    let text = String::from_utf8_lossy(&output.stdout);
    for needle in [
        "route-kicad-board",
        "layout-kicad-board",
        "layout-kicad-schematic",
        "place-kicad-board",
        "Exit codes",
        "  3  incomplete and cut short",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
    for command in [
        "route-kicad-board",
        "layout-kicad-board",
        "layout-kicad-schematic",
        "place-kicad-board",
        "import-kicad-netlist",
    ] {
        let output = binary().args([command, "--help"]).output().unwrap();
        assert_eq!(code(&output), 0, "{command}");
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains(&format!("usage: pcb-maker {command} ")),
            "{command}"
        );
    }
    assert_eq!(
        code(
            &binary()
                .args(["help", "verify-kicad-rung"])
                .output()
                .unwrap()
        ),
        0
    );
}

#[test]
fn schematic_layout_reports_conflicting_constraints_before_import() {
    let root = scratch("schematic-layout-constraints");
    let destination = root.join("run");
    let schematic = root.join("t.kicad_sch");
    let brief = root.join("brief.json");
    let layout = root.join("layout.json");
    fs::write(&schematic, "(kicad_sch)").unwrap();
    fs::write(&brief, r#"{"version":1}"#).unwrap();
    fs::write(&layout, r#"{"placer":{"constraints":"other-brief.json"}}"#).unwrap();
    let output = binary()
        .args(["layout-kicad-schematic"])
        .arg(schematic)
        .arg("t")
        .arg(&destination)
        .arg("--constraints")
        .arg(brief)
        .arg("--layout-config")
        .arg(layout)
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(destination.join("workflow.json")).unwrap()).unwrap();
    assert_eq!(report["stage"], "prepare");
    assert_eq!(report["status"], "usage_error");
    assert_eq!(report["exit_code"], 2);
    assert!(
        report["next_actions"][0]
            .as_str()
            .unwrap()
            .contains("placer.constraints")
    );
    assert!(!destination.join("project").exists());
    assert!(!destination.join("layout").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_single_boards_assignment_check_needs_no_kicad_or_output_directory() {
    let root = scratch("check-sub-boards");
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/f1");
    let destination = root.join("layout");
    let output = binary()
        .env("PATH", "")
        .env("PCB_WORK_RATE", "invalid")
        .arg("layout-kicad-board")
        .arg(project)
        .arg("f1")
        .arg(&destination)
        .arg("--check-sub-boards")
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["check"], "sub_board_assignments");
    assert_eq!(report["enabled"], true);
    assert_eq!(report["status"], "complete");
    assert!(report["sub_boards"].is_null());
    assert_eq!(report["next_actions"], serde_json::json!([]));
    assert!(!destination.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_layout_placement_seed_override_matches_the_same_seed_in_config() {
    let root = scratch("layout-placement-seed");
    let project = project(&root);
    let source = |seed: u64| {
        let config = serde_json::json!({
            "total_seconds": 30, "moves": 0, "polish_seconds": 0,
            "placer": {"fixed": ["J3"], "tuning": {"seed": seed, "placement_seeds": 1}},
            "tuning": {"congestion_score": "none"}
        });
        let path = root.join(format!("config-{seed}.json"));
        fs::write(&path, config.to_string()).unwrap();
        path
    };
    let run = |name, config: &Path, override_seed: &[&str]| {
        let destination = root.join(name);
        let output = binary()
            .env("PCB_SKIP_NATIVE", "1")
            .env("PCB_WORK_RATE", "3.15e6,150e6")
            .env("PCB_ROUTER_NO_WALL_GUARD", "1")
            .arg("layout-kicad-board")
            .arg(&project)
            .arg("t")
            .arg(&destination)
            .arg("auto")
            .arg(config)
            .args(override_seed)
            .output()
            .unwrap();
        (output, destination)
    };
    let original = source(7);
    let original_contents = fs::read(&original).unwrap();
    let explicit = source(101);
    let (invalid, dir) = run("invalid", &original, &["--placement-seed", "-1"]);
    assert_eq!(code(&invalid), 2, "{}", stderr(&invalid));
    assert!(stderr(&invalid).contains("--placement-seed needs a non-negative 64-bit integer"));
    assert!(!dir.exists());
    let (override_run, override_dir) = run("override", &original, &["--placement-seed", "101"]);
    let (explicit_run, explicit_dir) = run("explicit", &explicit, &[]);
    for run in [&override_run, &explicit_run] {
        assert_eq!(code(run), 1, "{}", stderr(run));
    }
    let read = |dir: &Path, file| -> serde_json::Value {
        serde_json::from_slice(&fs::read(dir.join(file)).unwrap()).unwrap()
    };
    let placed_path = "placed/board-placer.json";
    let placed_override = read(&override_dir, placed_path);
    let placed_explicit = read(&explicit_dir, placed_path);
    assert_eq!(placed_override["seed_kept"], 101);
    assert_eq!(placed_override["seed_kept"], placed_explicit["seed_kept"]);
    assert_eq!(
        placed_override,
        read(&override_dir, "result/board-placer.json")
    );
    assert!(placed_override.get("selected_placement").is_none());
    assert!(!override_dir.join("initial-placement").exists());
    assert!(
        placed_override["footprints"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["side"] == "front")
    );
    let layout_path = "board-layout.json";
    let override_digest = read(&override_dir, layout_path)["placement_digest"].clone();
    assert!(override_digest.is_string());
    assert_eq!(
        override_digest,
        read(&explicit_dir, layout_path)["placement_digest"]
    );
    assert_eq!(fs::read(&original).unwrap(), original_contents);
    fs::remove_dir_all(root).unwrap();
}

/// Each footprint's reference and `(at x y angle)` as a board file holds
/// them (the first `at` of the footprint is its own).
fn footprint_poses(board: &str) -> Vec<(String, [f64; 3])> {
    let starts: Vec<usize> = board
        .match_indices("(footprint \"")
        .map(|(at, _)| at)
        .collect();
    starts
        .iter()
        .enumerate()
        .filter_map(|(index, &start)| {
            let end = starts.get(index + 1).copied().unwrap_or(board.len());
            let text = &board[start..end];
            let at = &text[text.find("(at ")? + 4..];
            let numbers: Vec<f64> = at[..at.find(')')?]
                .split_whitespace()
                .filter_map(|value| value.parse().ok())
                .collect();
            let reference = &text[text.find("(property \"Reference\" \"")? + 23..];
            let reference = &reference[..reference.find('"')?];
            Some((
                reference.to_string(),
                [
                    numbers[0],
                    numbers[1],
                    numbers.get(2).copied().unwrap_or(0.0),
                ],
            ))
        })
        .collect()
}

#[test]
fn a_layouts_placement_report_describes_the_board_it_wrote() {
    // The eval study of 2026-11-24: on the sweep of 2026-11-18,
    // USB_Keypad's result/board-placer.json described the placer's kept
    // seed while the board held the placement the race kept (69 of 98
    // parts elsewhere; 57 of 106 sweep boards differed). Since 84c4c3eb
    // (2026-11-20) the selected placement's report is written beside it
    // (`selected_placement`). At seed 7 with four placements F1's race
    // keeps another placement than the placer's (pool_index 7 on
    // e38be883): every part the report names must stand where the board
    // has it, in placed/ and in result/.
    let root = scratch("placer-report-matches");
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/f1");
    let config = root.join("layout.json");
    fs::write(
        &config,
        r#"{"total_seconds": 20, "moves": 0, "polish_seconds": 0,
            "placer": {"fixed": ["J1", "H1"], "tuning": {"seed": 7, "placement_seeds": 4}}}"#,
    )
    .unwrap();
    let destination = root.join("layout");
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .env("PCB_WORK_RATE", "3.15e6,150e6")
        .env("PCB_ROUTER_NO_WALL_GUARD", "1")
        .arg("layout-kicad-board")
        .arg(&project)
        .arg("f1")
        .arg(&destination)
        .arg("auto")
        .arg(&config)
        .output()
        .unwrap();
    assert!(matches!(code(&output), 0 | 1), "{}", stderr(&output));
    for directory in ["placed", "result"] {
        let report: serde_json::Value = serde_json::from_slice(
            &fs::read(destination.join(directory).join("board-placer.json")).unwrap(),
        )
        .unwrap();
        let board = fs::read_to_string(destination.join(directory).join("f1.kicad_pcb")).unwrap();
        let poses = footprint_poses(&board);
        let rows = report["footprints"].as_array().unwrap();
        assert!(!rows.is_empty());
        for row in rows {
            let reference = row["reference"].as_str().unwrap();
            let at: Vec<f64> = row["at"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_f64().unwrap())
                .collect();
            let same = |pose: &[f64; 3]| {
                (pose[0] - at[0]).abs() < 1.0e-6
                    && (pose[1] - at[1]).abs() < 1.0e-6
                    && ((pose[2] - at[2]).rem_euclid(360.0) < 1.0e-6
                        || (pose[2] - at[2]).rem_euclid(360.0) > 360.0 - 1.0e-6)
            };
            assert!(
                poses
                    .iter()
                    .any(|(name, pose)| name == reference && same(pose)),
                "{directory}: {reference} at {at:?} in board-placer.json, on the board {:?}",
                poses
                    .iter()
                    .filter(|(name, _)| name == reference)
                    .collect::<Vec<_>>()
            );
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_layout_stopped_by_placement_reports_reuse_as_skipped() {
    let root = scratch("reuse-placement-blocked");
    let project = project(&root);
    let board = project.join("t.kicad_pcb");
    let prior = root.join("prior.kicad_pcb");
    fs::copy(&board, &prior).unwrap();
    let config = root.join("layout.json");
    fs::write(
        &config,
        r#"{
            "total_seconds": 2,
            "placer": {
                "constraints": {
                    "version": 1,
                    "move_all": true,
                    "keepout": [{"x": [0, 20], "y": [0, 20]}]
                },
                "tuning": {"placement_seeds": 1}
            },
            "tuning": {"congestion_score": "none"}
        }"#,
    )
    .unwrap();
    let destination = root.join("layout");
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .env("PCB_WORK_RATE", "3.15e6,150e6")
        .env("PCB_ROUTER_NO_WALL_GUARD", "1")
        .arg("layout-kicad-board")
        .arg(&project)
        .arg("t")
        .arg(&destination)
        .arg("auto")
        .arg(&config)
        .arg("--reuse-routes")
        .arg(&prior)
        .output()
        .unwrap();
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(!destination.join("board-layout.json").exists());
    let verdict: serde_json::Value =
        serde_json::from_slice(&fs::read(destination.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(
        verdict["route_reuse"],
        serde_json::json!({
            "status": "skipped", "reason": "the initial placement has unplaced or illegal footprints",
            "retained_nets": 0, "retained_segments": 0, "retained_arcs": 0,
            "retained_vias": 0, "restored_poses": 0
        })
    );
    fs::remove_dir_all(root).unwrap();
}

/// A change request through the CLI: the previous board, one part moved
/// by `place` onto another part's place. The layout says at once which
/// parts keep their poses, which it moves to the nearest free place and
/// which it places anew, and why; the one net
/// has moved pads and keeps what does not hang on them; without KiCad's
/// check that copper cannot be admitted, so the board is laid out from
/// nothing, and the verdict records the attempt.
#[test]
fn a_change_request_says_what_it_keeps_and_what_it_places_anew() {
    let root = scratch("change-request");
    let project = project(&root);
    let prior = root.join("prior.kicad_pcb");
    fs::copy(project.join("t.kicad_pcb"), &prior).unwrap();
    let config = root.join("layout.json");
    fs::write(
        &config,
        r#"{
            "total_seconds": 6,
            "placer": {
                "constraints": {
                    "version": 1,
                    "move_all": true,
                    "place": [{"part": "J1", "x": 18, "y": 10, "origin": "absolute"}]
                },
                "tuning": {"placement_seeds": 1}
            },
            "tuning": {"congestion_score": "none"}
        }"#,
    )
    .unwrap();
    let destination = root.join("layout");
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .env("PCB_WORK_RATE", "3.15e6,150e6")
        .env("PCB_ROUTER_NO_WALL_GUARD", "1")
        .arg("layout-kicad-board")
        .arg(&project)
        .arg("t")
        .arg(&destination)
        .arg("auto")
        .arg(&config)
        .arg("--reuse-routes")
        .arg(&prior)
        .output()
        .unwrap();
    let log = stderr(&output);
    assert!(![2, 4].contains(&code(&output)), "{log}");
    // The decision, when it is made: J2 stays, J3 lies where J1 goes.
    let decision = log
        .lines()
        .find(|line| line.starts_with("layout: reuse: 1 part(s) keep their previous poses"))
        .unwrap_or_else(|| panic!("no decision line in {log}"));
    assert!(
        decision.contains("1 held by the request")
            && decision.contains(
                "1 moved to the nearest free place, 0 placed anew: J3 (J1 is now where it was; moved 1.20 mm)"
            ),
        "{decision}"
    );
    // What of the net's copper stays (the track between the pads that
    // stayed and its via), and why it was not kept, when it is decided.
    assert!(
        log.contains("layout: reuse: prior copper offered on 1 net(s) (2 segments, 0 arcs, 1 vias"),
        "{log}"
    );
    assert!(
        log.contains("layout: reuse: fallback: native KiCad verification is disabled"),
        "{log}"
    );
    let verdict: serde_json::Value =
        serde_json::from_slice(&fs::read(destination.join("verdict.json")).unwrap()).unwrap();
    let attempt = &verdict["route_reuse"]["incremental"];
    assert_eq!(attempt["status"], "fallback", "{verdict}");
    assert_eq!(attempt["kept_poses"], 1);
    assert_eq!(attempt["replaced"][0]["part"], "J3");
    assert_eq!(attempt["replaced"][0]["why"], "J1 is now where it was");
    let moved = attempt["replaced"][0]["moved_mm"].as_f64().unwrap();
    assert!((moved - 1.2).abs() < 1.0e-6, "{moved}");
    assert_eq!(attempt["replaced"].as_array().unwrap().len(), 1);
    assert_eq!(attempt["reason"], "native KiCad verification is disabled");
    // The attempt's files are kept with the layout's; its input copy is gone.
    assert!(destination.join("reuse-attempt/placed").is_dir());
    assert!(!root.join("layout.reuse-input").exists());
    assert!(!root.join("layout.reuse-attempt").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn version_prints_the_version_the_commit_and_the_build_date() {
    let output = binary().arg("--version").output().unwrap();
    assert_eq!(code(&output), 0);
    let text = String::from_utf8(output.stdout).unwrap();
    // `pcb-maker 0.1.0 (<commit> <date>)`.
    let words: Vec<&str> = text.split_whitespace().collect();
    assert_eq!(words.len(), 4, "{text:?}");
    assert_eq!(words[0], "pcb-maker");
    assert_eq!(words[1], env!("CARGO_PKG_VERSION"));
    let commit = words[2].strip_prefix('(').expect("the commit in brackets");
    let date = words[3].strip_suffix(')').expect("the date in brackets");
    // The date is YYYY-MM-DD, the commit HEAD's (or "unknown" without git).
    assert!(
        date.len() == 10 && date.chars().filter(|c| *c == '-').count() == 2,
        "{text:?}"
    );
    let head = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string());
    match head {
        Some(head) => assert_eq!(commit, head),
        None => assert_eq!(commit, "unknown"),
    }
    assert_eq!(code(&binary().arg("-V").output().unwrap()), 0);
}

#[test]
fn usage_and_input_errors_exit_2_with_one_line() {
    let root = scratch("usage");
    let project = project(&root);
    let cases: Vec<Vec<String>> = vec![
        vec!["no-such-command".into()],
        vec!["route-kicad-board".into()],
        vec![
            "route-kicad-board".into(),
            root.join("missing").display().to_string(),
            "t".into(),
            root.join("out").display().to_string(),
        ],
        vec![
            "route-kicad-board".into(),
            project.display().to_string(),
            "nope".into(),
            root.join("out").display().to_string(),
        ],
        // The output directory exists.
        vec![
            "route-kicad-board".into(),
            project.display().to_string(),
            "t".into(),
            project.display().to_string(),
        ],
        vec![
            "layout-kicad-board".into(),
            project.display().to_string(),
            "t".into(),
            root.join("out").display().to_string(),
            "--bogus".into(),
        ],
        vec!["describe-kicad-board".into(), project.display().to_string()],
        // A board to take footprints from that is not there.
        vec![
            "import-kicad-netlist".into(),
            project.join("t.kicad_pcb").display().to_string(),
            root.join("import").display().to_string(),
            "t".into(),
            "--layers".into(),
            "2".into(),
            "--footprints-from".into(),
            root.join("missing.kicad_pcb").display().to_string(),
        ],
    ];
    for arguments in cases {
        let output = binary().args(&arguments).output().unwrap();
        assert_eq!(code(&output), 2, "{arguments:?}: {}", stderr(&output));
        assert_eq!(
            stderr(&output).lines().count(),
            1,
            "{arguments:?}: {}",
            stderr(&output)
        );
    }
    // An unreadable router config: nothing is written.
    fs::write(root.join("router.json"), "{not json").unwrap();
    let out = root.join("out");
    let output = binary()
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            &root.join("router.json").display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(!out.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_route_kicad_did_not_check_is_never_complete() {
    let root = scratch("route");
    let project = project(&root);
    let out = root.join("out");
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .env("PCB_ROUTER_SEED", "0")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            "auto",
        ])
        .output()
        .unwrap();
    // The router's count finds every connection made, but without KiCad's
    // check that is no pass: exit 1, router_complete_unverified.
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let verdict = verdict(&out.join("board-router.json"));
    assert_eq!(verdict["status"], "router_complete_unverified");
    assert_eq!(verdict["exit_code"], 1);
    assert_eq!(verdict["kicad_checked"], false);
    assert_eq!(verdict["kicad_unconnected_items"], serde_json::Value::Null);
    assert_eq!(verdict["clean_without_subtraction"], false);
    assert!(!verdict["reason"].as_str().unwrap().starts_with("complete"));
    let file: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(file, verdict);
    assert_eq!(verdict["open_connections"], 0);
    assert_eq!(verdict["cut"], serde_json::json!([]));
    assert!(verdict["work_seconds"].as_f64().is_some());
    // The reference's rates are applied whatever the machine measured
    // at the start; the measurement is recorded beside them.
    assert_eq!(verdict["work_rate_source"], "reference");
    assert_eq!(verdict["work_rate"], 3.15e6);
    assert_eq!(verdict["placer_work_rate"], 150e6);
    for measured in ["work_rate_measured", "placer_work_rate_measured"] {
        assert!(
            verdict[measured].as_f64().is_some_and(|rate| rate > 0.0),
            "{measured}"
        );
    }
    assert!(verdict["work_wall_ratio"].as_f64().is_some());
    assert!(
        stderr(&output).contains("work rate: "),
        "{}",
        stderr(&output)
    );
    assert!(
        verdict["outputs"]["board"]
            .as_str()
            .is_some_and(|path| Path::new(path).is_absolute() && Path::new(path).exists())
    );
    // The switches that were set, and what the run repaired.
    assert_eq!(verdict["environment"]["PCB_SKIP_NATIVE"], "1");
    assert_eq!(verdict["environment"]["PCB_ROUTER_SEED"], "0");
    // The build that judged it, as `--version` prints it.
    let version = String::from_utf8(binary().arg("--version").output().unwrap().stdout).unwrap();
    assert_eq!(
        verdict["environment"]["pcb_maker_version"]
            .as_str()
            .map(|v| format!("pcb-maker {v}\n")),
        Some(version)
    );
    assert_eq!(verdict["repairs"]["neck_tracks"], 0);
    assert!(verdict["repairs"]["pour_mode"].is_string());
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("board-router.json")).unwrap()).unwrap();
    assert_eq!(report["repairs"], verdict["repairs"]);
    // The ladder's ledger: every attempt judged, the one written marked.
    let attempts = report["attempts"].as_array().expect("attempts");
    assert!(!attempts.is_empty());
    assert_eq!(
        attempts
            .iter()
            .filter(|attempt| attempt["selected"] == true)
            .count(),
        1,
        "{attempts:?}"
    );
    assert!(attempts[0]["work_seconds"].as_f64().is_some());
    assert!(attempts[0]["grid_pitch_mm"].as_f64().is_some());
    fs::remove_dir_all(root).unwrap();
}

/// `inspect-routing-run` on a route's output whose board lost a track:
/// the pads' groups with their identities, KiCad's pair joined to them,
/// the rules with their sources, the reference's route, the ledger, and
/// access and cause unknown. Errors in the arguments exit 2.
#[test]
fn inspect_routing_run_names_the_groups_and_reconciles_the_counts() {
    let root = scratch("inspect");
    let project = project(&root);
    let run = root.join("run");
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .env("PCB_ROUTER_SEED", "0")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &run.display().to_string(),
            "auto",
        ])
        .output()
        .unwrap();
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    // The run's board without the track from the via to J3, J3's pad
    // with its uuid.
    let board = fs::read_to_string(project.join("t.kicad_pcb")).unwrap();
    let lines: Vec<&str> = board
        .lines()
        .filter(|line| !line.contains("(start 12 10) (end 18 10)"))
        .collect();
    assert_eq!(lines.len() + 1, board.lines().count(), "{board}");
    let board = lines.join("\n").replace(
        "(net \"/TARGET\")))\n  (segment",
        "(net \"/TARGET\") (uuid \"j3-pad-1\")))\n  (segment",
    ) + ")\n";
    assert!(board.contains("j3-pad-1"), "{board}");
    fs::write(run.join("t.kicad_pcb"), board).unwrap();
    fs::write(
        run.join("drc.json"),
        serde_json::json!({
            "violations": [],
            "unconnected_items": [{
                "description": "Missing connection between items",
                "severity": "error",
                "type": "unconnected_items",
                "items": [
                    {"description": "Via [/TARGET] on F.Cu - B.Cu", "pos": {"x": 12.0, "y": 10.0}, "uuid": "via-1"},
                    {"description": "Pad 1 [/TARGET] of J3 on F.Cu", "pos": {"x": 18.0, "y": 10.0}, "uuid": "j3-pad-1"}
                ]
            }]
        })
        .to_string(),
    )
    .unwrap();
    let report = root.join("diagnosis.json");
    let output = binary()
        .args([
            "inspect-routing-run",
            &run.display().to_string(),
            "--terminal",
            "J3:1",
            "--reference",
            &project.display().to_string(),
            "--output",
            &report.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let diagnosis: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&report).unwrap()).unwrap();
    assert_eq!(diagnosis["schema_version"], 1);
    assert_eq!(diagnosis["units"], "mm");
    let nets = diagnosis["nets"].as_array().unwrap();
    assert_eq!(nets.len(), 1);
    let net = &nets[0];
    let components = net["components"].as_array().unwrap();
    assert_eq!(components.len(), 2, "{net}");
    let alone = components
        .iter()
        .position(|component| component["pads"][0]["ref"] == "J3")
        .unwrap();
    assert_eq!(
        components[alone]["pads"][0],
        serde_json::json!({"ref": "J3", "number": "1", "uuid": "j3-pad-1", "at": [18.0, 10.0], "layers": ["F.Cu"]})
    );
    assert_eq!(components[alone]["largest"], false);
    assert_eq!(components[1 - alone]["pads"].as_array().unwrap().len(), 2);
    assert_eq!(net["terminal"]["component"], alone);
    assert_eq!(net["terminal"]["in_largest"], false);
    assert_eq!(net["counts"]["components"], 2);
    assert_eq!(net["counts"]["missing_links"], 1);
    assert_eq!(net["counts"]["native_pairs"], 1);
    assert!(
        net["counts"]["explanation"]
            .as_str()
            .unwrap()
            .contains("KiCad reports 1 unconnected pair")
    );
    // The pair's pad is in J3's group; the via in the group its copper
    // joins (the other one).
    assert_eq!(
        net["native_pairs"][0]["components"],
        serde_json::json!([1 - alone, alone])
    );
    assert_eq!(net["rules"]["track_width_mm"], 0.25);
    assert!(
        net["rules"]["project_minimums"]["track_width_source"]
            .as_str()
            .unwrap()
            .starts_with("KiCad's default min_track_width")
    );
    assert_eq!(
        net["rules"]["emitted_track_widths_mm"],
        serde_json::json!([0.25])
    );
    assert_eq!(net["reference"]["connected"], true);
    // The run's parts where the reference has them: its route is on this
    // placement.
    assert_eq!(net["reference"]["placement"], "this placement");
    assert_eq!(diagnosis["reference"]["placement"], "this placement");
    assert!(diagnosis["reference"]["evidence_for_this_placement"].is_null());
    assert_eq!(net["reference"]["vias"], 1);
    assert_eq!(
        net["reference"]["track_widths_mm"],
        serde_json::json!([0.25])
    );
    assert_eq!(net["copper"]["segments"], 2);
    assert_eq!(net["access"]["status"], "unknown");
    assert_eq!(net["cause"]["status"], "unknown");
    assert_eq!(diagnosis["checks"]["native"]["status"], "failed");
    assert_eq!(diagnosis["checks"]["native"]["unconnected_pairs"], 1);
    // The hot spots with their tiles' objects (none on a board this easy).
    assert!(diagnosis["hot_spots"].is_array(), "{diagnosis}");
    assert!(diagnosis["attempts"]["ledger"].is_array());
    assert!(diagnosis["attempts"]["selected"].is_object());
    // Without --output: the same JSON on stdout.
    let output = binary()
        .args([
            "inspect-routing-run",
            &run.display().to_string(),
            "--net",
            "/TARGET",
        ])
        .output()
        .unwrap();
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    let printed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed["nets"][0]["counts"]["components"], 2);
    for arguments in [
        vec![
            "inspect-routing-run".to_string(),
            root.join("missing").display().to_string(),
        ],
        vec![
            "inspect-routing-run".to_string(),
            project.display().to_string(),
        ],
        vec![
            "inspect-routing-run".to_string(),
            run.display().to_string(),
            "--terminal".to_string(),
            "J9:1".to_string(),
        ],
        vec![
            "inspect-routing-run".to_string(),
            run.display().to_string(),
            "--net".to_string(),
            "NOPE".to_string(),
        ],
    ] {
        let output = binary().args(&arguments).output().unwrap();
        assert_eq!(code(&output), 2, "{arguments:?}: {}", stderr(&output));
    }
    fs::remove_dir_all(root).unwrap();
}

/// The remapper trial's narrow-four control: a net class below the
/// board's minimum track width is refused before any work, unless the
/// file allows it; then the verdict warns and describe-kicad-board shows
/// the project's width and the class's.
#[test]
fn a_class_below_the_boards_minimum_is_refused_unless_allowed() {
    let root = scratch("below-minimum");
    let project = project(&root);
    let narrow = root.join("narrow.json");
    fs::write(
        &narrow,
        r#"{"net_classes": [{"name": "Narrow", "nets": ["/TARGET"], "track_width_mm": 0.15}]}"#,
    )
    .unwrap();
    let out = root.join("refused");
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            &narrow.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    let message = stderr(&output);
    assert!(
        message.contains("net_classes[Narrow] asks for track width 0.15 mm below the project's 0.2 mm (KiCad's default min_track_width"),
        "{message}"
    );
    assert!(message.contains("allow_below_project_minimum"), "{message}");
    assert!(!out.join("board-router.json").exists());
    let allowed = root.join("allowed.json");
    fs::write(
        &allowed,
        r#"{"allow_below_project_minimum": true, "net_classes": [{"name": "Narrow", "nets": ["/TARGET"], "track_width_mm": 0.15}]}"#,
    )
    .unwrap();
    let out = root.join("allowed");
    // --strip: the board's own 0.25 mm tracks go, the class routes.
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            &allowed.display().to_string(),
            "--strip",
        ])
        .output()
        .unwrap();
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let verdict = verdict(&out.join("board-router.json"));
    // Without kicad-cli (CI) a KiCad warning comes first; the override
    // warning must be among the next actions, not necessarily the first.
    assert!(
        verdict["next_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a.as_str().unwrap_or("").starts_with(
                "rules below the project's minimum (allow_below_project_minimum): net_classes[Narrow] asks for track width 0.15 mm"
            )),
        "{verdict}"
    );
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("board-router.json")).unwrap()).unwrap();
    assert_eq!(report["rules"]["overrides"][0]["requested_mm"], 0.15);
    assert_eq!(report["rules"]["overrides"][0]["project_minimum_mm"], 0.2);
    // The verdict says what became of it: asked for, the project's
    // minimum, routed with, written, KiCad's (not checked here).
    let outcome = &verdict["rule_overrides"][0];
    assert_eq!(outcome["source"], "net_classes[Narrow]", "{verdict}");
    assert_eq!(outcome["requested_mm"], 0.15);
    assert_eq!(outcome["project_minimum_mm"], 0.2);
    assert_eq!(outcome["routed_with_mm"], 0.15);
    assert_eq!(outcome["native_required_mm"], 0.2);
    assert_eq!(
        outcome["emitted_track_widths_mm"],
        serde_json::json!([0.15])
    );
    assert!(
        outcome["emitted_below_minimum"].as_u64().unwrap() > 0,
        "{outcome}"
    );
    assert_eq!(outcome["native_findings"], serde_json::Value::Null);
    let described = binary()
        .args(["describe-kicad-board", &out.display().to_string(), "t"])
        .output()
        .unwrap();
    assert_eq!(code(&described), 0, "{}", stderr(&described));
    let described: serde_json::Value = serde_json::from_slice(&described.stdout).unwrap();
    let net = described["nets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|net| net["name"] == "TARGET" || net["name"] == "/TARGET")
        .unwrap()
        .clone();
    assert_eq!(net["track_width_mm"], 0.2, "{net}");
    assert_eq!(net["class_track_width_mm"], 0.15, "{net}");
    fs::remove_dir_all(root).unwrap();
}

/// The remapper trial ran inspect-kicad-terminal-access and
/// inspect-kicad-routing-cut, removed since: they name what replaces them
/// (exit 2), with or without --help.
#[test]
fn a_removed_diagnostic_names_its_replacement() {
    for arguments in [
        vec![
            "inspect-kicad-terminal-access",
            "board.kicad_pcb",
            "QSPI_SCLK",
            "out.json",
        ],
        vec!["inspect-kicad-routing-cut", "--help"],
        vec!["help", "inspect-kicad-routing-cut"],
    ] {
        let output = binary().args(&arguments).output().unwrap();
        assert_eq!(code(&output), 2, "{arguments:?}: {}", stderr(&output));
        let message = stderr(&output);
        assert!(message.contains("was removed on 2026-10-21"), "{message}");
        assert!(
            message.contains("inspect-routing-run <run-dir> --terminal REF:PAD"),
            "{message}"
        );
        assert!(message.contains("arcs"), "{message}");
    }
}

/// The remapper trial's board has eight lines and eight arcs on Edge.Cuts,
/// which the removed grid router's diagnostics refused while the router
/// read it. The commands an agent inspects with now share the router's
/// outline lowering: on the three-pad board with round corners (radius
/// 2 mm, lines and arcs as KiCad writes them) they all run, describe's
/// outline follows the arcs, and the removed commands name their
/// replacement rather than the outline.
#[test]
fn the_diagnostic_commands_read_an_outline_with_arcs() {
    let root = scratch("arc-outline");
    let project = project(&root);
    let board = project.join("t.kicad_pcb");
    let text = fs::read_to_string(&board).unwrap();
    let rect = "(gr_rect (start 0 0) (end 20 20) (stroke (width 0.05) (type default)) (layer \"Edge.Cuts\"))";
    assert!(text.contains(rect));
    let edge = "(stroke (width 0.05) (type default)) (layer \"Edge.Cuts\"))";
    let (near, far) = (0.585786, 19.414214);
    let rounded = [
        format!("(gr_line (start 2 0) (end 18 0) {edge}"),
        format!("(gr_arc (start 18 0) (mid {far} {near}) (end 20 2) {edge}"),
        format!("(gr_line (start 20 2) (end 20 18) {edge}"),
        format!("(gr_arc (start 20 18) (mid {far} {far}) (end 18 20) {edge}"),
        format!("(gr_line (start 18 20) (end 2 20) {edge}"),
        format!("(gr_arc (start 2 20) (mid {near} {far}) (end 0 18) {edge}"),
        format!("(gr_line (start 0 18) (end 0 2) {edge}"),
        format!("(gr_arc (start 0 2) (mid {near} {near}) (end 2 0) {edge}"),
    ]
    .join("\n  ");
    fs::write(&board, text.replace(rect, &rounded)).unwrap();
    let json = |output: &Output| -> serde_json::Value {
        assert_eq!(code(output), 0, "{}", stderr(output));
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let described = json(
        &binary()
            .args(["describe-kicad-board", &project.display().to_string(), "t"])
            .output()
            .unwrap(),
    );
    let outline = &described["outline"];
    assert_eq!(outline["from_footprints"], false, "{outline}");
    assert!((outline["width"].as_f64().unwrap() - 20.0).abs() < 1.0e-6);
    assert!((outline["height"].as_f64().unwrap() - 20.0).abs() < 1.0e-6);
    // The arcs as segments: more than the rectangle's corners, none of
    // them at a corner the round edge cuts off.
    let points = outline["points"].as_array().unwrap();
    assert!(points.len() > 8, "{outline}");
    assert!(
        points.iter().all(|point| {
            let [x, y] = [point[0].as_f64().unwrap(), point[1].as_f64().unwrap()];
            x.min(20.0 - x) + y.min(20.0 - y) > 0.5
        }),
        "{outline}"
    );
    let path = board.display().to_string();
    for command in ["inspect-kicad-board", "inspect-kicad-connections"] {
        json(&binary().args([command, &path]).output().unwrap());
    }
    json(
        &binary()
            .args(["score-kicad-board", &project.display().to_string(), "t"])
            .output()
            .unwrap(),
    );
    // A route of it, and inspect-routing-run on the result.
    let run = root.join("run");
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .env("PCB_ROUTER_SEED", "0")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &run.display().to_string(),
            "auto",
            "--strip",
        ])
        .output()
        .unwrap();
    assert!(
        matches!(code(&output), 0 | 1),
        "{}: {}",
        code(&output),
        stderr(&output)
    );
    let diagnosis = json(
        &binary()
            .args([
                "inspect-routing-run",
                &run.display().to_string(),
                "--terminal",
                "J3:1",
            ])
            .output()
            .unwrap(),
    );
    let net = &diagnosis["nets"][0];
    assert_eq!(net["components"].as_array().unwrap().len(), 1, "{net}");
    assert_eq!(net["counts"]["missing_links"], 0, "{net}");
    // The removed diagnostics on this board: their replacement, not an
    // outline error.
    for command in ["inspect-kicad-terminal-access", "inspect-kicad-routing-cut"] {
        let output = binary()
            .args([command, &path, "/TARGET", "out.json"])
            .output()
            .unwrap();
        assert_eq!(code(&output), 2, "{command}: {}", stderr(&output));
        let message = stderr(&output);
        assert!(message.contains("inspect-routing-run"), "{message}");
        assert!(!message.contains("gr_rect or an unambiguous"), "{message}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_pinned_work_rate_is_applied_and_recorded() {
    let root = scratch("rate");
    let project = project(&root);
    let route = |out: &Path, rate: Option<&str>, config: &str| {
        let mut command = binary();
        command.env("PCB_SKIP_NATIVE", "1");
        if let Some(rate) = rate {
            command.env("PCB_WORK_RATE", rate);
        }
        command
            .args([
                "route-kicad-board",
                &project.display().to_string(),
                "t",
                &out.display().to_string(),
                config,
            ])
            .output()
            .unwrap()
    };
    // The variable: both rates as given, the measurement beside them.
    let out = root.join("variable");
    let output = route(&out, Some("3.15e6,150e6"), "auto");
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let judged = verdict(&out.join("board-router.json"));
    assert_eq!(judged["work_rate"], 3.15e6);
    assert_eq!(judged["placer_work_rate"], 150.0e6);
    assert_eq!(judged["work_rate_source"], "PCB_WORK_RATE");
    assert!(
        judged["work_rate_measured"]
            .as_f64()
            .is_some_and(|rate| rate > 0.0)
    );
    assert_eq!(judged["environment"]["PCB_WORK_RATE"], "3.15e6,150e6");
    // The router settings, the placer's rate scaled as the search's.
    let config = root.join("router.json");
    fs::write(
        &config,
        r#"{"work_rate": 1.575e6, "skip_native_verification": true}"#,
    )
    .unwrap();
    let out = root.join("config");
    let output = route(&out, None, &config.display().to_string());
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let judged = verdict(&out.join("board-router.json"));
    assert_eq!(judged["work_rate"], 1.575e6);
    assert_eq!(judged["placer_work_rate"], 75.0e6);
    assert_eq!(judged["work_rate_source"], "config");
    // A rate that is no rate is the input's error.
    let out = root.join("bad");
    let output = route(&out, Some("fast"), "auto");
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("PCB_WORK_RATE"),
        "{}",
        stderr(&output)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn with_kicads_check_the_exit_code_is_the_verdicts() {
    if !Command::new("kicad-cli")
        .arg("version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        eprintln!("skipping: kicad-cli is unavailable");
        return;
    }
    let root = scratch("native");
    let project = project(&root);
    let out = root.join("out");
    let output = binary()
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            "auto",
        ])
        .output()
        .unwrap();
    let verdict = verdict(&out.join("board-router.json"));
    assert_eq!(
        verdict["exit_code"].as_i64(),
        Some(code(&output) as i64),
        "{}",
        stderr(&output)
    );
    assert_eq!(verdict["kicad_unconnected_items"], 0);
    assert_eq!(verdict["kicad_checked"], true);
    assert!(verdict["new_findings_strict"].is_object());
    assert!(verdict["clean_without_subtraction"].is_boolean());
    assert!(verdict["outputs"]["drc"].as_str().is_some());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_panic_exits_4_with_one_line_and_a_report() {
    let root = scratch("panic");
    let project = project(&root);
    let out = root.join("out");
    // KiCad's check off: the run starts without kicad-cli too.
    let output = binary()
        .env("PCB_MAKER_TEST_PANIC", "1")
        .env("PCB_SKIP_NATIVE", "1")
        .env_remove("RUST_BACKTRACE")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            "auto",
        ])
        .output()
        .unwrap();
    assert_eq!(code(&output), 4);
    // One line besides the work rates' (measured before the run starts).
    let text = stderr(&output);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.starts_with("work rate: "))
        .collect();
    assert_eq!(lines.len(), 1, "{text}");
    assert!(text.contains("PCB_MAKER_TEST_PANIC"), "{text}");
    assert!(!out.join("board-router.json").exists());
    let verdict: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(verdict["status"], "internal_error");
    assert_eq!(verdict["exit_code"], 4);
    assert!(
        verdict["error"]
            .as_str()
            .is_some_and(|error| error.contains("panic"))
    );
    fs::remove_dir_all(root).unwrap();
}

/// The ladder's fault isolation (`PCB_MAKER_TEST_PANIC_ATTEMPT`): a panic
/// in the first rung is recorded and the finer pitch's rung gives the
/// board; the run is no internal error.
#[test]
fn a_panic_in_one_attempt_keeps_the_ladder_going() {
    let root = scratch("attempt-panic");
    let project = project(&root);
    let out = root.join("out");
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .env("PCB_ROUTER_SEED", "0")
        .env("PCB_MAKER_TEST_PANIC_ATTEMPT", "rung")
        .env_remove("RUST_BACKTRACE")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            "auto",
        ])
        .output()
        .unwrap();
    let text = stderr(&output);
    assert_eq!(code(&output), 1, "{text}");
    assert!(
        text.contains("failed (panic: PCB_MAKER_TEST_PANIC_ATTEMPT"),
        "{text}"
    );
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("board-router.json")).unwrap()).unwrap();
    let failed = report["attempts_failed"]
        .as_array()
        .expect("attempts_failed");
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(
        failed[0]
            .as_str()
            .is_some_and(|failure| failure.starts_with("the rung pours=")
                && failure.contains("pitch=regular: panic: PCB_MAKER_TEST_PANIC_ATTEMPT")),
        "{failed:?}"
    );
    // The board is the finer lattice's.
    assert!(report["grid_pitch_mm"].as_f64().unwrap() < 0.1);
    let verdict = &report["verdict"];
    assert_eq!(verdict["status"], "router_complete_unverified");
    assert!(
        verdict["next_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|action| action.as_str().is_some_and(
                |action| action.starts_with("1 attempts of the router's ladder failed")
            )),
        "{verdict}"
    );
    assert_eq!(
        verdict["environment"]["PCB_MAKER_TEST_PANIC_ATTEMPT"],
        "rung"
    );
    fs::remove_dir_all(root).unwrap();
}

/// Every attempt panicking leaves no board: exit 4, the failures named.
#[test]
fn every_attempt_panicking_exits_4() {
    let root = scratch("attempts-panic");
    let project = project(&root);
    let out = root.join("out");
    let output = binary()
        .env("PCB_SKIP_NATIVE", "1")
        .env("PCB_MAKER_TEST_PANIC_ATTEMPT", "rung:all")
        .env_remove("RUST_BACKTRACE")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            "auto",
        ])
        .output()
        .unwrap();
    let text = stderr(&output);
    assert_eq!(code(&output), 4, "{text}");
    let verdict: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(verdict["status"], "internal_error");
    assert!(
        verdict["error"].as_str().is_some_and(
            |error| error.contains("no attempt of the ladder produced a board: 3 failed")
        ),
        "{verdict}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_closed_stdout_ends_quietly_with_exit_0() {
    // `pcb-maker --help | head -1`: the reader closes the pipe early.
    let mut child = binary()
        .arg("--help")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert_eq!(code(&output), 0, "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
}

/// A fake kicad-cli on the PATH that writes `report` for any DRC and
/// counts its DRC runs in `<directory>/runs`.
#[cfg(unix)]
fn fake_kicad(directory: &Path, report: &serde_json::Value, exit: u8) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = directory.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let program = bin.join("kicad-cli");
    let runs = directory.join("runs");
    fs::write(
        &program,
        format!(
            "#!/bin/sh\nif [ \"$1\" = version ]; then echo 10.0.7; exit 0; fi\necho run >> {}\nwhile [ \"$#\" -gt 0 ]; do\n  if [ \"$1\" = --output ]; then\n    shift\n    cat > \"$1\" <<'REPORT'\n{report}\nREPORT\n    exit {exit}\n  fi\n  shift\ndone\nexit 99\n",
            runs.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    bin
}

#[test]
#[cfg(unix)]
fn drc_exits_by_the_findings_that_count_and_caches_the_report() {
    use serde_json::json;
    let root = scratch("drc");
    let project = project(&root);
    let finding = |kind: &str, severity: &str| json!({"type": kind, "description": kind, "severity": severity, "items": []});
    let report = |violations: serde_json::Value, unconnected: serde_json::Value| {
        json!({"$schema": "https://schemas.kicad.org/drc.v1.json", "source": "t.kicad_pcb", "date": "2026-10-14T12:00:00",
               "kicad_version": "10.0.7", "coordinate_units": "mm", "included_severities": ["error", "warning", "exclusion"],
               "violations": violations, "unconnected_items": unconnected, "schematic_parity": []})
    };
    let cases = [
        ("clean", report(json!([]), json!([])), 0, 0),
        (
            "warnings and cosmetic errors only",
            report(
                json!([
                    finding("clearance", "warning"),
                    finding("silk_overlap", "error")
                ]),
                json!([]),
            ),
            0,
            0,
        ),
        (
            "an error",
            report(json!([finding("clearance", "error")]), json!([])),
            0,
            1,
        ),
        (
            "an unconnected item",
            report(json!([]), json!([finding("unconnected_items", "error")])),
            0,
            1,
        ),
        ("kicad-cli fails", report(json!([]), json!([])), 1, 4),
    ];
    for (index, (name, contents, fake_exit, expected)) in cases.into_iter().enumerate() {
        let case = root.join(format!("case-{index}"));
        let bin = fake_kicad(&case, &contents, fake_exit);
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = case.join("reports/drc.json");
        let run = || {
            binary()
                .env("PATH", &path)
                .env("PCB_MAKER_CACHE_DIR", case.join("cache"))
                .env_remove("PCB_MAKER_NO_CACHE")
                .args([
                    "drc-kicad-board",
                    &project.display().to_string(),
                    "t",
                    &out.display().to_string(),
                ])
                .output()
                .unwrap()
        };
        let output = run();
        assert_eq!(code(&output), expected, "{name}: {}", stderr(&output));
        if expected == 4 {
            assert_eq!(
                stderr(&output).lines().count(),
                1,
                "{name}: {}",
                stderr(&output)
            );
            assert!(!out.exists(), "{name}");
            continue;
        }
        let written: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(written, contents, "{name}");
        // The second check of the same board comes from the cache.
        let again = run();
        assert_eq!(code(&again), expected, "{name}");
        assert!(
            String::from_utf8_lossy(&again.stdout).contains("drc_cache: {calls 1, hits 1}"),
            "{name}"
        );
        assert_eq!(
            fs::read_to_string(case.join("runs"))
                .unwrap()
                .lines()
                .count(),
            1,
            "{name}"
        );
        assert!(
            !out.with_extension("project").exists(),
            "{name}: the scratch copy is gone"
        );
    }
    // Usage and input errors.
    let missing = root.join("missing").display().to_string();
    for arguments in [
        vec!["drc-kicad-board".to_string()],
        vec![
            "drc-kicad-board".into(),
            project.display().to_string(),
            "t".into(),
        ],
        vec![
            "drc-kicad-board".into(),
            missing,
            "t".into(),
            "r.json".into(),
        ],
        vec![
            "drc-kicad-board".into(),
            project.display().to_string(),
            "nope".into(),
            "r.json".into(),
        ],
        vec![
            "drc-kicad-board".into(),
            project.display().to_string(),
            "t".into(),
            "r.json".into(),
            "--bogus".into(),
        ],
    ] {
        let output = binary().args(&arguments).output().unwrap();
        assert_eq!(code(&output), 2, "{arguments:?}: {}", stderr(&output));
        assert_eq!(
            stderr(&output).lines().count(),
            1,
            "{arguments:?}: {}",
            stderr(&output)
        );
    }
    let output = binary()
        .args(["drc-kicad-board", "--help"])
        .output()
        .unwrap();
    assert_eq!(code(&output), 0);
    assert!(String::from_utf8_lossy(&output.stdout).contains("usage: pcb-maker drc-kicad-board "));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn local_open_repair_keeps_the_cross_gap_open_on_the_panel() {
    if !Command::new("kicad-cli")
        .arg("version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        eprintln!("skipping native panel repair: kicad-cli is unavailable");
        return;
    }
    let root = scratch("local-open-repair-panel");
    let outline = |geometry: &str| {
        format!(r#"({geometry} (stroke (width 0.05) (type default)) (layer "Edge.Cuts"))"#)
    };
    let tab = outline(
        "gr_poly (pts (xy 0 0) (xy 12 0) (xy 12 4.5) (xy 15 4.5) (xy 15 0) (xy 27 0) (xy 27 10) (xy 15 10) (xy 15 5.5) (xy 12 5.5) (xy 12 10) (xy 0 10)) (fill none)",
    );
    let rectangle = outline("gr_rect (start 0 0) (end 27 10)");
    for (name, outline, panel) in [("tab", tab, true), ("rectangle", rectangle, false)] {
        let source = root.join(name);
        fs::create_dir(&source).unwrap();
        let path = source.join("board.kicad_pcb");
        let mut board = format!(
            r#"(kicad_pcb (version 20241229) (generator "pcbnew")
  (general (thickness 1.6)) (paper "A4")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
  {outline}
"#
        );
        for (index, x) in [3, 8, 22].into_iter().enumerate() {
            // On the panel the right board is a copy of the left (its J0
            // repeats the left's): what makes the 1 mm neck a tab.
            let reference = if panel && index == 2 { 0 } else { index };
            board.push_str(&format!(
                r#"  (footprint "test" (layer "F.Cu") (at {x} 5)
    (uuid "1b0aa000-13dd-462e-9898-234e65f5ff0{index}")
    (property "Reference" "J{reference}" (at 0 -2) (layer "F.SilkS")
      (effects (font (size 1 1) (thickness 0.15))))
    (pad "1" smd circle (at 0 0) (size 1 1) (layers "F.Cu") (net "/TARGET")
      (uuid "ef2ff1e8-13dd-462e-9898-234e65f5ff0{index}")))
"#
            ));
        }
        board.push_str(")\n");
        fs::write(&path, &board).unwrap();
        fs::write(source.join("board.kicad_pro"), "{}\n").unwrap();
        let output_dir = root.join(format!("{name}-repaired"));
        let output = binary()
            .env("PCB_MAKER_CACHE_DIR", root.join("cache"))
            .arg("repair-kicad-opens")
            .arg(&source)
            .args(["board", "--local"])
            .arg(&output_dir)
            .args(["--net", "/TARGET"])
            .output()
            .unwrap();
        assert_eq!(
            code(&output),
            0,
            "{}\n{}",
            stderr(&output),
            String::from_utf8_lossy(&output.stdout)
        );
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(output_dir.join("open-repair.json")).unwrap())
                .unwrap();
        assert_eq!(report["status"], "improved");
        assert_eq!(report["drc_refilled_zones"], false);
        assert_eq!(report["opens_before"], if panel { 1 } else { 2 });
        assert_eq!(report["opens_after"], 0);
        if panel {
            assert_eq!(report["panel_before"]["excluded_across"], 1);
            assert_eq!(report["panel_after"]["excluded_across"], 1);
            assert_eq!(report["panel_before"]["raw_opens"], 2);
            assert_eq!(report["panel_after"]["raw_opens"], 1);
            assert_eq!(report["panel_after"]["pieces"][0]["opens"], 0);
            assert_eq!(report["panel_after"]["pieces"][1]["opens"], 0);
            assert_eq!(report["trials"][0]["panel_piece"], 1);
        } else {
            assert!(report.get("panel_before").is_none());
            assert!(report.get("panel_after").is_none());
            for (net, expected_opens) in [("/TARGET", 0), ("/OTHER", 2)] {
                let selected = root.join(format!("donor-{expected_opens}-opens"));
                let run = binary()
                    .env("PCB_MAKER_CACHE_DIR", root.join("cache"))
                    .arg("repair-kicad-opens")
                    .arg(&source)
                    .arg("board")
                    .arg(output_dir.join("board.kicad_pcb"))
                    .arg(&selected)
                    .args(["--net", net])
                    .output()
                    .unwrap();
                assert_eq!(
                    code(&run),
                    i32::from(expected_opens > 0),
                    "{}",
                    stderr(&run)
                );
                let evidence: serde_json::Value =
                    serde_json::from_slice(&fs::read(selected.join("open-repair.json")).unwrap())
                        .unwrap();
                assert_eq!(evidence["requested_nets"], serde_json::json!([net]));
                assert_eq!(evidence["opens_after"], expected_opens);
                if expected_opens > 0 {
                    assert_eq!(
                        fs::read_to_string(selected.join("board.kicad_pcb")).unwrap(),
                        board
                    );
                }
            }
        }
        assert_eq!(fs::read_to_string(path).unwrap(), board);
        assert!(
            fs::read_to_string(output_dir.join("board.kicad_pcb"))
                .unwrap()
                .starts_with(board.strip_suffix(")\n").unwrap())
        );
        assert_eq!(
            fs::read_to_string(output_dir.join("board.kicad_pro")).unwrap(),
            "{}\n"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_island_stitch_refuses_reports_that_collide_with_the_board_or_repair() {
    let root = scratch("zone-stitch-paths");
    let project = project(&root);
    let board = project.join("t.kicad_pcb");
    let settings = project.join("t.kicad_pro");
    let schematic = project.join("t.kicad_sch");
    let child = project.join("sheets/child.kicad_sch");
    let tables = [project.join("fp-lib-table"), project.join("sym-lib-table")];
    let original = fs::read(&board).unwrap();
    fs::write(&settings, "{}").unwrap();
    fs::create_dir_all(child.parent().unwrap()).unwrap();
    for input in [&schematic, &child, &tables[0], &tables[1]] {
        fs::write(input, "project input").unwrap();
    }
    let occupied_scratch = root.join("occupied.project");
    fs::create_dir(&occupied_scratch).unwrap();
    fs::write(occupied_scratch.join("input"), "kept").unwrap();
    let repair = root.join("repaired");
    for (report, message) in [
        (repair.join("drc.json"), "beside the repair output"),
        (repair.join("../drc.json"), "beside the repair output"),
        (board.clone(), "would replace a project input file"),
        (settings.clone(), "would replace a project input file"),
        (schematic.clone(), "would replace a project input file"),
        (child.clone(), "would replace a project input file"),
        (tables[0].clone(), "would replace a project input file"),
        (tables[1].clone(), "would replace a project input file"),
        (root.join("occupied.json"), "temporary project path"),
    ] {
        let output = binary()
            .env("PATH", "")
            .arg("drc-kicad-board")
            .arg(&project)
            .arg("t")
            .arg(report)
            .arg("--stitch-zone-island")
            .arg(&repair)
            .output()
            .unwrap();
        assert_eq!(code(&output), 2, "{}", stderr(&output));
        assert!(stderr(&output).contains(message), "{}", stderr(&output));
        assert!(!repair.exists());
        assert_eq!(fs::read(&board).unwrap(), original);
        assert_eq!(fs::read_to_string(&settings).unwrap(), "{}");
        for input in [&schematic, &child, &tables[0], &tables[1]] {
            assert_eq!(fs::read_to_string(input).unwrap(), "project input");
        }
        assert_eq!(
            fs::read_to_string(occupied_scratch.join("input")).unwrap(),
            "kept"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn an_island_stitch_accepts_relative_report_and_output_paths() {
    let root = scratch("zone-stitch-relative-paths");
    let project = project(&root);
    let bin = fake_kicad(&root, &drc_report(serde_json::json!([])), 0);
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    fs::create_dir(root.join("results")).unwrap();
    for (report, repair) in [
        ("before.json", "repaired"),
        ("reports/before.json", "results/repaired"),
    ] {
        let output = binary()
            .current_dir(&root)
            .env("PATH", &path)
            .env("PCB_MAKER_CACHE_DIR", root.join("cache"))
            .args(["drc-kicad-board"])
            .arg(&project)
            .args(["t", report, "--stitch-zone-island", repair])
            .output()
            .unwrap();
        assert_eq!(code(&output), 0, "{report}: {}", stderr(&output));
        assert!(root.join(report).is_file());
        assert!(!root.join(repair).exists());
    }
    fs::remove_dir_all(root).unwrap();
}

/// A DRC report of the test board (`t.kicad_pcb`) with `violations`.
#[cfg(unix)]
fn drc_report(violations: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"$schema": "https://schemas.kicad.org/drc.v1.json", "source": "t.kicad_pcb",
        "date": "2026-10-21T12:00:00", "kicad_version": "10.0.7", "coordinate_units": "mm",
        "included_severities": ["error", "warning", "exclusion"], "violations": violations,
        "unconnected_items": [], "schematic_parity": []})
}

#[test]
#[cfg(unix)]
fn a_natively_connected_kept_board_preserves_its_bytes_and_reports_stored_connectivity() {
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    let root = scratch("native-kept-plane");
    let source = project(&root);
    let board = source.join("t.kicad_pcb");
    fs::write(source.join("t.kicad_pro"), "{}").unwrap();
    let original = fs::read_to_string(&board).unwrap();
    let mut refilled = drc_report(json!([]));
    refilled["ignored_checks"] = json!([]);
    let mut unfilled = refilled.clone();
    unfilled["unconnected_items"] = json!([{
        "type":"unconnected_items", "severity":"error",
        "description":"Missing connection between items", "items":[]
    }]);
    let checker = root.join("kicad-cli");
    fs::write(
        &checker,
        format!(
            r#"#!/bin/sh
if [ "$1" = version ]; then echo 10.0.7; exit 0; fi
all=no
refill=no
while [ "$#" -gt 0 ]; do
  case "$1" in
    --all-track-errors) all=yes ;;
    --refill-zones) refill=yes ;;
    --save-board) exit 11 ;;
    --output) shift; report="$1"; board="$2"; break ;;
  esac
  shift
done
[ "$all" = yes ] || exit 12
if [ "$refill" = yes ] && [ -n "$PCB_TEST_TAKES_ROUTE_OUTPUT" ]; then
  mkdir "$PCB_TEST_TAKES_ROUTE_OUTPUT" || exit 13
  printf 'another invocation' > "$PCB_TEST_TAKES_ROUTE_OUTPUT/verdict.json"
fi
if [ "$refill" = yes ] || grep -q filled_polygon "$board"; then
  cat > "$report" <<'REFILLED'
{refilled}
REFILLED
else
  cat > "$report" <<'UNFILLED'
{unfilled}
UNFILLED
fi
"#
        ),
    )
    .unwrap();
    fs::set_permissions(&checker, fs::Permissions::from_mode(0o700)).unwrap();

    for (case, stored_open_items) in [("stored", 0), ("refill_only", 1), ("concurrent", 0)] {
        let points = "(pts (xy 1 1) (xy 19 1) (xy 19 19) (xy 1 19))";
        let fill = if stored_open_items == 0 {
            format!("(filled_polygon (layer \"B.Cu\") {points})")
        } else {
            String::new()
        };
        let input = format!(
            "{}\n  (zone (net \"/TARGET\") (layer \"B.Cu\") (polygon {points}) {fill}))\n",
            original.trim_end().strip_suffix(')').unwrap()
        );
        fs::write(&board, &input).unwrap();
        let destination = root.join(case);
        let mut command = binary();
        command.env_remove("PCB_TEST_TAKES_ROUTE_OUTPUT");
        if case == "concurrent" {
            command.env("PCB_TEST_TAKES_ROUTE_OUTPUT", &destination);
        }
        let output = command
            .env("PCB_KICAD_CLI", &checker)
            .env_remove("PCB_SKIP_NATIVE")
            .arg("route-kicad-board")
            .arg(&source)
            .arg("t")
            .arg(&destination)
            .args(["auto", "--reference", "none"])
            .output()
            .unwrap();
        assert_eq!(fs::read_to_string(&board).unwrap(), input);
        if case == "concurrent" {
            assert_eq!(code(&output), 2, "{}", stderr(&output));
            assert_eq!(
                fs::read_to_string(destination.join("verdict.json")).unwrap(),
                "another invocation"
            );
            assert!(!destination.join("t.kicad_pcb").exists());
            continue;
        }
        assert_eq!(code(&output), 0, "{}", stderr(&output));
        assert_eq!(
            fs::read_to_string(destination.join("t.kicad_pcb")).unwrap(),
            input
        );
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(destination.join("verdict.json")).unwrap()).unwrap();
        let evidence = &report["input_connectivity"];
        assert_eq!(evidence["status"], "unchanged");
        assert_eq!(evidence["refilled_open_items"], 0);
        assert_eq!(evidence["stored_open_items"], stored_open_items);
        assert_eq!(evidence.get("retry_argv").is_some(), stored_open_items != 0);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn a_fill_handoff_reopens_the_saved_bytes_before_publishing() {
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    let root = scratch("save-filled");
    let project = project(&root);
    let board = project.join("t.kicad_pcb");
    let original = fs::read(&board).unwrap();
    for (name, content) in [
        ("t.kicad_pro", "{}"),
        ("t.kicad_dru", "(version 1)"),
        ("t.kicad_sch", "(kicad_sch)"),
        ("sheets/child.kicad_sch", "(kicad_sch)"),
        ("parts.pretty/Part.kicad_mod", "(footprint Part)"),
        ("drc.json", "old report"),
        ("verdict.json", "old verdict"),
    ] {
        let file = project.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    let cli = root.join("kicad-cli");
    fs::write(
        &cli,
        r#"#!/bin/sh
if [ "$1" = version ]; then echo 10.0.8; exit 0; fi
parity=no
refill=no
save=no
while [ "$#" -gt 0 ]; do
  case "$1" in
    --schematic-parity) parity=yes ;;
    --refill-zones) refill=yes ;;
    --save-board) save=yes ;;
    --output) shift; report="$1"; input="$2"; break ;;
  esac
  shift
done
[ "$parity" = yes ] && [ "$refill" = "$save" ] || exit 55
if [ "$save" = yes ]; then
  printf '\n' >> "$input"
  cp "$PCB_TEST_FILL/refilled.json" "$report"
  [ "$PCB_TEST_FILL_CONFIRM" = yes ] && echo 'Saved board'
elif cmp -s "$input" "$PCB_TEST_FILL_SOURCE"; then
  cp "$PCB_TEST_FILL/before.json" "$report"
else
  cp "$PCB_TEST_FILL/reopened.json" "$report"
fi
if grep -q 'net_conflict' "$report"; then
  echo 'Found 1 schematic parity issues'
else
  echo 'Found 0 schematic parity issues'
fi
"#,
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    for (name, expected, confirm) in [
        ("clean", 0, "yes"),
        ("inherited", 1, "yes"),
        ("different", 4, "yes"),
        ("malformed", 4, "yes"),
        ("unconfirmed", 4, "no"),
    ] {
        let data = root.join(name);
        fs::create_dir(&data).unwrap();
        let mut refilled = drc_report(json!([]));
        if name == "inherited" {
            refilled["schematic_parity"] = json!([{"type": "net_conflict", "description": "existing", "severity": "error", "items": []}]);
        }
        let mut before = refilled.clone();
        before["unconnected_items"] = json!([{"type": "unconnected_items", "description": "old fill", "severity": "error", "items": []}]);
        let mut reopened = refilled.clone();
        match name {
            "different" => reopened["unconnected_items"] = before["unconnected_items"].clone(),
            "malformed" => reopened["unconnected_items"] = json!([{"type": "unconnected_items"}]),
            _ => (),
        }
        for (kind, report) in [
            ("before.json", before),
            ("refilled.json", refilled),
            ("reopened.json", reopened),
        ] {
            fs::write(data.join(kind), report.to_string()).unwrap();
        }
        let report = format!("{name}/report.json");
        let output = format!("{name}/new/filled");
        let child = binary()
            .current_dir(&root)
            .env("PCB_KICAD_CLI", &cli)
            .env("PCB_MAKER_LEDGER", "off")
            .env("PCB_TEST_FILL", &data)
            .env("PCB_TEST_FILL_SOURCE", &board)
            .env("PCB_TEST_FILL_CONFIRM", confirm)
            .arg("drc-kicad-board")
            .arg(&project)
            .args(["t", &report, "--save-filled", &output])
            .output()
            .unwrap();
        assert_eq!(code(&child), expected, "{name}: {}", stderr(&child));
        let output = root.join(output);
        assert_eq!(fs::read(&board).unwrap(), original);
        if expected == 4 {
            assert!(!output.exists());
            assert!(!root.join(report).exists());
            assert_eq!(fs::read_dir(output.parent().unwrap()).unwrap().count(), 0);
            continue;
        }
        assert!(root.join(report).is_file());
        assert_ne!(fs::read(output.join("t.kicad_pcb")).unwrap(), original);
        for name in [
            "t.kicad_pro",
            "t.kicad_dru",
            "t.kicad_sch",
            "sheets/child.kicad_sch",
            "parts.pretty/Part.kicad_mod",
        ] {
            assert_eq!(
                fs::read(output.join(name)).unwrap(),
                fs::read(project.join(name)).unwrap()
            );
        }
        assert!(!output.join("verdict.json").exists());
        let summary: serde_json::Value =
            serde_json::from_slice(&fs::read(output.join("fill-handoff.json")).unwrap()).unwrap();
        assert_eq!(summary["source_as_stored"]["opens"], 1);
        assert_eq!(summary["saved_as_stored"]["opens"], 0);
        assert_eq!(summary["schematic_parity_checked"], true);
        if expected == 1 {
            assert_eq!(
                summary["inherited_findings"]["schematic_parity"]["net_conflict"],
                1
            );
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_fill_handoff_refuses_output_paths_that_would_touch_the_source() {
    let root = scratch("save-filled-paths");
    let project = project(&root);
    let board = project.join("t.kicad_pcb");
    let original = fs::read(&board).unwrap();
    let fill = root.join("fill");
    for (report, output) in [
        (board.clone(), fill.clone()),
        (root.join("report.json"), project.join("fill")),
        (fill.join("report.json"), fill.clone()),
    ] {
        let child = binary()
            .env("PATH", "")
            .arg("drc-kicad-board")
            .arg(&project)
            .arg("t")
            .arg(report)
            .arg("--save-filled")
            .arg(output)
            .output()
            .unwrap();
        assert_eq!(code(&child), 2, "{}", stderr(&child));
    }
    assert_eq!(fs::read(&board).unwrap(), original);
    assert!(!fill.exists());
    assert!(!project.join("fill").exists());
    fs::remove_dir_all(root).unwrap();
}

/// A fake kicad-cli on the PATH for the neck repair: every DRC reports
/// `report` until the repair saves its refilled copy (`--save-board`, which
/// gets `filled` as KiCad's fill); every DRC after that fails, as a
/// kicad-cli that crashes or times out.
#[cfg(unix)]
fn crashing_kicad(directory: &Path, report: &serde_json::Value, filled: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = directory.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let program = bin.join("kicad-cli");
    let mark = directory.join("saved");
    fs::write(
        &program,
        format!(
            "#!/bin/sh\nif [ \"$1\" = version ]; then echo 10.0.7; exit 0; fi\n\
             save=no\nfor argument in \"$@\"; do [ \"$argument\" = --save-board ] && save=yes; done\n\
             if [ $save = no ] && [ -e {mark} ]; then echo 'kicad-cli crashed' >&2; exit 3; fi\n\
             while [ \"$#\" -gt 0 ]; do\n  if [ \"$1\" = --output ]; then\n    shift\n    cat > \"$1\" <<'REPORT'\n{report}\nREPORT\n    shift\n    [ $save = yes ] && {{ cp {filled} \"$1\"; touch {mark}; }}\n    exit 0\n  fi\n  shift\ndone\nexit 99\n",
            mark = mark.display(),
            filled = filled.display(),
        ),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    bin
}

#[test]
#[cfg(unix)]
fn a_kicad_failure_in_the_neck_repair_leaves_the_last_report() {
    use serde_json::json;
    let root = scratch("necks");
    let project = project(&root);
    // A minimum connection width, so that the repair runs.
    fs::write(
        project.join("t.kicad_pro"),
        json!({"board": {"design_settings": {"rules": {"min_connection": 0.127}}}}).to_string(),
    )
    .unwrap();
    // KiCad's fill as the repair's save gets it: two squares of /TARGET on
    // B.Cu joined by a bridge 0.06 mm wide.
    let square = |x0: f64, y0: f64, x1: f64, y1: f64| {
        format!(
            "(filled_polygon (layer \"B.Cu\") (pts (xy {x0} {y0}) (xy {x1} {y0}) (xy {x1} {y1}) (xy {x0} {y1})))"
        )
    };
    let zone = format!(
        "(zone (net \"/TARGET\") (layer \"B.Cu\") (uuid \"6a1c1a5e-0000-4000-8000-000000000001\") (polygon (pts (xy 2 2) (xy 9 2) (xy 9 6) (xy 2 6))) {} {} {})",
        square(3.0, 3.0, 5.0, 5.0),
        square(5.3, 3.0, 7.3, 5.0),
        square(4.95, 3.97, 5.35, 4.03)
    );
    let board = fs::read_to_string(project.join("t.kicad_pcb")).unwrap();
    let filled = root.join("filled.kicad_pcb");
    fs::write(
        &filled,
        format!(
            "{}\n  {zone})\n",
            board.trim_end().strip_suffix(')').unwrap()
        ),
    )
    .unwrap();
    let neck = json!({"type": "connection_width", "severity": "error",
        "description": "Copper connection too narrow (board setup constraints minimum connection width 0.1270 mm; actual 0.0600 mm) (B.Cu)",
        "items": [{"description": "Zone [/TARGET] on B.Cu", "pos": {"x": 5.1, "y": 4.0}, "uuid": "6a1c1a5e-0000-4000-8000-000000000001"}]});
    let report = drc_report(json!([neck]));
    let bin = crashing_kicad(&root, &report, &filled);
    let out = root.join("out");
    let output = binary()
        .env(
            "PATH",
            format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env("PCB_MAKER_NO_CACHE", "1")
        .env_remove("PCB_SKIP_NATIVE")
        .env_remove("PCB_KICAD_NO_NECK_REPAIR")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            "auto",
        ])
        .output()
        .unwrap();
    let text = stderr(&output);
    assert!(root.join("saved").exists(), "the repair ran: {text}");
    let necks: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("necks.json")).unwrap()).unwrap();
    assert!(necks["found"].as_u64().unwrap() >= 1, "{necks}");
    assert_eq!(necks["kept"], false, "{necks}");
    assert!(
        necks["note"]
            .as_str()
            .is_some_and(|note| note.contains("kicad-cli") && note.contains("as before the repair")),
        "{necks}"
    );
    // The board and KiCad's report on it are the ones before the repair:
    // the verdict rests on KiCad's check, not on the router's count.
    assert!(
        !fs::read_to_string(out.join("t.kicad_pcb"))
            .unwrap()
            .contains("(width 0.127)"),
        "no trial's repair track is left on the board"
    );
    let written: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("drc.json")).unwrap()).unwrap();
    assert_eq!(written, report);
    assert_eq!(code(&output), 1, "{text}");
    let verdict = verdict(&out.join("board-router.json"));
    assert_eq!(verdict["status"], "incomplete", "{verdict}");
    assert_eq!(verdict["kicad_checked"], true);
    assert_eq!(verdict["kicad_unconnected_items"], 0);
    assert_eq!(
        verdict["new_findings_strict"],
        json!({"connection_width": 1})
    );
    assert_eq!(verdict["repairs"]["neck_tracks"], 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn a_missing_report_after_kicads_check_is_an_internal_error() {
    let root = scratch("dropped");
    let project = project(&root);
    let report = drc_report(serde_json::json!([]));
    let bin = fake_kicad(&root, &report, 0);
    let out = root.join("out");
    let output = binary()
        .env(
            "PATH",
            format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env("PCB_MAKER_CACHE_DIR", root.join("cache"))
        .env("PCB_MAKER_TEST_DROP_DRC", "1")
        .env_remove("PCB_SKIP_NATIVE")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            "auto",
        ])
        .output()
        .unwrap();
    let text = stderr(&output);
    assert_eq!(code(&output), 4, "{text}");
    assert!(
        text.lines().last().is_some_and(|line| line
            .starts_with("error: KiCad checked the board but its report is missing or unreadable")),
        "{text}"
    );
    let verdict: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(verdict["status"], "internal_error");
    assert_eq!(verdict["exit_code"], 4);
    assert_eq!(verdict["kicad_checked"], false);
    assert!(
        verdict["error"]
            .as_str()
            .is_some_and(|error| error.contains("drc.json")),
        "{verdict}"
    );
    fs::remove_dir_all(root).unwrap();
}

/// A layout with a free dimension: input errors exit 2 before any layout,
/// and a search ends with the chosen size's layout as the result, the
/// table of every size beside it.
#[test]
fn a_free_dimension_searches_the_sizes_and_keeps_one_layout() {
    let root = scratch("free-dimension");
    let project = project(&root);
    let layout = |name: &str, config: serde_json::Value, extra: &[(&str, &str)]| {
        let path = root.join(format!("{name}.json"));
        fs::write(&path, config.to_string()).unwrap();
        let out = root.join(name);
        // The rates pinned and the wall guard off: two probes side by side
        // under load were cut by the wall clock (exit 3 for 1).
        let mut command = binary();
        command
            .env("PCB_WORK_RATE", "3.15e6,150e6")
            .env("PCB_ROUTER_NO_WALL_GUARD", "1");
        for (key, value) in extra {
            command.env(key, value);
        }
        let output = command
            .args([
                "layout-kicad-board",
                &project.display().to_string(),
                "t",
                &out.display().to_string(),
                "auto",
                &path.display().to_string(),
            ])
            .output()
            .unwrap();
        (output, out)
    };
    // An edge that is none, and sizes where the fixed J3 (at x 18 of a
    // 20 mm board) would end outside: input errors, one line, exit 2.
    // (KiCad's check off: these need no kicad-cli.)
    let skip = [("PCB_SKIP_NATIVE", "1")];
    for (name, config) in [
        (
            "edge",
            serde_json::json!({"free_dimension": {"edge": "middle", "sizes": [20]}}),
        ),
        (
            "stranded",
            serde_json::json!({"placer": {"fixed": ["J3"]},
                               "free_dimension": {"edge": "right", "sizes": [5, 10]}}),
        ),
    ] {
        let (output, _) = layout(name, config, &skip);
        assert_eq!(code(&output), 2, "{name}: {}", stderr(&output));
        assert_eq!(stderr(&output).lines().count(), 1, "{}", stderr(&output));
    }
    let (output, out) = layout(
        "stranded2",
        serde_json::json!({"placer": {"fixed": ["J3"]},
                           "free_dimension": {"edge": "right", "sizes": [5]}}),
        &skip,
    );
    assert!(
        stderr(&output).contains("fixed part J3"),
        "{}",
        stderr(&output)
    );
    // No size feasible: the verdict and the table still say why.
    let file: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(file["status"], "usage_error");
    assert_eq!(file["exit_code"], 2);
    assert!(
        file["next_actions"][0]
            .as_str()
            .unwrap()
            .contains("free-dimension.json lists each size's reasons"),
        "{file}"
    );
    let table: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("free-dimension.json")).unwrap())
            .unwrap();
    assert_eq!(table["runs"][0]["status"], "infeasible", "{table}");
    assert!(
        table["runs"][0]["reasons"][0]
            .as_str()
            .unwrap()
            .contains("J3"),
        "{table}"
    );
    // Without KiCad's check no size is clean: the closest is kept (the
    // smallest of equals), its layout is the result.
    let (output, out) = layout(
        "search",
        serde_json::json!({"total_seconds": 30, "moves": 0,
                           "placer": {"fixed": ["J3"]},
                           "free_dimension": {"edge": "bottom", "sizes": [16, 20, 24],
                                              "probe_seconds": 2, "confirm_seconds": 6,
                                              "parallel": 2}}),
        &[("PCB_SKIP_NATIVE", "1"), ("PCB_ROUTER_SEED", "0")],
    );
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let verdict = verdict(&out.join("board-layout.json"));
    assert_eq!(verdict["status"], "router_complete_unverified");
    let free = &verdict["free_dimension"];
    assert_eq!(free["chosen"], 16.0, "{free}");
    assert_eq!(free["clean"], false);
    assert!(
        free["reason"]
            .as_str()
            .unwrap()
            .starts_with("no size was clean: 16 mm came closest"),
        "{free}"
    );
    assert!(
        verdict["next_actions"][0]
            .as_str()
            .unwrap()
            .starts_with("no size from 16 to 24 mm was clean"),
        "{verdict}"
    );
    // The result is where a layout puts it, at the chosen size.
    let board = verdict["outputs"]["board"].as_str().unwrap();
    assert_eq!(Path::new(board), out.join("result/t.kicad_pcb"));
    let text = fs::read_to_string(board).unwrap();
    assert!(text.contains("(end 20 16)"), "{text}");
    let table: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("free-dimension.json")).unwrap())
            .unwrap();
    let runs = table["runs"].as_array().unwrap();
    // The probes, two side by side, then the closest with the rest.
    let kinds: Vec<(f64, &str, f64)> = runs
        .iter()
        .map(|run| {
            (
                run["size_mm"].as_f64().unwrap(),
                run["kind"].as_str().unwrap(),
                run["budget_seconds"].as_f64().unwrap(),
            )
        })
        .collect();
    // The closest gets all that is left of the 30 s, not confirm_seconds.
    let probes_work: f64 = runs[..3]
        .iter()
        .map(|run| run["work_seconds"].as_f64().unwrap())
        .sum();
    assert_eq!(
        kinds,
        vec![
            (16.0, "probe", 2.0),
            (20.0, "probe", 2.0),
            (24.0, "probe", 2.0),
            (16.0, "closest", 30.0 - probes_work)
        ],
        "{table}"
    );
    assert_eq!(
        runs.iter().filter(|run| run["chosen"] == true).count(),
        1,
        "{table}"
    );
    assert!(
        out.join("free-dimension/20mm-probe/input/t.kicad_pcb")
            .is_file()
    );
    fs::remove_dir_all(root).unwrap();
}

/// A board of three nets of two pads each: /A pre-routed on F.Cu, /B
/// pre-routed through two vias and B.Cu, /C open.
const PREROUTED: &str = r#"(kicad_pcb (version 20241229) (generator "pcbnew")
  (general (thickness 1.6)) (paper "A4")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
  (gr_rect (start 0 0) (end 30 20) (stroke (width 0.05) (type default)) (layer "Edge.Cuts"))
  (footprint "test" (layer "F.Cu") (at 3 5)
    (property "Reference" "J1" (at -2 0) (layer "F.SilkS")
      (effects (font (size 1 1) (thickness 0.15))))
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "/A"))
    (pad "2" smd rect (at 0 5) (size 1 1) (layers "F.Cu") (net "/B"))
    (pad "3" smd rect (at 0 10) (size 1 1) (layers "F.Cu") (net "/C")))
  (footprint "test" (layer "F.Cu") (at 27 5)
    (property "Reference" "J2" (at 2 0) (layer "F.SilkS")
      (effects (font (size 1 1) (thickness 0.15))))
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "/A"))
    (pad "2" smd rect (at 0 5) (size 1 1) (layers "F.Cu") (net "/B"))
    (pad "3" smd rect (at 0 10) (size 1 1) (layers "F.Cu") (net "/C")))
  (segment (start 3 5) (end 27 5) (width 0.25) (layer "F.Cu") (net "/A"))
  (segment (start 3 10) (end 10 10) (width 0.25) (layer "F.Cu") (net "/B"))
  (via (at 10 10) (size 0.7) (drill 0.35) (layers "F.Cu" "B.Cu") (net "/B"))
  (segment (start 10 10) (end 20 10) (width 0.25) (layer "B.Cu") (net "/B"))
  (via (at 20 10) (size 0.7) (drill 0.35) (layers "F.Cu" "B.Cu") (net "/B"))
  (segment (start 20 10) (end 27 10) (width 0.25) (layer "F.Cu") (net "/B")))
"#;

/// The board's top-level tracks and vias, whitespace normalised.
fn copper_items(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut items = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    let mut quoted = false;
    for (index, &byte) in bytes.iter().enumerate() {
        match byte {
            b'"' => quoted = !quoted,
            b'(' if !quoted => {
                depth += 1;
                if depth == 2 {
                    start = index;
                }
            }
            b')' if !quoted => {
                if depth == 2 {
                    let item = text[start..=index]
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .replace("( ", "(")
                        .replace(" )", ")");
                    if item.starts_with("(segment") || item.starts_with("(via") {
                        items.push(item);
                    }
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    items
}

#[test]
fn route_keeps_the_boards_own_tracks_and_routes_what_is_open() {
    let root = scratch("prerouted");
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("t.kicad_pcb"), PREROUTED).unwrap();
    let route = |out: &Path, strip: bool| {
        let mut command = binary();
        command.env("PCB_SKIP_NATIVE", "1").args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            "auto",
        ]);
        if strip {
            command.arg("--strip");
        }
        command.output().unwrap()
    };
    let kept = copper_items(PREROUTED);
    assert_eq!(kept.len(), 6);
    // By default the board's own tracks and vias stay as they are, and
    // only /C is routed.
    let out = root.join("keep");
    let output = route(&out, false);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let judged = verdict(&out.join("board-router.json"));
    assert_eq!(judged["status"], "router_complete_unverified");
    assert_eq!(judged["open_connections"], 0);
    let routed = copper_items(&fs::read_to_string(out.join("t.kicad_pcb")).unwrap());
    for item in &kept {
        assert!(routed.contains(item), "{item} is gone: {routed:#?}");
    }
    let added: Vec<&String> = routed.iter().filter(|item| !kept.contains(item)).collect();
    assert!(!added.is_empty());
    assert!(
        added.iter().all(|item| item.contains("(net \"/C\")")),
        "{added:#?}"
    );
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("board-router.json")).unwrap()).unwrap();
    let copper = &report["kept_copper"];
    assert_eq!(copper["segments"], 4);
    assert_eq!(copper["vias"], 2);
    assert_eq!(copper["connections_made"], 2);
    assert_eq!(copper["nets_complete"], serde_json::json!(["A", "B"]));
    assert_eq!(report["routable_connections"], 1);
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("kept: the board's 4 track segments"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    // --strip routes from nothing: the board's own items are gone and
    // every net is the router's.
    let out = root.join("strip");
    let output = route(&out, true);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert_eq!(
        verdict(&out.join("board-router.json"))["open_connections"],
        0
    );
    let routed = copper_items(&fs::read_to_string(out.join("t.kicad_pcb")).unwrap());
    assert!(
        routed.iter().all(|item| !kept.contains(item)),
        "{routed:#?}"
    );
    for net in ["/A", "/B", "/C"] {
        assert!(
            routed
                .iter()
                .any(|item| item.contains(&format!("(net \"{net}\")"))),
            "{net}"
        );
    }
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("board-router.json")).unwrap()).unwrap();
    assert!(report.get("kept_copper").is_none());
    assert_eq!(report["routable_connections"], 3);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_fab_release_is_gated_by_kicads_drc() {
    let root = scratch("fab");
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("t.kicad_pcb"), PREROUTED).unwrap();
    let fab = |out: &Path, extra: &[&str]| {
        binary()
            .args([
                "fab-kicad-board",
                &project.display().to_string(),
                "t",
                &out.display().to_string(),
            ])
            .args(extra)
            .output()
            .unwrap()
    };
    // Usage errors before anything runs.
    let output = fab(&root.join("bad"), &["--profile", "oshpark"]);
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(stderr(&output).contains("unknown --profile"));
    assert_eq!(code(&fab(&project, &[])), 2);
    if !Command::new("kicad-cli")
        .arg("version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        eprintln!("skipping the release: kicad-cli is unavailable");
        fs::remove_dir_all(root).unwrap();
        return;
    }
    // /C is open: refused, nothing exported, the finding named.
    let out = root.join("refused");
    let output = fab(&out, &[]);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let verdict: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(verdict["status"], "incomplete");
    assert_eq!(verdict["kicad_unconnected_items"], 1);
    assert_eq!(verdict["fab_release"]["released"], false);
    assert!(
        verdict["next_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|action| action.as_str().unwrap().contains("[/C]")),
        "{verdict}"
    );
    assert!(!out.join("gerbers").exists());
    assert!(out.join("fab-manifest.json").is_file());
    // --allow-findings releases anyway, and says so.
    let out = root.join("allowed");
    let output = fab(
        &out,
        &["--allow-findings", "--profile", "jlcpcb", "--no-step"],
    );
    // The files are written, but the board does not pass: not "complete".
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let verdict: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(verdict["status"], "incomplete");
    assert!(
        verdict["reason"]
            .as_str()
            .unwrap()
            .starts_with("released, not passed: --allow-findings let through 1 unconnected items"),
        "{verdict}"
    );
    assert_eq!(verdict["fab_release"]["released"], true);
    assert_eq!(verdict["fab_release"]["findings_allowed"], true);
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("fab-manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["released"], true);
    assert_eq!(manifest["drc"]["unconnected_items"], 1);
    assert_eq!(manifest["zip"], "t-gerbers.zip");
    let kinds: Vec<&str> = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["kind"].as_str().unwrap())
        .collect();
    for kind in [
        "gerber",
        "drill",
        "drill_map",
        "placement",
        "bom",
        "netlist",
        "zip",
    ] {
        assert!(kinds.contains(&kind), "{kind}: {kinds:?}");
    }
    for file in manifest["files"].as_array().unwrap() {
        let path = out.join(file["path"].as_str().unwrap());
        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            file["bytes"].as_u64().unwrap(),
            "{}",
            path.display()
        );
    }
    let cpl = fs::read_to_string(out.join("assembly/t-cpl-jlcpcb.csv")).unwrap();
    assert!(
        cpl.starts_with("Designator,Mid X,Mid Y,Layer,Rotation\n"),
        "{cpl}"
    );
    assert_eq!(cpl.lines().count(), 3, "{cpl}");
    assert_eq!(manifest["skipped"].as_array().unwrap().len(), 2);
    fs::remove_dir_all(root).unwrap();
}

/// The agent skill (skills/pcb-maker/SKILL.md) cannot go stale: every
/// command it names is one of the binary's agent commands and in
/// docs/agents.md, every agent command is in it, and its exit code table
/// is `--help`'s.
#[test]
fn the_agent_skill_matches_the_command_table_and_the_exit_codes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let skill = fs::read_to_string(root.join("skills/pcb-maker/SKILL.md")).unwrap();
    let guide = fs::read_to_string(root.join("docs/agents.md")).unwrap();
    // Frontmatter: name and description, as the agent CLIs read it.
    let front = skill
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map(|(front, _)| front)
        .expect("frontmatter");
    assert!(front.lines().any(|line| line == "name: pcb-maker"));
    assert!(
        front
            .lines()
            .any(|line| line.starts_with("description: ") && line.len() > 80)
    );
    let help = binary().arg("--help").output().unwrap();
    let help = String::from_utf8_lossy(&help.stdout).into_owned();
    let commands: Vec<String> = help
        .split("Commands for agents")
        .nth(1)
        .unwrap()
        .lines()
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .collect();
    assert!(commands.len() >= 13, "{commands:?}");
    // Command names: words of the form <verb>-kicad-<noun>.
    let named: std::collections::BTreeSet<String> = skill
        .split(|c: char| !(c.is_ascii_lowercase() || c == '-'))
        .filter(|word| word.contains("-kicad-") || word.starts_with("inspect-"))
        .map(str::to_string)
        .collect();
    for name in &named {
        assert!(
            commands.contains(name),
            "the skill names {name}, which is no agent command"
        );
        assert!(
            guide.contains(name.as_str()),
            "the skill names {name}, which docs/agents.md does not"
        );
    }
    for command in &commands {
        assert!(named.contains(command), "the skill leaves out {command}");
    }
    // The exit code table: each code with its status, as --help says.
    for (exit, status, helped) in [
        (0, "`complete`", "complete"),
        (1, "`incomplete`", "incomplete"),
        (2, "`usage_error`", "usage or input error"),
        (3, "`cut`", "incomplete and cut short"),
        (4, "`internal_error`", "internal error"),
    ] {
        let row = skill
            .lines()
            .find(|line| line.starts_with(&format!("| {exit} | ")))
            .unwrap_or_else(|| panic!("no row for exit {exit}"));
        assert!(row.contains(status), "{row}");
        assert!(
            help.lines()
                .any(|line| line.starts_with(&format!("  {exit}  {helped}"))),
            "--help has no exit {exit} {helped}"
        );
        assert!(
            guide.contains(&format!("| {exit} | {status} |")),
            "docs/agents.md has no exit {exit} {status}"
        );
    }
    assert!(
        !skill
            .lines()
            .any(|line| line.starts_with("| 5 ") || line.starts_with("| 6 "))
    );
}

/// A kicad-cli that answers `version` with `version` and fails anything
/// else.
#[cfg(unix)]
fn versioned_kicad(directory: &Path, version: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = directory.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let program = bin.join("kicad-cli");
    fs::write(
        &program,
        format!("#!/bin/sh\nif [ \"$1\" = version ]; then echo {version}; exit 0; fi\nexit 1\n"),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    program
}

#[test]
#[cfg(unix)]
fn kicad_cli_is_checked_before_any_work() {
    let root = scratch("kicad-check");
    let project = project(&root);
    let missing = root.join("no-kicad-cli");
    let run = |program: &Path, skip: bool, arguments: &[String]| {
        let mut command = binary();
        command
            .env("PCB_KICAD_CLI", program)
            .env("PCB_ROUTER_SEED", "0")
            .args(arguments);
        if skip {
            command.env("PCB_SKIP_NATIVE", "1");
        } else {
            command.env_remove("PCB_SKIP_NATIVE");
        }
        command.output().unwrap()
    };
    let out = root.join("out");
    let route = vec![
        "route-kicad-board".to_string(),
        project.display().to_string(),
        "t".into(),
        out.display().to_string(),
        "auto".into(),
    ];
    // No kicad-cli: an input error before any work, its verdict naming
    // the requirement.
    let output = run(&missing, false, &route);
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert_eq!(stderr(&output).lines().count(), 1, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("PCB_KICAD_CLI"),
        "{}",
        stderr(&output)
    );
    let file: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(file["status"], "usage_error");
    let action = file["next_actions"][0].as_str().unwrap();
    assert!(
        action.contains("KiCad 10") && action.contains("PATH"),
        "{action}"
    );
    // With KiCad's check off the route goes on (into the same directory,
    // which holds only that verdict), with a warning in its verdict.
    let output = run(&missing, true, &route);
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let verdict = verdict(&out.join("board-router.json"));
    assert_eq!(verdict["status"], "router_complete_unverified");
    assert!(
        verdict["next_actions"][0]
            .as_str()
            .unwrap()
            .contains("goes on without KiCad"),
        "{verdict}"
    );
    // A KiCad older than 10: an input error too.
    let old = versioned_kicad(&root.join("old"), "9.0.1");
    let output = run(
        &old,
        false,
        &[
            "layout-kicad-board".to_string(),
            project.display().to_string(),
            "t".into(),
            root.join("layout").display().to_string(),
        ],
    );
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("kicad-cli 9.0.1 is older than KiCad 10"),
        "{}",
        stderr(&output)
    );
    // The DRC and a schematic's import need it.
    let output = run(
        &missing,
        false,
        &[
            "drc-kicad-board".to_string(),
            project.display().to_string(),
            "t".into(),
            root.join("drc.json").display().to_string(),
        ],
    );
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    let schematic = root.join("t.kicad_sch");
    fs::write(&schematic, "(kicad_sch)").unwrap();
    let output = run(
        &missing,
        false,
        &[
            "import-kicad-netlist".to_string(),
            schematic.display().to_string(),
            root.join("import").display().to_string(),
            "t".into(),
        ],
    );
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    // A schematic KiCad cannot read is the input's fault: exit 2.
    let failing = versioned_kicad(&root.join("failing"), "10.0.7");
    let output = run(
        &failing,
        false,
        &[
            "import-kicad-netlist".to_string(),
            schematic.display().to_string(),
            root.join("import2").display().to_string(),
            "t".into(),
        ],
    );
    assert_eq!(code(&output), 2, "{}", stderr(&output));
    assert!(
        stderr(&output).contains("sch export netlist failed"),
        "{}",
        stderr(&output)
    );
    fs::remove_dir_all(root).unwrap();
}

/// A harness's reservation handed to the binary is the binary's: run.py's
/// gate moves the board's reservation to the binary's pid
/// (harness_common.Ledger.move, `granted_mb`), and the binary counts it as
/// held, not only its own estimate (since 2026-10-27; until then
/// Quanta75's layout, admitted with 2.4 GB, replaced it with 1331 MB of
/// its own and in the nightly ended with exit 4 at 1474 MB resident, past
/// 1415 MB).
///
/// Deterministic under load: a third process holds 900 of the ledger's
/// 1000 MB, so the route's own request (its estimate, more than the 100 MB
/// handed to it) waits, and its waiting entry stays in the ledger until
/// the test ends the holder. That entry keeps the hand-over as held
/// (megabytes 100, `granted_mb` 100; before, a waiting entry held 0 and
/// the harness's reservation was gone). Until 2026-10-28 the test polled
/// the ledger every 5 ms for the route's entry while it held memory, which
/// it does for about 25 ms; under a merge gate's load the poll missed it.
#[test]
fn a_harness_s_reservation_handed_to_the_binary_is_its_own() {
    use pcb_kicad::ledger::{Ledger, Reservation, start_ticks};
    let root = scratch("ledger-grant");
    let project = project(&root);
    let path = root.join("ledger.json");
    let ledger = Ledger::at(&path);
    let mut holder = std::process::Command::new("sleep")
        .arg("3600")
        .spawn()
        .unwrap();
    ledger
        .update(|reservations| {
            reservations.push(Reservation {
                pid: holder.id(),
                started: 0.0,
                start_ticks: start_ticks(holder.id()),
                megabytes: 900.0,
                label: "another run".into(),
                ..Default::default()
            })
        })
        .unwrap();
    let out = root.join("out");
    let mut child = binary()
        .env("PCB_MAKER_LEDGER", &path)
        .env("PCB_MAKER_LEDGER_TOTAL_MB", "1000")
        .env("PCB_SKIP_NATIVE", "1")
        .env("PCB_WORK_RATE", "3.15e6,150e6")
        .args([
            "route-kicad-board",
            &project.display().to_string(),
            "t",
            &out.display().to_string(),
            "auto",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    // The harness's reservation, moved to the binary as the gate moves it
    // (merged into the binary's entry where it has one already, as
    // Ledger.move does: the order does not matter).
    ledger
        .update(|reservations| {
            if let Some(own) = reservations.iter_mut().find(|r| r.pid == pid) {
                own.megabytes = own.megabytes.max(100.0);
                own.granted_mb = Some(100.0);
            } else {
                reservations.push(Reservation {
                    pid,
                    started: 1.0,
                    start_ticks: start_ticks(pid),
                    megabytes: 100.0,
                    label: "run.py: t (expected peak)".into(),
                    granted_mb: Some(100.0),
                    ..Default::default()
                });
            }
        })
        .unwrap();
    // The route waits behind the holder with its own entry: it stays.
    let started = std::time::Instant::now();
    let entry = loop {
        let live = ledger.live().unwrap();
        if let Some(entry) = live
            .iter()
            .find(|r| r.pid == pid && !r.label.starts_with("run.py") && r.waiting_mb.is_some())
        {
            break entry.clone();
        }
        assert!(
            live.iter().any(|r| r.pid == pid),
            "the route's entry is gone without waiting: {live:?}"
        );
        assert!(
            started.elapsed().as_secs() < 600,
            "the route never waited: {live:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(entry.megabytes, 100.0, "{entry:?}");
    assert_eq!(entry.granted_mb, Some(100.0), "{entry:?}");
    assert!(entry.waiting_mb.unwrap() > 100.0, "{entry:?}");
    holder.kill().unwrap();
    holder.wait().unwrap();
    let output = child.wait().unwrap();
    assert_eq!(output.code(), Some(1));
    assert_eq!(
        verdict(&out.join("board-router.json"))["status"],
        "router_complete_unverified"
    );
    assert_eq!(ledger.live().unwrap(), vec![]);
    fs::remove_dir_all(root).unwrap();
}

/// Two routes started together under a memory ledger that holds one of
/// them at a time (`PCB_MAKER_LEDGER_TOTAL_MB`): both wait while a third
/// process holds most of it, then they go one after the other, never both
/// reserved at once, and both finish with their verdicts; the ledger is
/// empty afterwards. `pcb-maker ledger` lists who holds what.
///
/// One after the other is read from the order of their logs, not from
/// the ledger's state over time: both routes write their stderr into one
/// pipe, which keeps the order of the writes, and a route's admission
/// ("memory ledger: reserved") comes after the other route's last line
/// ("...; see <its output>/verdict.json", written before it releases its
/// reservation at exit). Until 2026-10-24 the test sampled the ledger
/// every 5 ms and wanted to see one route holding memory: a route of this
/// board holds its reservation for about 25 ms after 11 s of setup, and
/// under load the sampler missed both holds (most 0: "both routes held
/// memory at once"). The literal parts of a line are written whole (one
/// write each, atomic in a pipe), so the markers stay intact even where two
/// lines interleave.
#[test]
fn routes_side_by_side_serialise_through_the_memory_ledger() {
    use pcb_kicad::ledger::{Ledger, Reservation, start_ticks};
    use std::io::Read;
    let root = scratch("ledger");
    let project = project(&root);
    let path = root.join("ledger.json");
    let ledger = Ledger::at(&path);
    // A third process holding 900 of the 1000 MB (killed below; it lives
    // long enough for the slowest start under load).
    let mut holder = std::process::Command::new("sleep")
        .arg("3600")
        .spawn()
        .unwrap();
    ledger
        .update(|reservations| {
            reservations.push(Reservation {
                pid: holder.id(),
                started: 0.0,
                start_ticks: start_ticks(holder.id()),
                megabytes: 900.0,
                label: "another run".into(),
                ..Default::default()
            })
        })
        .unwrap();
    let listed = binary()
        .env("PCB_MAKER_LEDGER", &path)
        .env("PCB_MAKER_LEDGER_TOTAL_MB", "1000")
        .arg("ledger")
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    assert!(
        listed.contains("900 MB reserved of 1000 MB (PCB_MAKER_LEDGER_TOTAL_MB) by 1 run"),
        "{listed}"
    );
    assert!(listed.contains("another run"), "{listed}");
    let (mut reader, writer) = std::io::pipe().unwrap();
    let routes: Vec<_> = ["a", "b"]
        .iter()
        .map(|name| {
            let out = root.join(name);
            let child = binary()
                .env("PCB_MAKER_LEDGER", &path)
                .env("PCB_MAKER_LEDGER_TOTAL_MB", "1000")
                .env("PCB_SKIP_NATIVE", "1")
                .env("PCB_WORK_RATE", "3.15e6,150e6")
                .args([
                    "route-kicad-board",
                    &project.display().to_string(),
                    "t",
                    &out.display().to_string(),
                    "auto",
                ])
                .stdout(std::process::Stdio::piped())
                .stderr(writer.try_clone().unwrap())
                .spawn()
                .unwrap();
            (out, child)
        })
        .collect();
    drop(writer);
    let logs = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let pids: Vec<u32> = routes.iter().map(|(_, child)| child.id()).collect();
    // Both wait for the holder: they are in the ledger, holding nothing.
    let started = std::time::Instant::now();
    loop {
        let live = ledger.live().unwrap();
        let waiting = live
            .iter()
            .filter(|r| pids.contains(&r.pid) && r.waiting_mb.is_some() && r.megabytes == 0.0)
            .count();
        if waiting == 2 {
            break;
        }
        assert!(
            started.elapsed().as_secs() < 600,
            "the routes never waited: {live:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    holder.kill().unwrap();
    holder.wait().unwrap();
    for (out, child) in routes {
        let output = child.wait_with_output().unwrap();
        assert_eq!(code(&output), 1);
        assert_eq!(
            verdict(&out.join("board-router.json"))["status"],
            "router_complete_unverified"
        );
    }
    let log = logs.join().unwrap();
    // The order of the admissions and the routes' last lines in the pipe.
    let mut events: Vec<(usize, String)> = log
        .match_indices("memory ledger: reserved ")
        .map(|(at, _)| (at, "reserved".to_string()))
        .collect();
    for name in ["a", "b"] {
        let last = root.join(name).join("verdict.json").display().to_string();
        events.extend(
            log.match_indices(&last)
                .map(|(at, _)| (at, name.to_string())),
        );
    }
    events.sort();
    let order: Vec<&str> = events.iter().map(|(_, what)| what.as_str()).collect();
    assert!(
        order == ["reserved", "a", "reserved", "b"] || order == ["reserved", "b", "reserved", "a"],
        "the routes did not go one after the other: {order:?}\n{log}"
    );
    // (Said again each minute a route waits.)
    assert!(
        log.matches("memory ledger: waiting to reserve ").count() >= 2,
        "{log}"
    );
    // The first line of a wait says when it ends and how to run without
    // the ledger (since 2026-12-10).
    assert!(
        log.contains(
            "it starts when the memory is there and ends with exit 4 after 600 s without it"
        ),
        "{log}"
    );
    assert!(
        log.contains("PCB_MAKER_LEDGER=off runs without the ledger"),
        "{log}"
    );
    assert_eq!(log.matches("after waiting").count(), 2, "{log}");
    assert_eq!(ledger.live().unwrap(), vec![]);
    fs::remove_dir_all(root).unwrap();
}
