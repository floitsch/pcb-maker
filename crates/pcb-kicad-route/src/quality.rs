// Copyright (C) 2026 Toit contributors.

//! Objective layout-quality measures of a KiCad board (see
//! docs/quality.md): what the parts and nets are for is inferred from the
//! board file (net names, pad pin types, references, footprint names), then
//! each measure is computed from the geometry. The same report is made for
//! a designer's board and for ours, so the two can be compared.

use super::*;
use crate::footprint_bodies::{connector_mouth, local_body};
use crate::kicad_nets::footprint_value;
use std::collections::HashMap;

pub mod review;

#[derive(Clone, Debug, Serialize)]
pub struct KiCadQualityReport {
    pub board_id: String,
    pub economy: KiCadEconomy,
    pub decoupling: KiCadDecoupling,
    pub crystals: Vec<KiCadCrystal>,
    pub separation: KiCadSeparation,
    pub assembly: KiCadAssembly,
    pub connectors: KiCadConnectors,
    pub manufacturing: KiCadManufacturing,
    /// How the tracks look: bends, stair-steps, tracks between adjacent
    /// pins (crate::aesthetics).
    pub aesthetics: crate::aesthetics::KiCadAesthetics,
    /// Ground pours and how much other copper cuts them (return paths).
    pub planes: Vec<KiCadPlane>,
    /// ESD protectors and their distance to the nearest connector pin they
    /// guard (pad centre to pad centre).
    pub esd: Vec<(String, Option<f64>)>,
    /// Inductors on a switch node (one pad on a net that is neither ground
    /// nor a rail) and their distance to the IC pin on that net.
    pub switch_inductors: Vec<(String, Option<f64>)>,
    /// Parts that shed heat through one large pad and the copper it reaches.
    pub hot_parts: Vec<KiCadHotPart>,
    /// Estimated price of 10 boards at common fabs (docs/cost.md).
    pub cost: crate::cost::KiCadCost,
}

/// A part that sheds its heat through one large pad (a regulator's tab, an
/// exposed pad under a QFN or a module), and the copper that pad reaches:
/// heat leaves through copper area and through vias to the other layers
/// ([TI SLMA002](https://www.ti.com/lit/slma002)).
#[derive(Clone, Debug, Serialize)]
pub struct KiCadHotPart {
    pub reference: String,
    pub net: Option<String>,
    pub pad_mm2: f64,
    /// Copper layers where a zone of the pad's net covers the pad.
    pub planes: Vec<String>,
    /// Track copper of the pad's net that starts or ends within 5 mm of
    /// the pad, in mm².
    pub track_mm2: f64,
    /// Vias inside the pad (thermal vias).
    pub vias_in_pad: usize,
}

/// What the board costs to make, in the terms fabs price by.
#[derive(Clone, Debug, Serialize)]
pub struct KiCadEconomy {
    pub width_mm: f64,
    pub height_mm: f64,
    pub copper_layers: usize,
    pub parts: usize,
    /// Distinct value + footprint pairs (feeder slots at an assembler).
    pub unique_parts: usize,
    pub through_hole_parts: usize,
    /// Sides carrying SMD parts (1: one assembly pass).
    pub smd_sides: usize,
    pub vias: usize,
    pub smallest_via_drill_mm: Option<f64>,
    pub narrowest_track_mm: Option<f64>,
    pub track_length_mm: f64,
}

/// Distance from every IC supply pin to the nearest decoupling capacitor
/// pad on the same rail (pad centre to pad centre).
#[derive(Clone, Debug, Serialize)]
pub struct KiCadDecoupling {
    pub supply_pins: usize,
    pub capacitors: usize,
    pub median_mm: Option<f64>,
    /// Share of supply pins with a capacitor within 3 mm and within 5 mm.
    pub within_3mm: Option<f64>,
    pub within_5mm: Option<f64>,
    /// The farthest pins: `REF:PAD` and distance (none: no capacitor on
    /// that rail).
    pub worst: Vec<(String, Option<f64>)>,
    /// The other way round, for boards with fewer capacitors than pins: for
    /// every decoupling capacitor, the distance to the nearest supply pin on
    /// its rail. Median, and share within 3 mm.
    pub capacitor_median_mm: Option<f64>,
    pub capacitors_within_3mm: Option<f64>,
    /// For each of `worst`, the capacitors that count for it (1 uF or less
    /// on its rail, plus the rail's bulk capacitors for a regulator pin).
    #[serde(skip)]
    pub worst_capacitors: Vec<Vec<String>>,
    /// No pad of the board has a pin type (it was not imported from its
    /// schematic): the rails are the nets named like one, and a supply
    /// pin on a net with another name is not counted. Absent otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rail_names_only: bool,
}

/// A schematic-informed near constraint and its current body-to-pin gap.
#[derive(Clone, Debug, Serialize)]
pub struct KiCadDecouplingTarget {
    pub part: String,
    pub pin_of: String,
    pub max_mm: f64,
    pub distance_mm: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct KiCadCrystal {
    pub reference: String,
    /// Longest pad-to-pad distance from the crystal to the IC pins it
    /// drives.
    pub longest_mm: Option<f64>,
}

/// Distances from noisy parts (inductors) to sensitive ones (crystals,
/// antenna modules).
#[derive(Clone, Debug, Serialize)]
pub struct KiCadSeparation {
    /// Switching inductors: one side on a node (not a rail) with an IC pin.
    pub inductors: usize,
    /// Crystals, antenna modules and analog parts (op-amps, ADCs, codecs,
    /// references, ICs with AIN/VREF/IN+ pins).
    pub sensitive: usize,
    /// Smallest body-to-body gap between an inductor and a sensitive part.
    pub closest_mm: Option<f64>,
    /// Pairs closer than 15 mm.
    pub too_close: Vec<(String, String, f64)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct KiCadAssembly {
    /// Polarised parts (diodes, LEDs, ICs, transistors, polarised caps).
    pub polarised: usize,
    /// Share of them at the most common orientation of their kind and side.
    pub orientation_consistency: Option<f64>,
    /// Parts (other than connectors and mounting holes) whose body is closer
    /// than 2.5 mm to the board edge: assemblers then need rails.
    pub near_edge: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct KiCadConnectors {
    /// Connectors with a clear mouth (the side a plug goes in).
    pub with_mouth: usize,
    /// Of those, the ones at an edge (body within 2 mm) facing out.
    pub facing_out: usize,
    pub not_facing_out: Vec<String>,
}

/// A ground pour on one layer: signal tracks on that layer cut it, and
/// return currents detour around the cuts.
#[derive(Clone, Debug, Serialize)]
pub struct KiCadPlane {
    pub layer: String,
    pub net: String,
    /// Length of other nets' tracks on the layer.
    pub cut_by_mm: f64,
    /// The longest straight cut: the slot a return current must go around.
    pub longest_cut_mm: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct KiCadManufacturing {
    /// Vias whose hole lies in a small SMD pad (solder wicks away), but
    /// filled and capped ones (`(filling yes)` and `(capping yes)`, IPC-4761
    /// type VII: the via in pad a fab plates over, as the router writes
    /// the vias the via-in-pad rule allows).
    pub vias_in_pads: usize,
    /// Filled and capped vias in small SMD pads (not counted above).
    pub filled_vias_in_pads: usize,
    /// Every via in a small SMD pad, filled or not: the pad, the via and
    /// how far its centre lies from the pad's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub vias_in_pads_at: Vec<KiCadViaInPadSite>,
    /// Vias in large SMD pads (`vias_in_large_smd_pads`), not counted
    /// above: the designer's sign for the via-in-pad rule where such a pad
    /// has no other way out (Sisu's dome switches, a 4 mm pad inside
    /// another net's ring).
    pub vias_in_large_pads: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub vias_in_large_pads_at: Vec<KiCadViaInPadSite>,
    /// Two-pad parts of 0603 or smaller whose pads take tracks more than
    /// twice as wide on one side (tombstoning).
    pub tombstone_risk: Vec<String>,
    /// Counts by type in the directory's `drc.json`; `null` without one
    /// (`drc_note` says so: no DRC run, which is not a clean board).
    pub drc: Option<BTreeMap<String, usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drc_note: Option<String>,
}

/// A via whose drill reaches into a small SMD pad's copper
/// (`KiCadManufacturing::vias_in_pads_at`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KiCadViaInPadSite {
    pub part: String,
    /// The footprint's library name (`Package_TFBGA:TFBGA-153_11.5x13mm`).
    pub footprint: String,
    pub pad: String,
    pub net: Option<String>,
    pub at: [f64; 2],
    pub diameter_mm: f64,
    pub drill_mm: f64,
    /// The via's centre to the pad's.
    pub offset_mm: f64,
    /// Filled and capped (`(filling yes)`, `(capping yes)`).
    pub filled: bool,
}

/// A via of the board as the vias-in-pads count reads it.
struct BoardVia {
    at: [f64; 2],
    size: f64,
    drill: f64,
    filled: bool,
    /// The first and last copper layer it joins, as the board names them.
    ends: [Option<String>; 2],
}

impl BoardVia {
    /// Whether its copper lies on `pad`'s layer (an SMD pad's outer one).
    fn reaches(&self, pad: &Pad) -> bool {
        match (pad.outer, &self.ends) {
            (Some(outer), [Some(first), Some(last)]) => first == outer || last == outer,
            _ => true,
        }
    }
}

fn board_via(item: &Expr) -> Result<BoardVia, String> {
    let at = form_at(item)?;
    Ok(BoardVia {
        at: [at[0], at[1]],
        size: form_f64(item, "size", 1).unwrap_or(0.0),
        drill: form_f64(item, "drill", 1).unwrap_or(0.0),
        filled: form_atom(item, "filling", 1) == Some("yes")
            && form_atom(item, "capping", 1) == Some("yes"),
        ends: [1, 2].map(|end| form_atom(item, "layers", end).map(str::to_string)),
    })
}

/// The board's vias whose drill reaches into a small SMD pad's copper (the
/// drill's disc against the pad's copper as the router lowers it: a
/// chamfered corner cut, a trapezoid's slanted sides, a custom shape; a via
/// beside a pad's corner, where the router puts a pad's own via, is not in
/// it). Without that shape, the pad's box in its own frame with the pad's
/// corners rounded. An exposed pad's thermal vias are the designer's (the
/// router's rule: docs/router.md, "Vias in pads"). A via in two pads is
/// listed at the first.
pub(crate) fn vias_in_small_smd_pads(pcb: &Expr) -> Result<Vec<KiCadViaInPadSite>, String> {
    let names = NetNames::of(pcb);
    let parts = parts_of(pcb, &names)?;
    let vias = pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("via"))
        .map(board_via)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(sites_of(&parts, &vias, false))
}

/// The board's vias whose drill reaches into a large SMD pad's copper, as
/// `vias_in_small_smd_pads` finds them in small ones (not an exposed
/// pad's): no via-in-pad count (a large pad keeps its solder), but where
/// such a pad has no other way out the designer's via in it is the
/// via-in-pad rule's evidence (`designer_entries`): Sisu_SSE-9's dome
/// switches SW2 to SW17, a 4 mm pad inside a 6.2 mm ring of another net,
/// each with the designer's via.
pub(crate) fn vias_in_large_smd_pads(pcb: &Expr) -> Result<Vec<KiCadViaInPadSite>, String> {
    let names = NetNames::of(pcb);
    let parts = parts_of(pcb, &names)?;
    let vias = pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("via"))
        .map(board_via)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(sites_of(&parts, &vias, true))
}

/// How far `at` lies outside a pad's copper (0 or less: inside).
fn copper_distance(pad: &Pad, at: [f64; 2]) -> f64 {
    match &pad.copper_shape {
        Some(shape) => shape.distance_to_point(at),
        None => {
            let local = rotate_vector([at[0] - pad.center[0], at[1] - pad.center[1]], pad.angle);
            let outside = [0, 1]
                .map(|axis| (local[axis].abs() - (pad.size[axis] / 2.0 - pad.corner)).max(0.0));
            outside[0].hypot(outside[1]) - pad.corner
        }
    }
}

/// A via's ring this deep in a pad's copper overlaps it; the pad's own
/// net's via may touch it from outside.
const RING_OVERLAP_MM: f64 = 0.001;

/// Every via whose ring overlaps an SMD pad's copper, large and exposed
/// pads included: what `via_in_pad: false` keeps out. A via over several
/// pieces of one pad is listed once, one over two pads at each.
fn ring_overlaps(parts: &[Part], vias: &[BoardVia]) -> Vec<KiCadViaInPadSite> {
    let mut sites: Vec<KiCadViaInPadSite> = Vec::new();
    for via in vias {
        let first = sites.len();
        for part in parts {
            for pad in part.pads.iter().filter(|pad| {
                pad.smd
                    && pad.copper
                    && via.reaches(pad)
                    && copper_distance(pad, via.at) < via.size / 2.0 - RING_OVERLAP_MM
            }) {
                let name = pad.name.trim_matches('"');
                if sites[first..]
                    .iter()
                    .any(|site| site.part == part.reference && site.pad == name)
                {
                    continue;
                }
                sites.push(KiCadViaInPadSite {
                    part: part.reference.clone(),
                    footprint: part.footprint.clone(),
                    pad: name.to_string(),
                    net: pad.net.clone(),
                    at: via.at,
                    diameter_mm: via.size,
                    drill_mm: via.drill,
                    offset_mm: (distance(via.at, pad.center) * 1.0e4).round() / 1.0e4,
                    filled: via.filled,
                });
            }
        }
    }
    sites
}

/// The vias in small SMD pads, or with `large` in large ones (the pads
/// `vias_in_small_smd_pads` leaves out but exposed pads).
fn sites_of(parts: &[Part], vias: &[BoardVia], large: bool) -> Vec<KiCadViaInPadSite> {
    let exposed: Vec<Vec<usize>> = parts.iter().map(exposed_pad).collect();
    let mut sites = Vec::new();
    for via in vias {
        let at = via.at;
        let inside = parts
            .iter()
            .zip(&exposed)
            .flat_map(|(part, exposed)| {
                part.pads
                    .iter()
                    .enumerate()
                    .filter(move |(index, _)| !exposed.contains(index))
                    .map(move |(_, pad)| (part, pad))
            })
            .find(|(_, pad)| {
                let distance = copper_distance(pad, at);
                // Small by the nominal size; a custom pad by its copper's
                // extent, its anchor not being its copper (d20_pcb's touch
                // electrode, a die's face on a 1.5 mm anchor, holds its
                // net's via by design).
                let small = match (&pad.copper_shape, pad.custom) {
                    (Some(shape), true) => {
                        let bounds = shape.aabb();
                        (bounds.maximum[0] - bounds.minimum[0])
                            .max(bounds.maximum[1] - bounds.minimum[1])
                            < 2.0
                    }
                    _ => pad.half[0].max(pad.half[1]) < 1.0,
                };
                pad.smd && pad.copper && small != large && distance < via.drill / 2.0
            });
        if let Some((part, pad)) = inside {
            sites.push(KiCadViaInPadSite {
                part: part.reference.clone(),
                footprint: part.footprint.clone(),
                pad: pad.name.trim_matches('"').to_string(),
                net: pad.net.clone(),
                at,
                diameter_mm: via.size,
                drill_mm: via.drill,
                offset_mm: (distance(at, pad.center) * 1.0e4).round() / 1.0e4,
                filled: via.filled,
            });
        }
    }
    sites
}

struct Pad {
    name: String,
    net: Option<String>,
    center: [f64; 2],
    half: [f64; 2],
    smd: bool,
    /// Whether the pad has copper (a paste-only aperture has none).
    copper: bool,
    /// The one outer copper layer an SMD pad lists, if it lists one
    /// (a reversible footprint's pads lie on the side its part is not).
    outer: Option<&'static str>,
    /// The copper in the pad's own frame: its size, the radius of its
    /// corners (a circle's half its size), and its absolute angle.
    size: [f64; 2],
    corner: f64,
    angle: f64,
    /// An SMD pad's copper as the router lowers it (chamfered corners, a
    /// trapezoid's slanted sides, a custom shape's primitives), for the
    /// vias in pads; `None` for other pads and where the lowering fails
    /// (the rounded box above stands in).
    copper_shape: Option<pcb_router::geometry::Shape>,
    /// A custom pad (its size is its anchor's, not its copper's).
    custom: bool,
    power_pin: bool,
    /// Pin function without KiCad's appended pin number (`AIN0`, `SW`).
    function: String,
}

/// A part's exposed pad (a QFN's thermal pad), as the router's lowering
/// finds it (`board_router::exposed_pad`: same-number copies and pieces
/// one pad), by the indices of its pads: the largest SMD pad with copper,
/// at least twice any other's area, its centre strictly inside the box of
/// the centres of at least three other pads with copper.
fn exposed_pad(part: &Part) -> Vec<usize> {
    let with_copper: Vec<usize> = (0..part.pads.len())
        .filter(|index| part.pads[*index].copper)
        .collect();
    let boxes: Vec<board_router::PadBox> = with_copper
        .iter()
        .map(|index| {
            let pad = &part.pads[*index];
            board_router::PadBox {
                number: pad.name.trim_matches('"').to_string(),
                center: pad.center,
                smd: pad.smd,
                bounds: [
                    [pad.center[0] - pad.half[0], pad.center[1] - pad.half[1]],
                    [pad.center[0] + pad.half[0], pad.center[1] + pad.half[1]],
                ],
            }
        })
        .collect();
    board_router::exposed_pad(&boxes)
        .into_iter()
        .map(|index| with_copper[index])
        .collect()
}

struct Part {
    reference: String,
    value: String,
    footprint: String,
    angle: f64,
    back: bool,
    through_hole: bool,
    body: [f64; 4],
    pads: Vec<Pad>,
    mouth: Option<[f64; 2]>,
    /// Not fitted (`unfitted`).
    unfitted: bool,
}

/// Whether the board marks `footprint` as not fitted: KiCad's "do not
/// populate" (`dnp` in its `attr`). The footprint is placed and routed
/// like any other, so that it can be fitted later, but no part is soldered
/// there: its supply pins need no decoupling and a capacitor there
/// decouples nothing. `exclude_from_bom` and `exclude_from_pos_files` alone
/// say who buys or places a part, not that it is absent.
pub fn unfitted(footprint: &Expr) -> bool {
    footprint.child("attr").is_some_and(|attr| {
        attr.children()
            .iter()
            .skip(1)
            .any(|flag| flag.atom() == Some("dnp"))
    })
}

impl Part {
    fn prefix(&self) -> &str {
        self.reference
            .trim_end_matches(|c: char| c.is_ascii_digit() || c == '_')
    }
}

/// Whether a part is an ESD or surge protector (TVS diodes, USBLC6,
/// TPD4E001, ...): a word of its value starts with a known name and it is
/// no capacitor, resistor, inductor or ferrite bead, whose value may name
/// the protector it serves ("1u TPD1S514 VBUS_POWER stability": ducktop2
/// right_io's C1771, fresh-agent trial 5). The score's `esd` list and the
/// placer's pull to a connector both ask this.
pub fn esd_protector(reference: &str, value: &str) -> bool {
    let letters = reference.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_');
    !matches!(
        letters.to_ascii_uppercase().as_str(),
        "C" | "R" | "L" | "FB"
    ) && esd_value(value)
}

/// Whether a value names an ESD or surge protector: a word of it starts
/// with a known name.
fn esd_value(value: &str) -> bool {
    const NAMES: [&str; 12] = [
        "TVS", "ESD", "USBLC", "PESD", "SMAJ", "SMBJ", "PRTR", "TPD", "SP05", "IP4", "RCLAMP",
        "SRV05",
    ];
    value
        .to_ascii_uppercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| NAMES.iter().any(|name| word.starts_with(name)))
}

/// A net's own name, without its sheet path (`/power/3V3` is `3V3`).
fn own_name(net: &str) -> String {
    net.rsplit('/').next().unwrap_or(net).to_ascii_uppercase()
}

pub fn ground(net: &str) -> bool {
    let name = own_name(net);
    name.contains("GND") || name == "VSS" || name == "0V" || name.starts_with("VSS")
}

pub fn rail_name(net: &str) -> bool {
    let name = own_name(net);
    // A voltage first: 3V3, 5V, 3.3V, 12V_IN, 3V3_DUT.
    let rest = name.trim_start_matches('+');
    let number = rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let voltage = number.len() < rest.len() && number.starts_with('V');
    name.starts_with('+')
        || voltage
        || [
            "VCC", "VDD", "VBUS", "VIN", "VBAT", "VSYS", "VIO", "VREF", "VDDA", "AVCC", "AVDD",
            "DVDD", "V+",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// A capacitor's value in farads ("100n", "0.1uF", "4u7", "10 µF"), also
/// as one word of a compound field ("C_10u_0603", "CAP 100n X7R": the
/// first word that reads as a value).
pub fn capacitance(value: &str) -> Option<f64> {
    plain_capacitance(value).or_else(|| {
        value
            .split(['_', ' ', '/', ',', ';', '(', ')'])
            .filter(|word| word.starts_with(|c: char| c.is_ascii_digit()))
            .find_map(plain_capacitance)
    })
}

/// A capacitor's value in farads where the whole field is the value. The
/// placer's and the import's bulk test read this one: reading compound
/// fields there moves capacitors between the bulk and the small limit,
/// which is a placement change that has not been judged.
pub fn plain_capacitance(value: &str) -> Option<f64> {
    let value = value.trim().replace('µ', "u").replace("μ", "u");
    let value = value.trim_end_matches(['F', 'f']).trim();
    let unit = value.find(|c: char| c.is_ascii_alphabetic())?;
    let scale = match value[unit..].chars().next()? {
        'p' => 1e-12,
        'n' => 1e-9,
        'u' => 1e-6,
        'm' => 1e-3,
        _ => return None,
    };
    let (whole, fraction) = (&value[..unit], &value[unit + 1..]);
    let fraction: String = fraction
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let number: f64 = if fraction.is_empty() {
        whole.trim().parse().ok()?
    } else {
        format!("{whole}.{fraction}").parse().ok()?
    };
    Some(number * scale)
}

fn box_gap(a: [f64; 4], b: [f64; 4]) -> f64 {
    let dx = (a[0] - b[2]).max(b[0] - a[2]).max(0.0);
    let dy = (a[1] - b[3]).max(b[1] - a[3]).max(0.0);
    dx.hypot(dy)
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    Some(values[values.len() / 2])
}

fn share(count: usize, total: usize) -> Option<f64> {
    (total > 0).then(|| (count as f64 / total as f64 * 1000.0).round() / 1000.0)
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn parts_of(pcb: &Expr, names: &NetNames) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    for footprint in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let at = form_at(footprint)?;
        let (center, size, _) = local_body(footprint)?;
        let (sin, cos) = (-at[2]).to_radians().sin_cos();
        let middle = [
            at[0] + center[0] * cos - center[1] * sin,
            at[1] + center[0] * sin + center[1] * cos,
        ];
        let half = [
            (cos.abs() * size[0] + sin.abs() * size[1]) / 2.0,
            (sin.abs() * size[0] + cos.abs() * size[1]) / 2.0,
        ];
        let mut pads = Vec::new();
        let mut through_hole = false;
        for pad in footprint
            .children()
            .iter()
            .filter(|child| child.head() == Some("pad"))
        {
            let kind = pad.children().get(2).and_then(Expr::atom).unwrap_or("");
            through_hole |= matches!(kind, "thru_hole" | "np_thru_hole");
            let pad_at = form_at(pad)?;
            let offset = rotate_vector([pad_at[0], pad_at[1]], -at[2]);
            let size = form_xy(pad, "size").unwrap_or([0.0, 0.0]);
            let (sin, cos) = (-pad_at[2]).to_radians().sin_cos();
            pads.push(Pad {
                name: pad
                    .children()
                    .get(1)
                    .and_then(Expr::atom)
                    .unwrap_or("")
                    .to_string(),
                net: node_net(pad)
                    .filter(|raw| names.routable(raw))
                    .map(|raw| names.normalize(raw).to_string()),
                center: [at[0] + offset[0], at[1] + offset[1]],
                half: [
                    (cos.abs() * size[0] + sin.abs() * size[1]) / 2.0,
                    (sin.abs() * size[0] + cos.abs() * size[1]) / 2.0,
                ],
                smd: kind == "smd",
                size,
                corner: {
                    let shape = pad.children().get(3).and_then(Expr::atom).unwrap_or("");
                    let short = size[0].min(size[1]);
                    match shape {
                        "circle" | "oval" => short / 2.0,
                        "roundrect" => {
                            form_f64(pad, "roundrect_rratio", 1)
                                .unwrap_or(0.25)
                                .clamp(0.0, 0.5)
                                * short
                        }
                        _ => 0.0,
                    }
                },
                angle: pad_at[2],
                custom: pad.children().get(3).and_then(Expr::atom) == Some("custom"),
                copper_shape: (kind == "smd")
                    .then(|| lower_pad(pad, at).ok())
                    .flatten()
                    .map(|lowered| lowered.geometry.router_shape()),
                copper: pad
                    .child("layers")
                    .map(Expr::children)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(Expr::atom)
                    .any(|layer| layer.trim_matches('"').ends_with(".Cu")),
                outer: {
                    let layers: Vec<&str> = pad
                        .child("layers")
                        .map(Expr::children)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(Expr::atom)
                        .map(|layer| layer.trim_matches('"'))
                        .collect();
                    match (layers.contains(&"F.Cu"), layers.contains(&"B.Cu")) {
                        (true, false) => Some("F.Cu"),
                        (false, true) => Some("B.Cu"),
                        _ => None,
                    }
                },
                power_pin: matches!(form_atom(pad, "pintype", 1), Some("power_in")),
                function: {
                    let function = form_atom(pad, "pinfunction", 1).unwrap_or("");
                    function
                        .rsplit_once('_')
                        .filter(|(_, number)| {
                            !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
                        })
                        .map_or(function, |(name, _)| name)
                        .to_ascii_uppercase()
                },
            });
        }
        parts.push(Part {
            reference: footprint_reference(footprint).unwrap_or_default(),
            // A board of KiCad 6 or 7 spells the value as `fp_text`: read
            // as a property alone, every part of a designer's older board
            // had the empty value and `unique_parts` counted footprints.
            value: footprint_value(footprint).unwrap_or_default(),
            footprint: footprint
                .children()
                .get(1)
                .and_then(Expr::atom)
                .unwrap_or("")
                .to_string(),
            angle: at[2],
            back: crate::footprint_bodies::on_back(footprint),
            through_hole,
            body: [
                middle[0] - half[0],
                middle[1] - half[1],
                middle[0] + half[0],
                middle[1] + half[1],
            ],
            pads,
            mouth: connector_mouth(footprint)?.map(|local| rotate_vector(local, -at[2])),
            unfitted: unfitted(footprint),
        });
    }
    Ok(parts)
}

struct Track {
    start: [f64; 2],
    end: [f64; 2],
    /// An arc's middle point.
    mid: Option<[f64; 2]>,
    width: f64,
    layer: String,
    net: Option<String>,
}

/// Scores the routed board `<directory>/<board_id>.kicad_pcb`: one stage per
/// family of metrics, assembled into the report.
pub fn score_kicad_board(directory: &Path, board_id: &str) -> Result<KiCadQualityReport, String> {
    let board_path = directory.join(format!("{board_id}.kicad_pcb"));
    let text = fs::read_to_string(&board_path)
        .map_err(|error| format!("failed to read {}: {error}", board_path.display()))?;
    let pcb = parse(&text)?;
    // The board's own net facts, whatever this thread lowered before.
    let names = NetNames::of(&pcb);
    let parts = parts_of(&pcb, &names)?;
    let layers = board_router::LayerTable::from_pcb(&pcb)?;
    let outline = outline_box(&pcb);
    let (tracks, board_vias) = tracks_and_vias_of(&pcb, &names)?;
    let vias: Vec<([f64; 2], f64)> = board_vias.iter().map(|via| (via.at, via.drill)).collect();

    let economy = economy_of(
        &parts,
        &tracks,
        &vias,
        outline,
        layers.len(),
        pcb_kicad_file::board_stats::saved_copper(&pcb)?.track_length_mm,
    );
    let rails = supply_rails(&parts);
    let mut decoupling = decoupling_of(&parts, &rails);
    decoupling.rail_names_only = !has_pin_types(&pcb);
    let crystals = crystals_of(&parts, &rails);
    let separation = separation_of(&parts, &rails);
    let assembly = assembly_of(&parts, outline);
    let connectors = connectors_of(&parts, outline);
    let manufacturing = manufacturing_of(directory, board_id, &parts, &tracks, &board_vias);
    let switch_inductors = switch_inductors_of(&parts);
    let hot_parts = hot_parts_of(&pcb, &names, &parts, &tracks, &vias);
    let esd = esd_of(&parts);
    let planes = ground_planes_of(&pcb, &names, &tracks);
    let cost = cost_of(&parts, &economy, &manufacturing);
    let aesthetics = aesthetics_of(&parts, &tracks, &vias);

    Ok(KiCadQualityReport {
        board_id: board_id.into(),
        economy,
        aesthetics,
        decoupling,
        crystals,
        separation,
        assembly,
        connectors,
        manufacturing,
        planes,
        esd,
        switch_inductors,
        hot_parts,
        cost,
    })
}

/// Whether any pad of the board carries a pin type (KiCad writes them
/// when the board is updated from its schematic).
fn has_pin_types(pcb: &Expr) -> bool {
    pcb.children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
        .flat_map(Expr::children)
        .any(|child| child.head() == Some("pad") && child.child("pintype").is_some())
}

/// The bounding box `[min x, min y, max x, max y]` of the board outline,
/// if it has one.
fn outline_box(pcb: &Expr) -> Option<[f64; 4]> {
    outline::board_loops(pcb).ok().map(|loops| {
        loops.outline.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            },
        )
    })
}

/// The board's tracks (segments and arcs) and vias, in file order.
fn tracks_and_vias_of(pcb: &Expr, names: &NetNames) -> Result<(Vec<Track>, Vec<BoardVia>), String> {
    let codes = net_codes(pcb);
    let mut tracks = Vec::new();
    let mut board_vias = Vec::new();
    for item in pcb.children() {
        match item.head() {
            Some("segment" | "arc") => {
                tracks.push(Track {
                    start: form_xy(item, "start")?,
                    end: form_xy(item, "end")?,
                    mid: if item.head() == Some("arc") {
                        form_xy(item, "mid").ok()
                    } else {
                        None
                    },
                    width: form_f64(item, "width", 1).unwrap_or(0.0),
                    layer: form_atom(item, "layer", 1).unwrap_or("").to_string(),
                    // By name, or by code on a board of KiCad 9 and before
                    // (`(net 5)`: without the table every such track had
                    // no net, so a designer's board had no cut pour).
                    net: item_net(item, &codes).map(|raw| names.normalize(raw).to_string()),
                });
            }
            Some("via") => board_vias.push(board_via(item)?),
            _ => {}
        }
    }
    Ok((tracks, board_vias))
}

/// Board size, layer count, part counts and the track and via extremes.
fn economy_of(
    parts: &[Part],
    tracks: &[Track],
    vias: &[([f64; 2], f64)],
    outline: Option<[f64; 4]>,
    copper_layers: usize,
    track_length_mm: f64,
) -> KiCadEconomy {
    let mut unique = BTreeSet::new();
    let mut smd_sides = BTreeSet::new();
    for part in parts {
        if part.pads.is_empty() {
            continue;
        }
        unique.insert((part.value.clone(), part.footprint.clone()));
        if part.pads.iter().any(|pad| pad.smd) {
            smd_sides.insert(part.back);
        }
    }
    KiCadEconomy {
        width_mm: outline.map_or(0.0, |b| round(b[2] - b[0])),
        height_mm: outline.map_or(0.0, |b| round(b[3] - b[1])),
        copper_layers,
        parts: parts.iter().filter(|part| !part.pads.is_empty()).count(),
        unique_parts: unique.len(),
        through_hole_parts: parts
            .iter()
            .filter(|part| part.through_hole && part.pads.iter().any(|pad| pad.net.is_some()))
            .count(),
        smd_sides: smd_sides.len(),
        vias: vias.len(),
        smallest_via_drill_mm: vias
            .iter()
            .map(|(_, drill)| *drill)
            .filter(|drill| *drill > 0.0)
            .reduce(f64::min),
        narrowest_track_mm: tracks
            .iter()
            .map(|track| track.width)
            .filter(|width| *width > 0.0)
            .reduce(f64::min),
        track_length_mm: round(track_length_mm),
    }
}

/// An IC: a U or IC part of three pads or more.
fn is_ic(part: &Part) -> bool {
    matches!(part.prefix(), "U" | "IC") && part.pads.len() >= 3
}

/// A crystal, oscillator or resonator, by reference or footprint.
fn is_crystal(part: &Part) -> bool {
    let name = part.footprint.to_ascii_lowercase();
    part.prefix() == "Y"
        || name.contains("crystal")
        || name.contains("oscillator")
        || name.contains("resonator")
}

/// A connector, by reference or because its footprint has a mouth.
fn is_connector(part: &Part) -> bool {
    matches!(part.prefix(), "J" | "P" | "CN" | "CON" | "USB" | "X") || part.mouth.is_some()
}

/// The rails: the supply nets that are no ground, by the recognition the
/// supply widths share (`supply_widths::supply`): a net named like a rail
/// or with a power-input pin on any part.
fn supply_rails(parts: &[Part]) -> BTreeSet<String> {
    let mut power_pins: BTreeMap<&str, usize> = BTreeMap::new();
    for pad in parts.iter().flat_map(|part| &part.pads) {
        if let Some(net) = &pad.net {
            *power_pins.entry(net).or_default() += usize::from(pad.power_pin);
        }
    }
    power_pins
        .into_iter()
        .filter(|(net, power_pins)| {
            let facts = crate::supply_widths::NetFacts {
                power_pins: *power_pins,
                ..Default::default()
            };
            !ground(net) && crate::supply_widths::supply(net, &facts).is_some()
        })
        .map(|(net, _)| net.to_string())
        .collect()
}

/// A regulator: an IC of at most eight pads with supply pins on two
/// rails or more (an LDO's input and output). Its input and output
/// capacitors are bulk ones (1 to 22 uF), and they decouple it: they
/// count for its pins whatever their value (the fence's U2, an
/// XC6206: VOUT on +3V3 with only C4, 10 uF, 3.1 mm away, was null).
fn is_regulator(part: &Part, rails: &BTreeSet<String>) -> bool {
    is_ic(part)
        && part.pads.len() <= 8
        && part
            .pads
            .iter()
            .filter_map(|pad| pad.net.as_ref())
            .filter(|net| rails.contains(*net))
            .collect::<BTreeSet<_>>()
            .len()
            >= 2
}

/// Decoupling: supply pins of ICs (on a rail its name shows, every pad of
/// an IC, so a board whose pads carry no pin types counts the same pins
/// there as the same design updated from its schematic; on a rail only a
/// power-input pin shows, the power-input pins, which such a board does
/// not have: `rail_names_only`) against small capacitors between a
/// rail and ground. Parts that are not fitted (`unfitted`) stay out on
/// both sides: an absent IC's pins need no capacitor and an absent
/// capacitor serves no pin.
fn decoupling_of(parts: &[Part], rails: &BTreeSet<String>) -> KiCadDecoupling {
    let fitted: Vec<&Part> = parts.iter().filter(|part| !part.unfitted).collect();
    let parts = fitted.as_slice();
    // Per rail, its regulators' pins on it.
    let mut regulator_pads: BTreeMap<String, Vec<[f64; 2]>> = BTreeMap::new();
    for part in parts
        .iter()
        .copied()
        .filter(|part| is_regulator(part, rails))
    {
        for pad in &part.pads {
            if let Some(net) = &pad.net
                && rails.contains(net)
            {
                regulator_pads
                    .entry(net.clone())
                    .or_default()
                    .push(pad.center);
            }
        }
    }
    let mut bulk_pads: BTreeMap<String, Vec<[f64; 2]>> = BTreeMap::new();
    let mut capacitor_pads: BTreeMap<String, Vec<[f64; 2]>> = BTreeMap::new();
    // The same capacitors by reference, per rail.
    let mut bulk_parts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut capacitor_parts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut supply_pads: BTreeMap<String, Vec<[f64; 2]>> = BTreeMap::new();
    for part in parts.iter().copied().filter(|part| is_ic(part)) {
        for pad in &part.pads {
            if let Some(net) = &pad.net
                && rails.contains(net)
                && (pad.power_pin || rail_name(net))
            {
                supply_pads.entry(net.clone()).or_default().push(pad.center);
            }
        }
    }
    let mut capacitors = 0;
    for part in parts
        .iter()
        .copied()
        .filter(|part| part.prefix() == "C" && part.pads.len() == 2)
    {
        let nets: Vec<Option<&String>> = part.pads.iter().map(|pad| pad.net.as_ref()).collect();
        let small = capacitance(&part.value).is_none_or(|farads| farads <= 1.0e-6 + 1e-12);
        let (Some(a), Some(b)) = (nets[0], nets[1]) else {
            continue;
        };
        let supply = match (
            rails.contains(a) && ground(b),
            rails.contains(b) && ground(a),
        ) {
            (true, _) => 0,
            (_, true) => 1,
            _ => continue,
        };
        let net = part.pads[supply].net.clone().unwrap();
        if small {
            capacitors += 1;
            capacitor_parts
                .entry(net.clone())
                .or_default()
                .push(part.reference.clone());
            capacitor_pads
                .entry(net)
                .or_default()
                .push(part.pads[supply].center);
        } else if regulator_pads.contains_key(&net) {
            capacitors += 1;
            bulk_parts
                .entry(net.clone())
                .or_default()
                .push(part.reference.clone());
            bulk_pads
                .entry(net)
                .or_default()
                .push(part.pads[supply].center);
        }
    }
    let mut pin_distances = Vec::new();
    for part in parts.iter().copied().filter(|part| is_ic(part)) {
        let regulator = is_regulator(part, rails);
        for pad in &part.pads {
            let Some(net) = &pad.net else {
                continue;
            };
            if !rails.contains(net) || !(pad.power_pin || rail_name(net)) {
                continue;
            }
            let bulk = regulator.then(|| bulk_pads.get(net)).flatten();
            let nearest = capacitor_pads
                .get(net)
                .into_iter()
                .chain(bulk)
                .flatten()
                .map(|center| distance(*center, pad.center))
                .reduce(f64::min);
            let serving: Vec<String> = capacitor_parts
                .get(net)
                .into_iter()
                .chain(regulator.then(|| bulk_parts.get(net)).flatten())
                .flatten()
                .cloned()
                .collect();
            pin_distances.push((format!("{}:{}", part.reference, pad.name), nearest, serving));
        }
    }
    // A bulk capacitor against its rail's regulator pins.
    let mut capacitor_distances: Vec<f64> = capacitor_pads
        .iter()
        .map(|(net, pads)| (pads, supply_pads.get(net)))
        .chain(
            bulk_pads
                .iter()
                .map(|(net, pads)| (pads, regulator_pads.get(net))),
        )
        .flat_map(|(pads, pins)| {
            pads.iter().filter_map(move |pad| {
                pins?
                    .iter()
                    .map(|pin| distance(*pin, *pad))
                    .reduce(f64::min)
            })
        })
        .collect();
    let capacitors_within_3mm = share(
        capacitor_distances.iter().filter(|d| **d <= 3.0).count(),
        capacitor_distances.len(),
    );
    let capacitor_median_mm = median(&mut capacitor_distances).map(round);
    let mut found: Vec<f64> = pin_distances.iter().filter_map(|(_, d, _)| *d).collect();
    let supply_pins = pin_distances.len();
    let within = |limit: f64| {
        share(
            pin_distances
                .iter()
                .filter(|(_, d, _)| d.is_some_and(|d| d <= limit))
                .count(),
            supply_pins,
        )
    };
    let (within_3mm, within_5mm) = (within(3.0), within(5.0));
    pin_distances.sort_by(|a, b| {
        b.1.unwrap_or(f64::INFINITY)
            .total_cmp(&a.1.unwrap_or(f64::INFINITY))
    });
    KiCadDecoupling {
        supply_pins,
        capacitors,
        median_mm: median(&mut found).map(round),
        within_3mm,
        within_5mm,
        worst: pin_distances
            .iter()
            .take(5)
            .map(|(pin, d, _)| (pin.clone(), d.map(round)))
            .collect(),
        capacitor_median_mm,
        capacitors_within_3mm,
        worst_capacitors: pin_distances
            .iter()
            .take(5)
            .map(|(_, _, serving)| serving.clone())
            .collect(),
        rail_names_only: false,
    }
}

/// Crystals: pads to the IC pins on the same nets.
fn crystals_of(parts: &[Part], rails: &BTreeSet<String>) -> Vec<KiCadCrystal> {
    let mut crystals = Vec::new();
    for part in parts.iter().filter(|part| is_crystal(part)) {
        let mut longest: Option<f64> = None;
        for pad in &part.pads {
            let Some(net) = pad
                .net
                .as_ref()
                .filter(|net| !ground(net) && !rails.contains(*net))
            else {
                continue;
            };
            for other in parts.iter().filter(|other| is_ic(other)) {
                for target in other
                    .pads
                    .iter()
                    .filter(|target| target.net.as_ref() == Some(net))
                {
                    let d = distance(pad.center, target.center);
                    longest = Some(longest.map_or(d, |l| l.max(d)));
                }
            }
        }
        crystals.push(KiCadCrystal {
            reference: part.reference.clone(),
            longest_mm: longest.map(round),
        });
    }
    crystals
}

/// An antenna or RF module, by footprint name.
fn is_antenna(part: &Part) -> bool {
    let name = part.footprint.to_ascii_lowercase();
    name.contains("esp32")
        || name.contains("esp8266")
        || name.contains("wroom")
        || name.contains("antenna")
        || name.contains("rf_module")
        || name.contains("nrf24")
        || name.contains("rfm")
}

/// An analog IC, by its value or by analog-looking pin functions.
fn is_analog(part: &Part) -> bool {
    if !is_ic(part) {
        return false;
    }
    let value = part.value.to_ascii_uppercase();
    let named = [
        "OPA", "LM358", "LM324", "TL07", "TL08", "NE5532", "MCP60", "AD8", "INA", "ADS1", "ADC",
        "PCM", "WM8", "CS42", "CODEC", "REF", "LM4040", "TL431",
    ]
    .iter()
    .any(|key| value.starts_with(key) || value.contains(&format!(" {key}")));
    let pins = part.pads.iter().any(|pad| {
        let function = pad.function.as_str();
        function.starts_with("AIN")
            || function.starts_with("VREF")
            || function.starts_with("MIC")
            || matches!(
                function,
                "IN+" | "IN-" | "+IN" | "-IN" | "INP" | "INN" | "V+IN" | "V-IN"
            )
    });
    named || pins
}

/// Separation: switching inductors against crystals, antenna modules and
/// analog parts.
fn separation_of(parts: &[Part], rails: &BTreeSet<String>) -> KiCadSeparation {
    // An inductor switches when one side is a node (neither ground nor a
    // rail) it shares with an IC pin: a regulator's switch node.
    let ic_nets: BTreeSet<&String> = parts
        .iter()
        .filter(|part| is_ic(part))
        .flat_map(|part| part.pads.iter().filter_map(|pad| pad.net.as_ref()))
        .collect();
    let inductors: Vec<&Part> = parts
        .iter()
        .filter(|part| part.prefix() == "L" && part.pads.len() == 2)
        .filter(|part| {
            part.pads.iter().any(|pad| {
                pad.net.as_ref().is_some_and(|net| {
                    !ground(net) && !rails.contains(net) && ic_nets.contains(net)
                })
            })
        })
        .collect();
    let sensitive: Vec<&Part> = parts
        .iter()
        .filter(|part| is_crystal(part) || is_antenna(part) || is_analog(part))
        .collect();
    let mut too_close = Vec::new();
    let mut closest: Option<f64> = None;
    for inductor in &inductors {
        for victim in &sensitive {
            let gap = box_gap(inductor.body, victim.body);
            closest = Some(closest.map_or(gap, |c| c.min(gap)));
            if gap < 15.0 {
                too_close.push((
                    inductor.reference.clone(),
                    victim.reference.clone(),
                    round(gap),
                ));
            }
        }
    }
    KiCadSeparation {
        inductors: inductors.len(),
        sensitive: sensitive.len(),
        closest_mm: closest.map(round),
        too_close,
    }
}

/// A mounting hole, by reference or footprint.
fn is_mounting(part: &Part) -> bool {
    part.prefix() == "H" || part.footprint.to_ascii_lowercase().contains("mountinghole")
}

/// Assembly: how consistently polarised parts are oriented, and the parts
/// close to the board edge.
fn assembly_of(parts: &[Part], outline: Option<[f64; 4]>) -> KiCadAssembly {
    let polarised = |part: &Part| {
        matches!(part.prefix(), "D" | "LED" | "U" | "IC" | "Q")
            || (part.prefix() == "C" && part.footprint.to_ascii_lowercase().contains("cp_"))
    };
    let mut by_kind: BTreeMap<(String, bool), BTreeMap<i64, usize>> = BTreeMap::new();
    for part in parts.iter().filter(|part| polarised(part)) {
        let angle = (part.angle.rem_euclid(360.0)).round() as i64 % 360;
        *by_kind
            .entry((part.prefix().to_string(), part.back))
            .or_default()
            .entry(angle)
            .or_default() += 1;
    }
    let polarised_count: usize = by_kind.values().flat_map(|angles| angles.values()).sum();
    let modal: usize = by_kind
        .values()
        .map(|angles| angles.values().copied().max().unwrap_or(0))
        .sum();
    let near_edge = match outline {
        Some(board) => parts
            .iter()
            .filter(|part| !part.pads.is_empty() && !is_connector(part) && !is_mounting(part))
            .filter(|part| {
                let b = part.body;
                (b[0] - board[0])
                    .min(b[1] - board[1])
                    .min(board[2] - b[2])
                    .min(board[3] - b[3])
                    < 2.5
            })
            .map(|part| part.reference.clone())
            .collect(),
        None => Vec::new(),
    };
    KiCadAssembly {
        polarised: polarised_count,
        orientation_consistency: share(modal, polarised_count),
        near_edge,
    }
}

/// Connectors: mouth at the nearest edge, pointing out.
fn connectors_of(parts: &[Part], outline: Option<[f64; 4]>) -> KiCadConnectors {
    let mut with_mouth = 0;
    let mut facing_out = 0;
    let mut not_facing_out = Vec::new();
    if let Some(board) = outline {
        for part in parts
            .iter()
            .filter(|part| part.mouth.is_some() && is_connector(part))
        {
            with_mouth += 1;
            let b = part.body;
            let edges = [
                (b[0] - board[0], [-1.0, 0.0]),
                (b[1] - board[1], [0.0, -1.0]),
                (board[2] - b[2], [1.0, 0.0]),
                (board[3] - b[3], [0.0, 1.0]),
            ];
            let (gap, normal) = edges
                .into_iter()
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap();
            let mouth = part.mouth.unwrap();
            if gap <= 2.0 && mouth[0] * normal[0] + mouth[1] * normal[1] > 0.7 {
                facing_out += 1;
            } else {
                not_facing_out.push(part.reference.clone());
            }
        }
    }
    KiCadConnectors {
        with_mouth,
        facing_out,
        not_facing_out,
    }
}

/// Small two-pad SMD parts whose pads get very unequal track widths: a
/// tombstoning risk. A track counts for a pad where it ends in the pad's
/// box on the pad's layer (the one it lists, else the side its part is
/// on) and on the pad's net: a wide track of another net or on an inner
/// layer that ends under the pad is no copper of it.
fn tombstone_risks(parts: &[Part], tracks: &[Track]) -> Vec<String> {
    let ends = TrackEnds::of(tracks);
    let mut tombstone_risk = Vec::new();
    for part in parts
        .iter()
        .filter(|part| part.pads.len() == 2 && part.pads.iter().all(|pad| pad.smd))
    {
        let small = ["0201", "0402", "0603", "1005", "1608"]
            .iter()
            .any(|size| part.footprint.contains(size));
        if !small {
            continue;
        }
        let width_into = |pad: &Pad| -> f64 {
            let layer = pad.outer.unwrap_or(if part.back { "B.Cu" } else { "F.Cu" });
            ends.near(pad.center, pad.half)
                .into_iter()
                .map(|index| &tracks[index])
                .filter(|track| track.layer == layer && track.net.is_some() && track.net == pad.net)
                .filter(|track| {
                    [track.start, track.end].iter().any(|end| {
                        (end[0] - pad.center[0]).abs() <= pad.half[0]
                            && (end[1] - pad.center[1]).abs() <= pad.half[1]
                    })
                })
                .map(|track| track.width)
                .sum()
        };
        let (a, b) = (width_into(&part.pads[0]), width_into(&part.pads[1]));
        if a > 0.0 && b > 0.0 && a.max(b) > 2.0 * a.min(b) {
            tombstone_risk.push(part.reference.clone());
        }
    }
    tombstone_risk
}

/// The tracks by the squares their ends lie in, for the tracks that end in
/// a pad (the tombstone risks asked every track of every small part: a
/// board of 940 parts and 20,000 tracks took a second).
struct TrackEnds {
    buckets: HashMap<(i64, i64), Vec<usize>>,
    tracks: usize,
}

impl TrackEnds {
    /// The squares' side, in mm.
    const SIDE: f64 = 1.0;

    fn of(tracks: &[Track]) -> Self {
        let mut buckets: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (index, track) in tracks.iter().enumerate() {
            for end in [track.start, track.end] {
                let bucket = Self::bucket(end);
                let list = buckets.entry(bucket).or_default();
                if list.last() != Some(&index) {
                    list.push(index);
                }
            }
        }
        Self {
            buckets,
            tracks: tracks.len(),
        }
    }

    fn bucket(point: [f64; 2]) -> (i64, i64) {
        (
            (point[0] / Self::SIDE).floor() as i64,
            (point[1] / Self::SIDE).floor() as i64,
        )
    }

    /// The tracks, in their order, that may end within `half` of
    /// `center` (a square around the box more, for the rounding): a
    /// superset of those that do.
    fn near(&self, center: [f64; 2], half: [f64; 2]) -> Vec<usize> {
        let low = Self::bucket([center[0] - half[0], center[1] - half[1]]);
        let high = Self::bucket([center[0] + half[0], center[1] + half[1]]);
        let (x0, y0) = (low.0.saturating_sub(1), low.1.saturating_sub(1));
        let (x1, y1) = (high.0.saturating_add(1), high.1.saturating_add(1));
        let squares = (x1.saturating_sub(x0) as u128 + 1) * (y1.saturating_sub(y0) as u128 + 1);
        if !(center[0].is_finite()
            && center[1].is_finite()
            && half[0].is_finite()
            && half[1].is_finite())
            || squares > self.buckets.len() as u128
        {
            return (0..self.tracks).collect();
        }
        let mut found = Vec::new();
        for x in x0..=x1 {
            for y in y0..=y1 {
                if let Some(list) = self.buckets.get(&(x, y)) {
                    found.extend_from_slice(list);
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// The DRC violation counts of `<directory>/drc.json`, if the file is there
/// and parses.
fn drc_counts(directory: &Path) -> Option<BTreeMap<String, usize>> {
    let mut drc = None;
    if let Ok(text) = fs::read_to_string(directory.join("drc.json"))
        && let Ok(report) = serde_json::from_str::<serde_json::Value>(&text)
    {
        let drc = drc.insert(BTreeMap::new());
        for violation in report["violations"].as_array().into_iter().flatten() {
            if let Some(kind) = violation["type"].as_str() {
                *drc.entry(kind.to_string()).or_default() += 1;
            }
        }
        let unconnected = report["unconnected_items"].as_array().map_or(0, Vec::len);
        if unconnected > 0 {
            drc.insert("unconnected_items".into(), unconnected);
        }
    }
    drc
}

/// Manufacturing: vias in small SMD pads (`vias_in_small_smd_pads`),
/// filled and capped ones apart, tombstone risks and the DRC counts.
fn manufacturing_of(
    directory: &Path,
    board_id: &str,
    parts: &[Part],
    tracks: &[Track],
    board_vias: &[BoardVia],
) -> KiCadManufacturing {
    let vias_in_pads_at = sites_of(parts, board_vias, false);
    let filled_vias_in_pads = vias_in_pads_at.iter().filter(|site| site.filled).count();
    let vias_in_pads = vias_in_pads_at.len() - filled_vias_in_pads;
    let vias_in_large_pads_at = sites_of(parts, board_vias, true);
    let tombstone_risk = tombstone_risks(parts, tracks);
    let drc = drc_counts(directory);
    KiCadManufacturing {
        vias_in_pads,
        filled_vias_in_pads,
        vias_in_pads_at,
        vias_in_large_pads: vias_in_large_pads_at.len(),
        vias_in_large_pads_at,
        tombstone_risk,
        drc_note: drc.is_none().then(|| {
            format!(
                "no DRC run: no drc.json beside the board (pcb-maker drc-kicad-board {} {board_id} {}/drc.json writes one)",
                directory.display(),
                directory.display()
            )
        }),
        drc,
    }
}

/// Each switching inductor with the distance to the nearest IC pin on its
/// switch node.
fn switch_inductors_of(parts: &[Part]) -> Vec<(String, Option<f64>)> {
    let mut switch_inductors = Vec::new();
    for part in parts
        .iter()
        .filter(|part| part.prefix() == "L" && part.pads.len() == 2)
    {
        let switch: Vec<&Pad> = part
            .pads
            .iter()
            .filter(|pad| {
                pad.net
                    .as_ref()
                    .is_some_and(|net| !ground(net) && !rail_name(net))
            })
            .collect();
        if switch.len() != 1 {
            continue;
        }
        let nearest = parts
            .iter()
            .filter(|other| is_ic(other))
            .flat_map(|other| &other.pads)
            .filter(|pad| pad.net == switch[0].net)
            .map(|pad| distance(pad.center, switch[0].center))
            .reduce(f64::min);
        switch_inductors.push((part.reference.clone(), nearest.map(round)));
    }
    switch_inductors
}

/// The layer names a zone lists (`layers`, or the single `layer`).
fn zone_layers(zone: &Expr) -> Vec<String> {
    zone.child("layers")
        .map(|layers| {
            layers
                .children()
                .iter()
                .skip(1)
                .filter_map(Expr::atom)
                .map(str::to_owned)
                .collect()
        })
        .or_else(|| form_atom(zone, "layer", 1).map(|layer| vec![layer.to_string()]))
        .unwrap_or_default()
}

/// A zone's net, normalised; `None` for a zone without one.
fn zone_net(zone: &Expr, names: &NetNames) -> Option<String> {
    form_atom(zone, "net_name", 1)
        .or_else(|| node_net(zone))
        .map(|raw| names.normalize(raw).to_string())
}

/// Hot parts: an IC or transistor whose largest pad is at least 2 mm²
/// and 2.5 times its median pad, with the copper around that pad.
fn hot_parts_of(
    pcb: &Expr,
    names: &NetNames,
    parts: &[Part],
    tracks: &[Track],
    vias: &[([f64; 2], f64)],
) -> Vec<KiCadHotPart> {
    let zones: Vec<(String, Vec<String>, Vec<[f64; 2]>)> = pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("zone") && item.child("keepout").is_none())
        .filter_map(|zone| {
            let net = zone_net(zone, names)?;
            let layers = zone_layers(zone);
            let outline: Vec<[f64; 2]> = zone
                .child("polygon")
                .and_then(|polygon| polygon.child("pts"))
                .map(|points| {
                    points
                        .children()
                        .iter()
                        .filter(|point| point.head() == Some("xy"))
                        .filter_map(|point| {
                            Some([
                                expression_coordinate(point, 1, "zone x").ok()?,
                                expression_coordinate(point, 2, "zone y").ok()?,
                            ])
                        })
                        .collect()
                })
                .unwrap_or_default();
            (outline.len() >= 3).then_some((net, layers, outline))
        })
        .collect();
    let mut hot_parts = Vec::new();
    for part in parts.iter().filter(|part| {
        matches!(part.prefix(), "U" | "IC" | "Q" | "VR" | "REG") && part.pads.len() >= 3
    }) {
        let area = |pad: &Pad| 4.0 * pad.half[0] * pad.half[1];
        let mut areas: Vec<f64> = part.pads.iter().map(area).collect();
        areas.sort_by(f64::total_cmp);
        let median = areas[areas.len() / 2];
        let Some(pad) = part.pads.iter().max_by(|a, b| area(a).total_cmp(&area(b))) else {
            continue;
        };
        if area(pad) < 2.0 || area(pad) < 2.5 * median || !pad.smd || pad.net.is_none() {
            continue;
        }
        let planes: Vec<String> = zones
            .iter()
            .filter(|(net, _, outline)| {
                pad.net.as_ref() == Some(net) && point_in_polygon(pad.center, outline)
            })
            .flat_map(|(_, layers, _)| layers.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let near =
            |point: [f64; 2]| distance(point, pad.center) <= 5.0 + pad.half[0].max(pad.half[1]);
        let track_mm2 = tracks
            .iter()
            .filter(|track| {
                track.net.is_some()
                    && track.net == pad.net
                    && (near(track.start) || near(track.end))
            })
            .map(|track| distance(track.start, track.end) * track.width)
            .sum::<f64>()
            + 0.0;
        let vias_in_pad = vias
            .iter()
            .filter(|(at, _)| {
                (at[0] - pad.center[0]).abs() <= pad.half[0]
                    && (at[1] - pad.center[1]).abs() <= pad.half[1]
            })
            .count();
        hot_parts.push(KiCadHotPart {
            reference: part.reference.clone(),
            net: pad.net.clone(),
            pad_mm2: round(area(pad)),
            planes,
            track_mm2: round(track_mm2),
            vias_in_pad,
        });
    }
    hot_parts
}

/// Each ESD protector with the distance from its signal pads to the
/// nearest connector pad on the same net.
fn esd_of(parts: &[Part]) -> Vec<(String, Option<f64>)> {
    let mut esd = Vec::new();
    for part in parts
        .iter()
        .filter(|part| esd_protector(&part.reference, &part.value))
    {
        let mut nearest: Option<f64> = None;
        for pad in part
            .pads
            .iter()
            .filter(|pad| pad.net.as_ref().is_some_and(|net| !ground(net)))
        {
            for other in parts
                .iter()
                .filter(|other| is_connector(other) && other.reference != part.reference)
            {
                for target in other.pads.iter().filter(|target| target.net == pad.net) {
                    let d = distance(pad.center, target.center);
                    nearest = Some(nearest.map_or(d, |n| n.min(d)));
                }
            }
        }
        esd.push((part.reference.clone(), nearest.map(round)));
    }
    esd
}

/// Ground pours by layer, and the other nets' tracks on those layers.
fn ground_planes_of(pcb: &Expr, names: &NetNames, tracks: &[Track]) -> Vec<KiCadPlane> {
    let mut planes = Vec::new();
    let mut seen = BTreeSet::new();
    for zone in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("zone"))
    {
        if zone.child("keepout").is_some() {
            continue;
        }
        let Some(net) = zone_net(zone, names) else {
            continue;
        };
        if !ground(&net) {
            continue;
        }
        for layer in zone_layers(zone) {
            if !seen.insert((layer.clone(), net.clone())) {
                continue;
            }
            let cuts: Vec<f64> = tracks
                .iter()
                .filter(|track| {
                    track.layer == layer && track.net.as_ref().is_some_and(|other| *other != net)
                })
                .map(|track| distance(track.start, track.end))
                .collect();
            planes.push(KiCadPlane {
                layer,
                net: net.clone(),
                cut_by_mm: round(cuts.iter().sum()),
                longest_cut_mm: round(cuts.iter().copied().fold(0.0, f64::max)),
            });
        }
    }
    planes
}

/// The fabrication cost estimate for ten boards.
fn cost_of(
    parts: &[Part],
    economy: &KiCadEconomy,
    manufacturing: &KiCadManufacturing,
) -> crate::cost::KiCadCost {
    let joints = |through: bool| {
        parts
            .iter()
            .flat_map(|part| &part.pads)
            .filter(|pad| pad.net.is_some() && pad.smd != through)
            .count()
    };
    crate::cost::estimate(
        &crate::cost::CostInputs {
            width_mm: economy.width_mm,
            height_mm: economy.height_mm,
            layers: economy.copper_layers,
            smallest_drill_mm: economy.smallest_via_drill_mm,
            narrowest_track_mm: economy.narrowest_track_mm,
            // Filled and capped ones cost the via-in-pad process.
            vias_in_pads: manufacturing.vias_in_pads + manufacturing.filled_vias_in_pads,
            smd_sides: economy.smd_sides,
            unique_parts: economy.unique_parts,
            smd_joints: joints(false),
            tht_joints: joints(true),
        },
        10,
    )
}

/// The aesthetics metrics of the routed copper.
fn aesthetics_of(
    parts: &[Part],
    tracks: &[Track],
    vias: &[([f64; 2], f64)],
) -> crate::aesthetics::KiCadAesthetics {
    crate::aesthetics::aesthetics(
        &tracks
            .iter()
            .map(|track| crate::aesthetics::AestheticTrack {
                start: track.start,
                end: track.end,
                mid: track.mid,
                layer: track.layer.clone(),
                net: track.net.clone(),
            })
            .collect::<Vec<_>>(),
        &vias.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
        &parts
            .iter()
            .enumerate()
            .flat_map(|(index, part)| {
                part.pads.iter().filter(|pad| pad.copper).map(move |pad| {
                    crate::aesthetics::AestheticPad {
                        center: pad.center,
                        half: pad.half,
                        net: pad.net.clone(),
                        // The layer the pad lists, else its part's side.
                        layer: pad.smd.then(|| {
                            pad.outer
                                .unwrap_or(if part.back { "B.Cu" } else { "F.Cu" })
                                .to_string()
                        }),
                        part: index,
                    }
                })
            })
            .collect::<Vec<_>>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smd_pad(x: f64) -> Pad {
        Pad {
            name: "1".into(),
            net: Some("N".into()),
            center: [x, 0.0],
            half: [0.3, 0.3],
            smd: true,
            copper: true,
            outer: None,
            size: [0.6, 0.6],
            corner: 0.0,
            angle: 0.0,
            copper_shape: None,
            custom: false,
            power_pin: false,
            function: String::new(),
        }
    }

    fn track_at(x: f64, width: f64) -> Track {
        Track {
            start: [x, 0.0],
            end: [x + 3.0, 0.0],
            mid: None,
            width,
            layer: "F.Cu".into(),
            net: Some("N".into()),
        }
    }

    #[test]
    fn a_small_part_with_unequal_track_widths_is_a_tombstone_risk() {
        let part = |back: bool| Part {
            reference: "C1".into(),
            value: "100n".into(),
            footprint: "Capacitor_SMD:C_0402_1005Metric".into(),
            angle: 0.0,
            back,
            through_hole: false,
            body: [-1.0, -0.5, 2.0, 0.5],
            pads: vec![smd_pad(0.0), smd_pad(1.0)],
            mouth: None,
            unfitted: false,
        };
        let parts = [part(false)];
        assert_eq!(
            tombstone_risks(&parts, &[track_at(0.0, 0.5), track_at(1.0, 0.2)]),
            vec!["C1".to_string()]
        );
        assert!(tombstone_risks(&parts, &[track_at(0.0, 0.3), track_at(1.0, 0.2)]).is_empty());
        // A wide track that ends under a pad on another net, on an inner
        // layer or without a net is no copper of the pad.
        for stray in [
            Track {
                net: Some("P".into()),
                ..track_at(0.0, 1.0)
            },
            Track {
                layer: "In1.Cu".into(),
                ..track_at(0.0, 1.0)
            },
            Track {
                net: None,
                ..track_at(0.0, 1.0)
            },
        ] {
            let tracks = [track_at(0.0, 0.2), track_at(1.0, 0.2), stray];
            assert!(tombstone_risks(&parts, &tracks).is_empty());
        }
        // A part on the back: its pads' tracks are the back's.
        let back = [part(true)];
        let on_back = |x, width| Track {
            layer: "B.Cu".into(),
            ..track_at(x, width)
        };
        assert!(tombstone_risks(&back, &[track_at(0.0, 0.5), track_at(1.0, 0.2)]).is_empty());
        assert_eq!(
            tombstone_risks(&back, &[on_back(0.0, 0.5), on_back(1.0, 0.2)]),
            vec!["C1".to_string()]
        );
    }

    #[test]
    fn values_and_roles_are_read_like_a_designer_writes_them() {
        for (value, farads) in [
            ("100n", 1e-7),
            ("0.1uF", 1e-7),
            ("4u7", 4.7e-6),
            ("10 µF", 1e-5),
            ("22pF", 2.2e-11),
        ] {
            let got = capacitance(value).unwrap();
            assert!((got - farads).abs() < farads * 1e-9, "{value}: {got}");
        }
        // A compound field: the first word that reads as a value.
        for (value, farads) in [
            ("C_10u_0603", 1e-5),
            ("CAP 100n X7R", 1e-7),
            ("C_0603_4u7", 4.7e-6),
        ] {
            let got = capacitance(value).unwrap();
            assert!((got - farads).abs() < farads * 1e-9, "{value}: {got}");
        }
        assert!(capacitance("DNP").is_none());
        assert!(capacitance("C_0603").is_none());
        for value in [
            "ESDA6V1BC6",
            "USBLC6-2SC6",
            "TVS",
            "SMAJ7.0A",
            "TPD4E001",
            "IP4220CZ6",
        ] {
            assert!(esd_protector("D1", value), "{value}");
        }
        for value in ["CONN_02X20_DIP40", "100n", "ATmega328P"] {
            assert!(!esd_protector("U1", value), "{value}");
        }
        for (reference, value) in [
            ("C1771", "1u TPD1S514 VBUS"),
            ("R4", "ESD 10k"),
            ("FB2", "TVS"),
        ] {
            assert!(!esd_protector(reference, value), "{reference} {value}");
        }
        for net in ["GND", "/AGND", "GNDA", "VSS", "/power/GND"] {
            assert!(ground(net), "{net}");
        }
        for net in [
            "+3V3",
            "3V3",
            "/VCC",
            "VDD_IO",
            "VBUS",
            "5V",
            "+12V",
            "3V3_DUT",
            "3.3V",
            "/pic_sockets/VCC_PIC",
        ] {
            assert!(rail_name(net), "{net}");
        }
        for net in ["/SDA", "Net-(U1-Pad3)", "LED1", "V_SENSE"] {
            assert!(!rail_name(net), "{net}");
        }
    }

    /// A capacitor whose value names the protector it serves is no ESD
    /// protector (trial 5's ducktop2 right_io: C1771 "1u TPD1S514
    /// VBUS_POWER stability" was listed at "null mm" from its pins).
    #[test]
    fn a_capacitor_named_after_its_protector_is_no_protector() {
        let board = r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
            (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts"))
            (footprint "USB" (layer "F.Cu") (at 2 10) (property "Reference" "J1") (property "Value" "USB_C")
              (pad "1" smd rect (at 0 0) (size 0.6 0.7) (layers "F.Cu") (net 2 "VBUS"))
              (pad "2" smd rect (at 0 1) (size 0.6 0.7) (layers "F.Cu") (net 1 "GND")))
            (footprint "SOT-23" (layer "F.Cu") (at 6 10) (property "Reference" "U1") (property "Value" "TPD1S514")
              (pad "1" smd rect (at 0 0) (size 0.6 0.7) (layers "F.Cu") (net 2 "VBUS"))
              (pad "2" smd rect (at 0 1) (size 0.6 0.7) (layers "F.Cu") (net 1 "GND")))
            (footprint "C_0603" (layer "F.Cu") (at 9 10) (property "Reference" "C1") (property "Value" "1u TPD1S514 VBUS stability")
              (pad "1" smd rect (at 0 0) (size 0.6 0.7) (layers "F.Cu") (net 2 "VBUS"))
              (pad "2" smd rect (at 1 0) (size 0.6 0.7) (layers "F.Cu") (net 1 "GND"))))"#;
        let directory = std::env::temp_dir().join(format!("pcb-maker-esd-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("b.kicad_pcb"), board).unwrap();
        let report = score_kicad_board(&directory, "b");
        fs::remove_dir_all(&directory).ok();
        let esd = report.unwrap().esd;
        assert_eq!(esd, vec![("U1".to_string(), Some(4.0))]);
    }

    #[test]
    fn a_board_without_pin_types_says_its_supply_pins_are_by_name() {
        // One design twice: updated from its schematic (pin types) and
        // written by a script (none). U1's pin on +3V3 counts on both;
        // its core supply on the net CORE shows only by its pin type.
        // Before 2026-12-04 the two were compared without a word.
        let board = |pin_types: bool| {
            let power = if pin_types {
                "(pintype \"power_in\")"
            } else {
                ""
            };
            let passive = if pin_types {
                "(pintype \"passive\")"
            } else {
                ""
            };
            format!(
                r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
            (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts"))
            (footprint "SOIC" (layer "F.Cu") (at 5 10) (property "Reference" "U1") (property "Value" "IC")
              (pad "1" smd rect (at 0 0) (size 0.3 1) (layers "F.Cu") (net 2 "+3V3") {power})
              (pad "2" smd rect (at 0.5 0) (size 0.3 1) (layers "F.Cu") (net 1 "GND") {power})
              (pad "3" smd rect (at 1 0) (size 0.3 1) (layers "F.Cu") (net 3 "CORE") {power}))
            (footprint "C_0402" (layer "F.Cu") (at 4 10) (property "Reference" "C1") (property "Value" "C_100n_0402")
              (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "+3V3") {passive})
              (pad "2" smd rect (at 0 1) (size 0.5 0.5) (layers "F.Cu") (net 1 "GND") {passive})))"#
            )
        };
        let score = |pin_types: bool| {
            let directory = std::env::temp_dir().join(format!(
                "pcb-maker-pin-types-{pin_types}-{}",
                std::process::id()
            ));
            fs::create_dir_all(&directory).unwrap();
            fs::write(directory.join("b.kicad_pcb"), board(pin_types)).unwrap();
            let report = score_kicad_board(&directory, "b");
            fs::remove_dir_all(&directory).ok();
            report.unwrap().decoupling
        };
        let (typed, untyped) = (score(true), score(false));
        assert_eq!((typed.supply_pins, typed.rail_names_only), (2, false));
        assert_eq!((untyped.supply_pins, untyped.rail_names_only), (1, true));
        // The pin both see, with the capacitor of the compound value.
        assert_eq!(typed.capacitors, 1);
        assert_eq!(untyped.worst, vec![("U1:1".to_string(), Some(1.0))]);
        let json = |decoupling: &KiCadDecoupling| serde_json::to_value(decoupling).unwrap();
        assert_eq!(json(&untyped)["rail_names_only"], true);
        assert!(json(&typed).get("rail_names_only").is_none());
    }

    #[test]
    fn parts_that_are_not_fitted_stay_out_of_the_decoupling_measure() {
        // U1 with C1 1 mm from its pin; U5 (DNP) 20 mm from any capacitor;
        // C9 (DNP) beside U5. Counted: one pin, one capacitor, 1 mm.
        let ic = |reference: &str, x: f64, attr: &str| {
            format!(
                r#"(footprint "SOIC" (layer "F.Cu") (at {x} 10) (property "Reference" "{reference}") (property "Value" "IC") {attr}
              (pad "1" smd rect (at 0 0) (size 0.3 1) (layers "F.Cu") (net 2 "+3V3"))
              (pad "2" smd rect (at 0.5 0) (size 0.3 1) (layers "F.Cu") (net 1 "GND"))
              (pad "3" smd rect (at 1 0) (size 0.3 1) (layers "F.Cu") (net 4 "SDA")))"#
            )
        };
        let capacitor = |reference: &str, x: f64, attr: &str| {
            format!(
                r#"(footprint "C_0402" (layer "F.Cu") (at {x} 10) (property "Reference" "{reference}") (property "Value" "100n") {attr}
              (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 2 "+3V3"))
              (pad "2" smd rect (at 0 1) (size 0.5 0.5) (layers "F.Cu") (net 1 "GND")))"#
            )
        };
        let dnp = "(attr smd exclude_from_pos_files dnp)";
        let board = format!(
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
            (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts"))
            {} {} {} {})"#,
            ic("U1", 5.0, "(attr smd)"),
            capacitor("C1", 4.0, "(attr smd)"),
            ic("U5", 30.0, dnp),
            capacitor("C9", 29.0, dnp),
        );
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-unfitted-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("b.kicad_pcb"), board).unwrap();
        let report = score_kicad_board(&directory, "b");
        fs::remove_dir_all(&directory).ok();
        let decoupling = report.unwrap().decoupling;
        assert_eq!((decoupling.supply_pins, decoupling.capacitors), (1, 1));
        assert_eq!(decoupling.median_mm, Some(1.0));
        assert_eq!(decoupling.worst, vec![("U1:1".to_string(), Some(1.0))]);
    }

    #[test]
    fn a_regulators_bulk_capacitors_decouple_its_pins() {
        // U2, an LDO: VOUT (+3V3) with only C4 (10 uF) 3.1 mm away, VIN
        // (VBUS) with C3 (10 uF) 2 mm and C5 (100 nF) 7 mm away; U1, an
        // MCU on +3V3, 20 mm from C4: a bulk capacitor does not decouple
        // it, so its pin has none.
        let board = r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
            (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts"))
            (footprint "SOT-23" (layer "F.Cu") (at 10 10) (property "Reference" "U2") (property "Value" "XC6206P332MR")
              (pad "1" smd rect (at -1 1) (size 0.6 0.7) (layers "F.Cu") (net 1 "GND"))
              (pad "2" smd rect (at 1 1) (size 0.6 0.7) (layers "F.Cu") (net 2 "+3V3"))
              (pad "3" smd rect (at 0 -1) (size 0.6 0.7) (layers "F.Cu") (net 3 "VBUS")))
            (footprint "C_0805" (layer "F.Cu") (at 14.1 11) (property "Reference" "C4") (property "Value" "10u")
              (pad "1" smd rect (at 0 0) (size 1 1.2) (layers "F.Cu") (net 2 "+3V3"))
              (pad "2" smd rect (at 2 0) (size 1 1.2) (layers "F.Cu") (net 1 "GND")))
            (footprint "C_0805" (layer "F.Cu") (at 10 7) (property "Reference" "C3") (property "Value" "10u")
              (pad "1" smd rect (at 0 0) (size 1 1.2) (layers "F.Cu") (net 3 "VBUS"))
              (pad "2" smd rect (at 2 0) (size 1 1.2) (layers "F.Cu") (net 1 "GND")))
            (footprint "C_0402" (layer "F.Cu") (at 10 2) (property "Reference" "C5") (property "Value" "100n")
              (pad "1" smd rect (at 0 0) (size 0.5 0.5) (layers "F.Cu") (net 3 "VBUS"))
              (pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "GND")))
            (footprint "QFP" (layer "F.Cu") (at 34.1 11) (property "Reference" "U1") (property "Value" "MCU")
              (pad "1" smd rect (at 0 0) (size 0.3 1) (layers "F.Cu") (net 2 "+3V3"))
              (pad "2" smd rect (at 0.5 0) (size 0.3 1) (layers "F.Cu") (net 1 "GND"))
              (pad "3" smd rect (at 1 0) (size 0.3 1) (layers "F.Cu") (net 4 "SDA"))
              (pad "4" smd rect (at 1.5 0) (size 0.3 1) (layers "F.Cu") (net 5 "SCL"))))"#;
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-decoupling-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("b.kicad_pcb"), board).unwrap();
        let report = score_kicad_board(&directory, "b");
        // A drc.json written later is read; none is no DRC run, not `{}`.
        fs::write(
            directory.join("drc.json"),
            r#"{"violations": [{"type": "clearance"}], "unconnected_items": []}"#,
        )
        .unwrap();
        let checked = score_kicad_board(&directory, "b").unwrap().manufacturing;
        fs::remove_dir_all(&directory).ok();
        let report = report.unwrap();
        assert_eq!(report.manufacturing.drc, None);
        assert!(
            report
                .manufacturing
                .drc_note
                .unwrap()
                .starts_with("no DRC run")
        );
        assert_eq!(
            checked.drc,
            Some(BTreeMap::from([("clearance".to_string(), 1)]))
        );
        assert_eq!(checked.drc_note, None);
        let decoupling = report.decoupling;
        // The capacitors that count for each far pin.
        assert_eq!(decoupling.worst.len(), decoupling.worst_capacitors.len());
        let pin = |name: &str| {
            decoupling
                .worst
                .iter()
                .find(|(pin, _)| pin == name)
                .unwrap_or_else(|| panic!("{name} in {:?}", decoupling.worst))
                .1
        };
        assert_eq!(pin("U2:2"), Some(3.1));
        assert_eq!(pin("U2:3"), Some(2.0));
        assert_eq!(pin("U1:1"), None);
        // C3, C4 (bulk, at the regulator) and C5.
        assert_eq!(decoupling.capacitors, 3);
    }

    #[test]
    fn the_score_reads_net_names_by_the_board_it_scores() {
        // Pads on "GND" and on "/GND" (gametank's "/A15" beside "A15"):
        // two nets, whatever board this thread lowered before. A track of
        // "/GND" on the GND pour's layer cuts it.
        crate::note_net_names(&parse("(kicad_pcb)").unwrap());
        let board = r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
            (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts"))
            (footprint "R_0805" (layer "F.Cu") (at 10 10) (property "Reference" "R1") (property "Value" "10k")
              (pad "1" smd rect (at -1 0) (size 1 1) (layers "F.Cu") (net "GND"))
              (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu") (net "/GND")))
            (footprint "R_0805" (layer "F.Cu") (at 30 10) (property "Reference" "R2") (property "Value" "10k")
              (pad "1" smd rect (at -1 0) (size 1 1) (layers "F.Cu") (net "GND"))
              (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu") (net "/GND")))
            (segment (start 11 10) (end 31 10) (width 0.25) (layer "B.Cu") (net "/GND"))
            (zone (net_name "GND") (layer "B.Cu") (polygon (pts (xy 0 0) (xy 40 0) (xy 40 20) (xy 0 20)))))"#;
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-net-names-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("b.kicad_pcb"), board).unwrap();
        let report = score_kicad_board(&directory, "b");
        fs::remove_dir_all(&directory).ok();
        let report = report.unwrap();
        let plane = report
            .planes
            .iter()
            .find(|plane| plane.net == "GND" && plane.layer == "B.Cu")
            .expect("the GND pour");
        assert_eq!(plane.cut_by_mm, 20.0);
    }

    #[test]
    fn a_reversible_footprints_pad_on_the_back_ends_a_back_path() {
        // A hot-swap socket's SMD pad on B.Cu of a part on the front (the
        // keyboards' reversible footprints): a B.Cu track that passes
        // through it on its way to SW2 ends a path there (its turn inside
        // the pad is no bend), and a B.Cu track crossing between its pads
        // is a pin-row crossing on B.Cu. Before 2026-11-05 the pad was
        // taken to lie on the part's side (our eternal-keypad on the
        // designer's placement: 0.966 bends per connection where there
        // are 0.651, 108 pin-row crossings where there are 37).
        let board = r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
            (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts"))
            (footprint "Socket" (layer "F.Cu") (at 10 10) (property "Reference" "SW1") (property "Value" "X")
              (pad "1" smd rect (at -1 0) (size 0.6 1) (layers "B.Cu") (net "A"))
              (pad "2" smd rect (at 0 0) (size 0.6 1) (layers "B.Cu") (net "B"))
              (pad "3" smd rect (at 1 0) (size 0.6 1) (layers "B.Cu") (net "C")))
            (footprint "Socket" (layer "F.Cu") (at 30 10) (property "Reference" "SW2") (property "Value" "X")
              (pad "1" smd rect (at 0 0) (size 1 1) (layers "B.Cu") (net "A")))
            (segment (start 2 4) (end 9 10) (width 0.25) (layer "B.Cu") (net "A"))
            (segment (start 9 10) (end 30 10) (width 0.25) (layer "B.Cu") (net "A"))
            (segment (start 10.5 5) (end 10.5 15) (width 0.25) (layer "B.Cu") (net "D")))"#;
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-reversible-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("b.kicad_pcb"), board).unwrap();
        let report = score_kicad_board(&directory, "b");
        fs::remove_dir_all(&directory).ok();
        let aesthetics = report.unwrap().aesthetics;
        assert_eq!((aesthetics.paths, aesthetics.bends), (3, 0));
        assert_eq!(aesthetics.pin_row_crossings, 1);
    }

    #[test]
    fn a_via_counts_in_a_small_smd_pad_not_beside_it_nor_in_an_exposed_pad() {
        // R1's pad 1 holds a via; one sits off pad 2's corner (its drill
        // clear of the copper, inside the old box test's margin); U1's
        // exposed pad, drawn on both sides (Sisu's U2.11), holds a thermal
        // via; a paste-only aperture of U1 has
        // a via over it; Q1's pad turned 45 degrees and its round pad have
        // vias inside their boxes, outside their copper.
        let board = r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
            (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts"))
            (footprint "R_0402" (layer "F.Cu") (at 10 10) (property "Reference" "R1") (property "Value" "10k")
              (pad "1" smd rect (at -0.5 0) (size 0.6 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "A"))
              (pad "2" smd rect (at 0.5 0) (size 0.6 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "B")))
            (footprint "QFN" (layer "F.Cu") (at 20 10) (property "Reference" "U1") (property "Value" "X")
              (pad "1" smd rect (at -1.5 0) (size 0.6 0.3) (layers "F.Cu") (net 1 "A"))
              (pad "2" smd rect (at 1.5 0) (size 0.6 0.3) (layers "F.Cu") (net 2 "B"))
              (pad "3" smd rect (at 0 -1.5) (size 0.3 0.6) (layers "F.Cu") (net 1 "A"))
              (pad "4" smd rect (at 0 1.5) (size 0.3 0.6) (layers "F.Cu") (net 2 "B"))
              (pad "5" smd rect (at 0 0) (size 1.7 1.7) (layers "F.Cu") (net 3 "GND"))
              (pad "5" smd rect (at 0 0) (size 1.7 1.7) (layers "B.Cu") (net 3 "GND"))
              (pad "" smd rect (at 3 3) (size 0.8 0.8) (layers "F.Paste")))
            (via (at 9.5 10) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1))
            (via (at 10.92 10.42) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 2))
            (via (at 20 10) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 3))
            (via (at 23 13) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 3))
            (footprint "SOT" (layer "F.Cu") (at 30 10 45) (property "Reference" "Q1") (property "Value" "X")
              (pad "1" smd rect (at 0 0 45) (size 1 0.3) (layers "F.Cu") (net 1 "A"))
              (pad "2" smd circle (at 2.1213 2.1213 45) (size 1 1) (layers "F.Cu") (net 2 "B")))
            (via (at 30 10.5) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1))
            (via (at 33.48 10.48) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 2)))"#;
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-vias-in-pads-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("b.kicad_pcb"), board).unwrap();
        let report = score_kicad_board(&directory, "b");
        fs::remove_dir_all(&directory).ok();
        assert_eq!(report.unwrap().manufacturing.vias_in_pads, 1);
    }

    #[test]
    fn a_filled_and_capped_via_in_a_pad_is_not_counted() {
        // An 0402's pads, an open via in R1.1 and a filled and capped one
        // (the via-in-pad rule's) in R2.1.
        let directory = std::env::temp_dir().join(format!("quality-filled-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("b.kicad_pcb"),
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
              (gr_rect (start 0 0) (end 20 10) (layer "Edge.Cuts"))
              (footprint "R_0402" (at 5 5) (property "Reference" "R1")
                (pad "1" smd roundrect (at -0.5 0) (size 0.6 0.6) (layers "F.Cu") (roundrect_rratio 0.25) (net "A"))
                (pad "2" smd roundrect (at 0.5 0) (size 0.6 0.6) (layers "F.Cu") (roundrect_rratio 0.25) (net "B")))
              (footprint "R_0402" (at 10 5) (property "Reference" "R2")
                (pad "1" smd roundrect (at -0.5 0) (size 0.6 0.6) (layers "F.Cu") (roundrect_rratio 0.25) (net "A"))
                (pad "2" smd roundrect (at 0.5 0) (size 0.6 0.6) (layers "F.Cu") (roundrect_rratio 0.25) (net "B")))
              (via (at 4.5 5) (size 0.4) (drill 0.2) (layers "F.Cu" "B.Cu") (net "A"))
              (via (at 9.5 5) (size 0.4) (drill 0.2) (layers "F.Cu" "B.Cu") (capping yes) (filling yes) (net "A")))"#,
        )
        .unwrap();
        let report = score_kicad_board(&directory, "b").unwrap();
        fs::remove_dir_all(&directory).ok();
        let manufacturing = &report.manufacturing;
        assert_eq!(manufacturing.vias_in_pads, 1);
        assert_eq!(manufacturing.filled_vias_in_pads, 1);
        let sites: Vec<(&str, &str, bool)> = manufacturing
            .vias_in_pads_at
            .iter()
            .map(|site| (site.part.as_str(), site.pad.as_str(), site.filled))
            .collect();
        assert_eq!(sites, [("R1", "1", false), ("R2", "1", true)]);
        assert_eq!(manufacturing.vias_in_pads_at[0].offset_mm, 0.0);
    }

    #[test]
    fn a_via_in_a_chamfered_corner_or_beside_a_trapezoids_slant_is_not_in_the_pad() {
        // The nightly of 2026-10-26: koeg's D23.4 (a rear-mount LED on
        // B.Cu turned 180 degrees, its GND pad's corner chamfered by half
        // its width) and bumwings' SW32.1 (a trapezoid, rect_delta 0.8)
        // each had their own net's via in the cut-away corner, its ring
        // clear of the copper (KiCad's own polygons: 0.3465 and 0.4337 mm
        // from the via's centre); the rounded box counted them. A via at
        // the LED pad's uncut corner and one in the trapezoid's wide end,
        // outside its nominal box, are in the pads. A custom pad is as
        // small as its copper, not its anchor.
        let board = |via: &str| {
            format!(
                r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
            (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts"))
            (footprint "LED_6028R" (layer "B.Cu") (at 10 10 180) (property "Reference" "D23") (property "Value" "LED")
              (pad "4" smd roundrect (at -2.725 -0.75 90) (size 0.82 1.35) (layers "B.Cu" "B.Mask" "B.Paste")
                (roundrect_rratio 0.1) (chamfer_ratio 0.5) (chamfer bottom_left) (net 1 "GND")))
            (footprint "hotswap" (layer "F.Cu") (at 30 10) (property "Reference" "SW32") (property "Value" "SW")
              (pad "1" smd trapezoid (at 0 0) (size 0.6 1.4) (rect_delta 0.8 0) (layers "B.Cu" "B.Paste" "B.Mask") (net 2 "COL")))
            (footprint "electrode" (layer "F.Cu") (at 20 10) (property "Reference" "J2") (property "Value" "PAD")
              (pad "1" smd custom (at 0 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask") (net 3 "PAD")
                (options (clearance outline) (anchor rect))
                (primitives (gr_poly (pts (xy -2 -2) (xy 2 -2) (xy 2 2) (xy -2 2)) (width 0) (fill yes)))))
            {via})"#
            )
        };
        let cases = [
            // The LED pad's centre is at (12.725, 10.75); its chamfered
            // corner points to +x +y on the board.
            (
                "(via (at 13.52 11.12) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net 1))",
                0,
            ),
            (
                "(via (at 13.52 10.38) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net 1))",
                1,
            ),
            // The trapezoid's narrow side at x 30.3 (y 9.7 to 10.3), its
            // wide one at x 29.7 (y 8.9 to 11.1).
            (
                "(via (at 30.468 9.201) (size 0.8) (drill 0.4) (layers \"F.Cu\" \"B.Cu\") (net 2))",
                0,
            ),
            (
                "(via (at 29.75 10.9) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net 2))",
                1,
            ),
            // A custom pad of 4 mm copper on a 0.5 mm anchor (d20_pcb's
            // touch electrode) is no small pad.
            (
                "(via (at 21.5 11.5) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net 3))",
                0,
            ),
        ];
        for (index, (via, expected)) in cases.into_iter().enumerate() {
            let directory = std::env::temp_dir().join(format!(
                "pcb-maker-vias-in-shaped-pads-{}-{index}",
                std::process::id()
            ));
            fs::create_dir_all(&directory).unwrap();
            fs::write(directory.join("b.kicad_pcb"), board(via)).unwrap();
            let report = score_kicad_board(&directory, "b");
            fs::remove_dir_all(&directory).ok();
            assert_eq!(
                report.unwrap().manufacturing.vias_in_pads,
                expected,
                "{via}"
            );
        }
    }
}
