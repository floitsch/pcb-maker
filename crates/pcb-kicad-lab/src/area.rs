// Copyright (C) 2026 Florian Loitsch.

//! The area census (`area-kicad-board`): where a board's area goes by the
//! placer's model, at the board's own placement (a designer's). Per side
//! the room as the tool counts it (`placement_room::room`, with the sides
//! as they are), the parts' area by each notion of a body (pads, tight
//! body, courtyard body, with the copper clearance, with the spacing, on
//! the grid), what the board's edge band, holes and held parts take, and
//! the gaps the placement keeps between neighbouring bodies, by the kind
//! of the two parts (docs/experiments/designer-area.md).

use crate::board_placer::*;
use crate::*;
use pcb_placer as core;
use serde::Serialize;

/// A two-pad part with a body of at most this area is a chip (an 0402 to
/// a 1206 by its courtyard).
const CHIP_MM2: f64 = 12.0;
/// A part with this many pads or more is an IC here.
const IC_PADS: usize = 8;
/// The raster the covered areas are counted on, mm.
const CELL: f64 = 0.05;

#[derive(Clone, Debug, Serialize)]
pub struct KiCadAreaReport {
    pub board_id: String,
    pub outline_mm: [f64; 2],
    pub outline_mm2: f64,
    pub spacing_mm: f64,
    pub clearance_mm: f64,
    pub grid_mm: f64,
    pub edge_margin_mm: f64,
    /// `placement_room::room` of the board as it is (no side chosen).
    pub room: KiCadRoom,
    /// Per side (front, back).
    pub sides: [KiCadAreaSide; 2],
    pub parts: Vec<KiCadAreaPart>,
    /// The gap from each movable part's body to the nearest other body on
    /// its side, by the kinds of the two (`chip-chip`, `chip-ic`,
    /// `chip-other`, `ic-ic`, `ic-other`, `other-other`): quantiles, mm
    /// (negative: the bodies overlap).
    pub gaps: BTreeMap<String, KiCadAreaGaps>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct KiCadAreaSide {
    /// The edge band, the solid cutouts and the held parts' cover, as the
    /// room takes them off the outline's area.
    pub edge_band_mm2: f64,
    pub cutouts_mm2: f64,
    pub held_mm2: f64,
    pub usable_mm2: f64,
    /// Movable parts on the side (a through-hole part on its own side).
    pub movable: usize,
    /// Their area, summed, by each notion of what a part takes.
    pub pads_mm2: f64,
    pub pad_box_mm2: f64,
    pub tight_mm2: f64,
    pub body_mm2: f64,
    pub body_clearance_mm2: f64,
    pub body_spacing_mm2: f64,
    /// Each body with the spacing, its sides rounded up to the grid.
    pub body_grid_mm2: f64,
    /// As the room counts it (hollow parts by their boxes, the far side's
    /// boxes not counted).
    pub room_parts_mm2: f64,
    /// What the movable bodies cover at their poses, each place once.
    pub covered_mm2: f64,
    /// The area two movable bodies both cover.
    pub overlap_mm2: f64,
    /// The far-side boxes of the other side's through-hole parts.
    pub far_boxes_mm2: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct KiCadAreaPart {
    pub reference: String,
    pub side: String,
    /// The angle on the board, degrees: the model's box of a part at
    /// another angle than a quarter turn is its bounding box.
    pub angle: f64,
    pub held: bool,
    pub kind: String,
    pub pads: usize,
    pub through_hole: bool,
    pub hollow: bool,
    pub body_mm: [f64; 2],
    pub tight_mm: Option<[f64; 2]>,
    pub pad_box_mm: [f64; 2],
    pub pads_mm2: f64,
    /// The share of the body its pads' box takes.
    pub pad_box_share: f64,
    /// The body's area beyond the outline's box (a connector over the
    /// edge).
    pub over_edge_mm2: f64,
    /// The nearest other body on the side and the gap to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nearest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct KiCadAreaGaps {
    pub count: usize,
    pub overlapping: usize,
    /// Closer than the copper clearance (and not overlapping).
    pub under_clearance: usize,
    /// Closer than the spacing.
    pub under_spacing: usize,
    pub p10: f64,
    pub p25: f64,
    pub p50: f64,
    pub p75: f64,
    pub p90: f64,
}

fn polygon_area(outline: &[core::Point]) -> f64 {
    (0..outline.len())
        .map(|index| {
            let (a, b) = (outline[index], outline[(index + 1) % outline.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

fn polygon_perimeter(outline: &[core::Point]) -> f64 {
    (0..outline.len())
        .map(|index| {
            let (a, b) = (outline[index], outline[(index + 1) % outline.len()]);
            ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
        })
        .sum()
}

fn kind(component: &core::Component) -> &'static str {
    let area = component.body_size[0] * component.body_size[1];
    if component.pads.len() == 2 && area <= CHIP_MM2 {
        "chip"
    } else if component.pads.len() >= IC_PADS {
        "ic"
    } else {
        "other"
    }
}

fn boxes_of(component: &core::Component, pose: core::Pose) -> Vec<(core::Point, core::Point)> {
    if component.hollow.is_empty() {
        vec![(component.center(pose), component.half_extent(pose.angle))]
    } else {
        component.hollow_boxes(pose)
    }
}

fn box_gap(a: &(core::Point, core::Point), b: &(core::Point, core::Point)) -> f64 {
    let dx = (a.0[0] - b.0[0]).abs() - (a.1[0] + b.1[0]);
    let dy = (a.0[1] - b.0[1]).abs() - (a.1[1] + b.1[1]);
    if dx > 0.0 && dy > 0.0 {
        (dx * dx + dy * dy).sqrt()
    } else {
        dx.max(dy)
    }
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let at = (q * (sorted.len() - 1) as f64).round() as usize;
    (sorted[at] * 1000.0).round() / 1000.0
}

fn round(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

pub fn area_kicad_board(
    source_directory: &Path,
    board_id: &str,
    config: &KiCadBoardPlacerConfig,
) -> Result<KiCadAreaReport, String> {
    // The rules and the constraints as a placement resolves them, the
    // board lowered as it is: `prepare_board` would choose sides.
    let prepared = prepare_board(source_directory, board_id, config, None)?;
    let path = source_directory.join(format!("{board_id}.kicad_pcb"));
    let pcb = canonical_order::parse_board(
        &fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?,
    )?;
    let lowered = lower_placement(&pcb, &prepared.config)?;
    let problem = &lowered.problem;
    let footprints = pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
        .count()
        .min(problem.components.len());
    let room = crate::placement_room::room(problem, &lowered.references, false);
    let bounds = problem.bounds();
    let outline = [bounds[2] - bounds[0], bounds[3] - bounds[1]];
    let outline_area = polygon_area(&problem.outline);
    let margin = problem.edge_margin.max(0.0);
    let held = core::fixed_areas(problem, margin);
    let (spacing, clearance, grid) = (problem.spacing, problem.min_spacing, problem.grid);
    let on_grid = |length: f64| {
        if grid > 0.0 {
            ((length + spacing) / grid - 1.0e-9).ceil() * grid
        } else {
            length + spacing
        }
    };

    let (nx, ny) = (
        (outline[0] / CELL).ceil().max(1.0) as usize,
        (outline[1] / CELL).ceil().max(1.0) as usize,
    );
    let mut cover = [vec![0u8; nx * ny], vec![0u8; nx * ny]];
    let mut far = [vec![false; nx * ny], vec![false; nx * ny]];
    let cells = |center: core::Point, half: core::Point| {
        let x0 = (((center[0] - half[0] - bounds[0]) / CELL).round().max(0.0) as usize).min(nx);
        let x1 = (((center[0] + half[0] - bounds[0]) / CELL).round().max(0.0) as usize).min(nx);
        let y0 = (((center[1] - half[1] - bounds[1]) / CELL).round().max(0.0) as usize).min(ny);
        let y1 = (((center[1] + half[1] - bounds[1]) / CELL).round().max(0.0) as usize).min(ny);
        (x0, x1, y0, y1)
    };
    let mut sides: [KiCadAreaSide; 2] = Default::default();
    for (side, entry) in sides.iter_mut().enumerate() {
        entry.usable_mm2 = room.usable_mm2[side];
        entry.held_mm2 = round(held[side]);
        entry.room_parts_mm2 = room.parts_mm2[side];
        entry.cutouts_mm2 = round(
            problem
                .constraints
                .solid_cutouts
                .iter()
                .map(|index| polygon_area(&problem.components[*index].cutout_outline))
                .sum(),
        );
        entry.edge_band_mm2 = round(polygon_perimeter(&problem.outline) * margin);
    }
    let own_sides = |side: core::Side| -> &'static [usize] {
        match side {
            core::Side::Front => &[0],
            core::Side::Back => &[1],
            core::Side::Both => &[0, 1],
            core::Side::Neither => &[],
        }
    };
    let mut parts = Vec::new();
    let mut gaps: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for index in 0..footprints {
        let component = &problem.components[index];
        if component.copper_only || component.side == core::Side::Neither {
            continue;
        }
        let pose = problem.poses[index];
        let body = component.body_size;
        let pads_area: f64 = component
            .pads
            .iter()
            .map(|pad| (pad[2] - pad[0]) * (pad[3] - pad[1]))
            .sum();
        let pad_box = component.pads.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, pad| {
                [
                    b[0].min(pad[0]),
                    b[1].min(pad[1]),
                    b[2].max(pad[2]),
                    b[3].max(pad[3]),
                ]
            },
        );
        let pad_box = if pad_box[0].is_finite() {
            [pad_box[2] - pad_box[0], pad_box[3] - pad_box[1]]
        } else {
            [0.0, 0.0]
        };
        let tight = component
            .tight
            .map(|tight| [tight[2] - tight[0], tight[3] - tight[1]]);
        let mine = boxes_of(component, pose);
        let over_edge: f64 = {
            let (center, half) = (component.center(pose), component.half_extent(pose.angle));
            let inside = |axis: usize| {
                ((center[axis] + half[axis]).min(bounds[axis + 2])
                    - (center[axis] - half[axis]).max(bounds[axis]))
                .max(0.0)
            };
            4.0 * half[0] * half[1] - inside(0) * inside(1)
        };
        // The nearest other footprint's body on a side the part is on.
        let mut nearest: Option<(f64, usize)> = None;
        for other in 0..footprints {
            let against = &problem.components[other];
            if other == index
                || against.copper_only
                || !against.side.collides(component.side)
                || !against.hollow.is_empty()
                || !component.hollow.is_empty()
            {
                continue;
            }
            // A through-hole part meets the other side's parts with its
            // holes and pads only.
            let theirs = if against.side.opposite(component.side) {
                continue;
            } else {
                boxes_of(against, problem.poses[other])
            };
            for a in &mine {
                for b in &theirs {
                    let gap = box_gap(a, b);
                    if nearest.is_none_or(|(least, _)| gap < least) {
                        nearest = Some((gap, other));
                    }
                }
            }
        }
        if !component.fixed {
            for side in own_sides(component.side) {
                let entry = &mut sides[*side];
                entry.movable += 1;
                entry.pads_mm2 += pads_area;
                entry.pad_box_mm2 += pad_box[0] * pad_box[1];
                entry.tight_mm2 += tight.map_or(body[0] * body[1], |tight| tight[0] * tight[1]);
                entry.body_mm2 += body[0] * body[1];
                entry.body_clearance_mm2 += (body[0] + clearance) * (body[1] + clearance);
                entry.body_spacing_mm2 += (body[0] + spacing) * (body[1] + spacing);
                entry.body_grid_mm2 += on_grid(body[0]) * on_grid(body[1]);
                for (center, half) in &mine {
                    let (x0, x1, y0, y1) = cells(*center, *half);
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let cell = &mut cover[*side][y * nx + x];
                            *cell = cell.saturating_add(1);
                        }
                    }
                }
            }
            // The far side of a part mounted on one side.
            let far_side = match component.side {
                core::Side::Front => Some(1),
                core::Side::Back => Some(0),
                _ => None,
            };
            if let Some(side) = far_side {
                for (center, half) in component.far_boxes(pose) {
                    let (x0, x1, y0, y1) = cells(center, half);
                    for y in y0..y1 {
                        for x in x0..x1 {
                            far[side][y * nx + x] = true;
                        }
                    }
                }
            }
            if let Some((gap, other)) = nearest {
                let mut pair = [kind(component), kind(&problem.components[other])];
                pair.sort();
                gaps.entry(format!("{}-{}", pair[0], pair[1]))
                    .or_default()
                    .push(gap);
            }
        }
        parts.push(KiCadAreaPart {
            reference: lowered.references[index].clone(),
            side: match component.side {
                core::Side::Front => "front",
                core::Side::Back => "back",
                _ => "both",
            }
            .into(),
            angle: pose.angle.rem_euclid(360.0),
            held: component.fixed,
            kind: kind(component).into(),
            pads: component.pads.len(),
            through_hole: !component.far_side.is_empty(),
            hollow: !component.hollow.is_empty(),
            body_mm: body,
            tight_mm: tight,
            pad_box_mm: pad_box,
            pads_mm2: round(pads_area),
            pad_box_share: if body[0] * body[1] > 0.0 {
                ((pad_box[0] * pad_box[1]) / (body[0] * body[1]) * 100.0).round() / 100.0
            } else {
                0.0
            },
            over_edge_mm2: round(over_edge),
            nearest: nearest.map(|(_, other)| lowered.references[other].clone()),
            gap_mm: nearest.map(|(gap, _)| (gap * 1000.0).round() / 1000.0),
        });
    }
    for (side, entry) in sides.iter_mut().enumerate() {
        let cell = CELL * CELL;
        entry.covered_mm2 =
            round(cover[side].iter().filter(|count| **count > 0).count() as f64 * cell);
        entry.overlap_mm2 =
            round(cover[side].iter().filter(|count| **count > 1).count() as f64 * cell);
        entry.far_boxes_mm2 = round(far[side].iter().filter(|set| **set).count() as f64 * cell);
        for value in [
            &mut entry.pads_mm2,
            &mut entry.pad_box_mm2,
            &mut entry.tight_mm2,
            &mut entry.body_mm2,
            &mut entry.body_clearance_mm2,
            &mut entry.body_spacing_mm2,
            &mut entry.body_grid_mm2,
        ] {
            *value = round(*value);
        }
    }
    let gaps = gaps
        .into_iter()
        .map(|(pair, mut values)| {
            values.sort_by(f64::total_cmp);
            let touch = 0.005;
            (
                pair,
                KiCadAreaGaps {
                    count: values.len(),
                    overlapping: values.iter().filter(|gap| **gap < -touch).count(),
                    under_clearance: values
                        .iter()
                        .filter(|gap| **gap >= -touch && **gap < clearance - touch)
                        .count(),
                    under_spacing: values.iter().filter(|gap| **gap < spacing - touch).count(),
                    p10: quantile(&values, 0.1),
                    p25: quantile(&values, 0.25),
                    p50: quantile(&values, 0.5),
                    p75: quantile(&values, 0.75),
                    p90: quantile(&values, 0.9),
                },
            )
        })
        .collect();
    Ok(KiCadAreaReport {
        board_id: board_id.into(),
        outline_mm: outline,
        outline_mm2: round(outline_area),
        spacing_mm: spacing,
        clearance_mm: clearance,
        grid_mm: grid,
        edge_margin_mm: margin,
        room,
        sides,
        parts,
        gaps,
    })
}
