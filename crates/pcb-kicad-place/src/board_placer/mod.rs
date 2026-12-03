// Copyright (C) 2026 Toit contributors.

//! Whole-board component placement through the `pcb-placer` core.

use super::*;
use crate::placement_constraints::{
    HeldParts, KEEPOUT_NAME, KiCadConstraintStatus, KiCadConstraintsSource, apply_constraints,
    apply_keepouts, apply_outline, apply_sides, constraint_report, held_parts, resolve_constraints,
};

mod config;
mod courtyards;
mod decoupling;
mod edges;
mod exits;
mod lower;
mod marks;
mod measured;
mod pair_rows;
mod panel;
mod place;
mod result;
mod rule_area_exits;
mod rules;
mod seed_race;
mod skeleton;
#[cfg(test)]
mod tests;
mod trace;

pub use self::courtyards::{courtyard_slabs, footprint_pads_in_pin_rows};
pub use self::decoupling::{
    DecouplingPads, KiCadDecouplingAtIc, KiCadDecouplingPin, KiCadDecouplingSeat,
    decoupling_at_ic_line, decoupling_at_ics, measure_decoupling_seats,
    measure_decoupling_seats_at,
};
pub use self::edges::nearest_edge;
pub use self::exits::closed_pad_reason;
pub use self::exits::pad_exits_settings;
pub use self::exits::propose_rule_area_pad_move;
pub use self::measured::{attribution, reference_index};
pub use self::place::room_hint;
pub use self::place::{KiCadSides, front_kicad_footprints};
pub(crate) use self::skeleton::passive_mask;
pub use self::{
    config::*,
    exits::{
        KiCadClosedPad, KiCadExitMove, KiCadPadExitScope, KiCadPadExits, KiCadPadExitsCensus,
        KiCadPadExitsReport, pad_exits_kicad_board, pad_exits_override,
    },
    panel::{KiCadPanelCellClass, KiCadPanelCopiesReport, KiCadPanelCopy},
    place::*,
    result::*,
    skeleton::{KiCadSkeletonRace, KiCadSkeletonRaceReport},
};
use self::{courtyards::*, decoupling::*, edges::*, trace::*};
pub use self::{lower::*, pair_rows::*, rules::*};
pub(crate) use self::{marks::*, seed_race::*};
use crate::board_router::largest_clearance;
use crate::footprint_bodies::*;

/// The mounting face named by the saved footprint's board layer.
pub fn footprint_mounting_side(footprint: &Expr) -> &'static str {
    match form_atom(footprint, "layer", 1) {
        Some("F.Cu") => "front",
        Some("B.Cu") => "back",
        _ => "unknown",
    }
}
