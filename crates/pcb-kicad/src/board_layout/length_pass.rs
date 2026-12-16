// Copyright (C) 2026 Florian Loitsch.

//! The recognised pairs' skew and the matched groups' spread on the
//! layout's board (`pcb_kicad_route`'s `length_pass`).

use super::setup::{LayoutContext, WorkLedger};
use super::*;

pub(super) fn recover(
    ctx: &LayoutContext,
    ledger: &mut WorkLedger,
    routed: &mut KiCadBoardRouterResult,
) -> Result<(), String> {
    if ctx.config.stop_after_first_route {
        return Ok(());
    }
    // The fill's two checks stay paid for.
    let reserved = if ctx.config.save_zone_fills {
        2.0 * ctx.check_seconds
    } else {
        0.0
    };
    let available = ledger.left(ctx.work_deadline) - routed.work_seconds - reserved;
    let checks = if ctx.wall_passed() || ctx.check_seconds <= 0.0 {
        0
    } else {
        (available / ctx.check_seconds).max(0.0) as usize
    };
    let pass = crate::match_lengths_after_route(
        &ctx.output_directory.join("result"),
        ctx.board_id,
        &ctx.router_config,
        routed,
        checks,
    )?;
    if let Some(pass) = pass {
        ledger.work += ledger.checks.add(pass.native_checks);
    }
    Ok(())
}
