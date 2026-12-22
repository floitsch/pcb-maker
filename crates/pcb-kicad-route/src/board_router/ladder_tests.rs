// Copyright (C) 2026 Toit contributors.

//! The attempt ladder's transitions with a scripted runner (`Fake`): the
//! probes and their leader, the rungs and their seed retry, the finer
//! pitches, the seed rounds, the narrow-signal step, with the reserve and
//! the work bound, and the fault isolation of every attempt.

use super::*;
use std::sync::Mutex;

/// What the scripted runner was asked to do, in order.
#[derive(Clone, Debug, PartialEq)]
enum Call {
    Probe {
        mode: usize,
        work: f64,
    },
    /// A probe on the lattice with lines at the pin rows.
    LinesProbe {
        mode: usize,
        work: f64,
    },
    /// A probe with the recognised pairs planned as coupled runs.
    PairsProbe {
        mode: usize,
        work: f64,
    },
    Resume {
        negotiation: f64,
        deadline_work: Option<f64>,
    },
    Route(Routed),
}

/// One routed attempt as the runner saw it.
#[derive(Clone, Debug, PartialEq)]
struct Routed {
    rung: &'static str,
    /// None: the regular lattice.
    pitch: Option<f64>,
    seeds: usize,
    first_seed: u64,
    narrow: bool,
    deadline_work: Option<f64>,
    negotiation: Option<f64>,
    /// On the lattice with lines at the pin rows.
    lines: bool,
}

/// An attempt's open connections and work in seconds (at most its work
/// deadline, as a router stops there).
#[derive(Clone, Copy, Debug)]
struct Outcome {
    open: usize,
    work: f64,
}

/// A probing router of the scripted runner.
struct FakeProbe {
    mode: usize,
    /// Its static maps' key (`statics_key_of`).
    key: u128,
    expansions: u64,
    pour: f64,
    /// Its limit counts its pour work (`limits_count_all`).
    counts_all: bool,
    /// On the lattice with lines at the pin rows.
    lines: bool,
    /// With the recognised pairs planned as coupled runs.
    pairs: bool,
}

/// A scripted attempt's outcome by what it routes (None: it panics).
type Script = Box<dyn Fn(&Routed) -> Option<Outcome> + Sync>;

/// The scripted runner: a board of `layers` and `connections`, the probes'
/// unfinished nets by rung, the continued probe's outcome and every other
/// attempt's (None: the attempt panics, as a router bug would).
struct Fake {
    layers: usize,
    connections: usize,
    probes: Vec<usize>,
    /// A probe whose router panics (the runner's own, not the test hook).
    panicking_probe: Option<usize>,
    continued: Outcome,
    route: Script,
    calls: Mutex<Vec<Call>>,
    /// Every routed attempt's manual spokes' work and the work of its
    /// first negotiation iteration (its report's).
    spokes: f64,
    first_iteration: f64,
    /// Every routed attempt's pour work (a probe's: `probe_pour`), every
    /// router's build and every lowering's work.
    pour: f64,
    probe_pour: f64,
    /// Per rung, a probe's pour work instead of `probe_pour` (empty: none).
    probe_pours: Vec<f64>,
    probe_first_pass: f64,
    held_keys: Mutex<Vec<u128>>,
    build: f64,
    lowering: f64,
    /// The part of `build` routers of the same static maps share
    /// (`SharedBuild::statics`, keyed by `statics_key_of`).
    shared_statics: f64,
    /// The memory limits as the runner measures them (how many routers
    /// run side by side).
    limits: MemoryLimits,
    /// The pads of rows the regular lattice misses an exit of, the pads
    /// a probe leaves unfinished, and the probes' unfinished nets on the
    /// lattice with lines by rung (empty: as without).
    missed: Vec<String>,
    probe_open: Vec<String>,
    lines_probes: Vec<usize>,
    /// The nets a probe with the recognised pairs planned leaves
    /// unfinished, and how many attempts routed with them planned.
    pairs_probe: usize,
    paired_routes: Mutex<usize>,
    /// The recognised pairs have no coupled run on this placement.
    pairs_without_runs: bool,
    /// KiCad's unconnected pads of every routed attempt ("Pad 1 [N] of
    /// U1 on F.Cu"), written to its drc.json (empty: none written).
    drc_open: Vec<String>,
    /// Candidate vias and native fixture per rung. None is a missing report.
    ranked: BTreeMap<&'static str, (usize, Option<serde_json::Value>)>,
}

/// The scripted runner's static maps' key of a rung on a lattice: the
/// exclusive planes act on the router, not on the maps (the connect
/// rung's), every other rung and pitch has its own.
fn statics_key_of(attempt: &KiCadBoardRouterConfig, connect: bool) -> u128 {
    let rung = match rung_of(attempt, connect) {
        "exclusive" => "connect",
        rung => rung,
    };
    let pitch = attempt
        .tuning
        .pitches
        .as_ref()
        .map_or(0, |pitches| (pitches[0] * 1.0e4).round() as u128);
    let index = ["connect", "skeleton", "stubs", "tracks"]
        .iter()
        .position(|other| *other == rung)
        .unwrap_or(9) as u128;
    // A board with the pairs' coupled runs planned is another board.
    let pairs = if attempt.pairs_first_on() {
        PAIRS_KEY
    } else {
        0
    };
    1 + index * 100_000 + pitch + pairs
}

/// What `statics_key_of` adds for a board with the pairs' runs planned.
const PAIRS_KEY: u128 = 1 << 100;

impl Fake {
    fn new(route: impl Fn(&Routed) -> Option<Outcome> + Sync + 'static) -> Self {
        Self {
            layers: 2,
            connections: 50,
            probes: Vec::new(),
            panicking_probe: None,
            continued: Outcome { open: 0, work: 1.0 },
            route: Box::new(route),
            calls: Mutex::new(Vec::new()),
            spokes: 0.0,
            first_iteration: 0.0,
            pour: 0.0,
            probe_pour: 0.0,
            probe_pours: Vec::new(),
            probe_first_pass: 0.0,
            held_keys: Mutex::new(Vec::new()),
            build: 0.0,
            lowering: 0.0,
            shared_statics: 0.0,
            limits: machine(),
            missed: Vec::new(),
            probe_open: Vec::new(),
            lines_probes: Vec::new(),
            pairs_probe: 0,
            paired_routes: Mutex::new(0),
            pairs_without_runs: false,
            drc_open: Vec::new(),
            ranked: BTreeMap::new(),
        }
    }

    /// A routed or probing router's shared parts (`RouterWork::shared`).
    fn shared(&self, key: u128) -> core::router::SharedBuild {
        core::router::SharedBuild {
            statics: (self.shared_statics > 0.0).then_some((key, self.shared_statics)),
            masks: None,
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    fn routes(&self) -> Vec<Routed> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::Route(routed) => Some(routed),
                _ => None,
            })
            .collect()
    }
}

/// The rung an attempt's configuration names.
fn rung_of(attempt: &KiCadBoardRouterConfig, connect: bool) -> &'static str {
    if !connect {
        "tracks"
    } else if attempt.exclusive_planes == Some(true) {
        "exclusive"
    } else if attempt.tuning.fixed_plane_stubs == Some(true) {
        "stubs"
    } else if attempt.tuning.plane_skeleton == Some(true) {
        "skeleton"
    } else {
        "connect"
    }
}

/// A routed board's report with `open` connections and `work` seconds of
/// work on a lattice of `pitch` mm.
fn report(open: usize, work: f64, pitch: f64) -> KiCadBoardRouterResult {
    KiCadBoardRouterResult {
        generated_pad_leaf_ids: Vec::new(),
        board_id: "t".into(),
        route_reuse: None,
        closed_reuse_drc: None,
        checked_layout_refill: None,
        routable_connections: 50,
        routed_connections: 50 - open.min(50),
        unconnected_terminals: open,
        vias: 10 + open,
        length_mm: 100.0,
        saved_copper: None,
        input_connectivity: None,
        grid_pitch_mm: pitch,
        grid_nodes: [100, 100],
        iterations: 1,
        searches: 1,
        expansions: (work * core::router::expansions_per_second()).round() as u64,
        lowering_seconds: 0.0,
        routing_seconds: work,
        internal_verification_seconds: 0.0,
        native_verification_seconds: 0.0,
        internal_violations: Vec::new(),
        native: None,
        native_candidate_errors: None,
        model_precedes_additive_repair: false,
        open_repair: None,
        model_precedes_generated_pad_via_repair: false,
        model_precedes_body_near_grid_retry: false,
        pours: String::new(),
        nets: Vec::new(),
        congestion: Vec::new(),
        grid_origin: [0.0, 0.0],
        pin_swaps: None,
        diagnostics: KiCadRoutingDiagnostics::default(),
        cut: Vec::new(),
        work_seconds: 0.0,
        kicad_check_work_seconds: 0.0,
        kicad_checks_charged: 0,
        skipped: Vec::new(),
        neck_repair: None,
        rules: KiCadRulesSummary::default(),
        maps_mb: 100.0,
        work_bound_seconds: None,
        memory_limits: String::new(),
        attempts_failed: Vec::new(),
        manual_spokes_work_seconds: 0.0,
        first_iteration_expansions: 0,
        pour_work_seconds: 0.0,
        build_work_seconds: 0.0,
        shared_build: Default::default(),
        lowering_work_seconds: 0.0,
        wall_accounting: None,
        kept_copper: None,
        vias_in_pads: None,
        diff_pairs: None,
        lengths: Vec::new(),
        length_groups: Vec::new(),
        warnings: Vec::new(),
        pour_quality: Vec::new(),
        pour_loss: None,
        predicted_starved_thermals: Vec::new(),
        solid_by_model: Vec::new(),
        solid_starved: None,
        negotiation_stop: String::new(),
        attempts: Vec::new(),
        pin_lines: None,
        pin_rows_missed: None,
    }
}

/// Writes an attempt's directory as a router would.
fn write_board(directory: &Path, what: &str) -> Result<(), String> {
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    fs::write(directory.join("board"), what).map_err(|error| error.to_string())
}

impl LadderRunner for Fake {
    /// The board's static maps' key.
    type Board = u128;
    type Probe = FakeProbe;
    type Routed = Outcome;
    type Hold = u128;

    fn lower(&self, attempt: &KiCadBoardRouterConfig, connect: bool) -> Result<u128, String> {
        Ok(statics_key_of(attempt, connect))
    }

    fn size(&self, board: &u128) -> (usize, usize) {
        // A coupled run is a net of its own: a connection more.
        let runs = usize::from(*board >= PAIRS_KEY && !self.pairs_without_runs);
        (self.layers, self.connections + runs)
    }

    fn build(&self, board: &u128, attempt: &KiCadBoardRouterConfig, _: bool) -> FakeProbe {
        FakeProbe {
            mode: usize::MAX,
            key: *board,
            expansions: 0,
            pour: 0.0,
            counts_all: attempt.limits_count_all,
            lines: attempt.pin_lines == Some(true),
            pairs: attempt.pairs_first_on(),
        }
    }

    fn hold(&self, board: &u128, _: &KiCadBoardRouterConfig) -> u128 {
        self.held_keys.lock().unwrap().push(*board);
        *board
    }

    fn hold_key(&self, hold: &u128) -> Option<u128> {
        Some(*hold)
    }

    fn statics_key(&self, board: &u128, _: &KiCadBoardRouterConfig) -> Option<u128> {
        Some(*board)
    }

    fn maps_mb(&self, _: &FakeProbe) -> Option<f64> {
        Some(100.0)
    }

    fn statics_mb(&self, _: &FakeProbe) -> Option<f64> {
        Some(40.0)
    }

    fn probe(&self, probe: &mut FakeProbe, work: f64, mode: usize) -> usize {
        self.calls.lock().unwrap().push(if probe.pairs {
            Call::PairsProbe { mode, work }
        } else if probe.lines {
            Call::LinesProbe { mode, work }
        } else {
            Call::Probe { mode, work }
        });
        if self.panicking_probe == Some(mode) {
            panic!("index out of bounds in the probe of rung {mode}");
        }
        probe.mode = mode;
        // A limit of all its work: its pour work comes out of it.
        let pour = self
            .probe_pours
            .get(mode)
            .copied()
            .unwrap_or(self.probe_pour);
        let search = if probe.counts_all { work - pour } else { work }.max(self.probe_first_pass);
        probe.expansions = (search * core::router::expansions_per_second()).round() as u64;
        probe.pour = pour;
        if probe.pairs {
            return self.pairs_probe;
        }
        if probe.lines && !self.lines_probes.is_empty() {
            return self.lines_probes[mode];
        }
        self.probes[mode]
    }

    fn work(&self, probe: &FakeProbe) -> RouterWork {
        RouterWork {
            expansions: probe.expansions,
            first_iteration_expansions: core::router::negotiation_expansions(self.probe_first_pass),
            pour: probe.pour,
            build: self.build,
            shared: self.shared(probe.key),
        }
    }

    fn lowering_work(&self, _: &u128) -> f64 {
        self.lowering
    }

    fn speak(&self, _: &mut FakeProbe, _: &KiCadBoardRouterConfig) {}

    fn resume(&self, probe: FakeProbe, limits: ResumeLimits) -> (Outcome, RouterWork) {
        self.calls.lock().unwrap().push(Call::Resume {
            negotiation: limits.negotiation,
            deadline_work: limits.deadline_work,
        });
        let probed = probe.expansions as f64 / core::router::expansions_per_second();
        let work = self.continued.work.min(
            limits
                .deadline_work
                .map_or(f64::INFINITY, |end| end - probed),
        );
        let mut charged = self.work(&probe);
        charged.expansions += (work * core::router::expansions_per_second()) as u64;
        charged.pour += self.pour;
        (self.continued, charged)
    }

    fn write(
        &self,
        _: &u128,
        routed: Outcome,
        _: &KiCadBoardRouterConfig,
        directory: &Path,
        _: f64,
    ) -> Result<KiCadBoardRouterResult, String> {
        write_board(directory, "continued")?;
        let mut result = report(routed.open, routed.work, 0.1);
        result.pour_work_seconds = self.probe_pour + self.pour;
        result.build_work_seconds = self.build;
        Ok(result)
    }

    fn route_lowered(
        &self,
        directory: &Path,
        attempt: &KiCadBoardRouterConfig,
        connect: bool,
        board: u128,
    ) -> Result<KiCadBoardRouterResult, String> {
        assert_eq!(board, statics_key_of(attempt, connect));
        self.route(directory, attempt, connect)
    }

    fn route(
        &self,
        directory: &Path,
        attempt: &KiCadBoardRouterConfig,
        connect: bool,
    ) -> Result<KiCadBoardRouterResult, String> {
        let routed = Routed {
            rung: rung_of(attempt, connect),
            pitch: attempt.tuning.pitches.as_ref().map(|pitches| pitches[0]),
            seeds: attempt.seeds.unwrap_or(1),
            first_seed: attempt.tuning.first_seed.unwrap_or(0),
            narrow: attempt.use_narrow_signals == Some(true),
            deadline_work: attempt.router_deadline_work,
            negotiation: attempt.tuning.negotiation_seconds,
            lines: attempt.pin_lines == Some(true),
        };
        if attempt.pairs_first_on() {
            *self.paired_routes.lock().unwrap() += 1;
        }
        self.calls.lock().unwrap().push(Call::Route(routed.clone()));
        let Some(outcome) = (self.route)(&routed) else {
            panic!("a router assertion in rung {}", routed.rung);
        };
        let work = outcome
            .work
            .min(routed.deadline_work.unwrap_or(f64::INFINITY));
        write_board(directory, routed.rung)?;
        if !self.drc_open.is_empty() {
            let items: Vec<serde_json::Value> = self
                .drc_open
                .iter()
                .map(|pad| serde_json::json!({"items": [{"description": pad}]}))
                .collect();
            fs::write(
                directory.join("drc.json"),
                serde_json::json!({ "unconnected_items": items }).to_string(),
            )
            .map_err(|error| error.to_string())?;
        }
        let mut result = report(outcome.open, work, routed.pitch.unwrap_or(0.1));
        if let Some((vias, _)) = self.ranked.get(routed.rung) {
            result.vias = *vias;
        }
        result.manual_spokes_work_seconds = self.spokes;
        result.pour_work_seconds = self.pour + self.spokes;
        result.build_work_seconds = self.build;
        result.shared_build = self.shared(statics_key_of(attempt, connect));
        result.lowering_work_seconds = self.lowering;
        result.first_iteration_expansions =
            (self.first_iteration.min(work) * core::router::expansions_per_second()).round() as u64;
        Ok(result)
    }

    fn check(
        &self,
        result: &mut KiCadBoardRouterResult,
        directory: &Path,
    ) -> Result<usize, String> {
        if !self.ranked.is_empty() {
            let rung = fs::read_to_string(directory.join("board")).map_err(|e| e.to_string())?;
            if let Some((_, findings)) = self.ranked.get(rung.as_str()) {
                result.native = Some(verification::VerificationReport {
                    board_id: "t".into(),
                    complete: false,
                    erc_violations: 0,
                    drc_design_violations: findings
                        .as_ref()
                        .and_then(|drc| drc["violations"].as_array())
                        .map_or(0, Vec::len),
                    schematic_parity_checked: false,
                    schematic_parity_issues: 0,
                    selected_net_unconnected_items: 0,
                    intentional_no_connect_groups: 0,
                    library_metadata_warnings: 0,
                    erc_library_warnings: BTreeMap::new(),
                });
                if let Some(findings) = findings {
                    fs::write(directory.join("drc.json"), findings.to_string())
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(1)
    }

    fn starved(&self, _: &Path) -> usize {
        0
    }

    fn memory_limits(&self) -> MemoryLimits {
        self.limits.clone()
    }

    fn missed_row_pads(&self, _: &KiCadBoardRouterConfig) -> Vec<String> {
        self.missed.clone()
    }

    fn probe_open_pads(&self, _: &FakeProbe) -> Vec<String> {
        self.probe_open.clone()
    }
}

/// A machine of 64 GB with 32 GB available and no limit of the process's
/// own.
fn machine() -> MemoryLimits {
    MemoryLimits::resolve(&MemoryInputs {
        virtual_mb: 400.0,
        resident_mb: 100.0,
        total_mb: Some(64000.0),
        available_mb: Some(32000.0),
        ..MemoryInputs::default()
    })
}

/// Route mode on a budget of `budget` s, without KiCad's check.
fn route_mode(budget: f64) -> KiCadBoardRouterConfig {
    KiCadBoardRouterConfig {
        skip_native_verification: true,
        ladder_budget_seconds: Some(budget),
        ..KiCadBoardRouterConfig::default()
    }
}

#[test]
fn a_reserved_route_ceiling_keeps_the_route_mode_recipe() {
    let mut config = route_mode(120.0);
    let path = Path::new("test-output");
    let ordinary_bound = ladder(&config, path, 6).work_bound;
    assert_eq!(ordinary_bound, Some(126.0));
    config.ladder_work_ceiling = Some(120.0);
    let protected = ladder(&config, path, 6);
    assert_eq!(protected.work_bound, Some(120.0));
    assert!(protected.leader_first);
}

/// `config` with signals narrower than the classes (the narrow-signal
/// step applies).
fn with_narrow_step(mut config: KiCadBoardRouterConfig) -> KiCadBoardRouterConfig {
    config.default_rules = Some(KiCadConnectionRoutingRules {
        trace_width_mm: 0.25,
        clearance_mm: 0.2,
        via_size_mm: 0.6,
        via_drill_mm: 0.3,
    });
    config.narrow_signal_mm = Some(0.15);
    config
}

/// A scratch output directory of the test `name`.
fn output(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("pcb-maker-ladder-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root.join("out")
}

/// The ladder of a board with pours on `layers` layers.
fn ladder<'a>(config: &'a KiCadBoardRouterConfig, output: &'a Path, layers: usize) -> Ladder<'a> {
    Ladder::new(
        config,
        output,
        vec!["GND".into()],
        layers,
        machine(),
        Some(64000.0),
    )
}

/// What the ladder kept: its open count and the attempt's directory.
fn kept(ladder: &Ladder, output: &Path) -> (usize, String) {
    (
        ladder.best.as_ref().expect("a board").0.0,
        fs::read_to_string(output.join("board")).unwrap(),
    )
}

#[test]
fn a_provisional_reroute_stops_checking_at_its_separate_native_limit() {
    let ordinary = KiCadBoardRouterConfig {
        skip_native_verification: false,
        ..route_mode(800.0)
    };
    let limited = KiCadBoardRouterConfig {
        provisional_native_check_limit: Some(1),
        ..ordinary.clone()
    };
    for (config, name) in [
        (&ordinary, "checks-unlimited"),
        (&limited, "checks-limited"),
    ] {
        let out = output(name);
        let fake = Fake::new(|attempt| {
            Some(Outcome {
                open: if attempt.rung == "tracks" { 1 } else { 5 },
                work: 5.0,
            })
        });
        let mut attempts = ladder(config, &out, 2);
        attempts.run(&fake).unwrap();
        if config.provisional_native_check_limit.is_some() {
            assert_eq!(attempts.checks_charged.checks, 1);
        } else {
            assert!(attempts.checks_charged.checks > 1);
        }
        assert!(attempts.best.is_some());
    }
}

#[test]
fn the_rungs_follow_the_board_layers_and_pour_mode() {
    let auto = KiCadBoardRouterConfig::default();
    assert_eq!(
        ladder_rungs(&auto, false, false),
        vec![(false, false, false, false)]
    );
    assert_eq!(
        ladder_rungs(&auto, true, true),
        vec![
            (true, false, false, false),
            (true, true, false, false),
            (false, false, false, false)
        ]
    );
    assert_eq!(
        ladder_rungs(&auto, true, false),
        vec![
            (true, false, true, false),
            (true, false, false, false),
            (true, false, false, true),
            (false, false, false, false)
        ]
    );
    let tracks = KiCadBoardRouterConfig {
        pours: KiCadPourMode::Tracks,
        ..KiCadBoardRouterConfig::default()
    };
    assert_eq!(ladder_rungs(&tracks, true, false).len(), 1);
    // The default lattices are 0.127 to 0.1 mm: both finer pitches.
    assert_eq!(
        ladder_pitches(&auto),
        vec![None, Some(vec![0.075]), Some(vec![0.05])]
    );
}

#[test]
fn a_checked_rung_with_fewer_native_errors_beats_fewer_vias_at_the_same_open_count() {
    use serde_json::json;

    let mut config = route_mode(90.0);
    config.skip_native_verification = false;
    config.tuning.leader_first = Some(false);
    let mut fake = Fake::new(|_| Some(Outcome { open: 4, work: 5.0 }));
    let drc = |findings| {
        json!({
            "included_severities": ["error", "warning", "exclusion"],
            "unconnected_items": [],
            "violations": findings,
        })
    };
    fake.ranked = BTreeMap::from([
        (
            "exclusive",
            (
                198,
                Some(drc(vec![
                    json!({"type": "skew_out_of_range", "severity": "error"});
                    8
                ])),
            ),
        ),
        (
            "connect",
            (
                296,
                Some(drc({
                    let mut findings = vec![
                        json!({"type": "diff_pair_uncoupled_length_too_long", "severity": "error"});
                        7
                    ];
                    findings.extend([
                        json!({"type": "clearance", "severity": "warning"}),
                        json!({"type": "clearance", "severity": "error", "excluded": true}),
                        json!({"type": "silk_overlap", "severity": "error"}),
                    ]);
                    findings
                })),
            ),
        ),
    ]);
    for (out, incomplete) in [
        ("native-rank-missing", None),
        ("native-rank-partial", Some(json!({"violations": []}))),
    ] {
        let out = output(out);
        fake.ranked.insert("tracks", (2, incomplete));
        let mut ladder = ladder(&config, &out, 4);
        ladder.run(&fake).unwrap();
        assert_eq!(kept(&ladder, &out), (4, "connect".into()));
        let ledger = ladder.attempt_ledger();
        assert!(
            ledger
                .iter()
                .any(|attempt| attempt.native_candidate_errors == Some(8))
        );
        let selected = ledger.iter().find(|attempt| attempt.selected).unwrap();
        assert_eq!(
            (selected.native_candidate_errors, selected.vias),
            (Some(7), 296)
        );
        assert!(
            ledger
                .iter()
                .any(|attempt| attempt.vias == 2 && attempt.native_candidate_errors.is_none())
        );
    }
}

#[test]
fn the_test_hook_names_a_kind_and_which_attempt_of_it() {
    assert_eq!(
        TestPanic::parse("probe:2"),
        Some(TestPanic {
            kind: "probe".into(),
            nth: 2
        })
    );
    assert_eq!(TestPanic::parse("rung").map(|hook| hook.nth), Some(1));
    assert_eq!(TestPanic::parse("rung:all").map(|hook| hook.nth), Some(0));
    assert_eq!(TestPanic::parse("rung:0"), None);
    assert_eq!(TestPanic::parse(""), None);
    assert!(
        isolate(|| panic!("boom {}", 1))
            .unwrap_err()
            .contains("boom 1")
    );
    assert_eq!(isolate(|| 7), Ok(7));
}

/// A four-layer board with enough connections is probed: every rung
/// negotiates briefly, the one with the fewest unfinished nets continues,
/// and a complete continuation ends the ladder (no rung, no seeds, no
/// step).
#[test]
fn the_probes_lead_and_a_complete_continuation_finishes() {
    let config = with_narrow_step(route_mode(100.0));
    let out = output("probes");
    let mut fake = Fake::new(|_| Some(Outcome { open: 5, work: 5.0 }));
    fake.layers = 4;
    fake.connections = 200;
    fake.probes = vec![30, 10, 20, 40];
    fake.continued = Outcome {
        open: 0,
        work: 20.0,
    };
    let mut ladder = ladder(&config, &out, 4);
    ladder.run(&fake).unwrap();
    let calls = fake.calls();
    // The probes share half the budget: 12.5 s each over four rungs.
    let mut probes: Vec<usize> = calls
        .iter()
        .filter_map(|call| match call {
            Call::Probe { mode, work } => {
                assert_eq!(*work, 12.5);
                Some(*mode)
            }
            _ => None,
        })
        .collect();
    // Side by side: in any order.
    probes.sort();
    assert_eq!(probes, vec![0, 1, 2, 3]);
    let Call::Resume {
        negotiation,
        deadline_work,
    } = calls[4].clone()
    else {
        panic!("the leader continues: {calls:?}");
    };
    // A third of what is left under the bound (105 - 50) at least 60 s,
    // but at most half of it, and the router stops at the bound (its
    // probe's work counted in it).
    assert!((negotiation - 27.5).abs() < 1e-6, "{negotiation}");
    assert!((deadline_work.unwrap() - (12.5 + 55.0)).abs() < 1e-6);
    assert_eq!(calls.len(), 5, "{calls:?}");
    assert_eq!(kept(&ladder, &out), (0, "continued".into()));
    assert!((ladder.work - 70.0).abs() < 1e-6, "{}", ladder.work);
    assert!(ladder.failed.is_empty());
}

/// A panic in one probe is recorded and the ladder goes on: the next best
/// probe leads, its continuation is the board.
#[test]
fn a_panic_in_one_probe_is_recorded_and_the_next_leads() {
    let config = route_mode(100.0);
    for hooked in [true, false] {
        let out = output(if hooked { "probe-hook" } else { "probe-router" });
        let mut fake = Fake::new(|_| Some(Outcome { open: 5, work: 5.0 }));
        fake.layers = 4;
        fake.connections = 200;
        fake.probes = vec![30, 10, 20, 40];
        fake.continued = Outcome {
            open: 2,
            work: 20.0,
        };
        let mut ladder = ladder(&config, &out, 4);
        if hooked {
            // The second probe, rung 1's (the leader without the panic).
            ladder.panic_at = TestPanic::parse("probe:2");
        } else {
            fake.panicking_probe = Some(1);
        }
        ladder.run(&fake).unwrap();
        assert_eq!(ladder.failed.len(), 1, "{:?}", ladder.failed);
        assert!(
            ladder.failed[0].starts_with("the probe of rung pours=connect: panic: "),
            "{:?}",
            ladder.failed
        );
        assert!(
            ladder.failed[0].contains(if hooked {
                TEST_PANIC_ATTEMPT
            } else {
                "index out of bounds"
            }),
            "{:?}",
            ladder.failed
        );
        // Rung 2 (20 unfinished) led and continued; the regular rungs
        // other than it ran after (it left 2 open).
        let routes = fake.routes();
        assert!(
            routes
                .iter()
                .all(|routed| routed.rung != "stubs" || routed.pitch.is_some())
        );
        assert!(ladder.best.is_some());
    }
}

/// The continuation's panic leaves no board from the probes: the regular
/// rungs all run, the probed one too.
#[test]
fn a_panic_in_the_continuation_falls_back_to_the_rungs() {
    let config = route_mode(100.0);
    let out = output("continuation");
    let mut fake = Fake::new(|routed| {
        Some(Outcome {
            open: if routed.rung == "tracks" { 0 } else { 3 },
            work: 4.0,
        })
    });
    fake.layers = 4;
    fake.connections = 200;
    fake.probes = vec![30, 10, 20, 40];
    let mut ladder = ladder(&config, &out, 4);
    ladder.panic_at = TestPanic::parse("continuation");
    ladder.run(&fake).unwrap();
    assert_eq!(ladder.failed.len(), 1);
    assert!(ladder.failed[0].starts_with("the continuation of the probed rung pours=connect"));
    let mut rungs: Vec<&str> = fake.routes().iter().map(|routed| routed.rung).collect();
    // The first alone, the others side by side in any order.
    rungs[1..].sort();
    // The rungs after the first run side by side; the plane stubs' is
    // then not judged (they only count when a pour net's pads stayed
    // open, none here: the report lists no nets).
    assert_eq!(rungs, vec!["exclusive", "connect", "stubs", "tracks"]);
    assert_eq!(kept(&ladder, &out), (0, "tracks".into()));
}

/// The leader first, its switch and its gate: route mode on two rungs or
/// more unless the setting or the environment turns it off; a rung runs
/// after the leader where its measure is at most twice the leader's, or
/// where either was not measured.
#[test]
fn the_leader_first_applies_in_route_mode_and_gates_by_twice_the_leader() {
    assert!(leader_first_applies(None, true, 4));
    assert!(leader_first_applies(Some(true), true, 2));
    assert!(!leader_first_applies(Some(false), true, 4));
    // A layout's ladder keeps its order; one rung has no other mode.
    assert!(!leader_first_applies(None, false, 4));
    assert!(!leader_first_applies(None, true, 1));
    assert!(leader_gate_admits(Some(20), Some(10)));
    assert!(!leader_gate_admits(Some(21), Some(10)));
    assert!(!leader_gate_admits(Some(1), Some(0)));
    assert!(leader_gate_admits(None, Some(10)));
    assert!(leader_gate_admits(Some(300), None));
}

/// A probed board, leader first: the continued leader's seed round, then
/// the leader on each finer pitch, then the rungs whose probe left at most
/// twice the leader's unfinished nets on the regular pitch and the finer
/// ones; the rungs the gate keeps out never run and `skipped` says why.
/// The attempts share what is left as they start (a seed round one share),
/// and the work stays within the bound.
#[test]
fn route_mode_probed_board_runs_the_leader_first() {
    let config = route_mode(1000.0);
    let out = output("leader-probed");
    let mut fake = Fake::new(|routed| {
        Some(Outcome {
            open: 3,
            work: if routed.pitch.is_some() { 30.0 } else { 20.0 },
        })
    });
    fake.layers = 4;
    fake.connections = 200;
    // exclusive 30, connect 10 (the leader), stubs 25, tracks 15.
    fake.probes = vec![30, 10, 25, 15];
    fake.continued = Outcome {
        open: 3,
        work: 40.0,
    };
    let mut ladder = ladder(&config, &out, 4);
    ladder.run(&fake).unwrap();
    let routes = fake.routes();
    let order: Vec<(&str, Option<f64>, usize)> = routes
        .iter()
        .map(|routed| (routed.rung, routed.pitch, routed.seeds))
        .collect();
    assert_eq!(
        order,
        vec![
            // (A) the leader's seed round,
            ("connect", None, 4),
            // (B) the leader on the finer pitches,
            ("connect", Some(0.075), 1),
            ("connect", Some(0.05), 1),
            // (C) the rung the gate admits (15 <= 2 x 10) on the regular
            // pitch, (D) on the finer ones,
            ("tracks", None, 1),
            ("tracks", Some(0.075), 1),
            ("tracks", Some(0.05), 1),
            // and the best rung's seed rounds after.
            ("connect", None, 4),
            ("connect", None, 4),
        ],
        "{routes:?}"
    );
    // Exclusive planes (30) and the plane stubs (25) are kept out.
    let kept_out: Vec<&String> = ladder
        .skipped
        .iter()
        .filter(|note| note.contains("leader_first"))
        .collect();
    assert_eq!(kept_out.len(), 2, "{:?}", ladder.skipped);
    assert!(kept_out[0].contains("pours=connect (exclusive planes)"));
    assert!(kept_out[0].contains("its probe left 30 unfinished"));
    assert!(kept_out[1].contains("pours=connect (plane stubs)"));
    // Every attempt had a work deadline, the seed round a share of four
    // (the round, two finer pitches, one admitted rung): its seeds a
    // quarter of that each; the ladder stays within its bound.
    assert!(routes.iter().all(|routed| routed.deadline_work.is_some()));
    let bound = ladder_work_bound(1000.0);
    let probes = 4.0 * bounded_probe_seconds(75.0, 1000.0, 4);
    let left = bound - probes - 40.0;
    assert!(
        (routes[0].deadline_work.unwrap() - left / 4.0 / 4.0).abs() < 1e-6,
        "{routes:?}"
    );
    assert!(ladder.work <= bound + 1e-6, "{}", ladder.work);
    assert!(ladder.failed.is_empty());
}

/// A board without probes, leader first: its rungs run on the regular
/// pitch as before but for the last rung's seed retry; the best of them
/// leads: its seed round, its finer pitches, then the other rungs whose
/// regular attempt left at most twice its open count on those pitches.
#[test]
fn route_mode_unprobed_board_runs_the_best_rung_first() {
    let config = route_mode(1000.0);
    let out = output("leader-unprobed");
    let fake = Fake::new(|routed| {
        Some(Outcome {
            open: match (routed.rung, routed.pitch, routed.seeds) {
                ("tracks", Some(0.05), _) => 0,
                ("tracks", ..) => 2,
                _ => 5,
            },
            work: 10.0,
        })
    });
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    let order: Vec<(&str, Option<f64>, usize)> = fake
        .routes()
        .iter()
        .map(|routed| (routed.rung, routed.pitch, routed.seeds))
        .collect();
    // The skeleton rung is skipped (no pour pad open); connect (5 open)
    // is more than twice the leader's 2: it does not run again.
    assert_eq!(
        order,
        vec![
            ("connect", None, 1),
            ("tracks", None, 1),
            ("tracks", None, 4),
            ("tracks", Some(0.075), 1),
            ("tracks", Some(0.05), 1),
        ]
    );
    assert_eq!(kept(&ladder, &out), (0, "tracks".into()));
    assert!(
        ladder
            .skipped
            .iter()
            .any(|note| note.contains("pours=connect did not run on the finer pitches")),
        "{:?}",
        ladder.skipped
    );
}

/// The regular ladder in route mode: the first rung alone with all that
/// is left, its work kept for the narrow-signal step once it leaves
/// connections open, the other rungs with an even share, the last rung's
/// seed retry, the finer pitches while their projection fits, the step
/// last with what was kept; the work stays within the bound.
#[test]
fn route_mode_rungs_seeds_and_the_narrow_step_stay_within_the_bound() {
    // The order before the leader first (`leader_ladder`).
    let mut config = with_narrow_step(route_mode(100.0));
    config.tuning.leader_first = Some(false);
    let out = output("bound");
    let fake = Fake::new(|routed| {
        Some(if routed.narrow {
            Outcome { open: 1, work: 6.0 }
        } else if routed.seeds > 1 {
            Outcome { open: 4, work: 3.0 }
        } else {
            Outcome {
                open: if routed.rung == "tracks" { 6 } else { 5 },
                work: 10.0,
            }
        })
    });
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    let routes = fake.routes();
    let bound = ladder_work_bound(100.0);
    // The first rung has all that is left under the bound.
    assert_eq!(routes[0].rung, "connect");
    assert_eq!(routes[0].pitch, None);
    assert_eq!(routes[0].deadline_work, Some(bound));
    // Its work (10 s) is kept for the step: the next rung (the skeleton
    // is skipped, no pour pad was open) shares the rest.
    assert_eq!(routes[1].rung, "tracks");
    assert!((routes[1].deadline_work.unwrap() - (bound - 10.0 - 10.0)).abs() < 1e-6);
    // The last rung's seed retry, four seeds sharing what is left.
    assert_eq!((routes[2].seeds, routes[2].first_seed), (4, 1));
    // The step is the last attempt, with what was kept.
    let step = routes.last().unwrap();
    assert!(step.narrow, "{routes:?}");
    assert!(
        routes[..routes.len() - 1]
            .iter()
            .all(|routed| !routed.narrow)
    );
    assert!(step.deadline_work.unwrap() >= 10.0 - 1e-9);
    // Every router had a work deadline, and the ladder's work stays
    // within the bound.
    assert!(routes.iter().all(|routed| routed.deadline_work.is_some()));
    assert!(ladder.work <= bound + 1e-6, "{}", ladder.work);
    // The tracks rung's seeds (4 open) beat the connect rung (5): the
    // step varies that attempt.
    assert_eq!(kept(&ladder, &out), (1, "tracks".into()));
    assert!(ladder.failed.is_empty());
}

/// Route mode: an attempt's manual spokes count in the ladder's work
/// beside its search, and the rungs after it share what is left of that.
#[test]
fn route_mode_counts_the_manual_spokes() {
    let config = route_mode(100.0);
    let out = output("spokes");
    let mut fake = Fake::new(|routed| {
        Some(Outcome {
            open: if routed.rung == "tracks" { 6 } else { 5 },
            work: 10.0,
        })
    });
    fake.spokes = 4.0;
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    let routes = fake.routes();
    let bound = ladder_work_bound(100.0);
    assert_eq!(routes[0].deadline_work, Some(bound));
    // The first attempt counted 10 s of search and 4 s of spokes (pour
    // work, all of it charged); the next rung's share of what is left is
    // search work in the proportion of the first attempt's, 10 of 14.
    assert_eq!(routes[1].rung, "tracks");
    assert!(
        (routes[1].deadline_work.unwrap() - (bound - 14.0) * 10.0 / 14.0).abs() < 1e-6,
        "{routes:?}"
    );
    assert!(ladder.work <= bound + 1e-6, "{}", ladder.work);
}

/// Route mode: every kind of an attempt's work counts in the ladder's
/// (its search, its pour analyses, its lattice's build, its board's
/// lowering), and a share of what is left is a router's limit in search
/// work by the share of search in the routers' work so far.
#[test]
fn route_mode_charges_all_the_work() {
    let config = route_mode(100.0);
    let out = output("charges");
    let mut fake = Fake::new(|routed| {
        Some(Outcome {
            open: if routed.rung == "tracks" { 6 } else { 5 },
            work: 10.0,
        })
    });
    fake.pour = 3.0;
    fake.build = 1.0;
    fake.lowering = 0.5;
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    let routes = fake.routes();
    let bound = ladder_work_bound(100.0);
    // The first attempt has all of the bound but the first rung's
    // lowering for the probes (which a two-layer board does not get):
    // nothing is known of its proportions yet.
    assert_eq!(routes[0].deadline_work, Some(bound - 0.5));
    // It counted 10 + 3 + 1 + 0.5 s; of its routers' 14 s (the lowerings
    // apart) 10 were search.
    assert_eq!(routes[1].rung, "tracks");
    assert!(
        (routes[1].deadline_work.unwrap() - (bound - 15.0) * 10.0 / 14.0).abs() < 1e-6,
        "{routes:?}"
    );
    let charged = ladder.charged;
    let attempts = routes.iter().map(|routed| routed.seeds as f64).sum::<f64>();
    assert!(
        (charged.pour_seconds - 3.0 * attempts).abs() < 1e-6,
        "{charged:?}"
    );
    assert!(
        (charged.lattice_seconds - attempts).abs() < 1e-6,
        "{charged:?}"
    );
    // One lowering an attempt (seeds share theirs) and the probes' first.
    assert!(
        (charged.lowering_seconds - 0.5 * (routes.len() as f64 + 1.0)).abs() < 1e-6,
        "{charged:?}"
    );
    assert_eq!(charged.kicad_check_seconds, 0.0);
    let sum = charged.search_seconds
        + charged.pour_seconds
        + charged.lattice_seconds
        + charged.lowering_seconds;
    assert!(
        (ladder.work - sum).abs() < 1e-6,
        "{} {charged:?}",
        ladder.work
    );
}

/// Route mode: the probes count their pour analyses, their lattices and
/// the rungs' lowerings, and the leader's continuation stops where the
/// bound ends in search work by the probes' proportion.
#[test]
fn route_mode_probes_charge_their_pour_work_and_lattices() {
    let config = with_narrow_step(route_mode(100.0));
    let out = output("probe-charges");
    let mut fake = Fake::new(|_| Some(Outcome { open: 5, work: 5.0 }));
    fake.layers = 4;
    fake.connections = 200;
    fake.probes = vec![30, 10, 20, 40];
    fake.probe_pour = 2.5;
    fake.build = 0.5;
    fake.lowering = 0.25;
    fake.pour = 1.0;
    fake.continued = Outcome {
        open: 0,
        work: 20.0,
    };
    let mut ladder = ladder(&config, &out, 4);
    ladder.run(&fake).unwrap();
    let calls = fake.calls();
    let Call::Resume {
        negotiation,
        deadline_work,
    } = calls[4].clone()
    else {
        panic!("the leader continues: {calls:?}");
    };
    // Four lowerings, four probes of 12.5 s of search (their limits are
    // search work: the ranking compares equal search), 2.5 s of pour work
    // and a lattice of 0.5 s each: 1 + 50 + 10 + 2 = 63 s.
    assert!(calls[..4].iter().all(|call| matches!(
        call,
        Call::Probe { work, .. } if (work - 12.5).abs() < 1e-6
    )));
    // The continuation builds no lattice: of its own probe's search and
    // pour work, 12.5 of 15 s were search.
    let left = 105.0 - 63.0;
    let share = 12.5 / 15.0;
    assert!(
        (deadline_work.unwrap() - (12.5 + left * share)).abs() < 1e-6,
        "{deadline_work:?}"
    );
    assert!(
        (negotiation - 0.5 * left * share).abs() < 1e-6,
        "{negotiation}"
    );
    // The continuation counts its own search and pour work (the probe's
    // were counted with the probes, its lattice too).
    let continued = (20.0f64).min(left * share);
    assert!(
        (ladder.work - (63.0 + continued + 1.0)).abs() < 1e-6,
        "{} {:?}",
        ladder.work,
        ladder.charged
    );
    assert_eq!(kept(&ladder, &out), (0, "continued".into()));
}

#[test]
fn route_mode_stops_probing_when_the_first_pass_uses_the_search_share() {
    let config = with_narrow_step(route_mode(90.0));
    let out = output("probe-first-pass-overruns");
    let mut fake = Fake::new(|_| panic!("the continuing probe completes the board"));
    fake.layers = 4;
    fake.connections = 200;
    fake.probes = vec![30, 10, 20, 40];
    fake.probe_first_pass = 44.0;
    fake.build = 0.5;
    fake.continued = Outcome {
        open: 0,
        work: 20.0,
    };
    let mut ladder = ladder(&config, &out, 4);
    ladder.run(&fake).unwrap();
    let calls = fake.calls();
    assert!(matches!(
        calls.as_slice(),
        [Call::Probe { mode: 0, .. }, Call::Resume { .. }]
    ));
    assert_eq!(ladder.probe_counts, vec![Some(30), None, None, None]);
    assert_eq!(fake.held_keys.lock().unwrap().len(), 1);
    assert!((ladder.work - 64.5).abs() < 1e-6);
    assert!(
        ladder
            .skipped
            .iter()
            .any(|reason| reason.contains("44.0 s"))
    );
    assert_eq!(kept(&ladder, &out), (0, "continued".into()));
}

/// Route mode: the probed rung's continuation takes its share in search
/// work by its own probe's proportion of search and pour work: a leader
/// routing its pours as tracks did none, whatever the connected rungs'
/// probes beside it did (Vortac: a third of their work).
#[test]
fn route_mode_continuation_goes_by_its_own_probe() {
    let config = with_narrow_step(route_mode(100.0));
    let out = output("continuation-own");
    let mut fake = Fake::new(|_| Some(Outcome { open: 5, work: 5.0 }));
    fake.layers = 4;
    fake.connections = 200;
    // The tracks rung (the last) leads.
    fake.probes = vec![30, 20, 40, 10];
    fake.probe_pours = vec![6.0, 6.0, 6.0, 0.0];
    fake.build = 0.5;
    fake.continued = Outcome {
        open: 0,
        work: 20.0,
    };
    let mut ladder = ladder(&config, &out, 4);
    ladder.run(&fake).unwrap();
    let calls = fake.calls();
    let Call::Resume { deadline_work, .. } = calls[4].clone() else {
        panic!("the leader continues: {calls:?}");
    };
    // Four probes of 12.5 s of search, 18 s of pour work, four lattices:
    // 50 + 18 + 2 = 70 s; the leader did no pour work: its share is
    // search work as it is.
    let left = 105.0 - 70.0;
    assert!(
        (deadline_work.unwrap() - (12.5 + left)).abs() < 1e-6,
        "{deadline_work:?}"
    );
}

/// Route mode: no step starts with less left under the bound than the
/// first attempt's first negotiation iteration took, which a fresh router
/// does whatever its work deadline.
#[test]
fn route_mode_steps_need_room_for_a_first_iteration() {
    let config = with_narrow_step(route_mode(30.0));
    let out = output("first-iteration");
    let mut fake = Fake::new(|routed| {
        Some(if routed.narrow {
            Outcome { open: 1, work: 3.0 }
        } else {
            Outcome {
                open: 5,
                work: 24.0,
            }
        })
    });
    fake.first_iteration = 17.0;
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    let routes = fake.routes();
    assert!(routes.iter().all(|routed| !routed.narrow), "{routes:?}");
    assert!(
        ladder
            .skipped
            .iter()
            .any(|why| why.contains("first negotiation iteration")),
        "{:?}",
        ladder.skipped
    );
    // With a first iteration that fits, the step runs.
    let out = output("first-iteration-fits");
    let mut fake = Fake::new(|routed| {
        Some(if routed.narrow {
            Outcome { open: 1, work: 3.0 }
        } else {
            Outcome {
                open: 5,
                work: 24.0,
            }
        })
    });
    fake.first_iteration = 2.0;
    let mut fitting = super::ladder::Ladder::new(
        &config,
        &out,
        vec!["GND".into()],
        2,
        machine(),
        Some(64000.0),
    );
    fitting.run(&fake).unwrap();
    assert!(fake.routes().iter().any(|routed| routed.narrow));
}

/// Route mode: a step needs a fifth of the ladder's first attempt's work
/// left under the bound (`step_cost_fits`), whatever its first iteration
/// takes: with a second left of 28 s, one iteration of a fresh router
/// leaves hundreds of nets in conflict (iorodeo, ducktop2, tuxkeychain).
#[test]
fn route_mode_steps_need_a_fifth_of_the_first_attempt() {
    let config = with_narrow_step(route_mode(30.0));
    let run = |first: f64, name: &str| {
        let out = output(name);
        let mut fake = Fake::new(move |routed| {
            Some(if routed.narrow {
                Outcome { open: 1, work: 3.0 }
            } else {
                Outcome {
                    open: 5,
                    work: first,
                }
            })
        });
        fake.first_iteration = 0.5;
        let mut ladder = ladder(&config, &out, 2);
        ladder.run(&fake).unwrap();
        let narrow = fake.routes().iter().any(|routed| routed.narrow);
        (narrow, ladder.skipped.clone())
    };
    // 31.5 - 28 = 3.5 s left, under a fifth of 28 s.
    let (narrow, skipped) = run(28.0, "step-cost-short");
    assert!(!narrow, "{skipped:?}");
    assert!(
        skipped.iter().any(|why| why.contains("a fifth")),
        "{skipped:?}"
    );
    // 31.5 - 24 = 7.5 s left, over a fifth of 24 s.
    let (narrow, skipped) = run(24.0, "step-cost-fits");
    assert!(narrow, "{skipped:?}");
}

/// A panic in a rung that runs beside others loses that rung only: the
/// board the ladder held stays, the other rungs are judged.
#[test]
fn a_panic_in_a_rung_keeps_the_best_board() {
    let config = route_mode(100.0);
    let out = output("rung");
    let fake = Fake::new(|routed| match routed.rung {
        "tracks" => None,
        _ => Some(Outcome {
            open: if routed.pitch.is_some() { 1 } else { 3 },
            work: 5.0,
        }),
    });
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    assert!(!ladder.failed.is_empty());
    assert!(
        ladder
            .failed
            .iter()
            .all(|failure| failure.starts_with("the rung pours=tracks")
                && failure.contains("a router assertion in rung tracks")),
        "{:?}",
        ladder.failed
    );
    // The finer pitch's connect rung is the best: 1 open.
    assert_eq!(kept(&ladder, &out), (1, "connect".into()));
    // No rung directory stays behind.
    for mode in 0..3 {
        assert!(!out.with_extension(format!("rung{mode}")).exists());
    }
}

/// Every attempt failing leaves no board: route_kicad_board then ends
/// with an error (exit 4) that lists the failures.
#[test]
fn every_attempt_failing_leaves_no_board() {
    let config = route_mode(30.0);
    let out = output("all");
    let fake = Fake::new(|_| None);
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    assert!(ladder.best.is_none());
    // The regular pitch's connect rung and each finer pitch's (no board,
    // so each pitch's first rung runs alone and fails).
    assert_eq!(ladder.failed.len(), fake.routes().len());
    assert!(ladder.failed.len() >= 3, "{:?}", ladder.failed);
}

/// A panic in the seed retry or a seed round keeps the rung's board.
#[test]
fn a_panic_in_the_seeds_keeps_the_rungs_board() {
    // The last rung's seed retry: the order before the leader first.
    let mut config = route_mode(100.0);
    config.tuning.leader_first = Some(false);
    let out = output("seeds");
    let fake = Fake::new(|routed| (routed.seeds == 1).then_some(Outcome { open: 4, work: 5.0 }));
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    assert!(!ladder.failed.is_empty());
    assert!(
        ladder.failed[0].contains("again with 4 seeds: panic: "),
        "{:?}",
        ladder.failed
    );
    assert_eq!(kept(&ladder, &out).0, 4);
    assert!(!out.with_extension("seeds").exists());
}

/// The layout's ladder (a work deadline): once the first attempt leaves
/// connections open a share of its work is kept for the narrow-signal
/// step (at least 240 s); no rung starts into it, their deadlines end
/// where it begins, and the step negotiates at least what the first
/// attempt did.
#[test]
fn a_layouts_ladder_keeps_its_reserve_for_the_step() {
    let mut config = with_narrow_step(route_mode(1000.0));
    config.deadline_work = Some(1500.0);
    let out = output("reserve");
    let fake = Fake::new(|routed| {
        Some(if routed.narrow {
            Outcome {
                open: 0,
                work: 100.0,
            }
        } else {
            Outcome {
                open: 3,
                work: 400.0,
            }
        })
    });
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    let routes = fake.routes();
    // 0.75 of the first attempt's 400 s: 300 s kept.
    assert_eq!(routes[0].deadline_work, Some(1500.0));
    assert_eq!(routes.len(), 3, "{routes:?}");
    // The next rung stops where the reserve begins (of the work left as
    // its pitch started); the finer pitch is projected beyond the
    // refinement budget.
    assert_eq!(routes[1].deadline_work, Some(1500.0 - 300.0));
    assert!(
        ladder
            .skipped
            .iter()
            .any(|why| why.contains("exceeds refine_budget_seconds"))
    );
    let step = routes.last().unwrap();
    assert!(step.narrow, "{routes:?}");
    // The first attempt's negotiation was a third of its rungs' share of
    // the budget; the step's is at least that.
    assert!(step.negotiation.unwrap() >= routes[0].negotiation.unwrap() - 1e-6);
    assert_eq!(kept(&ladder, &out), (0, "connect".into()));
}

/// The narrow-signal attempt a layout runs alone (its step applied, so
/// it keeps no reserve of its own): its seeds stop at their share of the
/// work left, and with `keep_for_continuation` they leave the attempt
/// after it its reserve. Before 2026-10-23 the seeds had no deadline:
/// DSP-ADAU1452 had 742 s left, its first attempt took 192 s, three
/// seeds ran to about 425 s each and the ladder charged 1470 s.
#[test]
fn a_layouts_narrow_attempt_alone_ends_within_its_work() {
    let mut config = with_narrow_step(route_mode(808.0));
    config.use_narrow_signals = Some(true);
    config.pours = KiCadPourMode::Connect;
    config.tuning.refine_pitches_mm = Some(Vec::new());
    config.tuning.negotiation_seconds = Some(501.0);
    config.deadline_work = Some(742.0);
    assert!(!narrow_step_applies(&config));
    for keep in [false, true] {
        config.keep_for_continuation = keep;
        let out = output(&format!("narrow-alone-{keep}"));
        let fake = Fake::new(|routed| {
            Some(if routed.first_seed > 0 {
                Outcome {
                    open: 70,
                    work: 425.0,
                }
            } else {
                Outcome {
                    open: 92,
                    work: 192.0,
                }
            })
        });
        let mut ladder = ladder(&config, &out, 4);
        ladder.run(&fake).unwrap();
        let routes = fake.routes();
        // Two seeds without the reserve (unbounded: 192 + 2 x 425 s), one
        // with it.
        let seeds = routes.last().unwrap().seeds;
        assert_eq!(seeds, if keep { 1 } else { 2 }, "{routes:?}");
        for routed in &routes {
            assert!(routed.deadline_work.is_some(), "{routes:?}");
        }
        assert!(
            ladder.work <= 742.0 + 1.0e-6,
            "{} ({routes:?})",
            ladder.work
        );
        if keep {
            assert!(
                742.0 - ladder.work >= NARROW_RESERVE_FLOOR,
                "{} ({routes:?})",
                ladder.work
            );
        }
    }
}

/// A finer pitch whose router (from the first attempt's maps) does not
/// fit the machine is not tried: decided by the maps and the machine's
/// memory, a fixed number, never by the process's peak.
#[test]
fn a_finer_pitch_that_does_not_fit_the_machine_is_skipped_by_its_maps() {
    let config = route_mode(1000.0);
    let out = output("machine");
    let fake = Fake::new(|_| Some(Outcome { open: 2, work: 5.0 }));
    // 100 MB of maps at 0.1 mm: about 0.94 GB a router at 0.075 mm, 1.28
    // GB at 0.05 mm (`router_peak_mb`); a machine of 3 GB takes routers
    // to 1.2 GB.
    let mut ladder = Ladder::new(
        &config,
        &out,
        vec!["GND".into()],
        2,
        machine(),
        Some(3000.0),
    );
    ladder.run(&fake).unwrap();
    let pitches: Vec<Option<f64>> = fake
        .routes()
        .iter()
        .filter(|routed| routed.seeds == 1)
        .map(|routed| routed.pitch)
        .collect();
    assert!(pitches.contains(&Some(0.075)), "{pitches:?}");
    assert!(!pitches.contains(&Some(0.05)), "{pitches:?}");
    assert!(
        ladder
            .skipped
            .iter()
            .any(|why| why.contains("0.05 mm) was not tried")
                && why.contains("does not fit the machine's memory")),
        "{:?}",
        ladder.skipped
    );
}

/// A machine where one router fits at a time (`routers_that_fit` gives 1).
fn one_at_a_time() -> MemoryLimits {
    MemoryLimits::resolve(&MemoryInputs {
        virtual_mb: 400.0,
        resident_mb: 100.0,
        total_mb: Some(64000.0),
        available_mb: Some(1500.0),
        ..MemoryInputs::default()
    })
}

/// The ladder's charged work, routes and kept board with the memory
/// limits `limits` (how many routers run side by side).
fn charged_with(
    config: &KiCadBoardRouterConfig,
    name: &str,
    layers: usize,
    probes: bool,
    limits: MemoryLimits,
) -> (KiCadWorkCharges, f64, Vec<Routed>, (usize, String)) {
    let probes = probes.then(|| vec![30, 10, 20, 40]);
    charged_with_probes(config, name, layers, probes, limits)
}

/// `charged_with`, the rungs' probes leaving `probes` nets unfinished
/// (None: a board without probes).
fn charged_with_probes(
    config: &KiCadBoardRouterConfig,
    name: &str,
    layers: usize,
    probes: Option<Vec<usize>>,
    limits: MemoryLimits,
) -> (KiCadWorkCharges, f64, Vec<Routed>, (usize, String)) {
    // (A rung that ran in a wave and that the order then skipped is in
    // the routes but charged nothing.)
    let out = output(name);
    let mut fake = Fake::new(|routed| {
        Some(if routed.narrow {
            Outcome { open: 1, work: 4.0 }
        } else if routed.seeds > 1 {
            Outcome { open: 4, work: 3.0 }
        } else {
            Outcome {
                open: if routed.rung == "tracks" { 6 } else { 5 },
                work: 6.0,
            }
        })
    });
    fake.layers = layers;
    if let Some(probes) = probes {
        fake.connections = 200;
        fake.probes = probes;
        fake.continued = Outcome { open: 3, work: 8.0 };
        fake.probe_pour = 0.5;
    }
    fake.pour = 1.0;
    fake.build = 1.0;
    fake.shared_statics = 0.6;
    fake.lowering = 0.25;
    fake.limits = limits;
    let mut ladder = ladder(config, &out, layers);
    ladder.run(&fake).unwrap();
    (
        ladder.charged,
        ladder.work,
        fake.routes(),
        kept(&ladder, &out),
    )
}

/// Route mode: the work the ladder charges, and so every share after it,
/// is the same whether its rungs, probes and seeds run one at a time or
/// side by side (which follows the memory available): a router charges
/// its own maps and each shared part of a build (the static maps, the
/// pours' masks) is charged once a phase, by the first router of its key
/// in the rungs' order; the ladder holds the maps for the phase so that
/// what it charges once is built once; a rung's board is lowered once
/// whether it runs alone or in a wave. Until 2026-10-21 a router that
/// found its maps in the process charged its own, one that did not the
/// whole build, and a wave's hold lowered its rungs a second time.
#[test]
fn route_mode_charges_the_same_one_at_a_time_and_side_by_side() {
    for (layers, probes) in [(4, false), (4, true), (2, false)] {
        let config = with_narrow_step(route_mode(100.0));
        let name = format!("side-by-side-{layers}-{probes}");
        let alone = charged_with(
            &config,
            &format!("{name}-1"),
            layers,
            probes,
            one_at_a_time(),
        );
        let wide = charged_with(&config, &format!("{name}-3"), layers, probes, machine());
        // The charges, the work and the kept board are the same; so is
        // every router's limit (a wave also routes a rung the order then
        // skips: it counts for nothing).
        assert_eq!(
            (alone.0, alone.1, &alone.3),
            (wide.0, wide.1, &wide.3),
            "{layers} layers, probes {probes}"
        );
        assert!(
            alone.2.iter().all(|routed| wide.2.contains(routed)),
            "{:?} {:?}",
            alone.2,
            wide.2
        );
        let (charged, work, routes, _) = alone;
        // Rungs sharing maps charged them once: less than a whole build
        // a router.
        let routers = routes.iter().map(|routed| routed.seeds as f64).sum::<f64>()
            + if probes { 4.0 } else { 0.0 };
        assert!(
            charged.lattice_seconds < routers - 1e-6,
            "{charged:?} {routes:?}"
        );
        assert!(
            charged.lattice_seconds >= routers * 0.4 - 1e-6,
            "{charged:?}"
        );
        // One lowering a rung's route, a seed round's or a step's (and
        // each probe's board).
        let lowerings = routes.len() as f64 + if probes { 4.0 } else { 1.0 };
        assert!(
            (charged.lowering_seconds - 0.25 * lowerings).abs() < 1e-6,
            "{charged:?} {routes:?}"
        );
        assert!(work > 0.0);
    }
}

/// Route mode: a rung whose probe completes ends the probing, and the
/// probes that ran beside it in its wave count for nothing, as they
/// would not have run one at a time. Until 2026-12-10 route mode charged
/// the whole wave, so the work left for the rest of the ladder followed
/// how many probes fitted side by side: the threads and the memory free.
#[test]
fn route_mode_a_complete_probe_ends_the_probing_whatever_ran_beside_it() {
    for probes in [vec![30, 0, 20, 40], vec![30, 10, 0, 40]] {
        let config = with_narrow_step(route_mode(100.0));
        let name = format!("complete-probe-{}", probes[1]);
        let run = |tag: &str, limits| {
            charged_with_probes(
                &config,
                &format!("{name}-{tag}"),
                4,
                Some(probes.clone()),
                limits,
            )
        };
        let alone = run("1", one_at_a_time());
        let wide = run("3", machine());
        assert_eq!(
            (alone.0, alone.1, &alone.3),
            (wide.0, wide.1, &wide.3),
            "{probes:?}"
        );
    }
}

#[test]
fn open_pad_parts_reads_the_footprints_of_kicads_unconnected_pads() {
    // Quanta75_BareRP2040's report with pin lines on (2026-11-07): two
    // items, one between two tracks of +1V1 (no pad), one at U1's pad 31.
    let root = std::env::temp_dir().join(format!("pcb-maker-open-pads-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("drc.json"),
        r#"{"violations": [], "unconnected_items": [
             {"items": [{"description": "Track [+1V1] on B.Cu, length 1.0624 mm"}, {"description": "Track [+1V1] on B.Cu, length 0.9626 mm"}]},
             {"items": [{"description": "Pad 31 [Row5] of U1 on B.Cu"}, {"description": "Track [Row5] on F.Cu, length 1.0393 mm"}]},
             {"items": [{"description": "PTH pad 2 [/SWD] of J5"}, {"description": "Pad 25 [/SWD] of U1 on B.Cu"}]}]}"#,
    )
    .unwrap();
    assert_eq!(open_pad_parts(&root), ["J5", "U1"]);
    assert!(open_pad_parts(&root.join("none")).is_empty());
    fs::remove_dir_all(&root).unwrap();
}

/// The probed board of `route_mode_probed_board_runs_the_leader_first`
/// whose rows the regular lattice misses at U1: `open` are the pads the
/// leader's probe leaves unfinished, `lines` the probes' unfinished nets
/// on the lattice with lines.
fn rows_board(open: &[&str], lines: Vec<usize>) -> Fake {
    let mut fake = Fake::new(|routed| {
        Some(Outcome {
            open: if routed.lines { 1 } else { 3 },
            work: if routed.pitch.is_some() { 30.0 } else { 20.0 },
        })
    });
    fake.layers = 4;
    fake.connections = 200;
    // exclusive 30, connect 10 (the leader), stubs 25, tracks 15.
    fake.probes = vec![30, 10, 25, 15];
    fake.continued = Outcome {
        open: 3,
        work: 40.0,
    };
    fake.missed = vec!["U1.1".into(), "U1.2".into(), "U1.3".into()];
    fake.probe_open = open.iter().map(|pad| pad.to_string()).collect();
    fake.lines_probes = lines;
    fake
}

/// Where the leader's probe leaves pads unfinished at rows the regular
/// lattice misses, its rung is probed once more with the lines, with the
/// same work; leading, it is continued and the rest of the ladder runs
/// with the lines (the gate by its count).
#[test]
fn route_mode_the_probe_with_lines_leads_where_its_rows_are_open() {
    let config = route_mode(1000.0);
    let out = output("lines-probe-leads");
    let fake = rows_board(&["R3.1", "U1.2"], vec![30, 6, 25, 15]);
    let mut ladder = ladder(&config, &out, 4);
    ladder.run(&fake).unwrap();
    let mut probes: Vec<Call> = fake
        .calls()
        .into_iter()
        .filter(|call| matches!(call, Call::Probe { .. } | Call::LinesProbe { .. }))
        .collect();
    // The rungs' probes side by side (in any order), then the lines'.
    probes[..4].sort_by_key(|call| format!("{call:?}"));
    let work = bounded_probe_seconds(75.0, 1000.0, 4);
    assert_eq!(
        probes,
        vec![
            Call::Probe { mode: 0, work },
            Call::Probe { mode: 1, work },
            Call::Probe { mode: 2, work },
            Call::Probe { mode: 3, work },
            Call::LinesProbe { mode: 1, work },
        ]
    );
    assert!(ladder.pin_lines_on);
    // The report says why (trial 8: only stderr did).
    assert!(
        ladder
            .pin_lines_why
            .as_deref()
            .is_some_and(|why| why.starts_with("decided at the probes: the probe ")
                && why.contains(", 6 with lines at those rows")),
        "{:?}",
        ladder.pin_lines_why
    );
    assert!(
        ladder
            .attempt_ledger()
            .iter()
            .all(|record| record.pin_lines)
    );
    assert_eq!(ladder.probe_counts[1], Some(6));
    let routes = fake.routes();
    assert!(routes.iter().all(|routed| routed.lines), "{routes:?}");
    // tracks (15) is more than twice the leader's 6 now: kept out.
    assert!(routes.iter().all(|routed| routed.rung == "connect"));
    assert!(
        ladder
            .skipped
            .iter()
            .any(|note| note.contains("pours=tracks") && note.contains("leader's 6")),
        "{:?}",
        ladder.skipped
    );
    // The lines probe's work is charged; the ladder stays in its bound.
    assert!(ladder.work <= ladder_work_bound(1000.0) + 1e-6);
    assert_eq!(kept(&ladder, &out).0, 1);
}

/// A probe with lines that does not leave a tenth fewer nets unfinished
/// (a tie here) is dropped: the leader without lines is continued and the ladder runs
/// as without lines (the trigger after the leader's run still applies:
/// none here, KiCad's report names no pad).
#[test]
fn route_mode_a_tied_probe_with_lines_keeps_the_leader_without() {
    let config = route_mode(1000.0);
    let out = output("lines-probe-tie");
    let fake = rows_board(&["U1.3"], vec![30, 10, 25, 15]);
    let mut ladder = ladder(&config, &out, 4);
    ladder.run(&fake).unwrap();
    assert!(
        fake.calls()
            .iter()
            .any(|call| matches!(call, Call::LinesProbe { mode: 1, .. }))
    );
    assert!(!ladder.pin_lines_on);
    assert_eq!(ladder.probe_counts[1], Some(10));
    assert!(fake.routes().iter().all(|routed| !routed.lines));
    assert_eq!(kept(&ladder, &out).0, 3);
}

/// A board whose leader's probe leaves no pad at a missed row, and one
/// whose regular lattice misses no row, route as the ladder without the
/// trigger: the same calls, the same work, the same board.
#[test]
fn route_mode_no_open_pad_at_a_missed_row_pays_nothing() {
    let config = route_mode(1000.0);
    let runs: Vec<(Vec<Call>, f64, usize)> = [
        rows_board(&["R3.1", "U2.1"], vec![30, 6, 25, 15]),
        {
            let mut fake = rows_board(&["U1.1"], vec![30, 6, 25, 15]);
            fake.missed.clear();
            fake
        },
        {
            // The setting decides: the ladder does not.
            let mut fake = rows_board(&["U1.1"], vec![30, 6, 25, 15]);
            fake.lines_probes.clear();
            fake.missed.clear();
            fake.probe_open.clear();
            fake
        },
    ]
    .into_iter()
    .enumerate()
    .map(|(index, fake)| {
        let out = output(&format!("lines-probe-none-{index}"));
        let mut ladder = ladder(&config, &out, 4);
        ladder.run(&fake).unwrap();
        assert!(!ladder.pin_lines_on);
        // The probes side by side: their order is the threads'.
        let mut calls = fake.calls();
        calls.sort_by_key(|call| format!("{call:?}"));
        (calls, ladder.work, kept(&ladder, &out).0)
    })
    .collect();
    assert!(
        runs[0]
            .0
            .iter()
            .all(|call| !matches!(call, Call::LinesProbe { .. }))
    );
    assert_eq!(runs[0], runs[1]);
    assert_eq!(runs[1], runs[2]);
    // pin_lines set: no lines probe whatever the pads.
    let mut config = route_mode(1000.0);
    config.pin_lines = Some(false);
    let out = output("lines-probe-setting");
    let fake = rows_board(&["U1.1"], vec![30, 6, 25, 15]);
    let mut ladder = ladder(&config, &out, 4);
    ladder.run(&fake).unwrap();
    assert!(
        fake.calls()
            .iter()
            .all(|call| !matches!(call, Call::LinesProbe { .. }))
    );
    assert!(fake.routes().iter().all(|routed| !routed.lines));
}

/// Without probes (two layers) the trigger after the leader's run
/// decides: KiCad's open pads of the best board at U1, a part with a
/// missed row: the attempts after the leader's run have the lines.
#[test]
fn route_mode_unprobed_board_takes_the_lines_after_its_leader() {
    let config = route_mode(1000.0);
    let out = output("lines-fallback");
    let mut fake = Fake::new(|routed| {
        Some(Outcome {
            open: if routed.lines { 0 } else { 2 },
            work: 10.0,
        })
    });
    fake.missed = vec!["U1.4".into()];
    fake.drc_open = vec!["Pad 4 [SDA] of U1 on F.Cu".into()];
    let mut ladder = ladder(&config, &out, 2);
    ladder.run(&fake).unwrap();
    assert!(
        fake.calls()
            .iter()
            .all(|call| !matches!(call, Call::Probe { .. } | Call::LinesProbe { .. }))
    );
    let lines: Vec<(&str, bool)> = fake
        .routes()
        .iter()
        .map(|routed| (routed.rung, routed.lines))
        .collect();
    // The regular rungs (the leader's run, connect leading on the tie)
    // without, its seed round with.
    assert_eq!(
        &lines[..3],
        &[("connect", false), ("tracks", false), ("connect", true)],
        "{lines:?}"
    );
    assert!(ladder.pin_lines_on);
    assert!(
        ladder.pin_lines_why.as_deref().is_some_and(
            |why| why.starts_with("decided after the leader's run: open pads at pin rows")
        ),
        "{:?}",
        ladder.pin_lines_why
    );
    // The leader's run without the lines, the seed round with them.
    let ledger = ladder.attempt_ledger();
    assert!(!ledger[0].pin_lines && ledger.iter().any(|record| record.pin_lines));
    assert_eq!(kept(&ladder, &out).0, 0);
}

#[test]
fn the_lines_probe_runs_where_rows_are_open_and_within_a_third_of_what_is_left() {
    assert_eq!(lines_probe_runs(true, 10, 2, 75.0, Some(700.0)), Ok(()));
    assert_eq!(lines_probe_runs(true, 10, 2, 75.0, Some(225.0)), Ok(()));
    assert!(lines_probe_runs(true, 10, 2, 75.0, Some(224.0)).is_err());
    // At 30 s: 3.75 s probes, about 14 s left after four.
    assert_eq!(lines_probe_runs(true, 85, 3, 3.75, Some(14.0)), Ok(()));
    assert!(lines_probe_runs(true, 10, 0, 75.0, Some(700.0)).is_err());
    assert!(lines_probe_runs(true, 0, 2, 75.0, Some(700.0)).is_err());
    assert!(lines_probe_runs(false, 10, 2, 75.0, Some(700.0)).is_err());
    assert!(lines_probe_runs(true, 10, 2, 75.0, None).is_err());
    let missed: Vec<String> = ["U1.1", "U1.2", "U19.3"].map(String::from).to_vec();
    let open: Vec<String> = ["R1.1", "U1.2", "U19.30"].map(String::from).to_vec();
    assert_eq!(pads_at_rows(&open, &missed), vec![&open[1]]);
    assert_eq!(parts_of(&missed), ["U1", "U19"]);
    // The lines lead at a tenth fewer unfinished nets.
    assert!(lines_lead(61, 18));
    assert!(lines_lead(27, 24));
    assert!(lines_lead(1, 0));
    assert!(!lines_lead(241, 240));
    assert!(!lines_lead(10, 10));
    assert!(!lines_lead(0, 0));
    assert!(!lines_lead(80, 83));
}

/// A layout's final ladder (its work deadline) decides at its probes as
/// route mode does: the leader's probe left pads unfinished at rows the
/// regular lattice misses, its rung is probed once more with the lines
/// (a layout's probe work, 75 s), leads, and the continuation and every
/// attempt after it have the lines.
#[test]
fn a_layouts_ladder_decides_the_lines_at_its_probes() {
    let mut config = route_mode(1000.0);
    config.deadline_work = Some(1500.0);
    let out = output("layout-lines-probe");
    let fake = rows_board(&["R3.1", "U1.2"], vec![30, 6, 25, 15]);
    let mut ladder = ladder(&config, &out, 4);
    ladder.run(&fake).unwrap();
    let lines: Vec<Call> = fake
        .calls()
        .into_iter()
        .filter(|call| matches!(call, Call::LinesProbe { .. }))
        .collect();
    assert_eq!(
        lines,
        vec![Call::LinesProbe {
            mode: 1,
            work: 75.0
        }]
    );
    assert!(ladder.pin_lines_on);
    let routes = fake.routes();
    assert!(!routes.is_empty());
    assert!(routes.iter().all(|routed| routed.lines), "{routes:?}");
    assert_eq!(kept(&ladder, &out).0, 1);
}

/// A layout's final ladder whose leader's probe leaves no pad at a missed
/// row, whose regular lattice misses none, or whose lines the layout
/// already decided (`pin_lines` true from the race) or the setting
/// refuses, runs no probe with lines; without one it routes as before.
#[test]
fn a_layouts_ladder_without_open_pads_at_missed_rows_pays_nothing() {
    let mut config = route_mode(1000.0);
    config.deadline_work = Some(1500.0);
    let runs: Vec<(Vec<Call>, f64, usize)> =
        [rows_board(&["R3.1", "U2.1"], vec![30, 6, 25, 15]), {
            let mut fake = rows_board(&["U1.1"], vec![30, 6, 25, 15]);
            fake.missed.clear();
            fake
        }]
        .into_iter()
        .enumerate()
        .map(|(index, fake)| {
            let out = output(&format!("layout-lines-none-{index}"));
            let mut ladder = ladder(&config, &out, 4);
            ladder.run(&fake).unwrap();
            assert!(!ladder.pin_lines_on);
            let mut calls = fake.calls();
            calls.sort_by_key(|call| format!("{call:?}"));
            (calls, ladder.work, kept(&ladder, &out).0)
        })
        .collect();
    assert!(
        runs[0]
            .0
            .iter()
            .all(|call| !matches!(call, Call::LinesProbe { .. }))
    );
    assert_eq!(runs[0], runs[1]);
    for setting in [true, false] {
        let mut config = config.clone();
        config.pin_lines = Some(setting);
        let out = output(&format!("layout-lines-setting-{setting}"));
        let fake = rows_board(&["U1.1"], vec![30, 6, 25, 15]);
        let mut ladder = ladder(&config, &out, 4);
        ladder.run(&fake).unwrap();
        // The four rungs' probes (each with the lines where the setting
        // is true) and no probe more.
        let probes = fake
            .calls()
            .iter()
            .filter(|call| matches!(call, Call::Probe { .. } | Call::LinesProbe { .. }))
            .count();
        assert_eq!(probes, 4, "{:?}", fake.calls());
        assert!(fake.routes().iter().all(|routed| routed.lines == setting));
    }
}

/// The repairs after a layout's ladder make only the KiCad checks its
/// budget still pays for; in route mode a check counts as no work and
/// nothing bounds them.
#[test]
fn a_layouts_ladder_pays_for_the_checks_after_its_attempts() {
    let out = output("checks-left");
    // WLED_Matrix's final ladder: 332 s, a check 15.9 s, 223 s used by its
    // attempts and their four checks.
    let mut config = KiCadBoardRouterConfig {
        ladder_budget_seconds: Some(332.0),
        deadline_work: Some(332.0),
        kicad_check_work: Some(15.9),
        ..Default::default()
    };
    let mut layout = ladder(&config, &out, 2);
    assert_eq!(layout.checks_left(), Some(20));
    layout.work = 159.8;
    layout.charge_checks(4);
    assert_eq!(layout.checks_left(), Some(6));
    // Six checks end the ladder within its budget; none is left after.
    layout.charge_checks(6);
    assert!(layout.work <= 332.0);
    assert_eq!(layout.checks_left(), Some(0));
    layout.work = 400.0;
    assert_eq!(layout.checks_left(), Some(0));
    // A work deadline nearer than the budget (the seed pool's excess)
    // counts: 258 s less the 170 s used pay for five checks, not eight.
    config.deadline_work = Some(258.4);
    config.ladder_budget_seconds = Some(301.4);
    let mut layout = ladder(&config, &out, 2);
    layout.work = 170.0;
    assert_eq!(layout.checks_left(), Some(5));
    config.deadline_work = None;
    config.kicad_check_work = None;
    assert_eq!(ladder(&config, &out, 2).checks_left(), None);
}

/// The pairs' pass routing the board again (`pair_target`): the ladder
/// is the ordinary one until an attempt is no worse than the routed board
/// by KiCad's report (none is here, without KiCad's check): connections
/// left open do not end it.
#[test]
fn a_board_routed_again_for_its_pairs_runs_its_ladder_until_an_attempt_reaches_the_board() {
    let routes_with = |target: Option<KiCadPairTarget>, name: &str| {
        let mut config = route_mode(1000.0);
        config.pair_target = target;
        let out = output(name);
        let fake = Fake::new(|_| Some(Outcome { open: 2, work: 5.0 }));
        let mut ladder = ladder(&config, &out, 2);
        ladder.run(&fake).unwrap();
        assert!(
            !ladder
                .skipped
                .iter()
                .any(|why| why.contains("for its pairs")),
            "{:?}",
            ladder.skipped
        );
        fake.routes().len()
    };
    assert_eq!(
        routes_with(Some(KiCadPairTarget::default()), "pairs-target"),
        routes_with(None, "pairs-none")
    );
}

/// A probed board's settings with recognised pairs to race at the probes
/// (`pair_race`), and the settings of the route with them planned.
fn raced(budget: f64) -> (KiCadBoardRouterConfig, KiCadBoardRouterConfig) {
    let pairs = vec![["D+".to_string(), "D-".to_string()]];
    let plain = KiCadBoardRouterConfig {
        pair_race: Some(pairs.clone()),
        ..route_mode(budget)
    };
    let paired = KiCadBoardRouterConfig {
        pair_filter: Some(pairs),
        pairs_first: true,
        pair_race: None,
        ..plain.clone()
    };
    (plain, paired)
}

/// The scripted board of the pairs' race: four layers, the connect rung
/// leading its probes with 10 nets unfinished, `pairs` with the pairs.
fn raced_board(pairs: usize) -> Fake {
    let mut fake = Fake::new(|routed| {
        Some(Outcome {
            open: 3,
            work: if routed.pitch.is_some() { 30.0 } else { 20.0 },
        })
    });
    fake.layers = 4;
    fake.connections = 200;
    fake.probes = vec![30, 10, 25, 15];
    fake.pairs_probe = pairs;
    fake.continued = Outcome {
        open: 3,
        work: 40.0,
    };
    fake
}

/// The leader's rung is probed once more with the recognised pairs
/// planned, for the same work; with fewer nets unfinished than the
/// leader's, or none where the leader has none, it leads, and its
/// continuation and the rest of the ladder plan the pairs.
#[test]
fn route_mode_the_probe_with_the_pairs_leads_at_fewer_unfinished_or_none() {
    for (leader, pairs) in [(10, 4), (10, 0), (0, 0)] {
        let (plain, paired) = raced(1000.0);
        let out = output(&format!("pairs-probe-leads-{leader}-{pairs}"));
        let mut fake = raced_board(pairs);
        fake.probes[1] = leader;
        let mut ladder = ladder(&plain, &out, 4);
        ladder.pair_config = Some(&paired);
        ladder.run(&fake).unwrap();
        let work = bounded_probe_seconds(75.0, 1000.0, 4);
        let calls = fake.calls();
        let probes: Vec<&Call> = calls
            .iter()
            .filter(|call| matches!(call, Call::PairsProbe { .. }))
            .collect();
        assert_eq!(probes, vec![&Call::PairsProbe { mode: 1, work }]);
        assert_eq!(ladder.pair_probe, Some((leader, pairs)));
        assert!(ladder.config.pairs_first_on());
        assert_eq!(ladder.probe_counts[1], Some(pairs));
        // Every attempt after the probes plans the pairs.
        assert_eq!(*fake.paired_routes.lock().unwrap(), fake.routes().len());
        assert!(ladder.work <= ladder_work_bound(1000.0) + 1e-6);
    }
}

/// A probe with the pairs that leaves more nets unfinished, or as many
/// and not none, is dropped: the leader without them is continued, no
/// attempt plans the pairs, and an incomplete board's report says why.
#[test]
fn route_mode_the_probe_with_the_pairs_loses_at_more_unfinished_or_a_tie() {
    for pairs in [11, 10] {
        let (plain, paired) = raced(1000.0);
        let out = output(&format!("pairs-probe-loses-{pairs}"));
        let fake = raced_board(pairs);
        let mut ladder = ladder(&plain, &out, 4);
        ladder.pair_config = Some(&paired);
        ladder.run(&fake).unwrap();
        assert_eq!(ladder.pair_probe, Some((10, pairs)));
        assert!(!ladder.config.pairs_first_on());
        assert_eq!(ladder.probe_counts[1], Some(10));
        assert_eq!(*fake.paired_routes.lock().unwrap(), 0);
        let note = format!("left {pairs} nets unfinished, the probe without them 10");
        assert!(
            ladder.skipped.iter().any(|line| line.contains(&note)),
            "{:?}",
            ladder.skipped
        );
    }
}

/// The pairs' pass routing a probed board again (`pair_target`): where the
/// pairs lose the probes the ladder ends there without an attempt, and
/// the pass is told the work and why; where they lead it goes on.
#[test]
fn a_board_routed_again_for_its_pairs_ends_at_the_probes_they_lose() {
    for (pairs, leads) in [(11, false), (4, true)] {
        let (mut plain, mut paired) = raced(1000.0);
        let target = KiCadPairTarget::default();
        plain.pair_target = Some(target.clone());
        paired.pair_target = Some(target.clone());
        let out = output(&format!("pairs-again-{pairs}"));
        let fake = raced_board(pairs);
        let mut ladder = ladder(&plain, &out, 4);
        ladder.pair_config = Some(&paired);
        assert_eq!(ladder.run(&fake).is_ok(), leads);
        assert_eq!(ladder.pair_probe, Some((10, pairs)));
        assert_eq!(ladder.best.is_some(), leads);
        assert_eq!(!fake.routes().is_empty(), leads);
        let lost = target.lost.lock().unwrap().clone();
        if leads {
            assert_eq!(lost, None);
        } else {
            let lost = lost.unwrap();
            assert_eq!(lost.work_seconds, ladder.work);
            assert!(lost.work_seconds > 0.0);
            assert!(
                lost.why
                    .contains("left 11 nets unfinished, without them 10")
            );
        }
    }
}

/// Without recognised pairs to race (`pair_config` unset), or where none
/// of them has a coupled run planned, the ladder is the one it was: the
/// same calls, the same work.
#[test]
fn route_mode_no_pairs_to_race_pays_nothing() {
    let run = |race: bool, name: &str| {
        let (plain, paired) = raced(1000.0);
        let out = output(name);
        let mut fake = raced_board(11);
        fake.pairs_without_runs = name.ends_with("no-runs");
        let mut ladder = ladder(&plain, &out, 4);
        if race {
            ladder.pair_config = Some(&paired);
        }
        ladder.run(&fake).unwrap();
        (fake.calls(), ladder.work)
    };
    let (without, without_work) = run(false, "pairs-race-none");
    let (with, with_work) = run(true, "pairs-race-lost");
    assert!(
        without
            .iter()
            .all(|call| !matches!(call, Call::PairsProbe { .. }))
    );
    assert!(
        with.iter()
            .any(|call| matches!(call, Call::PairsProbe { .. }))
    );
    // The lost race costs its probe's work.
    assert!(with_work > without_work);
    let (no_runs, no_runs_work) = run(true, "pairs-race-no-runs");
    // The probes run side by side: their calls come in any order.
    let sorted = |calls: &[Call]| {
        let mut lines: Vec<String> = calls.iter().map(|call| format!("{call:?}")).collect();
        lines.sort();
        lines
    };
    assert_eq!(sorted(&no_runs), sorted(&without));
    assert_eq!(no_runs_work, without_work);
}

/// On a board without probes the pass's route with the pairs planned goes
/// on past a first attempt with connections open: the pass's budget is no
/// other route's.
#[test]
fn a_board_routed_again_for_its_pairs_goes_on_past_an_open_first_attempt() {
    let (_, mut paired) = raced(1000.0);
    paired.pair_target = Some(KiCadPairTarget::default());
    let out = output("pairs-again-open");
    let fake = Fake::new(|_| Some(Outcome { open: 2, work: 5.0 }));
    let mut ladder = ladder(&paired, &out, 2);
    ladder.first_open = Some(2);
    ladder.run(&fake).unwrap();
    assert!(fake.routes().len() > 1);
}
