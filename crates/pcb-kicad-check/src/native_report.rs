// Copyright (C) 2026 Toit contributors.

//! Native report execution and the minimum structure required for admission.
//! Unknown metadata is retained in the original JSON. Required fields follow
//! https://schemas.kicad.org/erc.v1.json and https://schemas.kicad.org/drc.v1.json.

use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "zone_width.rs"]
mod zone_width;
pub use zone_width::{
    ZoneWidthLocalization, ZoneWidthLocation, localize_zone_widths,
    localize_zone_widths_from_checked_fill,
};

/// DRC findings excluded from routed-board scoring and verdicts.
pub fn is_cosmetic_drc(kind: &str) -> bool {
    [
        "silk_",
        "text_",
        "lib_footprint",
        "footprint_type_mismatch",
        "missing_courtyard",
        "isolated_copper",
        "nonmirrored_text",
    ]
    .iter()
    .any(|prefix| kind.starts_with(prefix))
}

/// KiCad's findings that neither added copper nor a part's pose can change:
/// a footprint compared with its library, and a text's height and stroke.
/// KiCad caps each finding type on its own (DRC_ENGINE's per-type limits),
/// so their cap hides no finding a repair could cause. The checks run
/// without the user's library tables (`kicad_config.rs`), which makes every
/// board of 199 library footprints or more reach the library findings' cap:
/// on the night of 2026-11-24 it refused the layout's open repair on 17
/// sweep boards and the single-net closes of DSP-ADAU1452 and
/// poly_kybd_split72_right, whose trials KiCad found closed and otherwise
/// unchanged. The text findings reach theirs on jetson-nano and link.
///
/// Every step that compares two of KiCad's reports of one board with
/// different copper reads the list here (the open repairs' `preserved`,
/// the reuse trial's `compare_reports`), so that none of them refuses a
/// board for a finding copper cannot cause: on 2026-12-03 the reuse trial
/// had its own cap test, and no board of 199 library footprints could be
/// continued (cynthion-hardware, 348).
pub const COPPER_INDEPENDENT_TYPES: [&str; 4] = [
    "lib_footprint_issues",
    "lib_footprint_mismatch",
    "text_height",
    "text_thickness",
];

/// Whether a finding is of a type in `COPPER_INDEPENDENT_TYPES`.
pub fn is_copper_independent_finding(finding: &Value) -> bool {
    finding["type"]
        .as_str()
        .is_some_and(|kind| COPPER_INDEPENDENT_TYPES.contains(&kind))
}

/// Electrical and other design errors in a complete all-severity report.
/// Open connections and schematic parity have their own counts.
pub fn count_scoped_drc_errors(report: &Value) -> Option<usize> {
    if !report["included_severities"]
        .as_array()
        .is_some_and(|severities| severities.iter().any(|severity| severity == "error"))
        || !report["unconnected_items"].is_array()
    {
        return None;
    }
    report["violations"]
        .as_array()?
        .iter()
        .try_fold(0, |count, finding| {
            let severity = finding["severity"].as_str()?;
            let kind = finding["type"].as_str()?;
            if !matches!(severity, "error" | "warning" | "exclusion") || kind.is_empty() {
                return None;
            }
            Some(
                count
                    + usize::from(
                        severity == "error"
                            && finding["excluded"].as_bool() != Some(true)
                            && !is_cosmetic_drc(kind),
                    ),
            )
        })
}

/// Whether a validated DRC finding is tracked as library metadata rather than
/// a board design violation. Keep this policy shared by absolute verification
/// and source/result admission; other warnings and mismatch errors still count.
pub fn is_library_metadata_warning(finding: &Value) -> bool {
    // `lib_footprint_issues`: the footprint's library is not installed, as
    // for boards shared without their libraries.
    matches!(
        finding["type"].as_str(),
        Some("lib_footprint_mismatch" | "lib_footprint_issues")
    ) && finding["severity"] == "warning"
}

/// Whether a validated ERC finding is library metadata: a warning about a
/// symbol's library (`lib_symbol_issues`: not in the table, or not found;
/// `lib_symbol_mismatch`: differs from the library) or a symbol's
/// footprint link (`footprint_link_issues`). These depend on the libraries
/// installed where KiCad runs, not on the design, and pcb-maker runs ERC
/// without the global libraries (`kicad_config`), so they are kept out of
/// `erc_violations` and counted in `erc_library_warnings`.
pub fn is_erc_library_warning(finding: &Value) -> bool {
    matches!(
        finding["type"].as_str(),
        Some("lib_symbol_issues" | "lib_symbol_mismatch" | "footprint_link_issues")
    ) && finding["severity"] == "warning"
}

/// Design findings of an already validated ERC report: every sheet's
/// violations but the library warnings.
pub fn erc_design_issues(report: &Value) -> Vec<&Value> {
    report["sheets"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|sheet| sheet["violations"].as_array().into_iter().flatten())
        .filter(|finding| !is_erc_library_warning(finding))
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub(super) enum ReportKind {
    Erc,
    Drc,
}

impl ReportKind {
    fn schema(self) -> &'static str {
        match self {
            Self::Erc => "https://schemas.kicad.org/erc.v1.json",
            Self::Drc => "https://schemas.kicad.org/drc.v1.json",
        }
    }
}

#[derive(Deserialize)]
struct Metadata<'a> {
    #[serde(rename = "$schema", borrow)]
    schema: Option<&'a str>,
    source: &'a str,
    date: &'a str,
    kicad_version: &'a str,
    coordinate_units: Option<&'a str>,
    included_severities: Option<Vec<&'a str>>,
}

/// Required finding data must not disappear into a default empty collection.
#[derive(Deserialize)]
struct Finding<'a> {
    #[serde(rename = "type", borrow)]
    kind: &'a str,
    description: &'a str,
    severity: &'a str,
    items: Vec<Item<'a>>,
}

#[derive(Deserialize)]
struct Item<'a> {
    uuid: &'a str,
    description: &'a str,
    pos: Position,
}

#[derive(Deserialize)]
struct Position {
    x: f64,
    y: f64,
}

#[derive(Deserialize)]
struct Sheet<'a> {
    path: &'a str,
    uuid_path: &'a str,
    #[serde(borrow)]
    violations: Vec<Finding<'a>>,
}

fn required_array<'a>(value: &'a Value, field: &str) -> Result<&'a Vec<Value>, String> {
    value
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("missing or non-array {field}"))
}

fn validate_findings(findings: &[Finding<'_>]) -> Result<(), String> {
    for finding in findings {
        if finding.kind.is_empty()
            || finding.description.is_empty()
            || !matches!(finding.severity, "error" | "warning" | "exclusion")
        {
            return Err("finding has an invalid type, description, or severity".into());
        }
        for item in &finding.items {
            if item.uuid.is_empty()
                || item.description.is_empty()
                || !item.pos.x.is_finite()
                || !item.pos.y.is_finite()
            {
                return Err("finding has an invalid affected item".into());
            }
        }
    }
    Ok(())
}

pub(super) fn validate_report(
    report: &Value,
    kind: ReportKind,
    input: &Path,
) -> Result<(), String> {
    let validate = || -> Result<(), String> {
        let metadata = Metadata::deserialize(report).map_err(|error| error.to_string())?;
        if metadata
            .schema
            .is_some_and(|schema| schema != kind.schema())
        {
            return Err("unsupported report schema".into());
        }
        if metadata.source.is_empty()
            || metadata.date.is_empty()
            || metadata.kicad_version.is_empty()
        {
            return Err("source, date, and kicad_version must be non-empty".into());
        }
        if Path::new(metadata.source).file_name() != input.file_name() {
            return Err(format!(
                "report source {:?} does not match {}",
                metadata.source,
                input.display()
            ));
        }
        if metadata
            .coordinate_units
            .is_some_and(|units| !matches!(units, "mm" | "mils" | "in"))
            || matches!(kind, ReportKind::Drc) && metadata.coordinate_units.is_none()
        {
            return Err("missing or unsupported coordinate_units".into());
        }
        // Older KiCad reports omit this metadata. When present, it must agree
        // with our --severity-all invocation rather than hide a finding class.
        if let Some(severities) = &metadata.included_severities
            && !["error", "warning", "exclusion"]
                .iter()
                .all(|kind| severities.contains(kind))
        {
            return Err("report does not include every requested severity".into());
        }
        match kind {
            ReportKind::Erc => {
                for (index, sheet) in required_array(report, "sheets")?.iter().enumerate() {
                    let sheet = Sheet::deserialize(sheet)
                        .map_err(|error| format!("sheets[{index}]: {error}"))?;
                    if sheet.path.is_empty() || sheet.uuid_path.is_empty() {
                        return Err(format!("sheets[{index}] has an empty identity"));
                    }
                    validate_findings(&sheet.violations)?;
                }
            }
            ReportKind::Drc => {
                for field in ["violations", "unconnected_items", "schematic_parity"] {
                    required_array(report, field)?;
                    let findings = Vec::<Finding<'_>>::deserialize(&report[field])
                        .map_err(|error| format!("{field}: {error}"))?;
                    validate_findings(&findings)?;
                }
            }
        }
        Ok(())
    };
    validate().map_err(|error| format!("invalid {kind:?} report for {}: {error}", input.display()))
}

pub fn validate_drc_report(report: &Value, input: &Path) -> Result<(), String> {
    validate_report(report, ReportKind::Drc, input)
}

pub fn remove_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("failed to invalidate {}: {error}", path.display())),
    }
}

/// Settings of the run that made a board which hold for whatever is done
/// to the board next (`keeps_vias_out_of_pads`), written where the run's
/// own board-router.json goes.
const RUN_SETTINGS: &str = "run-settings.json";

/// Whether the board in `directory` was routed with `via_in_pad: false`:
/// by its board-router.json (`vias_in_pads.forbidden`), else by what a
/// repair kept of it (`RUN_SETTINGS`). A local repair and the design
/// review of a routed board read it here, without the router's config.
pub fn keeps_vias_out_of_pads(directory: &Path) -> bool {
    let read = |name: &str| -> Option<Value> {
        serde_json::from_str(&fs::read_to_string(directory.join(name)).ok()?).ok()
    };
    match read("board-router.json") {
        Some(report) => {
            report
                .pointer("/vias_in_pads/forbidden")
                .and_then(Value::as_bool)
                == Some(true)
        }
        None => read(RUN_SETTINGS).is_some_and(|settings| settings["via_in_pad"] == false),
    }
}

/// Removes reports and previews for the prior board from a staged project
/// copy. Placement constraints, configuration and libraries are inputs.
/// That the board keeps vias out of its pads outlives its report
/// (`RUN_SETTINGS`).
pub fn remove_stale_board_run_reports(directory: &Path) -> Result<(), String> {
    let settings = directory.join(RUN_SETTINGS);
    if keeps_vias_out_of_pads(directory) {
        fs::write(&settings, "{\"via_in_pad\": false}\n")
            .map_err(|error| format!("failed to write {}: {error}", settings.display()))?;
    } else {
        remove_if_present(&settings)?;
    }
    for name in [
        "drc.json",
        "erc.json",
        "verification.json",
        "verdict.json",
        "board-router.json",
        "board-placer.json",
        "board-layout.json",
        "preview.json",
        "preview.svg",
        "preview-labels.json",
        "placement.html",
        "native-check-drc.json",
        "drc-stored-input.json",
        "drc-protected-planes.json",
        "drc-rejected-protected-planes.json",
        "drc-original-before-trial.json",
        "drc-original-library-sample.json",
        "drc-refilled-as-published.json",
        "drc-width-source-replay.json",
        "drc-width-source-replay-rotated.json",
        "reference-drc.json",
        "necks.json",
        "supplemental-neck-repair.json",
        "drc-before-supplemental-necks.json",
        "drc-supplemental-neck-trial.json",
        "hatched-neck-repair.json",
        "drc-before-hatched-necks.json",
        "drc-hatched-necks-trial.json",
        "drc-hatched-neck-bridges.json",
        "dangling-repair.json",
        "drc-before-dangling-repair.json",
        "drc-dangling-repair-trial.json",
        "drc-before-dangling-stored.json",
        "drc-before-dangling-refilled.json",
        "drc-dangling-trial-stored.json",
        "drc-dangling-trial-refilled.json",
        "silkscreen-repair.json",
        "zone-island-repair.json",
        "open-repair.json",
        "drc-before-open-repair.json",
        "relocated-open-repair.json",
        "drc-before-relocation-stored.json",
        "drc-before-relocation-refilled.json",
        "drc-relocation-trial-stored.json",
        "drc-relocation-trial-refilled.json",
        "fill-handoff.json",
        "drc-saved-fill.json",
        "drc-before-fill.json",
        "drc-as_saved.json",
        "drc-as_saved.log",
        "drc-refilled.json",
        "drc-refilled.log",
    ] {
        remove_if_present(&directory.join(name))?;
    }
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_name().to_str().is_some_and(|name| {
            let numeric =
                |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
            let Some(stem) = name.strip_suffix(".json") else {
                return false;
            };
            stem.strip_prefix("drc-open-trial-").is_some_and(numeric)
                || stem
                    .strip_prefix("drc-open-width-source-")
                    .and_then(|rest| rest.split_once('-'))
                    .is_some_and(|(trial, replay)| numeric(trial) && numeric(replay))
        }) {
            remove_if_present(&entry.path())?;
        }
    }
    Ok(())
}

pub(crate) struct ReportDirectory(pub(crate) PathBuf);

impl ReportDirectory {
    pub(crate) fn new(parent: &Path) -> Result<Self, String> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let directory = parent.join(format!(
            ".kicad-report-{}-{nonce}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory)
            .map_err(|error| format!("failed to create {}: {error}", directory.display()))?;
        Ok(Self(directory))
    }
}

impl Drop for ReportDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The oldest KiCad major version pcb-maker is checked against: it writes
/// KiCad 10's file format, and every benchmark ran on KiCad 10.0.7.
const KICAD_MAJOR: u32 = 10;

/// The major version of a `kicad-cli version` output; `None` when it does
/// not start with a number.
fn kicad_major(version: &str) -> Option<u32> {
    version
        .trim()
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// The warning for a kicad-cli of `version` (`kicad-cli version`'s output)
/// older than [`KICAD_MAJOR`]; `None` for a current or unreadable one.
fn old_kicad_warning(version: &str) -> Option<String> {
    let major = kicad_major(version)?;
    (major < KICAD_MAJOR).then(|| {
        format!(
            "warning: kicad-cli {} is older than KiCad {KICAD_MAJOR}: pcb-maker writes KiCad {KICAD_MAJOR} boards and is tested with KiCad 10.0.7 only; its checks may fail or differ",
            version.trim()
        )
    })
}

/// The kicad-cli program pcb-maker runs: `PCB_KICAD_CLI` (a path, for a
/// KiCad that is not on the PATH, such as macOS's
/// `/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli`), else
/// `kicad-cli` on the PATH. On Windows, where KiCad's installer leaves the
/// PATH alone, after the PATH the standard install directories
/// (`kicad_locate`: `C:\Program Files\KiCad\10.0\bin\kicad-cli.exe`).
pub fn kicad_cli() -> std::ffi::OsString {
    if let Some(named) = std::env::var_os("PCB_KICAD_CLI").filter(|program| !program.is_empty()) {
        return named;
    }
    if cfg!(windows)
        && let Some(found) = crate::kicad_locate::kicad_cli_of_this_windows(KICAD_MAJOR)
    {
        return found.into_os_string();
    }
    "kicad-cli".into()
}

/// The Python that runs the checks written against KiCad's `pcbnew`
/// module and the small scripts beside them: `python3` on the PATH; on
/// Windows, which has no `python3` and whose KiCad brings its own
/// interpreter with `pcbnew`, the `python.exe` beside [`kicad_cli`], else
/// `python` on the PATH.
pub fn kicad_python() -> std::ffi::OsString {
    if cfg!(windows) {
        crate::kicad_locate::python_on_windows(Path::new(&kicad_cli()), &|path| path.is_file())
    } else {
        "python3".into()
    }
}

/// What pcb-maker needs of KiCad and how to point it at kicad-cli: the
/// next action of a run that found none (`check_kicad_cli`).
#[cfg(not(windows))]
pub const KICAD_REQUIREMENT: &str = "pcb-maker needs KiCad 10's kicad-cli: install KiCad 10 and put kicad-cli on the PATH, or set PCB_KICAD_CLI to the program (on macOS /Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli)";

/// What pcb-maker needs of KiCad and how to point it at kicad-cli: the
/// next action of a run that found none (`check_kicad_cli`).
#[cfg(windows)]
pub const KICAD_REQUIREMENT: &str = "pcb-maker needs KiCad 10's kicad-cli: install KiCad 10 (kicad-cli.exe is looked for on the PATH, then under C:\\Program Files\\KiCad\\<version>\\bin and %LOCALAPPDATA%\\Programs\\KiCad\\<version>\\bin), or set PCB_KICAD_CLI to the program";

/// The agent commands' check of kicad-cli before any work: `kicad-cli
/// version` (asked once per process and cached) must run and give KiCad
/// 10 or newer. Returns the version, or what is wrong followed by
/// [`KICAD_REQUIREMENT`] (marked as the input's error: exit 2). A version
/// that does not start with a number passes.
pub fn check_kicad_cli() -> Result<String, String> {
    let program = kicad_cli();
    let Some(version) = crate::drc_cache::tool_version(&program) else {
        return Err(crate::exit::input_error(format!(
            "{} version did not run or failed: {KICAD_REQUIREMENT}",
            program.to_string_lossy()
        )));
    };
    if kicad_major(&version).is_some_and(|major| major < KICAD_MAJOR) {
        return Err(crate::exit::input_error(format!(
            "kicad-cli {version} is older than KiCad {KICAD_MAJOR}: {KICAD_REQUIREMENT}"
        )));
    }
    Ok(version)
}

/// Warns once per process, before the first KiCad check, when `program`
/// is older than KiCad 10 (its version is asked once and cached).
fn warn_if_old_kicad(program: &OsStr) {
    static CHECKED: std::sync::Once = std::sync::Once::new();
    CHECKED.call_once(|| {
        if let Some(warning) =
            crate::drc_cache::tool_version(program).and_then(|version| old_kicad_warning(&version))
        {
            eprintln!("{warning}");
        }
    });
}

static KICAD_CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static KICAD_NANOS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// kicad-cli's reports and saves in this process (the DRC cache's answers
/// among them) and their wall seconds, summed over threads.
pub fn kicad_totals() -> (u64, f64) {
    use std::sync::atomic::Ordering::Relaxed;
    (
        KICAD_CALLS.load(Relaxed),
        KICAD_NANOS.load(Relaxed) as f64 / 1.0e9,
    )
}

/// Counts a kicad-cli run that started at `started` (`kicad_totals`).
fn note_kicad(started: std::time::Instant) {
    use std::sync::atomic::Ordering::Relaxed;
    KICAD_CALLS.fetch_add(1, Relaxed);
    KICAD_NANOS.fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
}

pub fn run_kicad_report(arguments: &[&str], output: &Path, input: &Path) -> Result<(), String> {
    let started = std::time::Instant::now();
    let result = run_kicad_report_untimed(arguments, output, input);
    note_kicad(started);
    result
}

/// Exports the current schematic through KiCad into private scratch space.
/// There can also be a .net beside the schematic from a previous revision.
pub fn export_schematic_netlist(input: &Path) -> Result<crate::Expr, String> {
    let copy = crate::schematic_copy::SchematicCopy::new(input)?;
    let scratch = ReportDirectory::new(&std::env::temp_dir())?;
    let output = scratch.0.join("schematic.net");
    let mut command = Command::new(kicad_cli());
    command
        .args([
            "sch",
            "export",
            "netlist",
            "--format",
            "kicadsexpr",
            "--output",
        ])
        .arg(&output)
        .arg(copy.schematic());
    let started = std::time::Instant::now();
    let result = run_bounded(&mut command, &scratch.0);
    note_kicad(started);
    let (status, transcript) = result?;
    if !status.success() {
        return Err(format!(
            "kicad-cli netlist export failed with {status}: {}",
            copy.original_paths(&transcript)
        ));
    }
    let text = fs::read_to_string(output).map_err(|error| error.to_string())?;
    crate::parse(&copy.original_paths(&text))
}

fn run_kicad_report_untimed(arguments: &[&str], output: &Path, input: &Path) -> Result<(), String> {
    let program = kicad_cli();
    let program = program.as_os_str();
    warn_if_old_kicad(program);
    // ERC too: its library warnings are not counted (`is_erc_library_warning`).
    // The defects KiCad 10.0.7's refill cannot get past are repaired
    // first (`check_repairs`); the cache key below is the board as KiCad
    // reads it.
    if arguments.get(..2) == Some(&["pcb", "drc"]) && arguments.contains(&"--refill-zones") {
        for repair in crate::check_repairs::repair_file(input)? {
            eprintln!("kicad check: {repair}");
        }
    }
    let config_home = match arguments.get(..2) {
        Some(["pcb", "drc"]) => crate::kicad_config::drc_config_home(program, input),
        Some(["sch", "erc"]) => crate::kicad_config::erc_config_home(program, input),
        _ => None,
    };
    run_report_command_cached(
        program,
        arguments,
        output,
        input,
        crate::drc_cache::directory_from_env().as_deref(),
        config_home.as_deref(),
    )?;
    // KiCad's check judged per sub-board (a panel of different boards
    // sharing net names): the items across two sub-boards are moved out
    // of the counted list (`outline_pieces::excuse_across_with`); a zone
    // over several pieces asks for KiCad's fill.
    if arguments.get(..2) == Some(&["pcb", "drc"]) {
        let moved =
            crate::outline_pieces::excuse_across_file(output, input, &mut || kicad_filled(input))?;
        if moved > 0 {
            eprintln!(
                "kicad check: {moved} unconnected items join two sub-boards of a panel (nets of the same name no copper joins): not counted ({}){}",
                crate::outline_pieces::ACROSS_KEY,
                if crate::read_json(output).is_ok_and(|report: serde_json::Value| {
                    report[crate::outline_pieces::CAPPED_KEY].as_bool() == Some(true)
                }) {
                    "; KiCad's list stopped at its cap of 499, so those left are at least as many"
                } else {
                    ""
                }
            );
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
fn run_report_command(
    program: &OsStr,
    arguments: &[&str],
    output: &Path,
    input: &Path,
) -> Result<(), String> {
    run_report_command_cached(program, arguments, output, input, None, None)
}

/// Fresh, raw DRC for a staged fill handoff. The save pass lets KiCad
/// write the board. The stored pass reads the file as is, including for
/// panels, without repair, refill, cached reports or finding excuses.
pub fn run_fill_handoff_drc(
    board: &Path,
    output: &Path,
    parity: bool,
    save_refill: bool,
) -> Result<Value, String> {
    run_exact_drc(board, output, parity, save_refill, save_refill)
}

pub(crate) fn ordinary_drc_arguments(
    parity: bool,
    refill: bool,
    save_board: bool,
) -> Vec<&'static str> {
    let mut arguments = vec!["pcb", "drc", "--format", "json", "--severity-all"];
    if parity {
        arguments.push("--schematic-parity");
    }
    if refill {
        arguments.push("--refill-zones");
    }
    if save_board {
        arguments.push("--save-board");
    }
    arguments.push("--output");
    arguments
}

/// The ordinary layout DRC, saving its fill in the caller's private copy.
pub(crate) fn run_layout_refill_drc(board: &Path, output: &Path) -> Result<Value, String> {
    run_fresh_handoff_report(board, output, &ordinary_drc_arguments(true, true, true))
}

/// Resample a capped library report on the original project. Only the
/// enumeration order of its footprint forms changes in this private copy.
pub fn resample_footprint_warnings(
    board: &Path,
    output: &Path,
    expired: impl Fn() -> bool,
) -> Result<Value, String> {
    use pcb_kicad_file::kicad_sexpr::{Expr, encode, parse};
    if expired() {
        return Err("deadline reached before resampling the source footprint warnings".into());
    }
    let scratch = ReportDirectory::new(output.parent().ok_or("missing report directory")?)?;
    let project = scratch.0.join("project");
    pcb_kicad_file::fs_util::copy_directory_tree(
        board.parent().ok_or("missing project directory")?,
        &project,
    )?;
    let staged = project.join(board.file_name().ok_or("missing PCB name")?);
    let mut original = parse(&fs::read_to_string(&staged).map_err(|e| e.to_string())?)?;
    let Expr::List(items) = &mut original else {
        return Err("missing PCB forms".into());
    };
    let slots: Vec<_> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| (item.head() == Some("footprint")).then_some(i))
        .collect();
    for i in 0..slots.len() / 2 {
        items.swap(slots[i], slots[slots.len() - 1 - i]);
    }
    fs::write(&staged, encode(&original)).map_err(|e| e.to_string())?;
    check_kept_route_input(
        &staged,
        output,
        staged.with_extension("kicad_sch").is_file(),
        true,
        expired,
    )
}

/// Independent all-track DRC for routing with reused copper. Zone refill,
/// where needed, is in memory and the board under test is not saved.
pub fn run_route_reuse_drc(board: &Path, output: &Path, refill: bool) -> Result<Value, String> {
    run_exact_drc(board, output, true, refill, false)
}

/// Reads an unchanged private project under the same native rule policy as
/// an all-track DRC. An optional preflight can stop at its own time limit.
pub fn check_kept_route_input(
    board: &Path,
    output: &Path,
    parity: bool,
    refill: bool,
    expired: impl Fn() -> bool,
) -> Result<Value, String> {
    check_scoped_drc(board, output, parity, refill, false, expired)
}

/// Refill a private candidate under the native check's wall guard.
pub fn save_kept_route_fill(
    board: &Path,
    output: &Path,
    parity: bool,
    expired: impl Fn() -> bool,
) -> Result<Value, String> {
    check_scoped_drc(board, output, parity, true, true, expired)
}

/// Read KiCad's refilled geometry from a private copy, including transient
/// teardrops. The original board and its manufacturing rules stay intact.
pub fn read_refilled_board(
    board: &Path,
    expired: impl Fn() -> bool,
) -> Result<pcb_kicad_file::kicad_sexpr::Expr, String> {
    let scratch = ReportDirectory::new(&std::env::temp_dir())?;
    let saved = refilled_board_copy(board, &scratch.0, expired)?;
    let text = fs::read_to_string(&saved).map_err(|error| error.to_string())?;
    pcb_kicad_file::canonical_order::parse_board(&text)
}

fn refilled_board_copy(
    board: &Path,
    scratch: &Path,
    expired: impl Fn() -> bool,
) -> Result<PathBuf, String> {
    let name = board.file_name().ok_or("missing PCB filename")?;
    let saved = scratch.join(name);
    fs::copy(board, &saved).map_err(|error| error.to_string())?;
    for extension in ["kicad_pro", "kicad_dru"] {
        let source = board.with_extension(extension);
        if source.is_file() {
            fs::copy(source, saved.with_extension(extension)).map_err(|error| error.to_string())?;
        }
    }
    save_kept_route_fill(&saved, &scratch.join("drc.json"), false, expired)?;
    Ok(saved)
}

fn check_scoped_drc(
    board: &Path,
    output: &Path,
    parity: bool,
    refill: bool,
    save_board: bool,
    expired: impl Fn() -> bool,
) -> Result<Value, String> {
    check_guarded_drc(
        board,
        output,
        parity,
        exact_drc_arguments(parity, refill, save_board),
        expired,
    )
}

fn check_zone_width_witness(
    board: &Path,
    output: &Path,
    expired: impl Fn() -> bool,
) -> Result<Value, String> {
    let mut arguments = exact_drc_arguments(false, false, false);
    // The temporary tracks are used solely to tag connection widths.
    // Exhaustive track clearance occurrences do not enter that proof.
    arguments.retain(|argument| *argument != "--all-track-errors");
    check_guarded_drc(board, output, false, arguments, expired)
}

fn check_guarded_drc(
    board: &Path,
    output: &Path,
    parity: bool,
    arguments: Vec<&str>,
    expired: impl Fn() -> bool,
) -> Result<Value, String> {
    let parent = output.parent().ok_or("a DRC report needs a directory")?;
    let scratch = ReportDirectory::new(parent)?;
    let fresh = scratch.0.join("drc.json");
    let mut command = Command::new(kicad_cli());
    command.args(arguments).arg(&fresh).arg(board);
    crate::kicad_config::configure_drc(&mut command, &kicad_cli(), board);
    let (status, log) =
        crate::ledger::kicad_check(|| run_bounded_unreserved(&mut command, &scratch.0, expired))?;
    if !status.success() {
        return Err(format!("KiCad input DRC failed with {status}: {log}"));
    }
    name_opens_canonically(&fresh, board);
    let report = read_kicad_report(&fresh)?;
    let severities = report["included_severities"]
        .as_array()
        .ok_or("KiCad input DRC did not report its checked severities")?;
    if ["error", "warning", "exclusion"]
        .iter()
        .any(|wanted| !severities.iter().any(|known| known == *wanted))
    {
        return Err("KiCad input DRC did not cover all severities".into());
    }
    if parity {
        required_array(&report, "schematic_parity")?;
    }
    fs::rename(&fresh, output).map_err(|error| error.to_string())?;
    Ok(report)
}

/// An optional, read-only native electrical census. The caller supplies
/// the version of the DRC which it supplements and the same private PCB
/// path used for that DRC, with its project and rules next to it.
pub fn connectivity_partition(
    board: &Path,
    version: &str,
    refill: bool,
    wall_passed: impl Fn() -> bool,
) -> Result<Vec<(String, Vec<String>)>, String> {
    let bytes = connectivity_evidence(board, version, refill, false, wall_passed)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("invalid native connectivity result: {error}"))
}

/// A native filled polygon keyed by net, layer, teardrop and isolated
/// flags, its exact integer bounds, and its authored zone ID when available.
pub type FilledIslandKey = (String, String, bool, bool, [i64; 4], String);

#[derive(serde::Deserialize)]
pub struct NativeIslandTopology {
    pub ordinary: Vec<(String, Vec<String>)>,
    pub islands: Vec<(FilledIslandKey, Vec<String>)>,
    pub shapes: Vec<(FilledIslandKey, String)>,
}

impl NativeIslandTopology {
    /// The island identifiers must match exactly. Each previous island must
    /// still attach to the complete native group of its original members.
    pub fn keeps_island_attachments(&self, before: &Self) -> bool {
        let by_member: BTreeMap<_, _> = self
            .ordinary
            .iter()
            .flat_map(|group| group.1.iter().map(move |id| (id.as_str(), group)))
            .collect();
        !before.islands.is_empty()
            && self.islands.len() == before.islands.len()
            && before.islands.iter().zip(&self.islands).all(
                |((old_key, old_members), (key, members))| {
                    old_key == key
                        && !old_members.is_empty()
                        && old_members.iter().all(|id| {
                            by_member
                                .get(id.as_str())
                                .is_some_and(|(net, group)| net == &key.0 && group == members)
                        })
                },
            )
    }

    /// Count native open descriptions by net and full finding metadata.
    /// Endpoint positions on a native zone can be its outline origin, so
    /// a fill witness only names a net here. Its attachment proof is separate.
    pub fn open_counts(&self, report: &Value) -> Option<BTreeMap<(String, String), usize>> {
        let by_member: BTreeMap<_, _> = self
            .ordinary
            .iter()
            .enumerate()
            .flat_map(|(index, (net, group))| {
                group
                    .iter()
                    .map(move |id| (id.as_str(), (net.as_str(), Some(index))))
            })
            .collect();
        let net_of = |item: &Value| {
            let id = item["uuid"].as_str()?.to_ascii_lowercase();
            if let Some((net, index)) = by_member.get(id.as_str()) {
                return Some(((*net).to_owned(), *index));
            }
            let label = item["description"].as_str()?;
            let (teardrop, name) = label
                .strip_prefix("Teardrop [")
                .map(|name| (true, name))
                .or_else(|| label.strip_prefix("Zone [").map(|name| (false, name)))?;
            let (net, layer) = name.rsplit_once("] on ")?;
            let layer = layer.split(',').next()?;
            self.islands
                .iter()
                .any(|(key, _)| {
                    key.0 == net && key.1 == layer && key.2 == teardrop && (teardrop || key.5 == id)
                })
                .then(|| (net.to_owned(), None))
        };
        let mut counts = BTreeMap::new();
        let local = report["unconnected_items"].as_array()?;
        let across = match report.get(pcb_kicad_file::outline_pieces::ACROSS_KEY) {
            Some(across) => Some(across.as_array()?),
            None => None,
        };
        for item in local.iter().chain(across.into_iter().flatten()) {
            if item["severity"] != "error"
                || item["type"] != "unconnected_items"
                || item["excluded"] == true
            {
                return None;
            }
            let mut header = item.clone();
            let endpoints = header.as_object_mut()?.remove("items")?;
            let [a, b] = endpoints.as_array()?.as_slice() else {
                return None;
            };
            let (net, a_group) = net_of(a)?;
            let (other, b_group) = net_of(b)?;
            if net != other || (a_group.is_some() && a_group == b_group) {
                return None;
            }
            *counts.entry((net, header.to_string())).or_default() += 1;
        }
        Some(counts)
    }
}

/// Complete native memberships for every supported fill island. The
/// private probe proves its one-polygon copies preserve the ordinary
/// native partition before using their finer attribution.
pub fn connectivity_islands(
    board: &Path,
    version: &str,
    refill: bool,
    wall_passed: impl Fn() -> bool,
) -> Result<NativeIslandTopology, String> {
    let bytes = connectivity_evidence(board, version, refill, true, wall_passed)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("invalid native island connectivity result: {error}"))
}

fn connectivity_evidence(
    board: &Path,
    version: &str,
    refill: bool,
    islands: bool,
    wall_passed: impl Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let parent = board
        .parent()
        .ok_or("connectivity PCB needs a project directory")?;
    let scratch = ReportDirectory::new(parent)?;
    let result = scratch.0.join("partition.json");
    let filled;
    let (board, refill) = if islands && refill {
        // The Python zone filler alone does not construct native teardrops.
        // Use the same CLI fill as the native DRC, including derived copper.
        filled = refilled_board_copy(board, &scratch.0, &wall_passed)?;
        (filled.as_path(), false)
    } else {
        (board, refill)
    };
    let mut command = Command::new(kicad_python());
    command
        .args(["-I", "-c", include_str!("connectivity_partition.py")])
        .arg(board)
        .arg(&result)
        .args([if refill { "refill" } else { "stored" }, version]);
    if islands {
        command.arg("islands");
    }
    crate::kicad_config::configure_drc(&mut command, &kicad_cli(), board);
    let (status, log) = crate::ledger::kicad_check(|| {
        run_bounded_unreserved(&mut command, &scratch.0, wall_passed)
    })
    .map_err(|error| format!("optional KiCad Python connectivity check unavailable: {error}"))?;
    if !status.success() {
        return Err(format!(
            "optional KiCad Python connectivity check failed: {}",
            log.lines().last().unwrap_or("no native result")
        ));
    }
    fs::read(&result).map_err(|error| error.to_string())
}

/// Prove contacts between footprint copper graphics and pads on a private
/// copy of the exact saved board. This probe does not refill or edit copper.
pub fn footprint_artwork_bridges(
    board: &Path,
    version: &str,
    witnesses: &Value,
) -> Result<(Value, String), String> {
    native_board_probe(
        board,
        version,
        witnesses,
        include_str!("footprint_artwork_bridges.py"),
        "artwork",
    )
}

/// Screen candidate same-face placement moves around a short two-layer link.
pub fn placement_escape_probe(
    board: &Path,
    version: &str,
    request: &Value,
) -> Result<(Value, String), String> {
    native_board_probe(
        board,
        version,
        request,
        include_str!("placement_escape.py"),
        "placement escape",
    )
}

/// Measure explicit pad pairs or resolve authored near entries on saved copper.
pub fn routed_path_probe(
    board: &Path,
    version: &str,
    request: &Value,
) -> Result<(Value, String), String> {
    bounded_native_board_probe(
        board,
        version,
        request,
        concat!(
            include_str!("routed_supply_paths.py"),
            "\n",
            include_str!("routed_path_probe.py"),
        ),
        "routed pad path",
        true,
        || false,
    )
}

/// Screen short bridge or fill patches around chords found by the native
/// width locator. Its proposals still need an exact refill and reopen DRC.
pub fn hatch_neck_geometry(
    board: &Path,
    version: &str,
    request: &Value,
    expired: impl Fn() -> bool,
) -> Result<(Value, String), String> {
    bounded_native_board_probe(
        board,
        version,
        request,
        include_str!("hatch_neck_geometry.py"),
        "hatch neck geometry",
        true,
        expired,
    )
}

fn native_board_probe(
    board: &Path,
    version: &str,
    input_data: &Value,
    script: &str,
    name: &str,
) -> Result<(Value, String), String> {
    bounded_native_board_probe(board, version, input_data, script, name, false, || false)
}

fn bounded_native_board_probe(
    board: &Path,
    version: &str,
    input_data: &Value,
    script: &str,
    name: &str,
    copy_rules: bool,
    expired: impl Fn() -> bool,
) -> Result<(Value, String), String> {
    use std::time::{Duration, Instant};

    const MAX_BOARD_BYTES: u64 = 32 * 1024 * 1024;
    if fs::metadata(board)
        .map_err(|error| error.to_string())?
        .len()
        > MAX_BOARD_BYTES
    {
        return Err(format!(
            "the PCB exceeds the native {name} probe's board size limit"
        ));
    }
    let started = Instant::now();
    let scratch = ReportDirectory::new(&std::env::temp_dir())?;
    let original = crate::fs_util::file_sha256(board)?;
    let input = scratch
        .0
        .join(board.file_name().ok_or("missing PCB filename")?);
    fs::copy(board, &input).map_err(|error| error.to_string())?;
    if copy_rules {
        for extension in ["kicad_pro", "kicad_dru"] {
            let source = board.with_extension(extension);
            if source.is_file() {
                fs::copy(source, input.with_extension(extension))
                    .map_err(|error| error.to_string())?;
            }
        }
    }
    if crate::fs_util::file_sha256(&input)? != original {
        return Err(format!("the PCB changed before the native {name} probe"));
    }
    let request = scratch.0.join("request.json");
    let result = scratch.0.join("result.json");
    fs::write(
        &request,
        serde_json::to_vec(input_data).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let mut command = Command::new(kicad_python());
    command
        .args(["-I", "-c", script])
        .arg(&input)
        .arg(&request)
        .arg(&result)
        .arg(version);
    let (status, log) = crate::ledger::kicad_check(|| {
        run_bounded_unreserved(&mut command, &scratch.0, || {
            expired()
                || (started.elapsed() >= pcb_router::router::safety_cap(Duration::from_secs(8))
                    && {
                        // Noted as a cut: the caller goes on without the probe.
                        pcb_router::router::note_wall_cut(
                            "kicad",
                            format_args!("the native {name} probe ran past its safety stop"),
                        );
                        true
                    })
        })
    })
    .map_err(|error| format!("native KiCad {name} probe unavailable: {error}"))?;
    if !status.success() {
        return Err(format!(
            "native KiCad {name} probe failed: {}",
            log.lines().last().unwrap_or("no native result")
        ));
    }
    if crate::fs_util::file_sha256(board)? != original {
        return Err(format!("the PCB changed during the native {name} probe"));
    }
    let value = serde_json::from_slice(&fs::read(result).map_err(|error| error.to_string())?)
        .map_err(|error| format!("invalid native {name} probe result: {error}"))?;
    Ok((value, original))
}

pub(crate) fn exact_drc_arguments(
    parity: bool,
    refill: bool,
    save_board: bool,
) -> Vec<&'static str> {
    let mut args = vec![
        "pcb",
        "drc",
        "--format",
        "json",
        "--severity-all",
        "--all-track-errors",
    ];
    if parity {
        args.push("--schematic-parity");
    }
    if refill {
        args.push("--refill-zones");
    }
    if save_board {
        args.push("--save-board");
    }
    args.push("--output");
    args
}

pub(crate) fn route_reuse_drc_input_key(board: &Path, refill: bool) -> Result<String, String> {
    let program = kicad_cli();
    let config = crate::kicad_config::drc_config_home(&program, board)
        .ok_or("route reuse DRC is using the user's library configuration")?;
    let arguments = exact_drc_arguments(true, refill, false);
    let context = crate::drc_cache::KeyContext::current(&program, &arguments, Some(&config))?;
    crate::drc_cache::key(&context, board)
}

fn run_exact_drc(
    board: &Path,
    output: &Path,
    parity: bool,
    refill: bool,
    save_board: bool,
) -> Result<Value, String> {
    run_fresh_handoff_report(
        board,
        output,
        &exact_drc_arguments(parity, refill, save_board),
    )
}

fn run_fresh_handoff_report(
    board: &Path,
    output: &Path,
    arguments: &[&str],
) -> Result<Value, String> {
    let started = std::time::Instant::now();
    let program = kicad_cli();
    let program = program.as_os_str();
    let config = crate::kicad_config::drc_config_home(program, board);
    let checked = run_report_command_with_policy(
        program,
        arguments,
        output,
        board,
        None,
        config.as_deref(),
        true,
    );
    note_kicad(started);
    checked?;
    read_kicad_report(output)
}

/// Runs a native report, a DRC through the cache in `cache` (see
/// `drc_cache`): a hit is validated and published exactly as a fresh
/// report is. `config_home`, when given, is kicad-cli's `KICAD_CONFIG_HOME`
/// (see `kicad_config`) and part of the cache key.
fn run_report_command_cached(
    program: &OsStr,
    arguments: &[&str],
    output: &Path,
    input: &Path,
    cache: Option<&Path>,
    config_home: Option<&Path>,
) -> Result<(), String> {
    run_report_command_with_policy(program, arguments, output, input, cache, config_home, false)
}

fn run_report_command_with_policy(
    program: &OsStr,
    arguments: &[&str],
    output: &Path,
    input: &Path,
    cache: Option<&Path>,
    config_home: Option<&Path>,
    confirm_handoff: bool,
) -> Result<(), String> {
    let kind = match arguments.get(..2) {
        Some(["sch", "erc"]) => ReportKind::Erc,
        Some(["pcb", "drc"]) => ReportKind::Drc,
        _ => return Err("unsupported native report command".into()),
    };
    // Findings are interpreted from JSON. Nonzero exits mean execution failed;
    // do not ask KiCad to also encode ordinary findings in its exit status.
    if arguments.contains(&"--exit-code-violations") || arguments.last() != Some(&"--output") {
        return Err(
            "native report command requires --output last and no --exit-code-violations".into(),
        );
    }
    remove_if_present(output)?;
    let cache = match kind {
        ReportKind::Drc => {
            crate::drc_cache::count_call();
            // The key is taken before KiCad runs: the inputs as given.
            cache.and_then(|directory| {
                crate::drc_cache::DrcCache::for_run(
                    directory.to_path_buf(),
                    program,
                    arguments,
                    input,
                    config_home,
                )
            })
        }
        ReportKind::Erc => None,
    };
    if let Some(cache) = &cache
        && let Some(bytes) = cache.lookup()
    {
        let valid = serde_json::from_slice::<Value>(&bytes)
            .map_err(|error| error.to_string())
            .and_then(|report| validate_report(&report, kind, input));
        match valid {
            Ok(()) => {
                // An entry from before the names were made canonical.
                let bytes = canonical_open_names(&bytes, input).unwrap_or(bytes);
                crate::fs_util::write_atomically(output, &bytes).map_err(|error| {
                    format!(
                        "failed to publish native report {}: {error}",
                        output.display()
                    )
                })?;
                cache.count_hit();
                return Ok(());
            }
            Err(_) => cache.discard(),
        }
    }
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = ReportDirectory::new(parent)?;
    let fresh = temporary.0.join("report.json");
    let mut command = Command::new(program);
    command.args(arguments).arg(&fresh).arg(input);
    if let Some(home) = config_home {
        command.env("KICAD_CONFIG_HOME", home);
    }
    if confirm_handoff {
        command.env("LC_ALL", "C");
    }
    let report = with_one_rerun(|| {
        remove_if_present(&fresh)?;
        let (status, transcript) = run_bounded(&mut command, &temporary.0)?;
        if !status.success() {
            return Err(format!("kicad-cli failed with {status}: {transcript}"));
        }
        name_opens_canonically(&fresh, input);
        let report = read_kicad_report(&fresh);
        if confirm_handoff {
            if arguments.contains(&"--save-board")
                && !transcript.lines().any(|line| line.trim() == "Saved board")
            {
                return Err("kicad-cli did not confirm saving the refilled board".into());
            }
            if arguments.contains(&"--schematic-parity")
                && let Ok(value) = &report
            {
                let parity = required_array(value, "schematic_parity")?;
                let printed = transcript.lines().find_map(|line| {
                    line.trim()
                        .strip_prefix("Found ")?
                        .strip_suffix(" schematic parity issues")?
                        .parse::<usize>()
                        .ok()
                });
                if printed != Some(parity.len()) {
                    return Err(
                        "kicad-cli did not confirm the schematic parity findings in its report"
                            .into(),
                    );
                }
            }
        }
        Ok(report)
    })?;
    validate_report(&report, kind, input)?;
    if let Some(cache) = &cache {
        match fs::read(&fresh) {
            Ok(bytes) => cache.store(&bytes),
            Err(error) => eprintln!("DRC cache: failed to read {}: {error}", fresh.display()),
        }
    }
    fs::rename(&fresh, output).map_err(|error| {
        format!(
            "failed to publish native report {}: {error}",
            output.display()
        )
    })
}

/// `report`, the bytes of KiCad's DRC report of `board`, with what
/// KiCad's run chose made the same for every run: every missing
/// connection named by the same items whatever items of its two anchor
/// points the run named (`open_witness`), and one finding per mask
/// aperture over copper of several nets however often and by whatever
/// copper the run reported it (`mask_aperture`). Both change from run to
/// run on one board, and repairs decide by them. `None` when nothing
/// changes or the report or the board does not read: the report then
/// stays as it is, for the reader that names the fault.
fn canonical_open_names(report: &[u8], board: &Path) -> Option<Vec<u8>> {
    let mut report: Value = serde_json::from_slice(report).ok()?;
    let opens = report["unconnected_items"]
        .as_array()
        .is_some_and(|findings| {
            findings.iter().any(|finding| {
                finding["items"]
                    .as_array()
                    .is_some_and(|items| items.len() == 2)
            })
        });
    let bridges = report["violations"].as_array().is_some_and(|findings| {
        findings.iter().any(|finding| {
            finding["type"] == "solder_mask_bridge"
                && finding["items"]
                    .as_array()
                    .is_some_and(|items| items.len() == 2)
        })
    });
    (opens || bridges).then_some(())?;
    let board = pcb_kicad_file::kicad_sexpr::parse(&fs::read_to_string(board).ok()?).ok()?;
    let renamed = if opens {
        crate::open_witness::canonical_open_witnesses(&board, &mut report)
    } else {
        0
    };
    let merged = if bridges {
        crate::mask_aperture::canonical_mask_apertures(&board, &mut report)
    } else {
        0
    };
    (renamed + merged > 0).then_some(())?;
    serde_json::to_vec_pretty(&report).ok()
}

/// [`canonical_open_names`] on the fresh report file `path`, before it is
/// read, cached or published.
fn name_opens_canonically(path: &Path, board: &Path) {
    if let Ok(bytes) = fs::read(path)
        && let Some(canonical) = canonical_open_names(&bytes, board)
        && let Err(error) = fs::write(path, canonical)
    {
        eprintln!("kicad check: failed to rewrite {}: {error}", path.display());
    }
}

/// kicad-cli's JSON report at `path`, after a run that exited 0. KiCad
/// writes its reports without checking the write (`DRC_REPORT::
/// WriteJsonReport` returns true whatever happened, and kicad-cli prints
/// "Saved DRC Report" and exits 0): on a full disk the report is empty, cut
/// short or missing. A shared `/tmp` that other runs fill for a moment did
/// that to a netlist import's pad check (2026-11-11). The error names the
/// file, says what was there and how much space was free beside it.
pub fn read_kicad_report(path: &Path) -> Result<Value, String> {
    let (what, detail) = match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(report) => return Ok(report),
            Err(error) if bytes.is_empty() => ("is empty".to_string(), error.to_string()),
            Err(error) => (
                format!("does not parse ({} bytes)", bytes.len()),
                error.to_string(),
            ),
        },
        Err(error) => ("could not be read".to_string(), error.to_string()),
    };
    let free = path
        .parent()
        .and_then(free_megabytes)
        .map(|megabytes| format!("; {megabytes:.0} MB free there now"))
        .unwrap_or_default();
    Err(format!(
        "kicad-cli exited 0 but its report {} {what}: {detail} (KiCad does not check that \
         its report was written: a full disk leaves it empty or cut short{free})",
        path.display()
    ))
}

/// Runs `run` (a kicad-cli report: Err when kicad-cli failed, else the
/// report as [`read_kicad_report`] read it) and once more when the report
/// did not read: a disk that was full for a moment rarely is twice.
pub fn with_one_rerun(
    mut run: impl FnMut() -> Result<Result<Value, String>, String>,
) -> Result<Value, String> {
    match run()? {
        Ok(report) => Ok(report),
        Err(error) => {
            eprintln!("kicad check: {error}; running kicad-cli once more");
            run()?
        }
    }
}

/// Free space in megabytes on the file system holding `directory`.
#[cfg(unix)]
fn free_megabytes(directory: &Path) -> Option<f64> {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(directory.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `name` is NUL-terminated and `stat` is written by statvfs
    // before it is read, which happens only when the call succeeded.
    if unsafe { libc::statvfs(name.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return None;
    }
    let stat = unsafe { stat.assume_init() };
    Some(stat.f_bavail as f64 * stat.f_frsize as f64 / 1e6)
}

/// Free space in megabytes on the volume holding `directory`.
#[cfg(windows)]
fn free_megabytes(directory: &Path) -> Option<f64> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            free_to_caller: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
    }

    let name: Vec<u16> = directory.as_os_str().encode_wide().chain([0]).collect();
    if name[..name.len() - 1].contains(&0) {
        return None;
    }
    let mut free = 0u64;
    // SAFETY: `name` is NUL-terminated, `free` outlives the call and the
    // two totals are optional.
    let read = unsafe {
        GetDiskFreeSpaceExW(
            name.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } != 0;
    read.then_some(free as f64 / 1e6)
}

#[cfg(not(any(unix, windows)))]
fn free_megabytes(_directory: &Path) -> Option<f64> {
    None
}

/// Refills the zones of `board` with kicad-cli's DRC (which also rebuilds
/// teardrops) and saves the board in place: KiCad's own fill, for checks
/// that need its geometry (`necks`). Not cached: the cache keeps reports,
/// not boards. The report goes to `report`.
pub fn run_kicad_save_board(board: &Path, report: &Path) -> Result<(), String> {
    let started = std::time::Instant::now();
    let result = run_kicad_save_board_untimed(board, report);
    note_kicad(started);
    result
}

fn run_kicad_save_board_untimed(board: &Path, report: &Path) -> Result<(), String> {
    let scratch = board
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let program = kicad_cli();
    let program = program.as_os_str();
    warn_if_old_kicad(program);
    let mut command = Command::new(program);
    command
        .args([
            "pcb",
            "drc",
            "--refill-zones",
            "--save-board",
            "--severity-error",
            "--format",
            "json",
            "--output",
        ])
        .arg(report)
        .arg(board);
    crate::kicad_config::configure_drc(&mut command, program, board);
    let (status, transcript) = run_bounded(&mut command, scratch)?;
    if !status.success() {
        return Err(format!("kicad-cli failed with {status}: {transcript}"));
    }
    Ok(())
}

/// `board` with its zones as KiCad's refill leaves them, for the excuse of
/// items across sub-boards (`outline_pieces::excuse_across_with`): a
/// scratch copy with its project and rules, refilled and saved by
/// kicad-cli (`run_kicad_save_board`); None, said on stderr, when that
/// fails.
fn kicad_filled(board: &Path) -> Option<pcb_kicad_file::kicad_sexpr::Expr> {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let scratch = std::env::temp_dir().join(format!(
        "pcb-maker-zone-fill-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let filled = (|| {
        let stem = board
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| format!("no board name in {}", board.display()))?;
        fs::create_dir_all(&scratch).map_err(|error| error.to_string())?;
        for extension in ["kicad_pcb", "kicad_pro", "kicad_dru"] {
            let file = board.with_extension(extension);
            if file.exists() {
                fs::copy(&file, scratch.join(format!("{stem}.{extension}")))
                    .map_err(|error| error.to_string())?;
            }
        }
        let saved = scratch.join(format!("{stem}.kicad_pcb"));
        run_kicad_save_board(&saved, &scratch.join("drc.json"))?;
        let text = fs::read_to_string(&saved)
            .map_err(|error| format!("failed to read {}: {error}", saved.display()))?;
        pcb_kicad_file::canonical_order::parse_board(&text)
    })();
    let _ = fs::remove_dir_all(&scratch);
    filled
        .map_err(|error| {
            eprintln!("kicad check: no zone fill for the items across sub-boards: {error}")
        })
        .ok()
}

/// How a kicad-cli run that outlived `report_timeout` is reported (the
/// verdict's next action names `PCB_KICAD_TIMEOUT` on it).
pub const KICAD_TIMEOUT_MESSAGE: &str = "kicad-cli timed out after";

/// Seconds a kicad-cli report may take (`PCB_KICAD_TIMEOUT`, default 900):
/// a zone refill on 0xCB's panel never finished, and the hung process
/// outlived the router by hours.
fn report_timeout() -> std::time::Duration {
    let seconds = std::env::var("PCB_KICAD_TIMEOUT")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| *value > 0.0)
        .unwrap_or(900.0);
    std::time::Duration::from_secs_f64(seconds)
}

/// Runs `command` with its output in `scratch`, killed after
/// `report_timeout()` and, on Linux, when this process dies.
fn run_bounded(
    command: &mut Command,
    scratch: &Path,
) -> Result<(std::process::ExitStatus, String), String> {
    // kicad-cli's 2.2 GB, inside the process's reservation in the memory
    // ledger while it runs.
    crate::ledger::kicad_check(|| run_bounded_unreserved(command, scratch, || false))
}

fn run_bounded_unreserved(
    command: &mut Command,
    scratch: &Path,
    wall_passed: impl Fn() -> bool,
) -> Result<(std::process::ExitStatus, String), String> {
    let log = scratch.join("kicad-cli.log");
    let file = fs::File::create(&log)
        .map_err(|error| format!("failed to create {}: {error}", log.display()))?;
    let error_file = file.try_clone().map_err(|error| error.to_string())?;
    command.stdout(file).stderr(error_file);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: prctl is async-signal-safe and touches no memory.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            });
        }
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("failed to run kicad-cli: {error}"))?;
    let timeout = report_timeout();
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if wall_passed() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("layout wall guard expired during native connectivity proof".into());
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            // Noted as a cut: a caller that goes on without this check (a
            // repair refuses its trial) wrote a board the wall clock chose.
            pcb_router::router::note_wall_cut(
                "kicad",
                format_args!("kicad-cli ran {:.0} s", timeout.as_secs_f64()),
            );
            return Err(format!(
                "{KICAD_TIMEOUT_MESSAGE} {:.0} s (PCB_KICAD_TIMEOUT sets the limit in seconds, default 900)",
                timeout.as_secs_f64()
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    Ok((status, fs::read_to_string(&log).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn filled_island_attachments_distinguish_equal_ordinary_partitions() {
        let ordinary = vec![
            ("GND".to_owned(), vec!["pad-a".to_owned()]),
            ("GND".to_owned(), vec!["pad-b".to_owned()]),
        ];
        let key = (
            "GND".into(),
            "F.Cu".into(),
            false,
            false,
            [0, 0, 2, 3],
            "zone".into(),
        );
        let before = NativeIslandTopology {
            ordinary: ordinary.clone(),
            islands: vec![(key.clone(), vec!["pad-a".into()])],
            shapes: Vec::new(),
        };
        let candidate = NativeIslandTopology {
            ordinary,
            islands: vec![(key, vec!["pad-b".into()])],
            shapes: Vec::new(),
        };
        let open = json!({"type":"unconnected_items", "severity":"error", "items":[
            {"uuid":"pad-a"}, {"uuid":"zone", "description":"Zone [GND] on F.Cu, priority 0"}
        ]});
        let report = json!({"unconnected_items":[open.clone()]});
        let mut repartitioned = json!({"unconnected_items":[]});
        repartitioned[pcb_kicad_file::outline_pieces::ACROSS_KEY] = json!([open]);
        assert!(before.keeps_island_attachments(&before));
        assert!(!candidate.keeps_island_attachments(&before));
        assert!(before.open_counts(&report).is_some());
        assert_eq!(
            before.open_counts(&report),
            candidate.open_counts(&repartitioned)
        );
        let mut wrong_net = report;
        wrong_net["unconnected_items"][0]["items"][1]["description"] =
            json!("Zone [OTHER] on F.Cu");
        assert!(before.open_counts(&wrong_net).is_none());
    }

    #[test]
    fn stale_run_reports_are_removed_without_removing_project_inputs() {
        let directory = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let derived = [
            "board-layout.json",
            "preview.svg",
            "native-check-drc.json",
            "erc.json",
            "zone-island-repair.json",
            "drc-before-open-repair.json",
            "drc-open-trial-12.json",
        ];
        let preserved = [
            "constraints.json",
            "layout.json",
            "drc-open-trial-notes.json",
        ];
        for name in derived.into_iter().chain(preserved) {
            fs::write(directory.0.join(name), name).unwrap();
        }
        remove_stale_board_run_reports(&directory.0).unwrap();
        assert!(derived.iter().all(|name| !directory.0.join(name).exists()));
        for name in preserved {
            assert_eq!(fs::read_to_string(directory.0.join(name)).unwrap(), name);
        }
    }

    #[test]
    fn a_board_that_keeps_vias_out_of_pads_says_so_after_its_report_is_gone() {
        let directory = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let write = |text: &str| fs::write(directory.0.join("board-router.json"), text).unwrap();
        assert!(!keeps_vias_out_of_pads(&directory.0));
        write(r#"{"vias_in_pads": {"forbidden": true, "placed": 0}}"#);
        assert!(keeps_vias_out_of_pads(&directory.0));
        // A repair drops the report, a second one finds none.
        for _ in 0..2 {
            remove_stale_board_run_reports(&directory.0).unwrap();
            assert!(!directory.0.join("board-router.json").exists());
            assert!(keeps_vias_out_of_pads(&directory.0));
        }
        // A run without the setting has the last word.
        write(r#"{"unconnected_terminals": 0}"#);
        assert!(!keeps_vias_out_of_pads(&directory.0));
        remove_stale_board_run_reports(&directory.0).unwrap();
        assert!(!directory.0.join(RUN_SETTINGS).exists());
    }

    fn report(kind: ReportKind) -> Value {
        let mut report = json!({
            "$schema": kind.schema(),
            "source": match kind { ReportKind::Erc => "board.kicad_sch", ReportKind::Drc => "board.kicad_pcb" },
            "date": "2026-09-07T12:00:00", "kicad_version": "10.0.6",
            "coordinate_units": "mm", "included_severities": ["error", "warning", "exclusion"]
        });
        match kind {
            ReportKind::Erc => {
                report["sheets"] = json!([{"path": "/", "uuid_path": "/root", "violations": []}])
            }
            ReportKind::Drc => {
                for field in ["violations", "unconnected_items", "schematic_parity"] {
                    report[field] = json!([]);
                }
            }
        }
        report
    }

    #[test]
    fn kicad_older_than_10_is_warned_about() {
        assert!(old_kicad_warning("9.0.1\n").is_some_and(|text| text.contains("kicad-cli 9.0.1")));
        assert!(old_kicad_warning("8.0.9-rc1").is_some());
        assert_eq!(old_kicad_warning("10.0.7"), None);
        assert_eq!(old_kicad_warning("11.0.0"), None);
        assert_eq!(old_kicad_warning("unknown"), None);
    }

    #[test]
    fn library_warnings_remain_visible_without_masking_design_errors() {
        let erc = report(ReportKind::Erc);
        let mut drc = report(ReportKind::Drc);
        drc["violations"] = json!([{
            "type": "lib_footprint_mismatch", "severity": "warning",
            "description": "Footprint differs from library", "items": []
        }]);
        let assess = |drc: &Value| {
            crate::verification::assess_verification_reports("board", &erc, drc, true).unwrap()
        };
        let result = assess(&drc);
        assert!(result.complete);
        assert_eq!(result.library_metadata_warnings, 1);
        assert_eq!(result.drc_design_violations, 0);
        for (kind, severity) in [
            ("lib_footprint_mismatch", "error"),
            ("clearance", "warning"),
            ("new_kicad_rule", "warning"),
        ] {
            drc["violations"][0]["type"] = json!(kind);
            drc["violations"][0]["severity"] = json!(severity);
            let result = assess(&drc);
            assert!(!result.complete);
            assert_eq!(result.library_metadata_warnings, 0);
            assert_eq!(result.drc_design_violations, 1);
        }
    }

    #[test]
    fn rejects_missing_or_malformed_required_report_data() {
        let pcb = Path::new("board.kicad_pcb");
        for invalid in [json!({}), json!(null), json!([])] {
            assert!(validate_report(&invalid, ReportKind::Drc, pcb).is_err());
        }
        for field in [
            "violations",
            "unconnected_items",
            "schematic_parity",
            "source",
            "date",
            "kicad_version",
            "coordinate_units",
        ] {
            let mut invalid = report(ReportKind::Drc);
            invalid.as_object_mut().unwrap().remove(field);
            assert!(
                validate_report(&invalid, ReportKind::Drc, pcb).is_err(),
                "missing {field}"
            );
        }
        for invalid_findings in [json!(null), json!({}), json!([null]), json!([{}])] {
            let mut invalid = report(ReportKind::Drc);
            invalid["violations"] = invalid_findings;
            assert!(validate_report(&invalid, ReportKind::Drc, pcb).is_err());
        }
        let mut erc = report(ReportKind::Erc);
        erc["sheets"][0]
            .as_object_mut()
            .unwrap()
            .remove("violations");
        assert!(validate_report(&erc, ReportKind::Erc, Path::new("board.kicad_sch")).is_err());
    }

    #[test]
    fn rejects_wrong_source_kind_and_filtered_findings() {
        let pcb = Path::new("board.kicad_pcb");
        let valid = report(ReportKind::Drc);
        assert!(validate_report(&valid, ReportKind::Drc, pcb).is_ok());
        assert!(validate_report(&valid, ReportKind::Erc, pcb).is_err());
        assert!(
            validate_report(&valid, ReportKind::Drc, Path::new("different.kicad_pcb")).is_err()
        );
        let mut filtered = valid.clone();
        filtered["included_severities"] = json!(["warning"]);
        assert!(validate_report(&filtered, ReportKind::Drc, pcb).is_err());
        let mut older = valid;
        older.as_object_mut().unwrap().remove("included_severities");
        older.as_object_mut().unwrap().remove("$schema");
        assert!(validate_report(&older, ReportKind::Drc, pcb).is_ok());
    }

    fn finding() -> Value {
        json!({"type": "clearance", "description": "Copper too close", "severity": "error", "items": []})
    }

    #[test]
    fn an_empty_native_parity_array_does_not_prove_that_check_ran() {
        let erc = report(ReportKind::Erc);
        let drc = report(ReportKind::Drc);
        let assess = |requested| {
            crate::verification::assess_verification_reports("board", &erc, &drc, requested)
                .unwrap()
        };
        let checked = assess(true);
        assert!(checked.schematic_parity_checked);
        let board_only = assess(false);
        assert!(!board_only.schematic_parity_checked);
        assert_eq!(
            checked.schematic_parity_issues,
            board_only.schematic_parity_issues
        );
        assert_eq!(checked.complete, board_only.complete);
        let mut legacy = serde_json::to_value(checked).unwrap();
        legacy
            .as_object_mut()
            .unwrap()
            .remove("schematic_parity_checked");
        let legacy: crate::verification::VerificationReport =
            serde_json::from_value(legacy).unwrap();
        assert!(!legacy.schematic_parity_checked);
    }

    #[test]
    fn valid_reports_with_findings_are_incomplete_and_malformed_reports_invalidate_old_verdicts() {
        let directory = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let verdict = directory.0.join("verification.json");
        let erc = report(ReportKind::Erc);
        let mut drc = report(ReportKind::Drc);
        let assess = |drc: &Value| {
            crate::verification::write_verification_report(&directory.0, "board", &erc, drc, true)
        };
        assert!(assess(&drc).unwrap().complete);
        drc["violations"] = json!([finding()]);
        let result = assess(&drc).unwrap();
        assert!(!result.complete);
        assert_eq!(result.drc_design_violations, 1);
        assert!(assess(&json!({})).is_err());
        assert!(!verdict.exists());
    }

    #[cfg(unix)]
    fn fake_cli(directory: &Path, body: &str) -> PathBuf {
        let program = directory.join("fake-kicad-cli");
        // Written by a child process: a script this process had open for
        // writing cannot be run while another test's forked child still holds
        // the descriptor (ETXTBSY), and the child's descriptor is gone when it
        // has exited.
        let status = std::process::Command::new("sh")
            .arg("-c")
            .arg("printf '%s\\n' \"$1\" > \"$2\" && chmod 700 \"$2\"")
            .arg("sh")
            .arg(format!("#!/bin/sh\n{body}"))
            .arg(&program)
            .status()
            .unwrap();
        assert!(status.success());
        program
    }

    #[cfg(unix)]
    fn write_report_script(contents: &Value, exit: u8) -> String {
        format!(
            "while [ \"$#\" -gt 0 ]; do\n  if [ \"$1\" = \"--output\" ]; then\n    shift\n    cat > \"$1\" <<'REPORT'\n{contents}\nREPORT\n    exit {exit}\n  fi\n  shift\ndone\nexit 99"
        )
    }

    #[test]
    #[cfg(unix)]
    fn failed_missing_and_malformed_fresh_reports_never_reuse_old_output() {
        let directory = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let output = directory.0.join("drc.json");
        let valid = report(ReportKind::Drc);
        for body in [
            "exit 1".into(),
            "exit 0".into(),
            write_report_script(&valid, 1),
            write_report_script(&json!({}), 0),
        ] {
            fs::write(&output, valid.to_string()).unwrap();
            let cli = fake_cli(&directory.0, &body);
            let result = run_report_command(
                cli.as_os_str(),
                &["pcb", "drc", "--output"],
                &output,
                Path::new("board.kicad_pcb"),
            );
            assert!(result.is_err(), "accepted script: {body}");
            assert!(!output.exists(), "retained an unverified report");
            assert!(
                fs::read_dir(&directory.0).unwrap().all(|entry| !entry
                    .unwrap()
                    .file_type()
                    .unwrap()
                    .is_dir())
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_report_kicad_left_empty_runs_kicad_again_and_is_named_when_it_stays_empty() {
        // KiCad on a full disk: "Saved DRC Report", exit 0, an empty file.
        let directory = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let output = directory.0.join("drc.json");
        let runs = directory.0.join("runs");
        let valid = report(ReportKind::Drc);
        let empty_first = format!(
            "echo run >> {runs}\nif [ \"$(wc -l < {runs})\" -lt 2 ]; then\n  \
             while [ \"$1\" != --output ]; do shift; done\n  : > \"$2\"\n  exit 0\nfi\n{}",
            write_report_script(&valid, 0),
            runs = runs.display()
        );
        let always_empty = format!(
            "echo run >> {}\nwhile [ \"$1\" != --output ]; do shift; done\n: > \"$2\"\nexit 0",
            runs.display()
        );
        let run = |body: &str| {
            let _ = fs::remove_file(&runs);
            let cli = fake_cli(&directory.0, body);
            let result = run_report_command(
                cli.as_os_str(),
                &["pcb", "drc", "--output"],
                &output,
                Path::new("board.kicad_pcb"),
            );
            let kicad_runs = fs::read_to_string(&runs).unwrap().lines().count();
            (result, kicad_runs)
        };
        let (result, kicad_runs) = run(&empty_first);
        assert_eq!((result, kicad_runs), (Ok(()), 2));
        assert_eq!(super::super::read_json(&output).unwrap(), valid);
        let (result, kicad_runs) = run(&always_empty);
        let error = result.unwrap_err();
        assert_eq!(kicad_runs, 2, "once more, not more");
        assert!(
            error.contains("report.json is empty") && error.contains("full disk"),
            "{error}"
        );
        assert!(!output.exists());
    }

    #[test]
    fn a_report_that_does_not_read_names_its_file_and_what_was_there() {
        let directory = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let path = directory.0.join("drc.json");
        let error = |contents: Option<&str>| {
            let _ = fs::remove_file(&path);
            if let Some(contents) = contents {
                fs::write(&path, contents).unwrap();
            }
            read_kicad_report(&path).unwrap_err()
        };
        let empty = error(Some(""));
        assert!(
            empty.contains(&format!("{} is empty", path.display())),
            "{empty}"
        );
        assert!(empty.contains("MB free there now"), "{empty}");
        assert!(error(Some("{\"violations\": [")).contains("does not parse (16 bytes)"));
        assert!(error(None).contains("could not be read"));
        fs::write(&path, "{\"violations\": []}").unwrap();
        assert_eq!(read_kicad_report(&path).unwrap(), json!({"violations": []}));
    }

    #[test]
    #[cfg(unix)]
    fn two_drc_runs_on_the_same_board_make_one_cache_entry_and_one_kicad_run() {
        let directory = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let project = directory.0.join("project");
        let cache = directory.0.join("cache");
        fs::create_dir(&project).unwrap();
        let board = project.join("board.kicad_pcb");
        fs::write(&board, "(kicad_pcb (version 20240108))\n").unwrap();
        fs::write(project.join("board.kicad_pro"), "{}\n").unwrap();
        let runs = directory.0.join("runs");
        let mut valid = report(ReportKind::Drc);
        valid["violations"] = json!([finding()]);
        let body = format!(
            "if [ \"$1\" = version ]; then echo 10.0.7; exit 0; fi\necho run >> {}\n{}",
            runs.display(),
            write_report_script(&valid, 0)
        );
        let cli = fake_cli(&directory.0, &body);
        let arguments = [
            "pcb",
            "drc",
            "--format",
            "json",
            "--severity-all",
            "--output",
        ];
        let run = |output: &Path| {
            run_report_command_cached(
                cli.as_os_str(),
                &arguments,
                output,
                &board,
                Some(&cache),
                None,
            )
            .unwrap();
            fs::read(output).unwrap()
        };
        let kicad_runs = || fs::read_to_string(&runs).map_or(0, |text| text.lines().count());
        let entries = || fs::read_dir(&cache).map_or(0, |entries| entries.count());
        let counts = crate::drc_cache::drc_cache_counts();
        let first = run(&project.join("drc.json"));
        assert_eq!((kicad_runs(), entries()), (1, 1));
        let second = run(&directory.0.join("second.json"));
        assert_eq!((kicad_runs(), entries()), (1, 1), "the second run is a hit");
        assert_eq!(first, second, "a hit gives the fresh report's bytes");
        assert_eq!(
            super::super::read_json(&directory.0.join("second.json")).unwrap(),
            valid
        );
        let after = crate::drc_cache::drc_cache_counts();
        assert!(after.calls >= counts.calls + 2 && after.hits > counts.hits);
        // One byte more in the board, or other arguments: a miss and a new entry.
        fs::write(&board, "(kicad_pcb (version 20240108)) \n").unwrap();
        run(&project.join("drc.json"));
        assert_eq!((kicad_runs(), entries()), (2, 2));
        let refill = [
            "pcb",
            "drc",
            "--format",
            "json",
            "--severity-all",
            "--refill-zones",
            "--output",
        ];
        run_report_command_cached(
            cli.as_os_str(),
            &refill,
            &project.join("drc.json"),
            &board,
            Some(&cache),
            None,
        )
        .unwrap();
        assert_eq!((kicad_runs(), entries()), (3, 3));
        // A corrupt entry is dropped and the DRC runs again.
        for entry in fs::read_dir(&cache).unwrap() {
            fs::write(entry.unwrap().path(), "{").unwrap();
        }
        run(&project.join("drc.json"));
        assert_eq!(kicad_runs(), 4);
        assert_eq!(
            super::super::read_json(&project.join("drc.json")).unwrap(),
            valid
        );
        // No temporary files are left next to the outputs or in the cache.
        for place in [&project, &cache, &directory.0] {
            for entry in fs::read_dir(place).unwrap() {
                let name = entry.unwrap().file_name().into_string().unwrap();
                assert!(
                    !name.ends_with(".tmp"),
                    "left {name} in {}",
                    place.display()
                );
            }
        }
    }

    #[test]
    fn erc_library_warnings_are_not_design_issues() {
        let finding = |kind: &str, severity: &str| json!({"type": kind, "severity": severity, "description": "", "items": []});
        let erc = json!({"sheets": [
            {"violations": [finding("lib_symbol_issues", "warning"), finding("pin_not_connected", "error")]},
            {"violations": [finding("footprint_link_issues", "warning"), finding("lib_symbol_mismatch", "warning"),
                            finding("lib_symbol_issues", "error")]},
        ]});
        let kinds: Vec<_> = erc_design_issues(&erc)
            .iter()
            .map(|finding| finding["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            ["pin_not_connected", "lib_symbol_issues"],
            "a library rule rated an error counts"
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_drc_without_libraries_runs_with_the_empty_tables_and_its_own_cache_key() {
        let directory = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let project = directory.0.join("project");
        let cache = directory.0.join("cache");
        fs::create_dir(&project).unwrap();
        let board = project.join("board.kicad_pcb");
        fs::write(&board, "(kicad_pcb (version 20240108))\n").unwrap();
        fs::write(project.join("board.kicad_pro"), "{}\n").unwrap();
        let home =
            crate::kicad_config::prepare(&directory.0.join("kicad-config"), "10.0.7").unwrap();
        let runs = directory.0.join("runs");
        let body = format!(
            "if [ \"$1\" = version ]; then echo 10.0.7; exit 0; fi\n\
             if [ -f \"$KICAD_CONFIG_HOME/10.0/fp-lib-table\" ] && [ -f \"$KICAD_CONFIG_HOME/10.0/sym-lib-table\" ] \
             && ! grep -q '(lib ' \"$KICAD_CONFIG_HOME/10.0/fp-lib-table\"; then\n  echo \"empty $KICAD_CONFIG_HOME\" >> {runs}\n\
             else\n  echo \"user ${{KICAD_CONFIG_HOME:-}}\" >> {runs}\nfi\n{}",
            write_report_script(&report(ReportKind::Drc), 0),
            runs = runs.display(),
        );
        let cli = fake_cli(&directory.0, &body);
        let arguments = [
            "pcb",
            "drc",
            "--format",
            "json",
            "--severity-all",
            "--output",
        ];
        let output = project.join("drc.json");
        let lines = || {
            fs::read_to_string(&runs)
                .unwrap_or_default()
                .lines()
                .map(String::from)
                .collect::<Vec<_>>()
        };
        let entries = || fs::read_dir(&cache).map_or(0, |entries| entries.count());
        run_report_command_cached(
            cli.as_os_str(),
            &arguments,
            &output,
            &board,
            Some(&cache),
            Some(&home),
        )
        .unwrap();
        assert_eq!(lines(), [format!("empty {}", home.display())]);
        assert_eq!(entries(), 1);
        run_report_command_cached(
            cli.as_os_str(),
            &arguments,
            &output,
            &board,
            Some(&cache),
            Some(&home),
        )
        .unwrap();
        assert_eq!(
            (lines().len(), entries()),
            (1, 1),
            "the same configuration hits"
        );
        // The user's configuration is another key: a miss, a KiCad run without the override.
        run_report_command_cached(
            cli.as_os_str(),
            &arguments,
            &output,
            &board,
            Some(&cache),
            None,
        )
        .unwrap();
        let lines = lines();
        assert_eq!((lines.len(), entries()), (2, 2));
        assert!(
            !lines[1].contains(&home.display().to_string()),
            "{}",
            lines[1]
        );
    }

    #[test]
    #[cfg(unix)]
    fn successful_fresh_report_preserves_findings_and_cleans_temporary_files() {
        let directory = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let output = directory.0.join("drc.json");
        let mut valid = report(ReportKind::Drc);
        valid["violations"] = json!([finding()]);
        let cli = fake_cli(&directory.0, &write_report_script(&valid, 0));
        run_report_command(
            cli.as_os_str(),
            &["pcb", "drc", "--output"],
            &output,
            Path::new("board.kicad_pcb"),
        )
        .unwrap();
        assert_eq!(super::super::read_json(&output).unwrap(), valid);
        assert!(
            fs::read_dir(&directory.0).unwrap().all(|entry| !entry
                .unwrap()
                .file_type()
                .unwrap()
                .is_dir())
        );
    }
}
