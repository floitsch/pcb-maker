// Copyright (C) 2026 Florian Loitsch.

//! Where the placements of this process are, for a running run's status
//! (pcb-kicad-file's `run_status`): the work done so far, the stage a seed
//! last entered and the seeds finished of the pool that runs. Only the
//! status reads it; no placement does, so a board is placed the same with
//! or without a reader.
//!
//! The placer counts its work per thread (`crate::work`). A thread adds
//! what it did since it last told to the process's sum at points the
//! placer passes anyway and not in a move's loop: where a stage begins, a
//! phase ends, an anneal stage or a global iteration ends, and where a
//! pass asks whether its budget is spent (`tick`: two thread-local reads
//! unless `TICK_WORK` was done since).

use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// The work a thread does before `tick` adds it to the sum: a second of
/// the reference machine's.
const TICK_WORK: u64 = crate::REFERENCE_WORK_PER_SECOND as u64;

static LIVE_WORK: AtomicU64 = AtomicU64::new(0);
/// The seeds of the running pool that count side by side (`pool_starts`).
static LANES: AtomicU64 = AtomicU64::new(1);
static SEEDS: AtomicU64 = AtomicU64::new(0);
static SEEDS_FINISHED: AtomicU64 = AtomicU64::new(0);
static STAGE: Mutex<Option<String>> = Mutex::new(None);

thread_local! {
    /// This thread's work (`crate::work`) already in `LIVE_WORK`.
    static TOLD: Cell<u64> = const { Cell::new(0) };
    /// The part of the board the placement on this thread places
    /// (`within`).
    static PART: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// What the status shows of the placements.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    /// The stage a seed last entered (`global`, `legalise, level 3 of 8`,
    /// `legalise, level 8 of 8 (tight bodies)`, `refine`, and
    /// `skeleton: global` and so on while a seed of a race over skeletons
    /// places its skeleton, before the passives); with seeds side by
    /// side, of the one that entered a stage last.
    pub stage: Option<String>,
    /// Seeds finished of the pool that runs or ran last, and its size.
    pub seeds_finished: u64,
    pub seeds: u64,
}

/// Adds this thread's work since it last told to the process's sum.
fn tell() {
    let work = crate::work();
    let told = TOLD.with(|told| told.replace(work));
    if work > told {
        let lanes = LANES.load(Ordering::Relaxed).max(1);
        LIVE_WORK.fetch_add((work - told) / lanes, Ordering::Relaxed);
    }
}

/// Tells the work once `TICK_WORK` of it is untold.
pub(crate) fn tick() {
    if crate::work().saturating_sub(TOLD.with(|told| told.get())) >= TICK_WORK {
        tell();
    }
}

/// A placement on this thread entered `stage`.
pub(crate) fn stage(stage: impl Into<String>) {
    tell();
    let stage = stage.into();
    let stage = match PART.with(|part| part.get()) {
        Some(part) => format!("{part}: {stage}"),
        None => stage,
    };
    if let Ok(mut current) = STAGE.lock() {
        *current = Some(stage);
    }
}

/// Runs `body`, a placement of `part` of the board (the skeleton of a
/// race over skeletons): its stages are named with it.
pub(crate) fn within<T>(part: &'static str, body: impl FnOnce() -> T) -> T {
    let before = PART.with(|current| current.replace(Some(part)));
    let result = body();
    PART.with(|current| current.set(before));
    result
}

/// A pool of `seeds` placement seeds starts whose work the run counts as
/// `lanes` threads side by side take it (the reference machine's pool):
/// a seed's work is told as its share of that.
pub fn pool_starts(seeds: u64, lanes: u64) {
    LANES.store(lanes.max(1), Ordering::Relaxed);
    SEEDS_FINISHED.store(0, Ordering::Relaxed);
    SEEDS.store(seeds, Ordering::Relaxed);
}

/// A seed of the pool ended on this thread.
pub fn seed_ends() {
    tell();
    SEEDS_FINISHED.fetch_add(1, Ordering::Relaxed);
}

/// The placement work of this process so far as its threads told it, in
/// seconds of an idle reference machine as the run counts a pool's seeds
/// (side by side on the pool's lanes); a probe that is thrown away counts. For a status
/// that moves while a placement runs: the budgets are counted by each
/// placement's own work, not by this.
pub fn live_work_seconds() -> f64 {
    LIVE_WORK.load(Ordering::Relaxed) as f64 / crate::work_per_second()
}

/// The stage and the seeds for the status; `None` before any pool ran.
pub fn progress() -> Option<Progress> {
    let seeds = SEEDS.load(Ordering::Relaxed);
    (seeds > 0).then(|| Progress {
        stage: STAGE.lock().ok().and_then(|stage| stage.clone()),
        seeds_finished: SEEDS_FINISHED.load(Ordering::Relaxed).min(seeds),
        seeds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_reaches_the_sum_at_a_stage_a_tick_and_a_seeds_end() {
        // The 2026-12-03 trial: `placing` stood at work 0 for up to 13
        // minutes, the placement's work being counted when its seeds end.
        // The sum is the process's (other tests place too): it is read on
        // a thread of its own and only ever compared from below.
        std::thread::spawn(|| {
            let before = LIVE_WORK.load(Ordering::Relaxed);
            // Under a tick's worth nothing is told.
            crate::add_work(TICK_WORK - 1);
            tick();
            assert_eq!(TOLD.with(|told| told.get()), 0);
            crate::add_work(1);
            tick();
            assert_eq!(TOLD.with(|told| told.get()), TICK_WORK);
            assert!(LIVE_WORK.load(Ordering::Relaxed) >= before + TICK_WORK);
            // A stage tells what is there, however little.
            crate::add_work(5);
            within("skeleton", || stage("refine"));
            assert_eq!(TOLD.with(|told| told.get()), TICK_WORK + 5);
            // Another thread's stage may follow at once: only its shape.
            assert!(PART.with(|part| part.get()).is_none());
            crate::add_work(7);
            seed_ends();
            assert_eq!(TOLD.with(|told| told.get()), TICK_WORK + 12);
            assert!(LIVE_WORK.load(Ordering::Relaxed) >= before + TICK_WORK + 12);
            assert!(live_work_seconds() > 0.0);
        })
        .join()
        .unwrap();
    }
}
