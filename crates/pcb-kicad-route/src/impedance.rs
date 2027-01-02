// Copyright (C) 2026 Toit contributors.
// Use of this source code is governed by an MIT-style license that can be
// found in the LICENSE file.

//! Controlled-impedance trace width solver from a KiCad board's stackup.
//!
//! Reads `(setup (stackup ...))` from a `.kicad_pcb` S-expression (falling
//! back to KiCad's default 1.6 mm FR-4 stackup when none is authored) and
//! solves per-copper-layer trace widths using standard closed-form
//! transmission-line equations:
//!
//! - Outer layers: microstrip over the adjacent copper layer using the
//!   Hammerstad-Jensen model with Wadell's copper-thickness correction.
//! - Inner layers: stripline between the two neighbouring copper layers using
//!   Wheeler's thick-strip equation (asymmetric striplines combine the two
//!   symmetric halves).
//! - Differential pairs: edge-coupled IPC-2141 coupling factor.

use pcb_kicad_file::kicad_sexpr::{Expr, form_atom};

const ETA0: f64 = 376.730_313_668;
const DEFAULT_EPSILON_R: f64 = 4.5;
const DEFAULT_COPPER_MM: f64 = 0.035;
const DEFAULT_BOARD_THICKNESS_MM: f64 = 1.6;

/// Whether a stackup entry is a copper layer or a dielectric insulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackupLayerKind {
    Copper,
    Dielectric,
}

/// One layer in the physical PCB stackup, ordered top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct StackupLayer {
    pub name: String,
    pub kind: StackupLayerKind,
    pub thickness_mm: f64,
    pub epsilon_r: f64,
}

/// Transmission-line geometry of a single copper layer in the stackup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayerGeometry {
    /// Outer-layer microstrip of thickness `t` at height `h` over its
    /// reference plane with effective dielectric constant `er`.
    Microstrip { h: f64, t: f64, er: f64 },
    /// Inner-layer stripline of thickness `t` at distances `h1` (above) and
    /// `h2` (below) from its reference planes with effective `er`.
    Stripline { h1: f64, h2: f64, t: f64, er: f64 },
}

/// Target impedance specification for a net class.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpedanceTarget {
    /// Single-ended characteristic impedance in ohms (e.g. 50 Ω).
    SingleEnded(f64),
    /// Differential impedance in ohms (e.g. 90 Ω USB, 100 Ω Ethernet) with
    /// optional explicit edge-to-edge gap in mm (`None` uses gap = width).
    Differential { ohms: f64, gap_mm: Option<f64> },
}

/// Solved trace geometry for one copper layer.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerImpedanceWidth {
    pub layer: String,
    pub width_mm: f64,
    pub gap_mm: Option<f64>,
}

/// Reads the copper and dielectric stackup of `pcb` (top to bottom).
/// Falls back to KiCad's default FR-4 stackup when `(setup (stackup ...))`
/// is missing or has fewer than two copper layers.
pub fn read_stackup(pcb: &Expr, copper_layers: &[String]) -> Vec<StackupLayer> {
    if let Some(stackup) = pcb.child("setup").and_then(|setup| setup.child("stackup")) {
        let mut layers = Vec::new();
        for child in stackup
            .children()
            .iter()
            .filter(|item| item.head() == Some("layer"))
        {
            let name = child
                .children()
                .get(1)
                .and_then(Expr::atom)
                .unwrap_or("")
                .trim_matches('"')
                .to_string();
            let kind_str = form_atom(child, "type", 1).unwrap_or("").trim_matches('"');
            let lower = kind_str.to_ascii_lowercase();
            if lower == "copper" {
                let thickness = form_atom(child, "thickness", 1)
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|&v| v > 0.0)
                    .unwrap_or(DEFAULT_COPPER_MM);
                layers.push(StackupLayer {
                    name,
                    kind: StackupLayerKind::Copper,
                    thickness_mm: thickness,
                    epsilon_r: 1.0,
                });
            } else if matches!(lower.as_str(), "core" | "prepreg")
                || lower.starts_with("dielectric")
            {
                let (thickness, er) = dielectric_properties(child);
                if thickness > 0.0 {
                    layers.push(StackupLayer {
                        name,
                        kind: StackupLayerKind::Dielectric,
                        thickness_mm: thickness,
                        epsilon_r: er,
                    });
                }
            }
        }
        let copper_count = layers
            .iter()
            .filter(|layer| layer.kind == StackupLayerKind::Copper)
            .count();
        if copper_count >= 2 {
            return layers;
        }
    }

    // Default KiCad FR-4 stackup: evenly spaced dielectrics across the
    // board's copper layers.
    let names: Vec<String> = if copper_layers.len() >= 2 {
        copper_layers.to_vec()
    } else {
        vec!["F.Cu".to_string(), "B.Cu".to_string()]
    };
    let board_thickness = pcb
        .child("general")
        .and_then(|general| form_atom(general, "thickness", 1))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|&v| v > 0.0)
        .unwrap_or(DEFAULT_BOARD_THICKNESS_MM);
    let n = names.len();
    let total_copper = n as f64 * DEFAULT_COPPER_MM;
    let dielectric = ((board_thickness - total_copper) / (n - 1) as f64).max(0.05);
    let mut layers = Vec::with_capacity(2 * n - 1);
    for (index, name) in names.into_iter().enumerate() {
        layers.push(StackupLayer {
            name,
            kind: StackupLayerKind::Copper,
            thickness_mm: DEFAULT_COPPER_MM,
            epsilon_r: 1.0,
        });
        if index + 1 < n {
            layers.push(StackupLayer {
                name: format!("dielectric {}", index + 1),
                kind: StackupLayerKind::Dielectric,
                thickness_mm: dielectric,
                epsilon_r: DEFAULT_EPSILON_R,
            });
        }
    }
    layers
}

/// Sums thickness and computes thickness-weighted epsilon_r across a
/// dielectric layer (including multi-ply sublayers in KiCad 8/9/10).
fn dielectric_properties(layer: &Expr) -> (f64, f64) {
    let mut thicknesses = Vec::new();
    let mut epsilons = Vec::new();
    collect_dielectric_values(layer, &mut thicknesses, &mut epsilons);
    let total_t: f64 = thicknesses.iter().copied().filter(|&v| v > 0.0).sum();
    if total_t <= 0.0 {
        return (0.0, DEFAULT_EPSILON_R);
    }
    let er = if epsilons.is_empty() {
        DEFAULT_EPSILON_R
    } else if epsilons.len() == thicknesses.len() {
        let weighted: f64 = thicknesses.iter().zip(&epsilons).map(|(t, e)| t * e).sum();
        weighted / total_t
    } else {
        epsilons.iter().sum::<f64>() / epsilons.len() as f64
    };
    (total_t, er)
}

fn collect_dielectric_values(expr: &Expr, thicknesses: &mut Vec<f64>, epsilons: &mut Vec<f64>) {
    match expr.head() {
        Some("thickness") => {
            if let Some(v) = expr
                .children()
                .get(1)
                .and_then(Expr::atom)
                .and_then(|s| s.parse::<f64>().ok())
                && v > 0.0
            {
                thicknesses.push(v);
            }
        }
        Some("epsilon_r") => {
            if let Some(v) = expr
                .children()
                .get(1)
                .and_then(Expr::atom)
                .and_then(|s| s.parse::<f64>().ok())
                && v > 0.0
            {
                epsilons.push(v);
            }
        }
        _ => {
            for child in expr.children() {
                if !child.children().is_empty() {
                    collect_dielectric_values(child, thicknesses, epsilons);
                }
            }
        }
    }
}

/// Computes the transmission-line geometry (microstrip or stripline) for
/// copper layer `layer_name` from `stackup`.
pub fn layer_geometry(stackup: &[StackupLayer], layer_name: &str) -> Option<LayerGeometry> {
    let idx = stackup
        .iter()
        .position(|layer| layer.kind == StackupLayerKind::Copper && layer.name == layer_name)?;
    let t = stackup[idx].thickness_mm;

    let side = |step: isize| -> Option<(f64, f64)> {
        let mut h = 0.0;
        let mut weighted_er = 0.0;
        let mut j = idx as isize + step;
        while j >= 0 && (j as usize) < stackup.len() {
            let entry = &stackup[j as usize];
            if entry.kind == StackupLayerKind::Copper {
                return (h > 0.0).then_some((h, weighted_er / h));
            }
            h += entry.thickness_mm;
            weighted_er += entry.thickness_mm * entry.epsilon_r;
            j += step;
        }
        None
    };

    match (side(-1), side(1)) {
        (Some((h1, e1)), Some((h2, e2))) => {
            let er = (h1 * e1 + h2 * e2) / (h1 + h2);
            Some(LayerGeometry::Stripline { h1, h2, t, er })
        }
        (Some((h, er)), None) | (None, Some((h, er))) => {
            Some(LayerGeometry::Microstrip { h, t, er })
        }
        (None, None) => None,
    }
}

/// Hammerstad-Jensen microstrip characteristic impedance (ohms) with Wadell's
/// copper thickness correction.
pub fn microstrip_z0(w: f64, h: f64, t: f64, er: f64) -> f64 {
    let z01 = |u: f64| -> f64 {
        let f = 6.0 + (2.0 * std::f64::consts::PI - 6.0) * (-(30.666 / u).powf(0.7528)).exp();
        ETA0 / (2.0 * std::f64::consts::PI) * (f / u + (1.0 + (2.0 / u).powi(2)).sqrt()).ln()
    };
    let eeff = |u: f64| -> f64 {
        let a = 1.0
            + ((u.powi(4) + (u / 52.0).powi(2)) / (u.powi(4) + 0.432)).ln() / 49.0
            + (1.0 + (u / 18.1).powi(3)).ln() / 18.7;
        let b = 0.564 * ((er - 0.9) / (er + 3.0)).powf(0.053);
        (er + 1.0) / 2.0 + (er - 1.0) / 2.0 * (1.0 + 10.0 / u).powf(-a * b)
    };

    let u = w / h;
    let (du1, dur) = if t > 0.0 {
        let t1 = t / h;
        let coth = 1.0 / (6.517 * u).sqrt().tanh();
        let du1 =
            t1 / std::f64::consts::PI * (1.0 + 4.0 * std::f64::consts::E / (t1 * coth * coth)).ln();
        let dur = 0.5 * (1.0 + 1.0 / (er - 1.0).max(0.0).sqrt().cosh()) * du1;
        (du1, dur)
    } else {
        (0.0, 0.0)
    };
    let u1 = u + du1;
    let ur = u + dur;
    let eff = eeff(ur) * (z01(u1) / z01(ur)).powi(2);
    z01(ur) / eff.sqrt()
}

/// Wheeler's symmetric thick-strip stripline characteristic impedance (ohms)
/// between planes separated by `b = 2*h + t`.
fn symmetric_stripline_z0(w: f64, b: f64, t: f64, er: f64) -> f64 {
    let b_eff = (b - t).max(1.0e-6);
    let m = 2.0 / (1.0 + 2.0 / 3.0 * t / b_eff);
    let delta_w = if t > 0.0 {
        t / std::f64::consts::PI
            * (1.0
                - 0.5
                    * ((t / (2.0 * b_eff)).powi(2)
                        + (1.0 / (4.0 * std::f64::consts::PI * (w / t + 1.1))).powf(m))
                    .ln())
    } else {
        0.0
    };
    let w_eff = (w + delta_w).max(1.0e-6);
    let f = 4.0 * b_eff / (std::f64::consts::PI * w_eff);
    let two_f = 2.0 * f;
    let inner = two_f + (two_f * two_f + 6.27).sqrt();
    (ETA0 / (4.0 * std::f64::consts::PI * er.sqrt())) * (1.0 + f * inner).ln()
}

/// Stripline characteristic impedance (ohms) for arbitrary (symmetric or
/// asymmetric) distances `h1`, `h2` to upper and lower reference planes.
pub fn stripline_z0(w: f64, h1: f64, h2: f64, t: f64, er: f64) -> f64 {
    let b = h1 + h2 + t;
    if (h1 - h2).abs() <= 1.0e-6 * b {
        return symmetric_stripline_z0(w, b, t, er);
    }
    // Combine the two symmetric halves in parallel (standard asymmetric
    // stripline approximation accurate to ~1 % against Cohn's exact formula).
    let z1 = symmetric_stripline_z0(w, 2.0 * h1 + t, t, er);
    let z2 = symmetric_stripline_z0(w, 2.0 * h2 + t, t, er);
    2.0 * z1 * z2 / (z1 + z2)
}

/// Single-ended characteristic impedance for `geom` at trace width `w` (mm).
pub fn single_ended_z0(geom: LayerGeometry, w: f64) -> f64 {
    match geom {
        LayerGeometry::Microstrip { h, t, er } => microstrip_z0(w, h, t, er),
        LayerGeometry::Stripline { h1, h2, t, er } => stripline_z0(w, h1, h2, t, er),
    }
}

/// Differential characteristic impedance (ohms) using the IPC-2141 edge
/// coupling approximation for trace width `w` and edge-to-edge gap `s` (mm).
pub fn differential_z0(geom: LayerGeometry, w: f64, s: f64) -> f64 {
    let z0 = single_ended_z0(geom, w);
    match geom {
        LayerGeometry::Microstrip { h, .. } => 2.0 * z0 * (1.0 - 0.48 * (-0.96 * s / h).exp()),
        LayerGeometry::Stripline { h1, h2, t, .. } => {
            let b = h1 + h2 + t;
            2.0 * z0 * (1.0 - 0.347 * (-2.9 * s / b).exp())
        }
    }
}

/// Solves for the trace width (mm, rounded to 0.001 mm) that achieves
/// `target_ohm` on `geom`. Returns `None` if the target falls outside the
/// solvable `[0.03, 12.0]` mm range.
pub fn solve_width_mm(geom: LayerGeometry, target: ImpedanceTarget) -> Option<(f64, Option<f64>)> {
    let (ohms, fixed_gap) = match target {
        ImpedanceTarget::SingleEnded(ohms) => (ohms, None),
        ImpedanceTarget::Differential { ohms, gap_mm } => (ohms, gap_mm),
    };
    if !ohms.is_finite() || ohms <= 0.0 {
        return None;
    }
    let eval = |w: f64| -> f64 {
        match target {
            ImpedanceTarget::SingleEnded(_) => single_ended_z0(geom, w),
            ImpedanceTarget::Differential { gap_mm, .. } => {
                differential_z0(geom, w, gap_mm.unwrap_or(w))
            }
        }
    };

    let (mut lo, mut hi) = (0.03_f64, 12.0_f64);
    let z_lo = eval(lo);
    let z_hi = eval(hi);
    // Impedance decreases monotonically as trace width increases.
    if target_out_of_range(ohms, z_hi, z_lo) {
        return None;
    }
    for _ in 0..64 {
        let mid = 0.5 * (lo + hi);
        if eval(mid) > ohms {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let w = ((0.5 * (lo + hi)) * 1000.0).round() / 1000.0;
    let gap = match target {
        ImpedanceTarget::SingleEnded(_) => None,
        ImpedanceTarget::Differential { .. } => Some(fixed_gap.unwrap_or(w)),
    };
    Some((w, gap))
}

fn target_out_of_range(target: f64, min_z: f64, max_z: f64) -> bool {
    target < min_z || target > max_z
}

/// Solves per-layer trace widths (and gaps for differential pairs) for every
/// copper layer in `copper_layers`.
pub fn solve_class_widths(
    pcb: &Expr,
    copper_layers: &[String],
    target: ImpedanceTarget,
) -> Result<Vec<LayerImpedanceWidth>, String> {
    let stackup = read_stackup(pcb, copper_layers);
    let mut widths = Vec::with_capacity(copper_layers.len());
    for layer in copper_layers {
        let geom = layer_geometry(&stackup, layer).ok_or_else(|| {
            format!("stackup has no reference plane geometry for copper layer {layer:?}")
        })?;
        let (width_mm, gap_mm) = solve_width_mm(geom, target).ok_or_else(|| {
            format!(
                "impedance target {target:?} on layer {layer} is outside the solvable width range (0.03 to 12 mm)"
            )
        })?;
        widths.push(LayerImpedanceWidth {
            layer: layer.clone(),
            width_mm,
            gap_mm,
        });
    }
    Ok(widths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcb_kicad_file::kicad_sexpr::parse;

    const JLC_4LAYER_7628: &str = r#"(kicad_pcb
        (setup
            (stackup
                (layer "F.Cu" (type "copper") (thickness 0.035))
                (layer "dielectric 1" (type "prepreg") (thickness 0.2104) (epsilon_r 4.6))
                (layer "In1.Cu" (type "copper") (thickness 0.0152))
                (layer "dielectric 2" (type "core") (thickness 1.065) (epsilon_r 4.6))
                (layer "In2.Cu" (type "copper") (thickness 0.0152))
                (layer "dielectric 3" (type "prepreg") (thickness 0.2104) (epsilon_r 4.6))
                (layer "B.Cu" (type "copper") (thickness 0.035))
            )
        )
    )"#;

    #[test]
    fn jlc_4layer_microstrip_and_diff_widths_match_textbook_values() {
        let pcb = parse(JLC_4LAYER_7628).unwrap();
        let layers = vec![
            "F.Cu".to_string(),
            "In1.Cu".to_string(),
            "In2.Cu".to_string(),
            "B.Cu".to_string(),
        ];
        let single50 =
            solve_class_widths(&pcb, &layers, ImpedanceTarget::SingleEnded(50.0)).unwrap();
        // Uncoated 50 ohm microstrip on 0.2104 mm er=4.6 prepreg is ~0.35-0.37 mm.
        assert!(
            (0.32..=0.40).contains(&single50[0].width_mm),
            "expected ~0.36 mm on F.Cu, got {}",
            single50[0].width_mm
        );
        assert_eq!(single50[0].width_mm, single50[3].width_mm);
        // Inner stripline has two reference planes so 50 ohm is narrower than outer microstrip.
        assert!(single50[1].width_mm < single50[0].width_mm);

        let usb90 = solve_class_widths(
            &pcb,
            &layers,
            ImpedanceTarget::Differential {
                ohms: 90.0,
                gap_mm: Some(0.15),
            },
        )
        .unwrap();
        // Uncoated 90 ohm differential pair with 0.15 mm gap on JLC 7628 is ~0.24-0.31 mm.
        assert!(
            (0.20..=0.33).contains(&usb90[0].width_mm),
            "expected ~0.26 mm for 90 ohm diff pair, got {}",
            usb90[0].width_mm
        );
        assert_eq!(usb90[0].gap_mm, Some(0.15));
    }

    #[test]
    fn default_two_layer_stackup_falls_back_cleanly() {
        let pcb = parse("(kicad_pcb (general (thickness 1.6)))").unwrap();
        let layers = vec!["F.Cu".to_string(), "B.Cu".to_string()];
        let single50 =
            solve_class_widths(&pcb, &layers, ImpedanceTarget::SingleEnded(50.0)).unwrap();
        // Classic 1.6 mm FR-4 (er=4.5) 50 ohm microstrip is ~2.9-3.0 mm.
        assert!(
            (2.7..=3.2).contains(&single50[0].width_mm),
            "expected ~2.95 mm on 1.6 mm 2-layer FR-4, got {}",
            single50[0].width_mm
        );
    }

    #[test]
    fn differential_impedance_is_less_than_twice_single_ended() {
        let geom = LayerGeometry::Microstrip {
            h: 0.2,
            t: 0.035,
            er: 4.5,
        };
        let z0 = single_ended_z0(geom, 0.3);
        let zdiff = differential_z0(geom, 0.3, 0.15);
        assert!(zdiff < 2.0 * z0);
        assert!(zdiff > z0);
    }
}
