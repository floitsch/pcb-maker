// Copyright (C) 2026 Florian Loitsch.

//! The recognised differential pairs coupled on the layout's board, where
//! that makes it no worse (`pcb_kicad_route`'s `pair_pass`).

use super::setup::{LayoutContext, WorkLedger};
use super::*;

/// The most work the pass may use, in seconds.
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
    let reserved = if ctx.config.save_zone_fills {
        3.0 * ctx.check_seconds
    } else {
        ctx.check_seconds
    };
    let available = ledger.left(ctx.work_deadline) - routed.work_seconds - reserved;
    let pass = crate::couple_pairs_after_route(
        &ctx.output_directory.join("result"),
        ctx.board_id,
        &ctx.router_config,
        routed,
        available.min(MOST_WORK),
        None,
    )?;
    if let Some(pass) = pass {
        ledger.work += ledger.checks.add(pass.native_checks);
    }
    Ok(())
}
