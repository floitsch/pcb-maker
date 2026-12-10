// Copyright (C) 2026 Florian Loitsch.

//! One name for a missing connection, whatever KiCad's run named.
//!
//! KiCad's DRC reports a missing connection as an edge of its ratsnest
//! between two anchor points and names, per point, one of the copper
//! items that have an anchor there: a pad (its centre), a via (its
//! centre) or a track (either end). Where several items of the net meet
//! in the point (a track that ends in a pad's centre, a via under two
//! track ends) the item it names changes from run to run on the same
//! board bytes (KiCad 10.0.8: seven different sets of names in eight
//! checks of one board with five missing connections; the anchor points,
//! the count and every violation were equal). Everything that reads the
//! names inherits the choice: a repair that compares the report before
//! and after its copper refused or accepted the same copper by it, and
//! the same binary wrote two boards from one input (Miniboard,
//! 2026-12-10).
//!
//! `canonical_open_witnesses` rewrites a fresh report before anything
//! reads or caches it. For an unconnected item whose two items are both
//! pads, vias or tracks of one net of the checked board:
//!
//! - each named item stands for its piece: the net's items joined through
//!   anchors in one point on a common copper layer (`pieces`);
//! - the anchor points are the closest pair between the two pieces (the
//!   ratsnest joins two pieces of copper by their nearest anchors, so the
//!   pair KiCad meant is a closest one; where two pairs are equally far,
//!   two parallel stubs, KiCad takes either, and the pair with the
//!   smallest point is taken here);
//! - each side names, among its piece's items with an anchor in its
//!   point, a pad before a via before a track, the smallest UUID within a
//!   kind.
//!
//! The new item's `uuid`, `description` and `pos` are written as KiCad
//! writes them (30 516 items of 305 boards of the night of 2026-12-10
//! compared equal: the ignored test `texts_match_kicads_reports`), so a
//! reader cannot tell the choice from one KiCad made. What stays as KiCad
//! wrote it: an unconnected item with a zone, a teardrop or a graphic
//! shape on a side (KiCad moves an edge's end onto a zone when the item
//! it picked touches the fill, so the same open reads `Zone` in one check
//! and `Via` in the next; the fill is not known here), items whose UUID
//! the board holds twice or not at all, and a point whose items have no
//! text here (an arc, a blind or micro via, a surface pad on several
//! copper layers).

use pcb_kicad_file::kicad_nets::{footprint_reference, footprint_uuid, item_net, net_codes};
use pcb_kicad_file::kicad_sexpr::{Expr, form_at, form_xy, unescape};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A point in KiCad's integer nanometres.
type Point = [i64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Pad,
    Via,
    Track,
}

#[derive(Debug)]
struct Item {
    kind: Kind,
    uuid: String,
    net: String,
    anchors: Vec<Point>,
    /// The copper layers by name; `None` is every copper layer.
    layers: Option<Vec<String>>,
    /// KiCad's text and position for the item, when known.
    described: Option<(String, [f64; 2])>,
}

impl Item {
    fn shares_layer(&self, other: &Item) -> bool {
        match (&self.layers, &other.layers) {
            (Some(left), Some(right)) => left.iter().any(|layer| right.contains(layer)),
            _ => true,
        }
    }
}

fn nanometres(point: [f64; 2]) -> Point {
    [
        (point[0] * 1e6).round() as i64,
        (point[1] * 1e6).round() as i64,
    ]
}

/// The names KiCad prints for the board's layers: a layer's own name
/// unless the board gives it a user name.
fn layer_names(board: &Expr) -> BTreeMap<String, String> {
    board
        .child("layers")
        .into_iter()
        .flat_map(Expr::children)
        .filter_map(|layer| {
            let fields = layer.children();
            let name = fields.get(1)?.atom()?;
            let shown = fields.get(3).and_then(Expr::atom).unwrap_or(name);
            Some((name.to_owned(), shown.to_owned()))
        })
        .collect()
}

/// A board's net name as KiCad prints it: the file's backslash escapes
/// and KiCad's brace escapes (`{slash}`) undone.
fn printed(net: &str) -> String {
    const BRACES: [(&str, &str); 13] = [
        ("{dblquote}", "\""),
        ("{quote}", "'"),
        ("{lt}", "<"),
        ("{gt}", ">"),
        ("{backslash}", "\\"),
        ("{slash}", "/"),
        ("{bar}", "|"),
        ("{comma}", ","),
        ("{colon}", ":"),
        ("{space}", " "),
        ("{dollar}", "$"),
        ("{tab}", "\t"),
        ("{return}", "\n"),
    ];
    let mut text = unescape(net).into_owned();
    if text.contains('{') {
        for (escape, character) in BRACES {
            text = text.replace(escape, character);
        }
        text = text.replace("{brace}", "{");
    }
    text
}

fn copper(layer: &str) -> bool {
    layer.ends_with(".Cu")
}

struct Board<'a> {
    codes: BTreeMap<String, String>,
    names: BTreeMap<String, String>,
    items: Vec<Item>,
    board: &'a Expr,
}

impl<'a> Board<'a> {
    fn shown(&self, layer: &str) -> String {
        self.names.get(layer).cloned().unwrap_or(layer.to_owned())
    }

    fn net(&self, item: &Expr) -> Option<String> {
        item_net(item, &self.codes)
            .filter(|net| !net.is_empty())
            .map(str::to_owned)
    }

    fn track(&self, item: &Expr) -> Option<Item> {
        let net = self.net(item)?;
        let start = form_xy(item, "start").ok()?;
        let end = form_xy(item, "end").ok()?;
        let layer = item.child("layer")?.children().get(1)?.atom()?;
        let arc = item.head() == Some("arc");
        let (a, b) = (nanometres(start), nanometres(end));
        // KiCad prints a length in millimetres with four decimals.
        let length = (((a[0] - b[0]) as f64).hypot((a[1] - b[1]) as f64)) / 1e6;
        let described = (!arc).then(|| {
            (
                format!(
                    "Track [{}] on {}, length {length:.4} mm",
                    printed(&net),
                    self.shown(layer)
                ),
                start,
            )
        });
        Some(Item {
            kind: Kind::Track,
            uuid: footprint_uuid(item)?.to_ascii_lowercase(),
            net,
            anchors: vec![a, b],
            layers: Some(vec![layer.to_owned()]),
            described,
        })
    }

    fn via(&self, item: &Expr) -> Option<Item> {
        let net = self.net(item)?;
        let at = form_xy(item, "at").ok()?;
        let layers: Vec<&str> = item
            .child("layers")?
            .children()
            .iter()
            .skip(1)
            .filter_map(Expr::atom)
            .collect();
        let through = !item
            .children()
            .iter()
            .any(|field| matches!(field.atom(), Some("blind" | "micro" | "buried")));
        let described = match (through, layers.as_slice()) {
            (true, [top, bottom]) => Some((
                format!(
                    "Via [{}] on {} - {}",
                    printed(&net),
                    self.shown(top),
                    self.shown(bottom)
                ),
                at,
            )),
            _ => None,
        };
        Some(Item {
            kind: Kind::Via,
            uuid: footprint_uuid(item)?.to_ascii_lowercase(),
            net,
            anchors: vec![nanometres(at)],
            // A through via is on every copper layer; another via's span
            // is not read here, and it is never chosen (no text).
            layers: None,
            described,
        })
    }

    fn pad(&self, footprint: &Expr, pad: &Expr) -> Option<Item> {
        let net = self.net(pad)?;
        let [x, y, angle] = form_at(footprint).ok()?;
        let offset = form_xy(pad, "at").ok()?;
        // KiCad turns a footprint's pads clockwise in file coordinates.
        let turned = pcb_kicad_file::geometry::rotate_vector(offset, -angle);
        let position = [x + turned[0], y + turned[1]];
        let fields = pad.children();
        let number = fields.get(1)?.atom()?;
        let kind = fields.get(2)?.atom()?;
        let layers: Vec<&str> = pad
            .child("layers")?
            .children()
            .iter()
            .skip(1)
            .filter_map(Expr::atom)
            .collect();
        let every = layers.contains(&"*.Cu");
        let on: Vec<String> = layers
            .iter()
            .filter(|layer| copper(layer) && !layer.contains('*'))
            .map(|layer| (*layer).to_owned())
            .collect();
        let reference = footprint_reference(footprint).unwrap_or_default();
        let name = format!("[{}]", printed(&net));
        let numbered = if number.is_empty() {
            name
        } else {
            format!("{number} {name}")
        };
        let text = match (kind, every, on.as_slice()) {
            ("thru_hole", _, _) => Some(format!("PTH pad {numbered} of {reference}")),
            ("smd" | "connect", false, [layer]) => Some(format!(
                "Pad {numbered} of {reference} on {}",
                self.shown(layer)
            )),
            _ => None,
        };
        Some(Item {
            kind: Kind::Pad,
            uuid: footprint_uuid(pad)?.to_ascii_lowercase(),
            net,
            anchors: vec![nanometres(position)],
            layers: (!every && kind != "thru_hole").then_some(on),
            described: text.map(|text| {
                (
                    text,
                    [
                        (position[0] * 1e6).round() / 1e6,
                        (position[1] * 1e6).round() / 1e6,
                    ],
                )
            }),
        })
    }

    fn read(board: &'a Expr) -> Board<'a> {
        let mut read = Board {
            codes: net_codes(board),
            names: layer_names(board),
            items: Vec::new(),
            board,
        };
        let mut items = Vec::new();
        for item in read.board.children() {
            match item.head() {
                Some("segment" | "arc") => items.extend(read.track(item)),
                Some("via") => items.extend(read.via(item)),
                Some("footprint") => {
                    for pad in item.children() {
                        if pad.head() == Some("pad") {
                            items.extend(read.pad(item, pad));
                        }
                    }
                }
                _ => {}
            }
        }
        // A UUID that anything else of the board carries too (a copied
        // footprint's pads and graphics) is no identity: KiCad may mean
        // the other item.
        let mut uses = BTreeMap::<String, usize>::new();
        count_uuids(board, &mut uses);
        items.retain(|item| uses.get(&item.uuid) == Some(&1));
        read.items = items;
        read
    }
}

fn count_uuids(node: &Expr, uses: &mut BTreeMap<String, usize>) {
    for child in node.children() {
        if matches!(child.head(), Some("uuid" | "tstamp")) {
            if let Some(uuid) = child.children().get(1).and_then(Expr::atom) {
                *uses.entry(uuid.to_ascii_lowercase()).or_default() += 1;
            }
        } else if matches!(child, Expr::List(_)) {
            count_uuids(child, uses);
        }
    }
}

/// The most anchor pairs compared for one missing connection; two pieces
/// with more between them are compared by the named items' own anchors.
const PAIRS: usize = 1_000_000;

/// The pieces of copper that the file's anchors join: items of one net
/// with an anchor in one point and a copper layer in common are of one
/// piece. (A subset of KiCad's connectivity: copper that only overlaps,
/// and zones, join nothing here.) Returns each item's piece and each
/// piece's anchors, sorted.
fn pieces(
    items: &[Item],
    at: &BTreeMap<(&str, Point), Vec<usize>>,
) -> (Vec<usize>, BTreeMap<usize, Vec<Point>>) {
    fn root(parent: &mut [usize], mut index: usize) -> usize {
        while parent[index] != index {
            parent[index] = parent[parent[index]];
            index = parent[index];
        }
        index
    }
    let mut parent: Vec<usize> = (0..items.len()).collect();
    for here in at.values() {
        for (position, &left) in here.iter().enumerate() {
            for &right in &here[position + 1..] {
                if items[left].shares_layer(&items[right]) {
                    let (a, b) = (root(&mut parent, left), root(&mut parent, right));
                    parent[a.max(b)] = a.min(b);
                }
            }
        }
    }
    let piece: Vec<usize> = (0..items.len())
        .map(|index| root(&mut parent, index))
        .collect();
    let mut anchors = BTreeMap::<usize, Vec<Point>>::new();
    for (index, item) in items.iter().enumerate() {
        anchors
            .entry(piece[index])
            .or_default()
            .extend(&item.anchors);
    }
    for points in anchors.values_mut() {
        points.sort_unstable();
        points.dedup();
    }
    (piece, anchors)
}

/// The closest pair of `left` and `right`; among equal distances the
/// pair with the smallest point, whichever side holds it.
fn closest(left: &[Point], right: &[Point]) -> Option<(Point, Point)> {
    left.iter()
        .flat_map(|p| right.iter().map(move |q| (*p, *q)))
        .min_by_key(|(p, q)| {
            let (dx, dy) = ((p[0] - q[0]) as i128, (p[1] - q[1]) as i128);
            (dx * dx + dy * dy, *p.min(q), *p.max(q))
        })
}

/// Rewrites the unconnected items of `report`, KiCad's DRC of `board`, to
/// name the same items for the same missing connection whatever KiCad's
/// run named (see the module's text). Returns how many item entries
/// changed.
pub fn canonical_open_witnesses(board: &Expr, report: &mut Value) -> usize {
    if report["coordinate_units"] != "mm" {
        return 0;
    }
    let read = Board::read(board);
    let items = &read.items;
    let mut by_uuid = BTreeMap::new();
    let mut at = BTreeMap::<(&str, Point), Vec<usize>>::new();
    for (index, item) in items.iter().enumerate() {
        by_uuid.insert(item.uuid.as_str(), index);
        for anchor in &item.anchors {
            let list = at.entry((item.net.as_str(), *anchor)).or_default();
            if !list.contains(&index) {
                list.push(index);
            }
        }
    }
    let (piece, anchors) = pieces(items, &at);
    // The item named for a piece's anchor point, if any has a text.
    let chosen = |of: usize, point: Point| {
        at[&(items[of].net.as_str(), point)]
            .iter()
            .copied()
            .filter(|&index| piece[index] == piece[of] && items[index].described.is_some())
            .min_by_key(|&index| (items[index].kind, &items[index].uuid))
    };
    let Some(findings) = report["unconnected_items"].as_array_mut() else {
        return 0;
    };
    let mut changed = 0;
    for finding in findings {
        let Some([left, right]) = finding["items"].as_array().map(Vec::as_slice) else {
            continue;
        };
        let index = |item: &Value| {
            by_uuid
                .get(item["uuid"].as_str()?.to_ascii_lowercase().as_str())
                .copied()
        };
        let (Some(a), Some(b)) = (index(left), index(right)) else {
            continue;
        };
        if piece[a] == piece[b] || items[a].net != items[b].net {
            continue;
        }
        let (whole_a, whole_b) = (&anchors[&piece[a]], &anchors[&piece[b]]);
        let pair = if whole_a.len().saturating_mul(whole_b.len()) <= PAIRS {
            closest(whole_a, whole_b)
        } else {
            closest(&items[a].anchors, &items[b].anchors)
        };
        let Some((p, q)) = pair else {
            continue;
        };
        let entries = finding["items"].as_array_mut().expect("two items");
        for (entry, (named, point)) in entries.iter_mut().zip([(a, p), (b, q)]) {
            let Some(now) = chosen(named, point).filter(|now| *now != named) else {
                continue;
            };
            let (text, position) = items[now].described.as_ref().expect("a chosen item's text");
            entry["uuid"] = json!(items[now].uuid);
            entry["description"] = json!(text);
            entry["pos"] = json!({"x": position[0], "y": position[1]});
            changed += 1;
        }
    }
    changed
}

/// The net of a missing connection, read from KiCad's texts of its two
/// items: every copper item's text carries its net in brackets (`Pad 2
/// [ROW] of KEY1 on F.Cu`, `Zone [GND] on F.Cu and B.Cu, priority 0`).
/// A net's name may hold brackets itself, so each text gives every
/// reading from its first `[` to one of its `]`, and the net is the
/// longest reading the two texts share. `None` when the finding has not
/// two items or they share none.
pub fn open_net(finding: &Value) -> Option<&str> {
    fn readings(text: &str) -> impl Iterator<Item = &str> {
        let inner = text.find('[').map_or("", |start| &text[start + 1..]);
        inner
            .match_indices(']')
            .map(move |(end, _)| &inner[..end])
            .filter(|net| !net.is_empty())
    }
    let [left, right] = finding["items"].as_array()?.as_slice() else {
        return None;
    };
    let (left, right) = (
        left["description"].as_str()?,
        right["description"].as_str()?,
    );
    readings(left)
        .filter(|net| readings(right).any(|other| other == *net))
        .last()
}

/// What a missing connection means, whatever items KiCad named for it:
/// the finding without its items, with its net. KiCad reports one
/// missing connection per pair of a net's pieces that its ratsnest still
/// joins, so a net in n pieces has n - 1 of them, and which items stand
/// for a piece is KiCad's choice per check (any item of the anchor
/// point; a zone when the item touches its fill). Two checks say the
/// same about a net's connections exactly when they hold these keys
/// equally often. `None` where the net cannot be read (`open_net`): such
/// a finding is compared whole.
pub fn open_meaning(finding: &Value) -> Option<Value> {
    let net = open_net(finding)?;
    let mut meaning = finding.clone();
    let fields = meaning.as_object_mut()?;
    fields.remove("items");
    fields.insert("net".into(), json!(net));
    Some(meaning)
}

/// How often `report` holds each missing connection, by its meaning
/// (`open_meaning`); one whose net cannot be read counts as the whole
/// finding, its items in one order.
pub fn open_meanings(report: &Value) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for finding in report["unconnected_items"].as_array().into_iter().flatten() {
        let mut finding = open_meaning(finding).unwrap_or_else(|| finding.clone());
        if let Some(items) = finding["items"].as_array_mut() {
            items.sort_by_cached_key(Value::to_string);
        }
        *counts.entry(finding.to_string()).or_default() += 1;
    }
    counts
}

/// KiCad's text and position for every item this module can name, by
/// UUID: what a check of the texts against KiCad's own reports reads.
pub fn described_items(board: &Expr) -> BTreeMap<String, (String, [f64; 2])> {
    Board::read(board)
        .items
        .into_iter()
        .filter_map(|item| Some((item.uuid, item.described?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcb_kicad_file::kicad_sexpr::parse;

    fn board() -> Expr {
        parse(
            r#"(kicad_pcb
            (layers (0 "F.Cu" signal) (2 "B.Cu" signal "Bottom"))
            (footprint "SW" (layer "F.Cu") (at 10 20 90)
                (property "Reference" "KEY1")
                (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu" "F.Mask") (net "ROW") (uuid "0c")))
            (footprint "J" (layer "F.Cu") (at 30 20)
                (property "Reference" "J1")
                (pad "1" thru_hole circle (at 0 0) (size 1 1) (drill 0.5) (layers "*.Cu" "*.Mask") (net "ROW") (uuid "0d")))
            (segment (start 9 19) (end 10 19) (width 0.2) (layer "F.Cu") (net "ROW") (uuid "0b"))
            (segment (start 10 19) (end 10 17) (width 0.2) (layer "F.Cu") (net "ROW") (uuid "0a"))
            (segment (start 30 20) (end 28 20) (width 0.2) (layer "B.Cu") (net "ROW") (uuid "0e"))
            (segment (start 28 20) (end 27 20) (width 0.2) (layer "B.Cu") (net "ROW") (uuid "0f"))
            (via (at 27 20) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net "ROW") (uuid "10"))
            (segment (start 27 20) (end 27 21) (width 0.2) (layer "F.Cu") (net "ROW") (uuid "11"))
            (segment (start 50 50) (end 51 50) (width 0.2) (layer "F.Cu") (net "ROW") (uuid "12"))
            (zone (net "ROW") (layer "F.Cu") (uuid "20")))"#,
        )
        .unwrap()
    }

    fn open(left: &str, right: &str) -> Value {
        let item =
            |uuid: &str| json!({"uuid": uuid, "description": uuid, "pos": {"x": 0.0, "y": 0.0}});
        json!({"type": "unconnected_items", "severity": "error", "items": [item(left), item(right)]})
    }

    fn report(opens: Vec<Value>) -> Value {
        json!({"coordinate_units": "mm", "violations": [], "unconnected_items": opens})
    }

    fn names(report: &Value) -> Vec<[String; 2]> {
        report["unconnected_items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|finding| {
                [0, 1].map(|side| finding["items"][side]["uuid"].as_str().unwrap().to_owned())
            })
            .collect()
    }

    #[test]
    fn every_item_of_an_anchor_point_gives_the_same_name() {
        // The pad KEY1:2 lies at (10, 19): 10 + 0, 20 - 1 after the
        // footprint's quarter turn. The tracks 0a and 0b end there. On
        // the other side the tracks 0f and 11 end in the via 10, the
        // piece's nearest point.
        let mut seen = Vec::new();
        for left in ["0c", "0b", "0a"] {
            for right in ["10", "0f", "11", "0e", "0d"] {
                let mut report = report(vec![open(left, right)]);
                canonical_open_witnesses(&board(), &mut report);
                seen.push(names(&report));
            }
        }
        assert!(seen.iter().all(|names| names == &seen[0]), "{seen:?}");
        assert_eq!(seen[0], [["0c".to_string(), "10".to_string()]]);
    }

    #[test]
    fn the_chosen_item_is_written_as_kicad_writes_it() {
        let mut report = report(vec![open("0a", "11")]);
        assert_eq!(canonical_open_witnesses(&board(), &mut report), 2);
        let items = &report["unconnected_items"][0]["items"];
        assert_eq!(items[0]["description"], "Pad 2 [ROW] of KEY1 on F.Cu");
        assert_eq!(items[0]["pos"], json!({"x": 10.0, "y": 19.0}));
        // The track 11 starts in the via: the via is named, with the
        // bottom layer's user name.
        assert_eq!(items[1]["uuid"], "10");
        assert_eq!(items[1]["description"], "Via [ROW] on F.Cu - Bottom");
        let described = described_items(&board());
        assert_eq!(described["0d"].0, "PTH pad 1 [ROW] of J1");
        assert_eq!(described["0f"].0, "Track [ROW] on Bottom, length 1.0000 mm");
        assert_eq!(described["0f"].1, [28.0, 20.0]);
    }

    #[test]
    fn a_track_keeps_its_name_where_nothing_else_ends() {
        // 12 is alone at both ends; its nearest end to the pad 0d names
        // itself, and the hole pad names itself before the track 0e.
        let mut report = report(vec![open("12", "0e")]);
        canonical_open_witnesses(&board(), &mut report);
        assert_eq!(names(&report), [["12".to_string(), "0d".to_string()]]);
    }

    #[test]
    fn two_equally_near_pairs_give_one_name() {
        // Two parallel stubs, their tops and their bottoms equally far
        // apart; a third track ends in the left stub's top. KiCad names
        // the stubs (by their bottoms) or the third track and the right
        // stub (by the tops).
        let board = parse(
            r#"(kicad_pcb
            (segment (start 1 2) (end 1 1) (width 0.2) (layer "F.Cu") (net "N") (uuid "0b"))
            (segment (start 0 3) (end 1 2) (width 0.2) (layer "F.Cu") (net "N") (uuid "0a"))
            (segment (start 5 2) (end 5 1) (width 0.2) (layer "F.Cu") (net "N") (uuid "0c")))"#,
        )
        .unwrap();
        let mut seen = Vec::new();
        for (left, right) in [("0b", "0c"), ("0a", "0c"), ("0c", "0b"), ("0c", "0a")] {
            let mut report = report(vec![open(left, right)]);
            canonical_open_witnesses(&board, &mut report);
            let mut names = names(&report)[0].clone();
            names.sort();
            seen.push(names);
        }
        // The pair of the smallest point, (1, 1) to (5, 1): the stubs.
        assert!(seen.iter().all(|names| names == &["0b", "0c"]), "{seen:?}");
    }

    #[test]
    fn zones_unknown_items_and_other_units_stay_as_kicad_wrote_them() {
        for (left, right) in [("20", "0a"), ("0a", "missing"), ("0a", "0a")] {
            let mut report = report(vec![open(left, right)]);
            let before = report.clone();
            assert_eq!(canonical_open_witnesses(&board(), &mut report), 0);
            assert_eq!(report, before);
        }
        let mut inches = report(vec![open("0a", "11")]);
        inches["coordinate_units"] = json!("in");
        assert_eq!(canonical_open_witnesses(&board(), &mut inches), 0);
    }

    #[test]
    fn a_pad_on_the_other_side_of_the_board_is_not_named_for_a_track() {
        // A surface pad on B.Cu in the end of a track on F.Cu, with no
        // via: KiCad cannot have meant it.
        let board = parse(
            r#"(kicad_pcb
            (footprint "R" (layer "B.Cu") (at 5 5)
                (property "Reference" "R1")
                (pad "1" smd rect (at 0 0) (size 1 1) (layers "B.Cu") (net "N") (uuid "01")))
            (segment (start 5 5) (end 6 5) (width 0.2) (layer "F.Cu") (net "N") (uuid "02"))
            (segment (start 9 5) (end 8 5) (width 0.2) (layer "F.Cu") (net "N") (uuid "03")))"#,
        )
        .unwrap();
        let mut report = report(vec![open("02", "03")]);
        assert_eq!(canonical_open_witnesses(&board, &mut report), 0);
    }

    #[test]
    fn a_missing_connection_means_its_net_whatever_items_name_it() {
        let open = |left: &str, right: &str| {
            json!({"type": "unconnected_items", "severity": "error",
                "description": "Missing connection between items",
                "items": [{"uuid": "a", "description": left}, {"uuid": "b", "description": right}]})
        };
        let via = open(
            "Via [GND] on F.Cu - B.Cu",
            "Track [GND] on B.Cu, length 0.7333 mm",
        );
        let zone = open(
            "Zone [GND] on F.Cu and B.Cu, priority 0",
            "Track [GND] on B.Cu, length 0.7333 mm",
        );
        assert_eq!(open_net(&via), Some("GND"));
        assert_eq!(open_meaning(&via), open_meaning(&zone));
        assert_eq!(
            open_meaning(&via).unwrap(),
            json!({"type": "unconnected_items", "severity": "error",
                "description": "Missing connection between items", "net": "GND"})
        );
        // A net's own brackets, and a bracket in a layer's name after it.
        let bus = open(
            "Pad 3 [/D[0]] of U1 on F.Cu",
            "Track [/D[0]] on In1[x].Cu, length 1.0000 mm",
        );
        assert_eq!(open_net(&bus), Some("/D[0]"));
        assert_ne!(open_meaning(&bus), open_meaning(&via));
        // Texts without a common net, or another number of items.
        assert_eq!(
            open_net(&open("Via [A] on F.Cu - B.Cu", "Via [B] on F.Cu - B.Cu")),
            None
        );
        assert_eq!(open_net(&open("a", "b")), None);
        assert_eq!(
            open_net(&json!({"items": [{"description": "Via [A] on F.Cu - B.Cu"}]})),
            None
        );
    }

    /// The texts and positions of this module against KiCad's own: every
    /// item of every `drc*.json` under `PCB_MAKER_WITNESS_CORPUS` (run
    /// directories: a report beside the one `.kicad_pcb` it checked).
    #[test]
    #[ignore = "reads a directory of runs named by PCB_MAKER_WITNESS_CORPUS"]
    fn texts_match_kicads_reports() {
        let root = std::env::var_os("PCB_MAKER_WITNESS_CORPUS").expect("PCB_MAKER_WITNESS_CORPUS");
        let (mut same, mut different, mut boards) = (0, 0, 0);
        let mut pending = vec![std::path::PathBuf::from(root)];
        while let Some(directory) = pending.pop() {
            let entries: Vec<_> = std::fs::read_dir(&directory)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .collect();
            pending.extend(entries.iter().filter(|path| path.is_dir()).cloned());
            let pcbs: Vec<_> = entries
                .iter()
                .filter(|path| path.extension().is_some_and(|kind| kind == "kicad_pcb"))
                .collect();
            let (Some(pcb), 1) = (pcbs.first(), pcbs.len()) else {
                continue;
            };
            let report = directory.join("drc.json");
            let (Ok(text), Ok(report)) = (std::fs::read_to_string(pcb), std::fs::read(&report))
            else {
                continue;
            };
            let (Ok(board), Ok(report)) = (parse(&text), serde_json::from_slice::<Value>(&report))
            else {
                continue;
            };
            boards += 1;
            let described = described_items(&board);
            for key in ["violations", "unconnected_items"] {
                for finding in report[key].as_array().into_iter().flatten() {
                    for item in finding["items"].as_array().into_iter().flatten() {
                        let Some((text, position)) = item["uuid"]
                            .as_str()
                            .and_then(|uuid| described.get(&uuid.to_ascii_lowercase()))
                        else {
                            continue;
                        };
                        let there = [item["pos"]["x"].as_f64(), item["pos"]["y"].as_f64()];
                        if item["description"] == text.as_str()
                            && there == [Some(position[0]), Some(position[1])]
                        {
                            same += 1;
                        } else {
                            different += 1;
                            if different <= 40 {
                                eprintln!(
                                    "{}: KiCad {} at {:?}, here {text} at {position:?}",
                                    pcb.display(),
                                    item["description"],
                                    there
                                );
                            }
                        }
                    }
                }
            }
        }
        eprintln!("{boards} boards, {same} items equal, {different} different");
        assert_eq!(different, 0);
    }
}
