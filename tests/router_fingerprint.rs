// Copyright (C) 2026 Toit contributors.

//! The router's result does not depend on its thread count: route mode on
//! a fence board of the project's own (`benchmarks/fence/v4-2layer/fence`)
//! at a short budget (2 s of ladder work, 6 negotiation iterations), with
//! `PCB_ROUTER_FINGERPRINT=1` (a hash of the routing state at each phase, on
//! stderr), at `RAYON_NUM_THREADS` 1 and 4: the fingerprints must be the
//! same, compared as a multiset (attempts side by side print in any order).
//! KiCad's check is skipped (`skip_native_verification`), so no kicad-cli
//! is needed, and the wall guard is off (`PCB_ROUTER_NO_WALL_GUARD`), so
//! that the machine's load cannot cut the route. About 15 s a run.
//!
//! A second test routes the same board with KiCad's check and the repairs
//! after it, twice (1 and 4 threads, each with an empty DRC cache), and
//! compares the boards' bytes; it needs kicad-cli and is skipped without.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const ROUTER: &str =
    r#"{"ladder_budget_seconds": 2, "maximum_iterations": 6, "skip_native_verification": true}"#;

fn scratch(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "pcb-maker-router-fingerprint-{}-{label}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

/// The sorted fingerprint lines of one route at `threads` search threads.
fn fingerprints(threads: usize) -> Vec<String> {
    let root = scratch(&threads.to_string());
    let router = root.join("router.json");
    fs::write(&router, ROUTER).unwrap();
    let board = Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/fence/v4-2layer/fence");
    let output = Command::new(env!("CARGO_BIN_EXE_pcb-maker"))
        .env(
            "PCB_MAKER_LEDGER",
            std::env::temp_dir().join("pcb-maker-test-ledger.json"),
        )
        .arg("route-kicad-board")
        .arg(&board)
        .arg("fence")
        .arg(root.join("out"))
        .arg(&router)
        .args(["--reference", "none"])
        .env("PCB_ROUTER_FINGERPRINT", "1")
        .env("PCB_ROUTER_NO_WALL_GUARD", "1")
        // The rates pinned: each process would measure its own.
        .env("PCB_WORK_RATE", "3.15e6,150e6")
        .env("RAYON_NUM_THREADS", threads.to_string())
        .env_remove("PCB_ROUTER_FINGERPRINT_ALL")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    // 0: complete, 1: connections left open (this board at this budget);
    // anything else is a failure of the route itself.
    assert!(
        matches!(output.status.code(), Some(0 | 1)),
        "route-kicad-board at {threads} threads exited with {:?}:\n{stderr}",
        output.status.code()
    );
    let mut lines: Vec<String> = stderr
        .lines()
        .filter(|line| line.starts_with("fingerprint "))
        .map(str::to_string)
        .collect();
    lines.sort();
    let _ = fs::remove_dir_all(&root);
    lines
}

#[test]
fn route_fingerprints_do_not_depend_on_the_thread_count() {
    let one = fingerprints(1);
    assert!(
        !one.is_empty(),
        "no fingerprint printed (PCB_ROUTER_FINGERPRINT)"
    );
    let four = fingerprints(4);
    assert_eq!(one, four, "fingerprints at 1 and 4 threads differ");
}

/// One route of the fence board with KiCad's check and the repairs that
/// read its report, at `threads` search threads and an empty DRC cache of
/// its own (a shared cache would hand the second run the first's
/// reports): the bytes of the routed board and the open repair's line.
fn checked_route(label: &str, threads: usize) -> (Vec<u8>, String) {
    let root = scratch(label);
    let router = root.join("router.json");
    fs::write(
        &router,
        r#"{"ladder_budget_seconds": 2, "maximum_iterations": 6}"#,
    )
    .unwrap();
    let board = Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/fence/v4-2layer/fence");
    let output = Command::new(env!("CARGO_BIN_EXE_pcb-maker"))
        .env(
            "PCB_MAKER_LEDGER",
            std::env::temp_dir().join("pcb-maker-test-ledger.json"),
        )
        .arg("route-kicad-board")
        .arg(&board)
        .arg("fence")
        .arg(root.join("out"))
        .arg(&router)
        .args(["--reference", "none"])
        .env("PCB_MAKER_CACHE_DIR", root.join("cache"))
        .env("PCB_ROUTER_NO_WALL_GUARD", "1")
        .env("PCB_WORK_RATE", "3.15e6,150e6")
        .env("RAYON_NUM_THREADS", threads.to_string())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        matches!(output.status.code(), Some(0 | 1)),
        "route-kicad-board ({label}) exited with {:?}:\n{text}",
        output.status.code()
    );
    let bytes = fs::read(root.join("out/fence.kicad_pcb")).unwrap();
    let repair = text
        .lines()
        .find(|line| line.starts_with("open repair:"))
        .unwrap_or_default()
        .to_string();
    let _ = fs::remove_dir_all(&root);
    (bytes, repair)
}

/// The same binary on the same input writes the same board, KiCad's
/// check and the repairs after it included: KiCad names a missing
/// connection by other items from run to run (`open_witness`), and until
/// 2026-12-10 a repair accepted or refused its copper by the names.
#[test]
fn a_checked_route_writes_the_same_board_again_at_four_threads() {
    if Command::new("kicad-cli").arg("version").output().is_err() {
        eprintln!("kicad-cli is not on the PATH: the checked route needs KiCad; skipped");
        return;
    }
    let (first, repair) = checked_route("first", 1);
    let (again, again_repair) = checked_route("again", 4);
    eprintln!("{repair}");
    assert!(
        first == again,
        "the routed board differs on the second run (4 threads): `{repair}` and `{again_repair}`"
    );
}
