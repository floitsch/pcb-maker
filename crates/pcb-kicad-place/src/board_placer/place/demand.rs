// Copyright (C) 2026 Toit contributors.

//! What the placer weighs beyond wirelength: the escape demand and the
//! ratsnest crossings.

use super::*;

/// Adds to the problem the routing demand the placer weighs: the escape
/// demand around dense parts (`escape_demand`, not where the fixed parts'
/// share reaches its guard) and the ratsnest crossings
/// (`ratsnest_crossings`).
pub(super) fn add_routing_demand(
    context: &PlaceContext,
    pcb: &Expr,
    lowered: &mut LoweredPlacement,
) -> Result<(), String> {
    let config = &context.config;
    let fixed = lowered
        .problem
        .components
        .iter()
        .filter(|component| component.fixed)
        .count();
    let fixed_share = fixed as f64 / lowered.problem.components.len().max(1) as f64;
    if let Some(escape) = &config.tuning.escape_demand
        && let Some(guard) = escape.fixed_share
        && fixed_share >= guard
    {
        eprintln!(
            "placer: escape demand not applied: {fixed} of the placer's {} bodies are fixed (share {:.2}, the guard {guard}); its bodies are the board's parts and the board marks and rule areas it keeps clear of, which count as fixed",
            lowered.problem.components.len(),
            fixed_share
        );
    } else if let Some(escape) = &config.tuning.escape_demand {
        // The measured version lowers the board as the layout routes it,
        // with the layout's router configuration (its rules): a placement
        // alone has none and runs on the estimate.
        let measured = match (&config.measure_router, escape.measured) {
            (Some(router_config), true) => Some(measured::measured_factory(
                pcb,
                &lowered.references,
                router_config,
                config.keep_board_marks,
                escape.threshold,
            )?),
            _ => None,
        };
        // What closes a pad row: no track between two of its pads, no via
        // inward of it, by the default class of the router's configuration.
        let exit_rules = config
            .measure_router
            .as_ref()
            .and_then(|router| router.default_rules.as_ref())
            .map(|rules| {
                (
                    rules.trace_width_mm + 2.0 * rules.clearance_mm,
                    rules.via_size_mm + 2.0 * rules.clearance_mm,
                )
            });
        let fact = escape_fact(
            escape,
            config.tuning.track_pitch_mm,
            lowered,
            measured,
            exit_rules,
        );
        if std::env::var_os("PCB_PLACER_DEBUG").is_some() {
            let walled: Vec<String> = fact
                .walled
                .iter()
                .zip(&lowered.references)
                .filter_map(|(pins, reference)| {
                    let count = pins.iter().flatten().count();
                    (count > 0).then(|| format!("{reference} {count}"))
                })
                .collect();
            eprintln!(
                "placer: escape demand: walled pads (rules {exit_rules:?}): {}",
                walled.join(", ")
            );
        }
        lowered.problem.escape = Some(std::sync::Arc::new(fact));
    }
    if let Some(crossings) = &config.tuning.ratsnest_crossings
        && (crossings.legalise || crossings.refine || crossings.anneal)
    {
        lowered.problem.crossings = Some(std::sync::Arc::new(core::crossings::Crossings {
            counted: crossing_nets(lowered),
            weight: if crossings.per_layer {
                crossings.weight * (2.0 / lowered.routing_layers.max(1.0)).min(1.0)
            } else {
                crossings.weight
            },
            legalise: crossings.legalise,
            refine: crossings.refine,
            anneal: crossings.anneal,
        }));
    }
    Ok(())
}
