// Copyright (C) 2026 Toit contributors.

//! Net classes asked for in the router config (`net_classes`): track width,
//! clearance and via size for named nets. They set the router's rules for
//! those nets and are written into the project's `.kicad_pro`, so KiCad and
//! its DRC use the same rules.

use super::*;
use crate::project_rules::wildcard_match;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KiCadNetClassRequest {
    /// The class's name in the `.kicad_pro` (not empty, not `Default`).
    pub name: String,
    /// Net names or KiCad wildcard patterns (`*`, `?`), with or without the
    /// sheet path's leading `/`, as KiCad shows the names or as the board
    /// spells them (a quote or a backslash escaped: `A\"B`).
    pub nets: Vec<String>,
    /// Track width of the class's nets (unset: what each net had).
    #[serde(default)]
    pub track_width_mm: Option<f64>,
    /// The narrowest track the class's nets may have anywhere, their
    /// neck-downs at narrow pads too: a rule, not a preference. A pad no
    /// track of this width reaches stays open, and the verdict's reason
    /// names it. At most the class's track width (exit 2 otherwise);
    /// written as a custom rule into the result's `.kicad_dru`, so KiCad's
    /// DRC holds it too (unset: the board's `neck_width_mm`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_track_width_mm: Option<f64>,
    /// Clearance of the class's nets (unset: what each net had).
    #[serde(default)]
    pub clearance_mm: Option<f64>,
    /// Via diameter of the class's nets (unset: what each net had).
    #[serde(default)]
    pub via_diameter_mm: Option<f64>,
    /// Via drill of the class's nets (unset: what each net had).
    #[serde(default)]
    pub via_drill_mm: Option<f64>,
}

/// The board's nets (raw names) each class takes; a net goes to the first
/// class naming it, by its spelling in the board or its text (`unescape`).
/// A pattern that matches no net is an error.
fn assign(pcb: &Expr, classes: &[KiCadNetClassRequest]) -> Result<Vec<Vec<String>>, String> {
    let names = NetNames::of(pcb);
    let mut nets = BTreeSet::new();
    for footprint in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("footprint"))
    {
        for pad in footprint
            .children()
            .iter()
            .filter(|child| child.head() == Some("pad"))
        {
            if let Some(net) = node_net(pad) {
                nets.insert(net.to_string());
            }
        }
    }
    let mut taken = BTreeSet::new();
    let mut assigned = Vec::new();
    for class in classes {
        if class.name.is_empty() || class.name == "Default" {
            return Err(format!(
                "net class name {:?} is reserved or empty",
                class.name
            ));
        }
        for value in [
            class.track_width_mm,
            class.min_track_width_mm,
            class.clearance_mm,
            class.via_diameter_mm,
            class.via_drill_mm,
        ] {
            // partial_cmp: NaN is not positive either.
            if value
                .is_some_and(|value| value.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater))
            {
                return Err(format!("net class {}: sizes must be positive", class.name));
            }
        }
        if class.min_track_width_mm.is_some() && class.name.contains(['\'', '"', '\\']) {
            return Err(format!(
                "net class {:?}: min_track_width_mm is written as a custom rule that names the class, so the name may hold no quote and no backslash",
                class.name
            ));
        }
        let mut members = Vec::new();
        for pattern in &class.nets {
            let matched: Vec<&String> = nets
                .iter()
                .filter(|net| {
                    let key = names.normalize(net);
                    [net.as_str(), key].into_iter().any(|name| {
                        wildcard_match(pattern, name) || wildcard_match(pattern, &unescape(name))
                    })
                })
                .collect();
            if matched.is_empty() {
                return Err(format!(
                    "net class {}: {pattern:?} matches no net",
                    class.name
                ));
            }
            for net in matched {
                if taken.insert(net.clone()) {
                    members.push(net.clone());
                }
            }
        }
        assigned.push(members);
    }
    Ok(assigned)
}

/// `config` with the rules of the requested classes' nets replaced.
pub fn with_net_classes(
    config: &KiCadBoardRouterConfig,
    pcb: &Expr,
) -> Result<KiCadBoardRouterConfig, String> {
    let mut config = config.clone();
    let names = NetNames::of(pcb);
    let assigned = assign(pcb, &config.net_classes)?;
    for (class, members) in config.net_classes.clone().iter().zip(assigned) {
        for net in members {
            let key = names.normalize(&net).to_string();
            let mut rules = config
                .connection_rules
                .get(&key)
                .or(config.default_rules.as_ref())
                .cloned()
                .unwrap_or(KiCadConnectionRoutingRules {
                    trace_width_mm: 0.2,
                    clearance_mm: 0.2,
                    via_size_mm: 0.6,
                    via_drill_mm: 0.3,
                });
            rules.trace_width_mm = class.track_width_mm.unwrap_or(rules.trace_width_mm);
            rules.clearance_mm = class.clearance_mm.unwrap_or(rules.clearance_mm);
            rules.via_size_mm = class.via_diameter_mm.unwrap_or(rules.via_size_mm);
            rules.via_drill_mm = class.via_drill_mm.unwrap_or(rules.via_drill_mm);
            // A width the file gives a supply is the supply's width.
            if class.track_width_mm.is_some()
                && let Some(project) = config.project_rules.as_mut()
            {
                project.supply_widths.retain(|supply| supply.net != key);
            }
            if let Some(floor) = class.min_track_width_mm {
                if floor > rules.trace_width_mm + 1.0e-9 {
                    return Err(format!(
                        "net class {}: min_track_width_mm {floor} is above the track width {} of {}{}",
                        class.name,
                        rules.trace_width_mm,
                        unescape(&net),
                        if class.track_width_mm.is_some() {
                            ""
                        } else {
                            " (the class names no track_width_mm, so the net keeps its own)"
                        }
                    ));
                }
                set_width_floor(&mut config, &key, floor);
            }
            config.connection_rules.insert(key, rules);
        }
    }
    Ok(config)
}

/// Holds every track of the net `key` at `floor` or wider, as a custom
/// `track_width` rule of the project with a minimum does
/// (`pcb_router::NetRules::width_floor`), also on a layer where the
/// project's rules allow less.
fn set_width_floor(config: &mut KiCadBoardRouterConfig, key: &str, floor: f64) {
    if let Some(project) = config.project_rules.as_mut() {
        project.class_width_floors.insert(key.to_string(), floor);
    }
    if floor <= config.neck_width_mm.unwrap_or(0.0) {
        return;
    }
    let mut rules = config.net_rules.as_deref().cloned().unwrap_or_default();
    let known = rules.width_floor.entry(key.to_string()).or_insert(floor);
    *known = known.max(floor);
    for bounds in rules.layer_widths.get_mut(key).into_iter().flatten() {
        bounds.min = bounds.min.max(floor);
    }
    config.net_rules = Some(std::sync::Arc::new(rules));
}

/// How the name of the custom rule starts that holds a class's
/// `min_track_width_mm` in the project; the class's name follows.
pub(crate) const FLOOR_RULE: &str = "pcb-maker min_track_width ";

/// Writes the classes' `min_track_width_mm` into the project's custom rules
/// (`<directory>/<board_id>.kicad_dru`), a rule a class on a line of its
/// own; a rule of ours for one of `classes` that was there is replaced.
/// KiCad takes the last rule that matches: ours stand last, over a fab's
/// general minimum, but ahead of the project's where one of those sets a
/// track width of its own (an opt, a maximum, a larger minimum), which
/// then holds in KiCad's DRC as before. No rule for a minimum the board
/// setup (`board_minimum`) holds already: KiCad would take the rule's.
fn write_width_floors(
    directory: &Path,
    board_id: &str,
    classes: &[KiCadNetClassRequest],
    board_minimum: f64,
) -> Result<(), String> {
    let path = directory.join(format!("{board_id}.kicad_dru"));
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("failed to read {}: {error}", path.display())),
    };
    let start = |class: &KiCadNetClassRequest| format!("(rule \"{FLOOR_RULE}{}\" ", class.name);
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| !classes.iter().any(|class| line.starts_with(&start(class))))
        .collect();
    let floors: Vec<(f64, String)> = classes
        .iter()
        .filter_map(|class| Some((class, class.min_track_width_mm?)))
        .filter(|(_, floor)| *floor > board_minimum + 1.0e-9)
        .map(|(class, floor)| {
            let rule = format!(
                "{}(condition \"A.hasNetclass('{}')\") (constraint track_width (min {floor}mm)))",
                start(class),
                class.name,
            );
            (floor, rule)
        })
        .collect();
    if floors.is_empty() && kept.len() == text.lines().count() {
        return Ok(());
    }
    let least = floors
        .iter()
        .map(|(floor, _)| *floor)
        .fold(f64::INFINITY, f64::min);
    let mut lines: Vec<String> = kept.iter().map(|line| line.to_string()).collect();
    let own_widths = crate::project_rules::sets_track_widths(&kept.join("\n"), least);
    let rules = floors.into_iter().map(|(_, rule)| rule);
    match lines
        .iter()
        .position(|line| line.trim_start().starts_with("(version"))
    {
        // Right after the `(version ...)` form, which KiCad wants first (a
        // rule may follow on its line).
        Some(at) if own_widths => {
            let end = lines[at].find(')').map_or(lines[at].len(), |end| end + 1);
            let rest = lines[at].split_off(end);
            let rest = (!rest.trim().is_empty()).then_some(rest);
            lines.splice(at + 1..at + 1, rules.chain(rest));
        }
        Some(_) => lines.extend(rules),
        None => {
            lines.insert(0, "(version 1)".into());
            lines.extend(rules);
        }
    }
    fs::write(&path, lines.join("\n") + "\n")
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

/// Writes the classes into `<directory>/<board_id>.kicad_pro` (created if
/// missing): each class with the exact names of its nets as patterns, ahead
/// of the project's own classes; their `min_track_width_mm` into the
/// `.kicad_dru` beside it (`write_width_floors`).
pub fn write_net_classes(
    directory: &Path,
    board_id: &str,
    pcb: &Expr,
    classes: &[KiCadNetClassRequest],
) -> Result<(), String> {
    let assigned = assign(pcb, classes)?;
    let path = directory.join(format!("{board_id}.kicad_pro"));
    let mut project: serde_json::Value = match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|error| format!("failed to parse {}: {error}", path.display()))?,
        Err(_) => {
            serde_json::json!({"meta": {"filename": format!("{board_id}.kicad_pro"), "version": 1}})
        }
    };
    let board_minimum = crate::project_rules::board_minimum_track_width(&project);
    write_width_floors(directory, board_id, classes, board_minimum)?;
    if !project["net_settings"].is_object() {
        project["net_settings"] = serde_json::json!({"meta": {"version": 3}});
    }
    let settings = &mut project["net_settings"];
    let mut existing: Vec<serde_json::Value> =
        settings["classes"].as_array().cloned().unwrap_or_default();
    existing.retain(|entry| {
        !classes
            .iter()
            .any(|class| entry["name"] == class.name.as_str())
    });
    let template = existing
        .iter()
        .find(|entry| entry["name"] == "Default")
        .cloned()
        .unwrap_or_else(|| {
            serde_json::json!({
                "name": "Default", "clearance": 0.2, "track_width": 0.2, "via_diameter": 0.6, "via_drill": 0.3,
                "microvia_diameter": 0.3, "microvia_drill": 0.1, "diff_pair_gap": 0.25, "diff_pair_via_gap": 0.25,
                "diff_pair_width": 0.2, "bus_width": 12, "wire_width": 6, "line_style": 0,
                "pcb_color": "rgba(0, 0, 0, 0.000)", "schematic_color": "rgba(0, 0, 0, 0.000)",
                "priority": 2147483647
            })
        });
    if !existing.iter().any(|entry| entry["name"] == "Default") {
        existing.push(template.clone());
    }
    // Ours first: KiCad takes a net's rules from its highest-priority class
    // (the smallest number).
    for entry in existing
        .iter_mut()
        .filter(|entry| entry["name"] != "Default")
    {
        if let Some(priority) = entry["priority"].as_i64() {
            entry["priority"] = (priority + classes.len() as i64).into();
        }
    }
    let mut result = Vec::new();
    for (index, class) in classes.iter().enumerate() {
        let mut entry = template.clone();
        entry["name"] = class.name.clone().into();
        entry["priority"] = (index as i64).into();
        for (key, value) in [
            ("track_width", class.track_width_mm),
            ("clearance", class.clearance_mm),
            ("via_diameter", class.via_diameter_mm),
            ("via_drill", class.via_drill_mm),
        ] {
            if let Some(value) = value {
                entry[key] = value.into();
            }
        }
        result.push(entry);
    }
    result.extend(existing);
    settings["classes"] = result.into();
    let mut patterns: Vec<serde_json::Value> = settings["netclass_patterns"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    patterns.retain(|entry| {
        !classes
            .iter()
            .any(|class| entry["netclass"] == class.name.as_str())
    });
    let mut ours = Vec::new();
    for (class, members) in classes.iter().zip(assigned) {
        for net in members {
            // KiCad matches the patterns with the nets' text.
            ours.push(serde_json::json!({"netclass": class.name, "pattern": unescape(&net)}));
        }
    }
    ours.extend(patterns);
    settings["netclass_patterns"] = ours.into();
    fs::write(
        &path,
        serde_json::to_string_pretty(&project).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = r#"(kicad_pcb (footprint "J" (layer "F.Cu") (at 0 0)
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "/VBUS"))
        (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu") (net "GND"))
        (pad "3" smd rect (at 2 0) (size 1 1) (layers "F.Cu") (net "/SDA"))))"#;

    fn classes(json: &str) -> Vec<KiCadNetClassRequest> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn classes_set_the_rules_of_their_nets() {
        let pcb = parse(BOARD).unwrap();
        let config = KiCadBoardRouterConfig {
            default_rules: Some(KiCadConnectionRoutingRules {
                trace_width_mm: 0.2,
                clearance_mm: 0.2,
                via_size_mm: 0.6,
                via_drill_mm: 0.3,
            }),
            net_classes: classes(
                r#"[{"name": "Power", "nets": ["VBUS", "GND"], "track_width_mm": 0.5, "clearance_mm": 0.3},
                    {"name": "Thin", "nets": ["*"], "track_width_mm": 0.15}]"#,
            ),
            ..KiCadBoardRouterConfig::default()
        };
        let config = with_net_classes(&config, &pcb).unwrap();
        let rules = |net: &str| config.connection_rules[net].clone();
        assert_eq!(
            (rules("VBUS").trace_width_mm, rules("VBUS").clearance_mm),
            (0.5, 0.3)
        );
        assert_eq!(rules("GND").via_size_mm, 0.6);
        // The first class naming a net wins.
        assert_eq!(
            (rules("SDA").trace_width_mm, rules("SDA").clearance_mm),
            (0.15, 0.2)
        );
        for bad in [
            r#"[{"name": "Power", "nets": ["VCC"]}]"#,
            r#"[{"name": "Default", "nets": ["GND"]}]"#,
            r#"[{"name": "Power", "nets": ["GND"], "track_width_mm": 0}]"#,
        ] {
            let config = KiCadBoardRouterConfig {
                net_classes: classes(bad),
                ..KiCadBoardRouterConfig::default()
            };
            assert!(
                with_net_classes(&config, &pcb).is_err(),
                "{bad} was accepted"
            );
        }
    }

    #[test]
    fn a_class_with_a_minimum_width_floors_its_nets_and_kicads_rules() {
        let pcb = parse(BOARD).unwrap();
        let base = KiCadBoardRouterConfig {
            default_rules: Some(KiCadConnectionRoutingRules {
                trace_width_mm: 0.2,
                clearance_mm: 0.2,
                via_size_mm: 0.6,
                via_drill_mm: 0.3,
            }),
            neck_width_mm: Some(0.127),
            ..KiCadBoardRouterConfig::default()
        };
        let with = |json: &str| {
            with_net_classes(
                &KiCadBoardRouterConfig {
                    net_classes: classes(json),
                    ..base.clone()
                },
                &pcb,
            )
        };
        let power = r#"[{"name": "Power", "nets": ["VBUS", "GND"], "track_width_mm": 0.5, "min_track_width_mm": 0.3}]"#;
        let config = with(power).unwrap();
        assert_eq!(config.net_width_floor("VBUS"), 0.3);
        assert_eq!(config.net_width_floor("SDA"), 0.0);
        // A minimum above the class's width, or above the width a net keeps
        // where the class names none, is an error.
        let above = r#"[{"name": "Power", "nets": ["GND"], "track_width_mm": 0.5, "min_track_width_mm": 0.6}]"#;
        let error = with(above).unwrap_err();
        assert!(
            error.contains("min_track_width_mm 0.6 is above the track width 0.5 of GND"),
            "{error}"
        );
        let own = r#"[{"name": "Power", "nets": ["GND"], "min_track_width_mm": 0.3}]"#;
        assert!(with(own).unwrap_err().contains("above the track width 0.2"));
        assert!(with(r#"[{"name": "It's", "nets": ["GND"], "min_track_width_mm": 0.1}]"#).is_err());

        // The rule goes behind the project's own minimum and ahead of a
        // width of the project's, once however often it is written, and
        // goes when the class drops it.
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-width-floor-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let dru = directory.join("board.kicad_dru");
        let rule = "(rule \"pcb-maker min_track_width Power\" (condition \"A.hasNetclass('Power')\") (constraint track_width (min 0.3mm)))";
        let written = |text: &str| {
            fs::write(&dru, text).unwrap();
            for _ in 0..2 {
                write_net_classes(&directory, "board", &pcb, &classes(power)).unwrap();
            }
            fs::read_to_string(&dru).unwrap()
        };
        let impedance = "(rule usb (constraint track_width (opt 0.16mm)))";
        assert_eq!(
            written(&format!("(version 1) {impedance}\n")),
            format!("(version 1)\n{rule}\n {impedance}\n")
        );
        let own = "(version 1)\n# ours\n(rule fab (constraint track_width (min 0.1mm)))\n";
        assert_eq!(written(own), format!("{own}{rule}\n"));
        // Read back as the project's rules, it holds the same nets.
        let board = BOARD.replace(
            "(kicad_pcb ",
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal)) "#,
        );
        fs::write(directory.join("board.kicad_pcb"), board).unwrap();
        let read = crate::resolve_project_rules(
            &directory.join("board.kicad_pro"),
            &directory.join("board.kicad_pcb"),
        )
        .unwrap();
        let report = read.project_rules.as_ref().unwrap();
        assert_eq!(
            read.net_width_floor("GND"),
            0.3,
            "{:?} {:?}",
            report.custom_rules,
            report.custom_rules_error
        );
        let floors = &read.project_rules.as_ref().unwrap().class_width_floors;
        assert_eq!(floors.keys().collect::<Vec<_>>(), ["GND", "VBUS"]);
        let plain = r#"[{"name": "Power", "nets": ["VBUS", "GND"], "track_width_mm": 0.5}]"#;
        write_net_classes(&directory, "board", &pcb, &classes(plain)).unwrap();
        assert_eq!(fs::read_to_string(&dru).unwrap(), own);
        fs::remove_file(&dru).unwrap();
        write_net_classes(&directory, "board", &pcb, &classes(plain)).unwrap();
        assert!(!dru.exists());
        // KiCad's default minimum is 0.2 mm: a rule of 0.15 would lower it.
        let low = r#"[{"name": "Power", "nets": ["GND"], "track_width_mm": 0.5, "min_track_width_mm": 0.15}]"#;
        write_net_classes(&directory, "board", &pcb, &classes(low)).unwrap();
        assert!(!dru.exists());
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn classes_are_written_into_the_project_ahead_of_its_own() {
        let directory =
            std::env::temp_dir().join(format!("pcb-maker-net-classes-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("board.kicad_pro"),
            r#"{"net_settings": {"classes": [{"name": "Default", "track_width": 0.25, "priority": 2147483647},
                {"name": "Old", "track_width": 1.0, "priority": 0}],
                "netclass_patterns": [{"netclass": "Old", "pattern": "GND"}]}}"#,
        )
        .unwrap();
        let pcb = parse(BOARD).unwrap();
        write_net_classes(
            &directory,
            "board",
            &pcb,
            &classes(r#"[{"name": "Power", "nets": ["VBUS", "GND"], "track_width_mm": 0.5}]"#),
        )
        .unwrap();
        let project: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(directory.join("board.kicad_pro")).unwrap())
                .unwrap();
        fs::remove_dir_all(&directory).unwrap();
        let classes = project["net_settings"]["classes"].as_array().unwrap();
        let power = classes
            .iter()
            .find(|class| class["name"] == "Power")
            .unwrap();
        assert_eq!(
            (power["track_width"].as_f64(), power["priority"].as_i64()),
            (Some(0.5), Some(0))
        );
        let old = classes.iter().find(|class| class["name"] == "Old").unwrap();
        assert_eq!(old["priority"].as_i64(), Some(1));
        let patterns = &project["net_settings"]["netclass_patterns"];
        assert_eq!(
            patterns[0],
            serde_json::json!({"netclass": "Power", "pattern": "/VBUS"})
        );
        assert_eq!(
            patterns[1],
            serde_json::json!({"netclass": "Power", "pattern": "GND"})
        );
        assert_eq!(patterns[2]["netclass"], "Old");
    }

    #[test]
    fn a_class_takes_a_net_by_its_text_or_its_spelling_and_writes_the_text() {
        // `A\"B` in the board is `A"B` as KiCad shows it and matches
        // `.kicad_pro` patterns.
        let pcb = parse(
            r#"(kicad_pcb (footprint "J" (layer "F.Cu") (at 0 0)
            (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "A\"B"))
            (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu") (net "/C\\D"))))"#,
        )
        .unwrap();
        for nets in [r#"["A\"B", "C\\D"]"#, r#"["A\\\"B", "/C\\\\D"]"#] {
            let request = format!(r#"[{{"name": "Q", "nets": {nets}, "track_width_mm": 0.5}}]"#);
            let assigned = assign(&pcb, &classes(&request)).unwrap();
            assert_eq!(
                assigned,
                [vec![r#"A\"B"#.to_string(), r"/C\\D".to_string()]]
            );
        }
        let directory = std::env::temp_dir().join(format!(
            "pcb-maker-net-classes-escapes-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        write_net_classes(
            &directory,
            "board",
            &pcb,
            &classes(r#"[{"name": "Q", "nets": ["*"], "track_width_mm": 0.5}]"#),
        )
        .unwrap();
        let project: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(directory.join("board.kicad_pro")).unwrap())
                .unwrap();
        fs::remove_dir_all(&directory).unwrap();
        let patterns: Vec<&str> = project["net_settings"]["netclass_patterns"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|entry| entry["pattern"].as_str())
            .collect();
        assert_eq!(patterns, [r"/C\D", r#"A"B"#]);
    }
}
