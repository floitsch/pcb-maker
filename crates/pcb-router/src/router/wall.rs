// Copyright (C) 2026 Toit contributors.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! Wall-clock cuts and the wall guard.

/// What the wall clock cut short in this process (`note_wall_cut`), one
/// bit per kind (`WALL_CUTS`).
pub(super) static WALL_CUT_BITS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// The kinds of wall-clock cut, in bit order.
pub const WALL_CUTS: [&str; 8] = [
    "deadline",
    "negotiation guard",
    "budget guard",
    "ladder",
    "placement",
    "layout",
    "repair",
    "kicad",
];

/// Records that the wall clock, not the work, stopped `what` (one of
/// `WALL_CUTS`): the result then depends on how fast the machine ran, and
/// the run says so (its log once per kind, its report's `cut`). Everything
/// else in a run is decided by work and is the same for the same input
/// and thread count.
pub fn note_wall_cut(what: &str, detail: std::fmt::Arguments) {
    let Some(bit) = WALL_CUTS.iter().position(|kind| *kind == what) else {
        return;
    };
    let before = WALL_CUT_BITS.fetch_or(1 << bit, std::sync::atomic::Ordering::Relaxed);
    if before & (1 << bit) == 0 {
        eprintln!(
            "wall guard: the wall clock cut the run short ({what}: {detail}); its result depends on the machine's load"
        );
    }
}

/// Whether the wall clock passed `limit` (never without one), noted as a
/// cut of `kind` in `what`: for a step outside the router's own loops (a
/// repair's search, proof or trial, a kicad-cli run) that a wall-clock
/// limit ends or refuses, so that no such step changes a result in
/// silence.
pub fn wall_passed(limit: Option<std::time::Instant>, kind: &str, what: &str) -> bool {
    let passed = limit.is_some_and(|limit| std::time::Instant::now() >= limit);
    if passed {
        note_wall_cut(kind, format_args!("{what}"));
    }
    passed
}

/// A step's wall-clock safety stop from now: `safety_cap(cap)`, or none
/// with the wall guard off (`PCB_ROUTER_NO_WALL_GUARD`: work and counts
/// alone end the step), and never later than the caller's `deadline`.
pub fn safety_limit(
    cap: std::time::Duration,
    deadline: Option<std::time::Instant>,
) -> Option<std::time::Instant> {
    let own = wall_guard().then(|| std::time::Instant::now() + safety_cap(cap));
    match (own, deadline) {
        (Some(own), Some(deadline)) => Some(own.min(deadline)),
        (own, deadline) => own.or(deadline),
    }
}

/// The kinds of wall-clock cut this process saw (`note_wall_cut`).
pub fn wall_cuts() -> Vec<String> {
    let bits = WALL_CUT_BITS.load(std::sync::atomic::Ordering::Relaxed);
    WALL_CUTS
        .iter()
        .enumerate()
        .filter(|(bit, _)| bits & (1 << bit) != 0)
        .map(|(_, kind)| kind.to_string())
        .collect()
}

/// How much longer than on an idle machine a fixed wall-clock cap lets a
/// step run (`safety_cap`): a machine that turns four times slower during
/// a run does not reach a cap an idle one keeps.
pub const SAFETY_CAP_MARGIN: f64 = 4.0;

/// A fixed wall-clock cap of a step (KiCad's check of an input, a local
/// repair's search, a probe: `seconds` on the reference machine idle) as
/// a safety stop: stretched by what the machine measured at its start
/// against its work rates (`wall_stretch`) and by `SAFETY_CAP_MARGIN` for load that
/// comes later. Such a step ends by its work or its count of trials; a
/// cap that fires makes the result depend on the machine's load, so it is
/// there for a step that hangs, not for one that is slow. (Until
/// 2026-12-03 the caps were their seconds on every machine: 20 s for a
/// local repair, whatever the load.)
pub fn safety_cap(cap: std::time::Duration) -> std::time::Duration {
    cap.mul_f64(SAFETY_CAP_MARGIN * super::wall_stretch())
}

/// Whether the wall clock guards the work budgets (always, unless
/// `PCB_ROUTER_NO_WALL_GUARD` is set: for measuring the router's speed
/// under valgrind, where the clock runs fifty times slower than the work,
/// so that a run's routes do not depend on how fast it ran; and for
/// checking that a run is deterministic on a machine too busy for its
/// budget: the layout then sets no wall-clock deadline either).
pub fn wall_guard() -> bool {
    static GUARDED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *GUARDED.get_or_init(|| std::env::var_os("PCB_ROUTER_NO_WALL_GUARD").is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passed_limit_is_a_noted_cut_and_no_limit_never_passes() {
        assert!(!wall_passed(None, "repair", "a step"));
        let later = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        assert!(!wall_passed(Some(later), "repair", "a step"));
        assert!(!wall_cuts().contains(&"repair".to_string()));
        assert!(wall_passed(
            Some(std::time::Instant::now()),
            "repair",
            "a step"
        ));
        assert!(wall_cuts().contains(&"repair".to_string()));
    }

    #[test]
    fn a_safety_limit_is_never_later_than_the_deadline() {
        let deadline = std::time::Instant::now();
        let limit = safety_limit(std::time::Duration::from_secs(20), Some(deadline));
        assert_eq!(limit, Some(deadline));
    }
}
