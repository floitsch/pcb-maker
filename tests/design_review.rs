// Copyright (C) 2026 Florian Loitsch.

//! `review-kicad-board` and the review a route prints: the findings
//! inform (exit 0 whatever they are), `review.json` accepts them, and a
//! run's verdict stays what it was.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

fn binary() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pcb-maker"));
    command.env("RAYON_NUM_THREADS", "2").env(
        "PCB_MAKER_LEDGER",
        std::env::temp_dir().join("pcb-maker-test-ledger.json"),
    );
    command
}

fn scratch(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "pcb-maker-review-{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&directory).unwrap();
    directory
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("exited")
}

/// A board whose USB-C receptacle has CC1 and CC2 on one net.
const BOARD: &str = r#"(kicad_pcb (version 20241229) (generator "test")
  (general (thickness 1.6))
  (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (5 "F.SilkS" user) (25 "Edge.Cuts" user))
  (gr_rect (start 100 100) (end 140 130) (layer "Edge.Cuts") (stroke (width 0.1) (type default)) (fill no))
  (footprint "Connector_USB:USB_C_Receptacle_HRO_TYPE-C-31-M-12" (layer "F.Cu") (at 101 110)
    (property "Reference" "J1" (at 0 -2) (layer "F.SilkS"))
    (property "Value" "USB_C" (at 0 2) (layer "F.Fab"))
    (pad "A5" smd rect (at 0 0) (size 0.3 1) (layers "F.Cu" "F.Mask" "F.Paste") (net "CC"))
    (pad "B5" smd rect (at 1 0) (size 0.3 1) (layers "F.Cu" "F.Mask" "F.Paste") (net "CC"))
    (pad "A4" smd rect (at 2 0) (size 0.3 1) (layers "F.Cu" "F.Mask" "F.Paste") (net "VBUS")))
  (footprint "Resistor_SMD:R_0603_1608Metric" (layer "F.Cu") (at 110 110)
    (property "Reference" "R1" (at 0 -2) (layer "F.SilkS"))
    (property "Value" "5k1" (at 0 2) (layer "F.Fab"))
    (pad "1" smd rect (at -0.8 0) (size 0.8 0.9) (layers "F.Cu" "F.Mask" "F.Paste") (net "CC"))
    (pad "2" smd rect (at 0.8 0) (size 0.8 0.9) (layers "F.Cu" "F.Mask" "F.Paste") (net "GND")))
)"#;

fn project(root: &Path) -> PathBuf {
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("t.kicad_pcb"), BOARD).unwrap();
    project
}

fn review(project: &Path, extra: &[&str]) -> Output {
    let mut arguments = vec![
        "review-kicad-board".to_string(),
        project.display().to_string(),
    ];
    arguments.push("t".into());
    arguments.extend(extra.iter().map(|argument| argument.to_string()));
    binary().args(arguments).output().unwrap()
}

#[test]
fn a_review_lists_findings_and_exits_0() {
    let root = scratch("list");
    let project = project(&root);
    let findings = root.join("findings.json");
    let output = review(&project, &[&findings.display().to_string()]);
    assert_eq!(code(&output), 0, "{}", stdout(&output));
    let text = stdout(&output);
    assert!(text.starts_with("review (personal): "), "{text}");
    assert!(
        text.contains("likely-problem power.usb-c-cc J1: "),
        "{text}"
    );
    assert!(
        text.contains(r#"accept: {"rule":"power.usb-c-cc","object":"J1","reason":""}"#),
        "{text}"
    );
    let written: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&findings).unwrap()).unwrap();
    assert_eq!(written["schema_version"], 1);
    assert_eq!(written["product"], "personal");
    let finding = &written["findings"][0];
    assert_eq!(finding["rule"], "power.usb-c-cc");
    assert_eq!(finding["group"], "power");
    assert_eq!(finding["severity"], "likely-problem");
    assert_eq!(finding["doc"], "docs/agents/review.md#power-usb-c-cc");
    for key in ["what", "why", "fix"] {
        assert!(
            finding[key].as_str().is_some_and(|text| !text.is_empty()),
            "{key}"
        );
    }
    // The same findings in the same order, and --json prints the file.
    let again = review(&project, &["--json"]);
    let printed: serde_json::Value = serde_json::from_str(&stdout(&again)).unwrap();
    assert_eq!(printed, written);
    // A product gets the product's rules.
    let product = review(&project, &["--product", "commercial"]);
    assert!(
        stdout(&product).contains("dfm.fiducials"),
        "{}",
        stdout(&product)
    );
    assert!(!text.contains("dfm.fiducials"));
}

#[test]
fn review_json_accepts_switches_off_and_is_checked() {
    let root = scratch("accept");
    let project = project(&root);
    let file = project.join("review.json");
    fs::write(
        &file,
        r#"{"version": 1, "accept": [
            {"rule": "power.usb-c-cc", "object": "J1", "reason": "a charger-only port, tested"},
            {"rule": "power.usb-c-cc", "object": "J9", "reason": "gone"}]}"#,
    )
    .unwrap();
    let output = review(&project, &[]);
    let text = stdout(&output);
    assert_eq!(code(&output), 0, "{text}");
    assert!(!text.contains("likely-problem power.usb-c-cc"), "{text}");
    assert!(
        text.lines().next().unwrap().contains("1 accepted"),
        "{text}"
    );
    assert!(
        text.contains("1 accepted entry of review.json matches nothing any more (remove it): power.usb-c-cc J9"),
        "{text}"
    );
    fs::write(
        &file,
        r#"{"version": 1, "product": "commercial", "off": ["power.usb-c-cc"]}"#,
    )
    .unwrap();
    let text = stdout(&review(&project, &[]));
    assert!(text.starts_with("review (commercial): "), "{text}");
    assert!(!text.contains("power.usb-c-cc J1"), "{text}");
    assert!(
        text.lines().next().unwrap().contains("1 rule off"),
        "{text}"
    );
    // An unknown key, an unknown rule and an empty reason are the input's.
    for bad in [
        r#"{"version": 1, "accepted": []}"#,
        r#"{"version": 1, "off": ["power.usb"]}"#,
        r#"{"version": 1, "accept": [{"rule": "power.usb-c-cc", "reason": ""}]}"#,
        r#"{"version": 3}"#,
    ] {
        fs::write(&file, bad).unwrap();
        let output = review(&project, &[]);
        assert_eq!(code(&output), 2, "{bad}: {}", stdout(&output));
    }
}

#[test]
fn a_route_prints_the_review_before_its_verdict_and_keeps_the_verdict() {
    let root = scratch("route");
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/pcb-kicad-route/tests/fixtures/plated-branch.kicad_pcb");
    fs::copy(fixture, project.join("t.kicad_pcb")).unwrap();
    fs::write(
        project.join("review.json"),
        r#"{"version": 1, "off": ["doc.no-revision"]}"#,
    )
    .unwrap();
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
    assert_eq!(code(&output), 1, "{}", stdout(&output));
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    let review = lines
        .iter()
        .position(|line| line.starts_with("review (personal): "));
    let verdict = lines.iter().position(|line| line.starts_with("verdict: "));
    assert!(review.is_some() && review < verdict, "{text}");
    assert!(lines[review.unwrap()].contains("1 rule off"), "{text}");
    let findings: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("review-findings.json")).unwrap())
            .unwrap();
    assert_eq!(findings["board_id"], "t");
    let verdict: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("verdict.json")).unwrap()).unwrap();
    assert_eq!(verdict["status"], "router_complete_unverified");
    assert!(
        verdict["outputs"]["review"]
            .as_str()
            .is_some_and(|path| path.ends_with("review-findings.json")),
        "{}",
        verdict["outputs"]
    );
    // The project's review.json came along with the result.
    assert!(out.join("review.json").is_file());
}

/// Every rule has its section in docs/agents/review.md, where a
/// finding's `doc` points, and is named in docs/design-review.md.
#[test]
fn every_rule_is_documented() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let user = fs::read_to_string(root.join("docs/agents/review.md")).unwrap();
    let judged = fs::read_to_string(root.join("docs/design-review.md")).unwrap();
    for rule in &pcb_kicad::REVIEW_RULES {
        let anchor = format!("<a id=\"{}\"></a>", rule.id.replace('.', "-"));
        assert!(
            user.contains(&anchor),
            "docs/agents/review.md lacks {anchor}"
        );
        assert!(user.contains(&format!("**`{}`**", rule.id)), "{}", rule.id);
        assert!(
            judged.contains(&format!("`{}`", rule.id)),
            "docs/design-review.md lacks {}",
            rule.id
        );
        // A commercial-only rule says so where it is described.
        if rule.commercial_only {
            let section = &user[user.find(&anchor).unwrap()..];
            let end = section[1..]
                .find("<a id=")
                .map_or(section.len(), |at| at + 1);
            assert!(
                section[..end].contains("commercial boards only"),
                "{}",
                rule.id
            );
        }
    }
}
