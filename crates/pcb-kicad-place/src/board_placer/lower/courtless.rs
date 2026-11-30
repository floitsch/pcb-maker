// Copyright (C) 2026 Florian Loitsch.

//! Footprints without a courtyard: the census of what designers put
//! inside them (docs/experiments/courtless-body.md).

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::{env, fs, path::Path};

    /// A box of the footprint's own frame as its box on the board.
    fn on_board(at: [f64; 3], local: [f64; 4]) -> [f64; 4] {
        let corners = [
            [local[0], local[1]],
            [local[0], local[3]],
            [local[2], local[1]],
            [local[2], local[3]],
        ];
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for corner in corners {
            let offset = rotate_vector(corner, -at[2]);
            let point = [at[0] + offset[0], at[1] + offset[1]];
            bounds = [
                bounds[0].min(point[0]),
                bounds[1].min(point[1]),
                bounds[2].max(point[0]),
                bounds[3].max(point[1]),
            ];
        }
        bounds
    }

    fn union(a: Option<[f64; 4]>, b: [f64; 4]) -> Option<[f64; 4]> {
        Some(a.map_or(b, |a| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        }))
    }

    /// The length a graphic draws (a circle's or a rectangle's whole
    /// line): against its layer's box it says whether the layer's
    /// graphics go around the part.
    fn drawn_length(child: &Expr) -> f64 {
        let closed = |points: &[[f64; 2]], close: bool| {
            let mut length: f64 = points
                .windows(2)
                .map(|pair| distance_squared(pair[0], pair[1]).sqrt())
                .sum();
            if close && points.len() > 2 {
                length += distance_squared(points[points.len() - 1], points[0]).sqrt();
            }
            length
        };
        match child.head() {
            Some("fp_rect") => match (form_xy(child, "start"), form_xy(child, "end")) {
                (Ok(start), Ok(end)) => {
                    2.0 * ((end[0] - start[0]).abs() + (end[1] - start[1]).abs())
                }
                _ => 0.0,
            },
            Some("fp_circle") => match (form_xy(child, "center"), form_xy(child, "end")) {
                (Ok(center), Ok(end)) => {
                    2.0 * std::f64::consts::PI * distance_squared(center, end).sqrt()
                }
                _ => 0.0,
            },
            Some("fp_line" | "fp_arc") => {
                closed(&outline::outline_points(child).unwrap_or_default(), false)
            }
            Some("fp_poly") => closed(&outline::pts_points(child).unwrap_or_default(), true),
            _ => 0.0,
        }
    }

    /// The census behind the rule: a JSON line per footprint without a
    /// courtyard of every board of `PCB_COURTLESS_CENSUS` (a tasks file,
    /// or a text file of `name<TAB>board path` lines) into
    /// `PCB_COURTLESS_CENSUS_OUT`: its pads' box and their centres (own
    /// frame), its graphics' boxes by layer, and the parts whose box meets any of them. The tables are
    /// `experiments/courtless-body/census.py`'s.
    #[test]
    #[ignore]
    fn census() {
        let list_path = env::var("PCB_COURTLESS_CENSUS").unwrap();
        let list = fs::read_to_string(&list_path).unwrap();
        let boards: Vec<(String, std::path::PathBuf)> = if list_path.ends_with(".json") {
            let tasks: serde_json::Value = serde_json::from_str(&list).unwrap();
            tasks["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|task| {
                    (
                        task["name"].as_str().unwrap().to_string(),
                        Path::new(task["directory"].as_str().unwrap())
                            .join(format!("{}.kicad_pcb", task["board_id"].as_str().unwrap())),
                    )
                })
                .collect()
        } else {
            list.lines()
                .filter_map(|line| line.split_once('\t'))
                .map(|(name, path)| (name.to_string(), path.into()))
                .collect()
        };
        let mut out = String::new();
        for (name, path) in boards {
            let Ok(text) = fs::read_to_string(&path) else {
                eprintln!("{name}: no board");
                continue;
            };
            let board = parse(&text).unwrap();
            struct Part {
                reference: String,
                library: String,
                courtyard: bool,
                back: bool,
                through: bool,
                pads: usize,
                netted: usize,
                pin_rows: bool,
                centers: Vec<[f64; 2]>,
                pad_box: Option<[f64; 4]>,
                part_box: Option<[f64; 4]>,
                layers: BTreeMap<String, ([f64; 4], f64)>,
            }
            let mut parts = Vec::new();
            for footprint in board
                .children()
                .iter()
                .filter(|item| item.head() == Some("footprint"))
            {
                let Ok(at) = form_at(footprint) else { continue };
                let Ok(pads) = pad_boxes(footprint) else {
                    continue;
                };
                let sides = super::super::footprint::FootprintSides::of(footprint);
                let mut centers = Vec::new();
                let mut through = false;
                for pad in footprint
                    .children()
                    .iter()
                    .filter(|child| child.head() == Some("pad"))
                {
                    if let Ok(center) = form_at(pad) {
                        centers.push([center[0], center[1]]);
                    }
                    through |= matches!(
                        pad.children().get(2).and_then(Expr::atom),
                        Some("thru_hole" | "np_thru_hole")
                    );
                }
                let mut layers: BTreeMap<String, ([f64; 4], f64)> = BTreeMap::new();
                for child in footprint.children() {
                    let Some(layer) = form_atom(child, "layer", 1) else {
                        continue;
                    };
                    let Ok(Some(graphic)) = graphic_box(child) else {
                        continue;
                    };
                    let graphic = on_board(at, graphic);
                    let entry = layers.entry(layer.to_string()).or_insert((graphic, 0.0));
                    entry.0 = union(Some(entry.0), graphic).unwrap();
                    entry.1 += drawn_length(child);
                }
                parts.push(Part {
                    reference: footprint_reference(footprint).unwrap_or_default(),
                    library: footprint
                        .children()
                        .get(1)
                        .and_then(Expr::atom)
                        .unwrap_or_default()
                        .to_string(),
                    courtyard: sides.own_courtyard || sides.other_courtyard,
                    back: sides.back,
                    through,
                    pads: pads.len(),
                    netted: pads.iter().filter(|pad| pad.3.is_some()).count(),
                    pin_rows: pads_in_pin_rows(&centers, draws_part(footprint)),
                    centers,
                    pad_box: pads.iter().fold(None, |all, pad| union(all, pad.0)),
                    part_box: part_box(footprint).ok().flatten(),
                    layers,
                });
            }
            for (index, host) in parts.iter().enumerate() {
                let Some(pad_box) = host.pad_box else {
                    continue;
                };
                if host.courtyard {
                    continue;
                }
                let reach = host
                    .layers
                    .values()
                    .fold(pad_box, |all, layer| union(Some(all), layer.0).unwrap());
                let guests: Vec<serde_json::Value> = parts
                    .iter()
                    .enumerate()
                    .filter(|(other, _)| *other != index)
                    .filter_map(|(_, guest)| {
                        let bounds = guest.part_box?;
                        (bounds[0] < reach[2]
                            && bounds[2] > reach[0]
                            && bounds[1] < reach[3]
                            && bounds[3] > reach[1])
                            .then(|| {
                                serde_json::json!({
                                    "reference": guest.reference,
                                    "library": guest.library,
                                    "box": bounds,
                                    "back": guest.back,
                                    "through": guest.through,
                                    "courtyard": guest.courtyard,
                                    "pads": guest.pads,
                                    "netted": guest.netted,
                                })
                            })
                    })
                    .collect();
                let layers: serde_json::Map<String, serde_json::Value> = host
                    .layers
                    .iter()
                    .map(|(layer, (bounds, length))| {
                        (
                            layer.clone(),
                            serde_json::json!({"box": bounds, "length": length}),
                        )
                    })
                    .collect();
                out.push_str(
                    &serde_json::json!({
                        "board": name,
                        "reference": host.reference,
                        "library": host.library,
                        "back": host.back,
                        "through": host.through,
                        "pads": host.pads,
                        "netted": host.netted,
                        "pin_rows": host.pin_rows,
                        "pad_centers": host.centers,
                        "pad_box": pad_box,
                        "layers": layers,
                        "guests": guests,
                    })
                    .to_string(),
                );
                out.push('\n');
            }
        }
        fs::write(env::var("PCB_COURTLESS_CENSUS_OUT").unwrap(), out).unwrap();
    }
}
