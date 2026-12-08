// Copyright (C) 2026 Toit contributors.

//! The starter constraints the import writes beside the board: the plug-in
//! connectors on an edge, the key matrix, the decoupling `near` entries.

use super::*;

/// Starter constraints: every part placed, the outline sized from the
/// parts, the plug-in connectors on an edge (by footprint name, facing out
/// when the footprint shows which way it opens) and the connectors whose
/// body reaches beyond their pads on one side (by reference and shape). Returns the `edge` entries and the
/// report's lines.
pub(super) fn edge_entries(board: &Expr) -> Result<(Vec<serde_json::Value>, Vec<String>), String> {
    let mut edges = Vec::new();
    let mut edge_connectors = Vec::new();
    for footprint in board
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let name = footprint
            .children()
            .get(1)
            .and_then(Expr::atom)
            .unwrap_or("");
        let reference = footprint
            .children()
            .iter()
            .find(|item| {
                item.head() == Some("property")
                    && item.children().get(1).and_then(Expr::atom) == Some("Reference")
            })
            .and_then(|item| item.children().get(2).and_then(Expr::atom))
            .unwrap_or("");
        let wired = footprint
            .children()
            .iter()
            .any(|item| item.head() == Some("pad") && item.child("net").is_some());
        if reference.is_empty() || !wired {
            continue;
        }
        let named = edge_connector(name);
        let mouth = crate::footprint_bodies::connector_mouth(footprint)?.is_some();
        // By its body: a connector by its reference whose courtyard
        // reaches beyond its pads on one side (a right-angle header or
        // socket, a horizontal receptacle no name in `edge_connector`
        // covers). On the 109 designers' boards 79 of 114 such parts stand
        // at the edge with that side outwards (69 %; most of them on 31 of
        // the 43 boards that have any), against 21 to 37 % of the
        // connectors without such a side and 41 % of the switches with
        // one, which get no entry (census 2026-12-04; the 2026-12-03
        // trial's PMOD sockets stood 1.7 mm inside the edge).
        let by_body = !named && mouth && super::mechanical_brief::connector_reference(footprint);
        if !named && !by_body {
            continue;
        }
        let mut edge = serde_json::json!({"part": reference, "edge": "any", "flush": true});
        if mouth {
            edge["opening_outwards"] = true.into();
        }
        edges.push(edge);
        edge_connectors.push(if by_body {
            format!("{reference} ({name}; by its body: a connector that reaches beyond its pads on one side)")
        } else {
            format!("{reference} ({name})")
        });
    }
    Ok((edges, edge_connectors))
}

/// A key matrix: the starter constraints for it, beside the agent's
/// file (rewritten on every import; constraints.json never is). `None`
/// where no part looks like a key switch.
pub(super) fn key_matrix_starter(
    board: &Expr,
    matrix_parts: &[crate::key_matrix::MatrixPart],
    starter: &serde_json::Value,
    missing_parts: usize,
    output: &Path,
) -> Result<Option<crate::key_matrix::KiCadStarterReport>, String> {
    let Some(matrix) = crate::key_matrix::infer_key_matrix(matrix_parts) else {
        return Ok(None);
    };
    let mut bodies = BTreeMap::new();
    for footprint in board
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        let Some(reference) = footprint_reference(footprint) else {
            continue;
        };
        let id = footprint
            .children()
            .get(1)
            .and_then(Expr::atom)
            .unwrap_or("")
            .to_string();
        let size =
            crate::board_footprints::body_size(footprint).map_or([0.0, 0.0], |(size, _)| size);
        bodies.insert(reference, (id, size));
    }
    let (keys, mut report) =
        crate::key_matrix::starter_constraints(&matrix, &bodies, starter.clone());
    if matrix.groups.is_empty() || report.switches == 0 {
        report.why = Some(no_matrix_why(matrix.unassigned.len(), missing_parts));
    } else {
        let path = output.join("constraints.starter.json");
        fs::write(&path, crate::key_matrix::constraints_text(&keys))
            .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
        report.file = Some(path);
    }
    Ok(Some(report))
}

/// With `--near-decoupling`: the `near` entries of the template for the
/// board written so far go into `starter`; returns their number.
pub(super) fn add_near_entries(
    output: &Path,
    board_id: &str,
    starter: &mut serde_json::Value,
) -> Result<usize, String> {
    let template = crate::constraints_template::constraints_template(output, board_id)?;
    let near = template["near"].as_array().cloned().unwrap_or_default();
    let count = near.len();
    if !near.is_empty() {
        starter["near"] = near.into();
        let comments: Vec<serde_json::Value> = template["comment"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|line| line.as_str().is_some_and(|line| line.starts_with("near:")))
            .cloned()
            .collect();
        starter["comment"] = comments.into();
    }
    Ok(count)
}

/// What the starter this import would write (`new`) has that the kept
/// file (`kept`) lacks: the entries of its lists (`edge`, `near`, ...)
/// the kept file has no equal of, as `<key>: <entry>`, and the keys the
/// kept file does not have at all. A second import with more parts found
/// writes more entries than the first (trial 2026-11-30: the first
/// import, 8 parts missing, wrote no edge entry for the HDMI socket; the
/// second kept that file and said nothing).
pub(super) fn starter_lacks(kept: &serde_json::Value, new: &serde_json::Value) -> Vec<String> {
    let mut lacks = Vec::new();
    for (key, value) in new.as_object().into_iter().flatten() {
        match (value.as_array(), kept.get(key)) {
            (Some(entries), Some(kept)) => {
                let have = kept.as_array().map(Vec::as_slice).unwrap_or_default();
                lacks.extend(
                    entries
                        .iter()
                        .filter(|entry| !have.contains(entry))
                        .map(|entry| format!("{key}: {entry}")),
                );
            }
            (Some(entries), None) => {
                lacks.extend(entries.iter().map(|entry| format!("{key}: {entry}")));
            }
            (None, None) => lacks.push(format!("{key}: {value}")),
            (None, Some(_)) => {}
        }
    }
    lacks
}

/// Writes the starter files that are new and notes the ones kept.
pub(super) struct StarterFiles<'a> {
    output: &'a Path,
    /// The files that existed and were kept as they are.
    pub kept: Vec<String>,
    /// Of a kept file that reads as JSON: what this import's starter has
    /// that it lacks (`starter_lacks`), by file.
    pub lacks: BTreeMap<String, Vec<String>>,
}

impl<'a> StarterFiles<'a> {
    pub fn new(output: &'a Path) -> Self {
        StarterFiles {
            output,
            kept: Vec::new(),
            lacks: BTreeMap::new(),
        }
    }

    /// `<output>/<name>` with `value` as pretty JSON, never over an
    /// existing file (a second import keeps the agent's edits; what the
    /// kept file lacks of `value` is noted).
    pub fn write_new(
        &mut self,
        name: &str,
        value: serde_json::Value,
    ) -> Result<Option<PathBuf>, String> {
        let path = self.output.join(name);
        if path.exists() {
            self.kept.push(name.to_string());
            let lacks = fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .map(|kept| starter_lacks(&kept, &value))
                .unwrap_or_default();
            if !lacks.is_empty() {
                self.lacks.insert(name.to_string(), lacks);
            }
            return Ok(Some(path));
        }
        fs::write(
            &path,
            serde_json::to_string_pretty(&value).map_err(|error| error.to_string())? + "\n",
        )
        .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
        Ok(Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The 2026-12-03 trial: only the USB connectors got an `edge` entry;
    /// the right-angle PMOD sockets stood 1.7 mm inside the edge. A
    /// connector by its reference whose courtyard reaches beyond its pads
    /// on one side gets one by its body (69 % of such stand at the edge on
    /// the designers' boards); a switch of that shape (41 %), a connector
    /// without such a side and an unwired one get none.
    #[test]
    fn a_connector_whose_body_reaches_beyond_its_pads_on_one_side_gets_an_edge_entry() {
        let pads = r#"(pad "1" thru_hole rect (at 0 0) (size 1.7 1.7) (layers "*.Cu") (net 1 "A"))
            (pad "2" thru_hole oval (at 0 2.54) (size 1.7 1.7) (layers "*.Cu") (net 2 "B"))"#;
        let unwired = r#"(pad "1" thru_hole rect (at 0 0) (size 1.7 1.7) (layers "*.Cu"))
            (pad "2" thru_hole oval (at 0 2.54) (size 1.7 1.7) (layers "*.Cu"))"#;
        // The body lies 8.5 mm to the right of the pads; upright it does not.
        let sideways = r#"(fp_rect (start -1.3 -1.3) (end 10.0 3.9) (layer "F.CrtYd"))"#;
        let upright = r#"(fp_rect (start -1.3 -1.3) (end 1.3 3.9) (layer "F.CrtYd"))"#;
        let part = |id: &str, reference: &str, pads: &str, courtyard: &str| {
            format!(
                r#"(footprint "{id}" (layer "F.Cu") (at 0 0)
                  (property "Reference" "{reference}") {pads} {courtyard})"#
            )
        };
        let board = parse(&format!(
            "(kicad_pcb {} {} {} {} {})",
            part(
                "Connector_PinSocket_2.54mm:PinSocket_1x02_P2.54mm_Horizontal",
                "J1",
                pads,
                sideways
            ),
            part(
                "Connector_PinSocket_2.54mm:PinSocket_1x02_P2.54mm_Vertical",
                "J2",
                pads,
                upright
            ),
            part("Button_Switch_THT:SW_Push_Side", "SW1", pads, sideways),
            part(
                "Connector_PinSocket_2.54mm:PinSocket_1x02_P2.54mm_Horizontal",
                "J3",
                unwired,
                sideways
            ),
            part("Connector_USB:USB_C_Receptacle_X", "J4", pads, upright),
        ))
        .unwrap();
        let (edges, report) = edge_entries(&board).unwrap();
        assert_eq!(
            edges,
            [
                serde_json::json!({"part": "J1", "edge": "any", "flush": true, "opening_outwards": true}),
                serde_json::json!({"part": "J4", "edge": "any", "flush": true}),
            ]
        );
        assert_eq!(
            report,
            [
                "J1 (Connector_PinSocket_2.54mm:PinSocket_1x02_P2.54mm_Horizontal; by its body: a connector that reaches beyond its pads on one side)",
                "J4 (Connector_USB:USB_C_Receptacle_X)",
            ]
        );
    }

    #[test]
    fn a_kept_starter_is_told_what_the_new_one_has_that_it_lacks() {
        let kept = json!({"version": 1, "move_all": true, "outline": {"width": 60},
            "edge": [{"part": "J1", "edge": "any", "flush": true}]});
        let new = json!({"version": 1, "move_all": true, "outline": {},
            "edge": [{"part": "J1", "edge": "any", "flush": true},
                     {"part": "J5", "edge": "any", "flush": true, "opening_outwards": true}],
            "near": [{"part": "C1", "pin_of": "U1:3"}]});
        assert_eq!(
            starter_lacks(&kept, &new),
            [
                r#"edge: {"edge":"any","flush":true,"opening_outwards":true,"part":"J5"}"#,
                r#"near: {"part":"C1","pin_of":"U1:3"}"#,
            ]
        );
        // An edited value is the agent's: only what is absent is named.
        assert!(starter_lacks(&new, &new).is_empty());
        assert!(starter_lacks(&kept, &json!({"version": 1, "outline": {}})).is_empty());
    }
}
