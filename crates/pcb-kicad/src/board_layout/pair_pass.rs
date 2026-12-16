// Copyright (C) 2026 Florian Loitsch.

//! The recognised differential pairs coupled on the layout's board, where
//! that makes it no worse (`pcb_kicad_route`'s `pair_pass`).

use super::setup::{LayoutContext, WorkLedger};
use super::*;

/// The most work the pass may use to route the board again, in seconds.
const MOST_WORK: f64 = 400.0;

pub(super) fn recover(
    ctx: &LayoutContext,
    ledger: &mut WorkLedger,
    routed: &mut KiCadBoardRouterResult,
) -> Result<(), String> {
    if ctx.config.stop_after_first_route || ctx.wall_passed() {
        return Ok(());
    }
    // The fill's two checks and the pass's own stay paid for.
    let fill = if ctx.config.save_zone_fills {
        2.0 * ctx.check_seconds
    } else {
        0.0
    };
    let before = ledger.left(ctx.work_deadline) - routed.work_seconds;
    let available = before - fill - ctx.check_seconds;
    let pass = crate::couple_pairs_after_route(
        &ctx.output_directory.join("result"),
        ctx.board_id,
        &ctx.router_config,
        routed,
        available.clamp(0.0, MOST_WORK),
        ctx.config.total_seconds,
        None,
    )?;
    if let Some(pass) = pass {
        ledger.work += ledger.checks.add(pass.native_checks);
        // The pass's reserve is its own (`pair_reserve`): what its probe
        // and commit used of it where the layout had less left does not
        // come out of the fill's checks.
        let after = ledger.left(ctx.work_deadline) - routed.work_seconds;
        ledger.pairs_beyond += (before.min(fill) - after).max(0.0);
    }
    Ok(())
}
