// Copyright (C) 2026 Florian Loitsch.

//! A running layout's or route's `status.json` in its output directory:
//! what an agent reads while the run works (the log between two phases is
//! the router's iterations).
//!
//! A layout writes it into its output directory. A route stages its
//! output beside the directory it publishes at the end (an exclusive
//! `mkdir` and a rename, which a file in it would break), so while it runs
//! its status is `<out-dir>.status.json` beside the output, and moves to
//! `<out-dir>/status.json` when the run ends with the directory there.
//!
//! The file is written whole and atomically at each phase change, at each
//! step a phase names (`step`: the size being tried, the move on trial,
//! the polish), at each attempt of the router's ladder, and otherwise
//! every `HEARTBEAT` while the process lives. Beside the work the run last
//! counted (`work_seconds_counted`), `work_seconds` moves by the routers'
//! search work as it is done (`pcb_router::router::live_work_seconds`: a route
//! that runs for minutes inside one phase showed the same work for 225 to
//! 345 s, trial 2026-11-30) and by the placer's work as its threads tell
//! it (`pcb_placer::progress`: `placing` stood at work 0 for up to 13
//! minutes, trial 2026-12-03), with `placement` saying how many seeds of
//! the pool ended and the stage a seed last entered. It records what the
//! run passes in and reads those counters: nothing here reads a clock the run decides by or draws a
//! random number, and nothing the run decides by reads the counter, so a
//! run routes the same board with or without it. Without `begin` every
//! call does nothing.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// The file's name in the output directory.
pub const STATUS_FILE: &str = "status.json";

/// How often the file is rewritten while nothing else changes it.
pub const HEARTBEAT: Duration = Duration::from_secs(30);

/// What `work_seconds` and `work_budget_seconds` are in.
const WORK_UNIT: &str = "seconds of an idle reference machine (work units, as the budgets are: total_seconds, ladder_budget_seconds), not wall time; attempts that run side by side each count";

/// What `predicted_wall_seconds` is.
const PREDICTED_WALL_UNIT: &str = "seconds of wall clock, from and to, that all of work_budget_seconds would take on this machine, one thread's work at a time, as it measured its speed at the start (null: no budget or nothing measured); the ceiling's wall clock, neither the expected run time nor a limit: a run ends when its board is done or its work is used, threads working side by side shorten it, and load changes the wall clock, not the result";

/// What an attempt's `ranking_count` is.
const RANKING_UNIT: &str = "the ladder's ranking count of an attempt: the router's unconnected terminals and internal violations plus, when KiCad checked the attempt (counted_by kicad), KiCad's unconnected items; lower is better, and it is not the verdict's count";

/// One attempt of the router's ladder as it was judged.
#[derive(Clone, Debug, PartialEq)]
pub struct Attempt {
    pub name: String,
    /// The ladder's ranking count (`RANKING_UNIT`).
    pub ranking_count: usize,
    /// `kicad` or `router`: who counted.
    pub counted_by: String,
    /// The router's own count: terminals its search left unjoined and its
    /// internal violations.
    pub router_unconnected_terminals: usize,
    /// KiCad's unconnected items on the attempt's board, when KiCad
    /// checked it.
    pub kicad_unconnected_items: Option<usize>,
}

impl Attempt {
    fn json(&self, id: usize) -> Value {
        json!({
            "attempt": id,
            "name": self.name,
            "ranking_count": self.ranking_count,
            "counted_by": self.counted_by,
            "router_unconnected_terminals": self.router_unconnected_terminals,
            "kicad_unconnected_items": self.kicad_unconnected_items,
        })
    }
}

/// Where a run's status file lies while it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// `<out-dir>/status.json`, once the run has created the directory.
    InDirectory,
    /// `<out-dir>.status.json` beside an output directory that appears
    /// only at the end; `<out-dir>/status.json` once the run has ended.
    Beside,
}

/// `<out-dir>.status.json`: a route's status file while it runs.
pub fn beside(output_directory: &Path) -> PathBuf {
    let mut name = output_directory
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(".");
    name.push(STATUS_FILE);
    output_directory.with_file_name(name)
}

/// The routers' search work and the placer's work of this process so far
/// (`pcb_router::router::live_work_seconds`,
/// `pcb_placer::progress::live_work_seconds`): what `work_seconds` moves
/// by between two counts of the run.
fn live_work_seconds() -> f64 {
    pcb_router::router::live_work_seconds() + pcb_placer::progress::live_work_seconds()
}

/// The file's `placement` while a pool of placement seeds runs: the seeds
/// finished of the pool's and the stage a seed last entered; `null` when
/// no pool runs (before the first, and once every seed of the last ended).
fn placement_json(progress: Option<pcb_placer::progress::Progress>) -> Value {
    match progress {
        Some(progress) if progress.seeds_finished < progress.seeds => json!({
            "seeds_finished": progress.seeds_finished,
            "seeds": progress.seeds,
            "stage": progress.stage,
            "stage_of": "the seed that last entered a stage (seeds run side by side): global, legalise with its relaxation level (the last levels place by the bodies alone: tight bodies), refine; skeleton: before them while a seed places its skeleton first",
        }),
        _ => Value::Null,
    }
}

struct Status {
    directory: PathBuf,
    place: Place,
    command: String,
    started: SystemTime,
    updated: SystemTime,
    state: String,
    phase: String,
    phase_started: SystemTime,
    /// The work spent before the ladder started (a layout's own clock).
    work_before_ladder: f64,
    /// The work the run counted, as it last said.
    work: f64,
    /// The work of an earlier pass of the run that its counter left
    /// behind (`carry_work`): a continuing layout's trial, before the
    /// layout from nothing counts from nothing again.
    carried: f64,
    /// The wall clock the whole budget is predicted to take on this
    /// machine, from and to (`predicted_wall`).
    predicted_wall: Option<(f64, f64)>,
    /// The routers' live search work when the file was last written, and
    /// the work it showed then (it never runs back while the run runs).
    live_seen: f64,
    shown: f64,
    budget: Option<f64>,
    attempts: usize,
    /// What the ladder is doing (`3 rungs side by side`).
    step: Option<String>,
    /// What the run waits for outside its work (the machine's memory
    /// ledger), and how many of its threads wait.
    waiting: Option<String>,
    waits: usize,
    best: Option<(usize, Attempt)>,
    first_route_open: Option<usize>,
    /// Whether the file was written once (its directory existed).
    written: bool,
    last_write: Instant,
    /// Tells this run's heartbeat from an earlier run's in the process.
    generation: u64,
}

impl Status {
    fn new(
        directory: PathBuf,
        place: Place,
        command: &str,
        budget: Option<f64>,
        generation: u64,
    ) -> Self {
        let now = SystemTime::now();
        Status {
            directory,
            place,
            command: command.to_string(),
            started: now,
            updated: now,
            state: "running".into(),
            phase: "starting".into(),
            phase_started: now,
            work_before_ladder: 0.0,
            work: 0.0,
            carried: 0.0,
            predicted_wall: None,
            live_seen: live_work_seconds(),
            shown: 0.0,
            budget,
            attempts: 0,
            step: None,
            waiting: None,
            waits: 0,
            best: None,
            first_route_open: None,
            written: false,
            last_write: Instant::now(),
            generation,
        }
    }

    fn set_phase(&mut self, phase: &str, work: Option<f64>) {
        if self.phase != phase {
            self.phase = phase.to_string();
            self.phase_started = SystemTime::now();
            self.step = None;
        }
        if let Some(work) = work {
            self.advance(work);
        }
    }

    /// The work never runs back: a layout's later ladders (the attempt
    /// after the narrow-signal step) count their own work from nothing,
    /// so between two phases `work_seconds` is a lower bound. The run's
    /// figures are on top of what an earlier pass left (`carried`).
    fn advance(&mut self, work: f64) {
        self.work = self.work.max(self.carried + work);
    }

    /// The work to show: what was shown before and the routers' search
    /// work since (`live`, of every router: routers side by side each
    /// count, and so does a probe that is thrown away), or the counted
    /// work where that is more. An attempt's work is counted when it is
    /// judged, so with rungs side by side the counted figure lags what is
    /// shown; going on from the shown figure keeps it moving meanwhile.
    /// The search work never lifts it above the budget.
    fn shown_work(&mut self, live: f64) -> f64 {
        let mut estimate = self.shown + (live - self.live_seen).max(0.0);
        self.live_seen = live;
        if let Some(budget) = self.budget {
            estimate = estimate.min(budget);
        }
        self.shown = self.shown.max(estimate).max(self.work);
        self.shown
    }

    /// Notes an attempt; whether it is the best so far (the lowest
    /// ranking count, the first of equals).
    fn note_attempt(&mut self, attempt: Attempt, ladder_work: f64) -> bool {
        let id = self.attempts;
        self.attempts += 1;
        self.advance(self.work_before_ladder + ladder_work);
        let better = self
            .best
            .as_ref()
            .is_none_or(|(_, best)| attempt.ranking_count < best.ranking_count);
        if better {
            self.best = Some((id, attempt));
        }
        better
    }

    fn json(&mut self) -> Value {
        let shown = self.shown_work(live_work_seconds());
        let placement = placement_json(pcb_placer::progress::progress());
        json!({
            "schema_version": 1,
            "command": self.command,
            "pid": std::process::id(),
            "state": self.state,
            "phase": self.phase,
            "phase_started": timestamp(self.phase_started),
            "step": self.step,
            "waiting": self.waiting,
            "placement": placement,
            "started": timestamp(self.started),
            "updated": timestamp(self.updated),
            "started_unix": unix(self.started),
            "updated_unix": unix(self.updated),
            "work_seconds": round(shown),
            "work_seconds_counted": round(self.work),
            "work_budget_seconds": self.budget.map(round),
            "work_unit": WORK_UNIT,
            "predicted_wall_seconds": self.predicted_wall.map(|(low, high)| json!([low.round(), high.round()])),
            "predicted_wall_unit": PREDICTED_WALL_UNIT,
            "attempts_judged": self.attempts,
            "first_route_router_open_terminals": self.first_route_open,
            "best_attempt": self.best.as_ref().map(|(id, attempt)| attempt.json(*id)),
            "ranking_count_unit": RANKING_UNIT,
            "updates": format!(
                "at each phase change, each step a phase names and each attempt judged; otherwise every {} s while the process lives: work_seconds then moves by the routers' search work and the placer's work since the run last counted its work (work_seconds_counted), and placement says where the placer's seeds are",
                HEARTBEAT.as_secs()
            ),
        })
    }

    /// Writes the file when its directory exists; an error is the next
    /// write's to repair.
    fn write(&mut self) {
        self.updated = SystemTime::now();
        let inside = self.directory.join(STATUS_FILE);
        let sibling = beside(&self.directory);
        // A running route never writes into its output directory: the
        // route publishes it with a rename onto an empty directory.
        let path = match self.place {
            Place::Beside if self.state == "running" || !self.directory.is_dir() => &sibling,
            _ if self.directory.is_dir() => &inside,
            _ => return,
        };
        let Ok(mut text) = serde_json::to_vec_pretty(&self.json()) else {
            return;
        };
        text.push(b'\n');
        if crate::fs_util::write_atomically(path, &text).is_ok() {
            self.written = true;
            self.last_write = Instant::now();
            if self.place == Place::Beside && path == &inside {
                let _ = std::fs::remove_file(&sibling);
            }
        }
    }

    /// How the log names the work: `work 512 of 1500 s`.
    fn work_text(&self) -> String {
        match self.budget {
            Some(budget) => format!("work {:.0} of {budget:.0} s", self.work),
            None => format!("work {:.0} s", self.work),
        }
    }

    /// Names what the phase is doing; whether that changed.
    fn set_step(&mut self, step: &str) -> bool {
        if self.step.as_deref() == Some(step) {
            return false;
        }
        self.step = Some(step.to_string());
        true
    }
}

fn round(seconds: f64) -> f64 {
    (seconds * 10.0).round() / 10.0
}

fn unix(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// `time` as `2026-11-28T23:05:09Z`.
fn timestamp(time: SystemTime) -> String {
    let seconds = unix(time);
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn with<T>(act: impl FnOnce(&mut Status) -> T) -> Option<T> {
    STATUS.lock().ok()?.as_mut().map(act)
}

/// Starts the status of a run of `command` (`layout`, `route`) whose
/// output is `output_directory`, with its work budget when it has one and
/// where the file lies meanwhile (`Place`).
pub fn begin(
    output_directory: &Path,
    place: Place,
    command: &str,
    work_budget_seconds: Option<f64>,
) {
    let generation = GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let Ok(mut status) = STATUS.lock() else {
        return;
    };
    let mut new = Status::new(
        output_directory.to_path_buf(),
        place,
        command,
        work_budget_seconds,
        generation,
    );
    new.write();
    *status = Some(new);
    drop(status);
    // The heartbeat: `updated` moves while the process lives, so a file
    // that stopped moving is a run that stopped.
    let _ = std::thread::Builder::new()
        .name("run-status".into())
        .spawn(move || {
            loop {
                // Looked at often enough that the file is never older
                // than `HEARTBEAT` (looked at every half of it, it was up
                // to 45 s old).
                std::thread::sleep(HEARTBEAT / 6);
                let alive = with(|status| {
                    if status.generation != generation || status.state != "running" {
                        return false;
                    }
                    if status.last_write.elapsed() >= HEARTBEAT - HEARTBEAT / 5 {
                        status.write();
                    }
                    true
                });
                if alive != Some(true) {
                    return;
                }
            }
        });
}

/// The wall clock the whole work budget is predicted to take on this
/// machine, from `low` to `high` seconds (the work rates' measurement at
/// the start): what an agent plans its wait by.
pub fn predicted_wall(low: f64, high: f64) {
    with(|status| {
        status.predicted_wall = Some((low, high));
        status.write();
    });
}

/// A pass of the run ended with `work_seconds` counted and the next
/// counts from nothing again (a continuing layout's trial, then the
/// layout from nothing): the work reported from here on is on top of it,
/// so that `work_seconds` goes on where the pass ended.
pub fn carry_work(work_seconds: f64) {
    with(|status| {
        status.carried += work_seconds.max(0.0);
        status.work_before_ladder = 0.0;
        status.advance(0.0);
    });
}

/// The run entered `phase`, with its work so far when the caller has it.
pub fn phase(phase: &str, work_seconds: Option<f64>) {
    with(|status| {
        status.set_phase(phase, work_seconds);
        status.write();
    });
}

/// What the current phase is doing (`size 2: the outline at 1.63 times the
/// parts' area: placing`), with the run's work so far when the caller has
/// it: the file is written when the step's text is new.
pub fn step(step: &str, work_seconds: Option<f64>) {
    with(|status| {
        let new = status.set_step(step);
        if let Some(work) = work_seconds {
            status.advance(work);
        }
        if new {
            status.write();
        }
    });
}

/// What the first route left open, by the router's count (terminals).
pub fn first_route(router_open_terminals: usize, work_seconds: f64) {
    with(|status| {
        status.first_route_open = Some(router_open_terminals);
        status.advance(work_seconds);
        status.write();
    });
}

/// The router's ladder starts, `work_seconds` of the run's work spent
/// before it: its attempts' work counts on top.
pub fn ladder_starts(work_seconds: f64) {
    with(|status| {
        status.work_before_ladder = work_seconds;
        status.set_phase("ladder", Some(work_seconds));
        status.write();
    });
}

/// The run waits for something outside its work (`what`: the machine's
/// memory ledger and what the memory is for); no work is counted
/// meanwhile. Each call is paired with a `wait_ends`.
pub fn wait_begins(what: &str) {
    with(|status| {
        status.waits += 1;
        status.waiting = Some(what.to_string());
        status.write();
    });
}

/// A wait ended; the status stops saying so when no thread waits.
pub fn wait_ends() {
    with(|status| {
        status.waits = status.waits.saturating_sub(1);
        if status.waits == 0 {
            status.waiting = None;
        }
        status.write();
    });
}

/// Route mode: the ladder's work bound is the run's budget (a layout's
/// budget is its own, given at `begin`).
pub fn ladder_budget(work_bound_seconds: f64) {
    with(|status| {
        if status.budget.is_none() {
            status.budget = Some(work_bound_seconds);
        }
    });
}

/// The ladder starts a step (`3 rungs side by side`), `ladder_work_seconds`
/// of its work spent: the file is written, and the log gets the run's line
/// (`layout: ladder: 3 rungs side by side, work 512 of 1500 s`).
pub fn ladder_step(step: &str, ladder_work_seconds: f64) {
    let line = with(|status| {
        status.advance(status.work_before_ladder + ladder_work_seconds);
        status.step = Some(step.to_string());
        status.write();
        format!("{}: ladder: {step}, {}", status.command, status.work_text())
    });
    if let Some(line) = line {
        eprintln!("{line}");
    }
}

/// An attempt of the ladder was judged, `ladder_work_seconds` of the
/// ladder's work spent: the file is written, and the log gets the run's
/// line (`layout: attempt 3 judged ...`).
pub fn attempt(attempt: Attempt, ladder_work_seconds: f64) {
    let line = with(|status| {
        let name = attempt.name.clone();
        status.note_attempt(attempt, ladder_work_seconds);
        status.write();
        let best = status.best.as_ref().map_or_else(String::new, |(id, best)| {
            format!(
                "; best so far attempt {id}: {}",
                match best.kicad_unconnected_items {
                    Some(items) => format!(
                        "{items} unconnected items by KiCad, {} terminals open by the router",
                        best.router_unconnected_terminals
                    ),
                    None => format!(
                        "{} terminals open by the router, not checked by KiCad",
                        best.router_unconnected_terminals
                    ),
                }
            )
        });
        format!(
            "{}: attempt {} judged ({name}), {}{best}",
            status.command,
            status.attempts - 1,
            status.work_text()
        )
    });
    if let Some(line) = line {
        eprintln!("{line}");
    }
}

/// The run ended (`done`, `failed`), with its work when the caller has it.
/// A layout whose directory never existed leaves no file; a route's file
/// moves into its directory, or stays beside where none was published.
pub fn finish(state: &str, work_seconds: Option<f64>) {
    with(|status| {
        if status.state != "running" {
            return;
        }
        status.state = state.to_string();
        status.set_phase(state, work_seconds);
        // The run is over: the work it counted is the work
        // (`work_seconds_counted`), and what was shown never runs back
        // (the search work shown meanwhile includes probes the run threw
        // away and did not count).
        status.shown = status.shown.max(status.work);
        status.live_seen = f64::INFINITY;
        status.write();
    });
}

/// The run goes on in another process that writes the status of the same
/// output (the layout on the designers' size after the compact attempt):
/// this one's file is left as it is and written no more.
pub fn hand_over() {
    with(|status| status.state = "handed over".to_string());
}

/// The run entered `phase`: the file is written, and the log gets the
/// run's line (`layout: checks and report, work 1071 of 1500 s`).
pub fn announce_phase(phase_name: &str, work_seconds: Option<f64>) {
    let line = with(|status| {
        status.set_phase(phase_name, work_seconds);
        status.write();
        format!("{}: {phase_name}, {}", status.command, status.work_text())
    });
    if let Some(line) = line {
        eprintln!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 2026-12-03 trial: `placing` stood at work 0 for up to 13
    /// minutes. While a pool of seeds runs the file says how many ended
    /// and the stage; with no pool running it says nothing.
    #[test]
    fn the_placement_is_shown_while_its_seeds_run() {
        use pcb_placer::progress::Progress;
        assert_eq!(placement_json(None), Value::Null);
        let running = placement_json(Some(Progress {
            stage: Some("legalise, level 8 of 8 (tight bodies)".into()),
            seeds_finished: 1,
            seeds: 3,
        }));
        assert_eq!(running["seeds_finished"], 1);
        assert_eq!(running["seeds"], 3);
        assert_eq!(running["stage"], "legalise, level 8 of 8 (tight bodies)");
        let ended = placement_json(Some(Progress {
            stage: Some("refine".into()),
            seeds_finished: 3,
            seeds: 3,
        }));
        assert_eq!(ended, Value::Null);
        // The placer's work moves the work shown as the routers' does.
        let mut status = Status::new(
            PathBuf::from("/nonexistent"),
            Place::Beside,
            "place",
            Some(600.0),
            0,
        );
        let live = status.live_seen;
        assert_eq!(status.shown_work(live + 85.0), 85.0);
        assert_eq!(status.shown_work(live + 900.0), 600.0);
    }

    /// A continuing layout's trial, then the layout from nothing counting
    /// from nothing: the work shown goes on, and the end does not take the
    /// search work shown meanwhile back (671 then 548, trial 2026-12-03).
    #[test]
    fn the_work_never_runs_back_over_a_second_pass_or_at_the_end() {
        let mut status = Status::new(
            PathBuf::from("/nonexistent"),
            Place::InDirectory,
            "layout",
            Some(1500.0),
            0,
        );
        let mut seen = 0.0_f64;
        let mut show = |status: &mut Status, live: f64| {
            let shown = status.shown_work(status.live_seen + live);
            assert!(shown >= seen, "{shown} after {seen}");
            seen = shown;
            shown
        };
        status.advance(300.0);
        assert_eq!(show(&mut status, 0.0), 300.0);
        // The trial's routers search on: 371 s shown beyond what is counted.
        assert_eq!(show(&mut status, 371.0), 671.0);
        // The trial is refused with 500 s counted; the next pass counts
        // from nothing.
        status.carried += 500.0;
        status.advance(0.0);
        assert_eq!(show(&mut status, 0.0), 671.0);
        status.advance(48.0);
        assert_eq!(show(&mut status, 0.0), 671.0);
        status.advance(400.0);
        assert_eq!(show(&mut status, 0.0), 900.0);
        // The end: what was shown stays where the counted work is less.
        status.shown = 950.0;
        status.shown = status.shown.max(status.work);
        assert_eq!(status.shown, 950.0);
        assert_eq!(status.work, 900.0);
    }

    fn attempt(name: &str, ranking: usize, kicad: Option<usize>) -> Attempt {
        Attempt {
            name: name.into(),
            ranking_count: ranking,
            counted_by: if kicad.is_some() { "kicad" } else { "router" }.into(),
            router_unconnected_terminals: ranking - kicad.unwrap_or(0),
            kicad_unconnected_items: kicad,
        }
    }

    #[test]
    fn a_timestamp_is_the_civil_date_in_utc() {
        let at = |seconds| timestamp(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(at(1_795_907_109), "2026-11-28T23:05:09Z");
    }

    /// Between two counted figures the shown work moves with the routers'
    /// search work, a step names what runs, and nothing runs back.
    #[test]
    fn the_work_shown_moves_with_the_routers_between_counted_figures() {
        let mut status = Status::new(
            PathBuf::from("/nowhere/out"),
            Place::InDirectory,
            "layout",
            Some(1500.0),
            0,
        );
        status.set_phase("moves and polish", Some(344.0));
        // The routers' counter stood at `base` when the file was written.
        let base = status.live_seen;
        assert_eq!(status.shown_work(base), 344.0);
        assert_eq!(status.shown_work(base + 30.0), 374.0);
        assert!(status.set_step("move trial 2: U4; routing"));
        assert!(!status.set_step("move trial 2: U4; routing"));
        // The run counts less than was shown (rungs side by side are
        // counted when judged): the shown work goes on from where it is.
        status.advance(360.0);
        assert_eq!(status.shown_work(base + 35.0), 379.0);
        assert_eq!(status.work, 360.0);
        // It counts more: the counted figure is shown.
        status.advance(500.0);
        assert_eq!(status.shown_work(base + 35.0), 500.0);
        // The search work never passes the budget; a counted figure may.
        assert_eq!(status.shown_work(base + 5000.0), 1500.0);
        status.advance(1502.0);
        assert_eq!(status.shown_work(base + 5000.0), 1502.0);
        // A new phase has no step until it names one.
        status.set_phase("ladder", None);
        assert_eq!(status.step, None);
    }

    #[test]
    fn the_best_attempt_is_the_lowest_ranking_count_and_the_work_adds_to_the_layouts() {
        let mut status = Status::new(
            PathBuf::from("/nowhere/out"),
            Place::InDirectory,
            "layout",
            None,
            0,
        );
        status.work_before_ladder = 273.0;
        assert!(status.note_attempt(attempt("probe", 85, Some(42)), 100.0));
        assert!(!status.note_attempt(attempt("rung", 85, None), 150.0));
        assert!(status.note_attempt(attempt("seeds", 60, Some(29)), 400.5));
        let value = status.json();
        assert_eq!(value["attempts_judged"], 3);
        assert_eq!(status.json()["step"], Value::Null);
        assert_eq!(status.json()["waiting"], Value::Null);
        assert_eq!(value["work_seconds"], 673.5);
        // A later ladder counts from nothing: the work does not run back.
        status.note_attempt(attempt("after", 70, None), 20.0);
        assert_eq!(status.json()["work_seconds"], 673.5);
        assert_eq!(status.json()["best_attempt"]["attempt"], 2);
        assert_eq!(value["work_budget_seconds"], Value::Null);
        assert_eq!(value["best_attempt"]["attempt"], 2);
        assert_eq!(value["best_attempt"]["kicad_unconnected_items"], 29);
        assert_eq!(value["best_attempt"]["router_unconnected_terminals"], 31);
        assert_eq!(value["best_attempt"]["counted_by"], "kicad");
    }

    #[test]
    fn the_file_follows_the_phases_and_is_absent_without_its_directory() {
        let directory = std::env::temp_dir().join(format!(
            "pcb-maker-run-status-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let path = directory.join(STATUS_FILE);
        let mut status = Status::new(
            directory.clone(),
            Place::InDirectory,
            "layout",
            Some(1500.0),
            0,
        );
        status.write();
        assert!(!path.exists() && !status.written);
        std::fs::create_dir_all(&directory).unwrap();
        let read =
            || -> Value { serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap() };
        status.set_phase("placing", Some(4.0));
        status.write();
        assert!(status.written);
        assert_eq!(read()["phase"], "placing");
        assert_eq!(read()["state"], "running");
        assert_eq!(read()["work_budget_seconds"], 1500.0);
        let placing_started = read()["phase_started"].clone();
        status.set_phase("placing", Some(80.0));
        status.write();
        assert_eq!(read()["phase_started"], placing_started);
        assert_eq!(read()["work_seconds"], 80.0);
        assert_eq!(status.work_text(), "work 80 of 1500 s");
        // Written whole: no temporary file is left beside it.
        let names: Vec<_> = std::fs::read_dir(&directory)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from(STATUS_FILE)]);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_wait_outside_the_work_is_said_until_the_last_one_ends() {
        // The only test on the process's own status (the others hold
        // theirs).
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-run-status-wait-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let read = || -> Value {
            let text = std::fs::read_to_string(directory.join(STATUS_FILE)).unwrap();
            serde_json::from_str(&text).unwrap()
        };
        begin(&directory, Place::InDirectory, "layout", Some(100.0));
        assert_eq!(read()["waiting"], Value::Null);
        wait_begins("the machine's memory ledger");
        wait_begins("the machine's memory ledger");
        assert_eq!(read()["waiting"], "the machine's memory ledger");
        wait_ends();
        assert_eq!(read()["waiting"], "the machine's memory ledger");
        wait_ends();
        assert_eq!(read()["waiting"], Value::Null);
        assert_eq!(read()["state"], "running");
        finish("done", Some(42.0));
        assert_eq!(read()["state"], "done");
        assert_eq!(read()["work_seconds"], 42.0);
        // A run that ended stays ended.
        finish("failed", None);
        assert_eq!(read()["state"], "done");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_routes_file_lies_beside_its_output_until_the_run_ends() {
        let root = std::env::temp_dir().join(format!(
            "pcb-maker-run-status-beside-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let output = root.join("routed");
        let sibling = root.join("routed.status.json");
        assert_eq!(beside(&output), sibling);
        let mut status = Status::new(output.clone(), Place::Beside, "route", None, 0);
        status.write();
        assert!(sibling.is_file() && !output.exists());
        // The route publishes its directory: a running route's status
        // stays out of it (the publication renames onto an empty one).
        std::fs::create_dir(&output).unwrap();
        status.write();
        assert_eq!(std::fs::read_dir(&output).unwrap().count(), 0);
        status.state = "done".into();
        status.write();
        assert!(output.join(STATUS_FILE).is_file() && !sibling.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
