// Copyright (C) 2026 Florian Loitsch.

//! The `next:` lines a command prints, made from a report's `next_actions`.
//!
//! `next_actions` keeps every action in full (a line of it runs to several
//! hundred characters: the evidence, the edit, the command). What a command
//! prints is the list an agent reads first: ranked, each line short, the
//! lines of one kind merged into one with their count, and what the input
//! brought along on parts the run does not move folded into one last line.
//! A line that was cut or merged ends with the indices of the entries of
//! `next_actions` that have the full text. A constraints entry a line gives
//! to paste (the outline a placement was found on) survives the cut whole.

use crate::verdict::{
    INPUT_FOOTPRINT_REVIEW_TAG, INPUT_HELD_REVIEW_TAG, INPUT_PARITY_REVIEW, INPUT_TAG,
};

/// The length a printed `next:` line aims to stay under, its reference to
/// `next_actions` included.
pub const NEXT_LINE_CHARS: usize = 160;

/// The key of the full lines in the report a command writes.
pub const NEXT_ACTIONS_KEY: &str = "next_actions";

/// What a line is about, in the order the list is printed. The lines of
/// one rank keep the order `next_actions` has them in, so a line this
/// module does not know stays where its author put it, among the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// Nothing after it can be judged before it is settled (KiCad's check
    /// did not run, a panel whose parts' boards are unknown).
    First,
    /// What decides the verdict and the levers on it; every line no other
    /// rank claims.
    Verdict,
    /// What a complete board can still have (a pour in pieces, a narrow
    /// supply, silkscreen).
    Quality,
    /// A review that changes nothing the run did.
    Review,
    /// The input's own, on parts and marks the run does not move: folded
    /// into the last line.
    Inherited,
}

/// The kinds that come one line per item and are merged into one line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Pours,
    Widths,
    HotSpots,
    OpenLinks,
    OpenItems,
    Rules,
    Rungs,
    WalledPads,
}

impl Family {
    fn rank(self) -> Rank {
        match self {
            Family::Pours | Family::Widths => Rank::Quality,
            _ => Rank::Verdict,
        }
    }

    /// The merged line's head for `count` lines.
    fn head(self, count: usize) -> String {
        match self {
            Family::Pours => format!("{count} pours are in many pieces"),
            Family::Widths => {
                format!("{count} nets run track below their class's preferred width")
            }
            Family::HotSpots => format!("{count} hot spots, each with its lever"),
            Family::OpenLinks => {
                format!("{count} open links, each with a near entry that shortens it")
            }
            Family::OpenItems => format!("{count} unconnected items (KiCad's pairs) on"),
            Family::Rules => format!("{count} DRC rules' findings explained"),
            Family::Rungs => format!("{count} steps of the router's ladder did not run"),
            Family::WalledPads => format!("{count} parts have walled pads"),
        }
    }
}

/// The text between `start` and the first of `ends` after it.
fn between<'a>(line: &'a str, start: &str, ends: &[&str]) -> Option<&'a str> {
    let rest = &line[line.find(start)? + start.len()..];
    let end = ends
        .iter()
        .filter_map(|end| rest.find(end))
        .min()
        .unwrap_or(rest.len());
    Some(rest[..end].trim())
}

/// Whether `line` starts with a KiCad rule's name and its count
/// (`clearance 40 (`), as a line that explains one rule's findings does.
fn rule_and_count(line: &str) -> Option<&str> {
    let (rule, rest) = line.split_once(' ')?;
    let (count, rest) = rest.split_once(' ')?;
    let named = !rule.is_empty()
        && rule
            .chars()
            .all(|letter| letter.is_ascii_lowercase() || letter == '_');
    let counted = !count.is_empty() && count.chars().all(|digit| digit.is_ascii_digit());
    (named && counted && rest.starts_with('(')).then(|| &line[..rule.len() + 1 + count.len()])
}

/// The family of `line` and what the merged line names of it.
fn family(line: &str) -> Option<(Family, String)> {
    let named = |family: Family, subject: Option<&str>| Some((family, subject?.to_string()));
    if line.starts_with("the ") && line.contains(" pour is in many pieces (") {
        return named(
            Family::Pours,
            between(line, " pour is in many pieces (", &[",", ")"]),
        );
    }
    if line.contains(" mm of track below its class ") {
        return named(Family::Widths, line.split(" uses ").next());
    }
    if line.starts_with("hot spot ") && line.contains("(diagnostics.hot_spots[") {
        return named(Family::HotSpots, between(line, "]: ", &[")", ";"]));
    }
    if line.starts_with("KiCad's open link on ") {
        return named(
            Family::OpenLinks,
            between(line, "KiCad's open link on ", &[" runs from "]),
        );
    }
    if line.starts_with("unconnected_items: ") {
        // The net of the pair's first item (`Pad 2 [GND] of C24 ...`).
        return named(Family::OpenItems, between(line, "[", &["]"]));
    }
    if let Some(rule) = rule_and_count(line) {
        return named(Family::Rules, Some(rule));
    }
    if (line.starts_with("the rung ") || line.starts_with("the ") && line.contains(" step ("))
        && line.contains(" did not run")
    {
        return named(Family::Rungs, between(line, "the ", &[" did not run"]));
    }
    if line.starts_with("walled pads of ") {
        return named(
            Family::WalledPads,
            between(line, "walled pads of ", &[": "]),
        );
    }
    None
}

fn rank(line: &str) -> Rank {
    if line.starts_with(INPUT_TAG)
        || line.starts_with(INPUT_HELD_REVIEW_TAG)
        || line.starts_with(INPUT_FOOTPRINT_REVIEW_TAG)
        || line.starts_with(INPUT_PARITY_REVIEW)
    {
        return Rank::Inherited;
    }
    if line.starts_with("KiCad's check did not run")
        || line.starts_with("the board is a panel of ")
        || line.starts_with("give --reference or a region per board")
        || line.starts_with("the wall clock cut the run")
        || line.starts_with(crate::verdict::PARITY_REUSE_BLOCK)
        || line.starts_with(crate::verdict::REUSE_REFUSED)
    {
        return Rank::First;
    }
    if line.contains(" % of decoupling capacitors ")
        || line.starts_with("nets with matching terminals run ")
        || line.contains(" silkscreen fields have no spot ")
        || line.starts_with("parts lie on ")
        || line.starts_with("classes went on layers ")
        || line.starts_with(crate::verdict::PAIRS_LINE)
        || line.starts_with(crate::verdict::COURTLESS_LINE)
        || line.starts_with(crate::verdict::LONG_CHAIN_LINE)
        || line.starts_with(crate::verdict::PAIR_ORDER_LINE)
    {
        return Rank::Quality;
    }
    if line.starts_with("The route passed native verification")
        || line.starts_with(crate::class_view::SUPPLY_WIDTHS_LINE)
        || line.starts_with("KiCad reports isolated fill in a zone with no assigned net")
    {
        return Rank::Review;
    }
    Rank::Verdict
}

/// What the last line says of one inherited line: its first clause,
/// without the tag.
fn inherited_gist(line: &str) -> String {
    if line.starts_with(INPUT_PARITY_REVIEW) {
        let end = line.find(')').map_or(line.len(), |close| close + 1);
        return line["review the ".len()..end].to_string();
    }
    let rest = [INPUT_TAG, INPUT_HELD_REVIEW_TAG, INPUT_FOOTPRINT_REVIEW_TAG]
        .iter()
        .find_map(|tag| line.strip_prefix(tag))
        .unwrap_or(line);
    let end = [" (", ": ", ". "]
        .iter()
        .filter_map(|end| rest.find(end))
        .min()
        .unwrap_or(rest.len());
    cut(&rest[..end], 80)
}

/// `text` in at most `room` characters: whole when it fits, otherwise cut
/// after the last clause that fits (or the last word) and ended with
/// ` ...`.
fn cut(text: &str, room: usize) -> String {
    if text.chars().count() <= room {
        return text.to_string();
    }
    let room = room.saturating_sub(" ...".len());
    let limit = text
        .char_indices()
        .nth(room)
        .map_or(text.len(), |(index, _)| index);
    let head = &text[..limit];
    // The end of a sentence or clause in the last third, else of a
    // phrase there, else of a word.
    let last = |marks: [&str; 2]| {
        marks
            .iter()
            .filter_map(|mark| head.rfind(mark))
            .max()
            .filter(|end| *end * 3 >= head.len() * 2)
    };
    let clause = last(["; ", ". "]).or_else(|| last([": ", ", "]));
    let end = clause.or_else(|| head.rfind(' ')).unwrap_or(head.len());
    format!(
        "{} ...",
        head[..end].trim_end_matches([' ', ',', ';', ':', '.'])
    )
}

/// The constraints entry a line gives to paste (`"outline": {...}`, the
/// size a placement was found on), with where it starts: a cut line keeps
/// it whole.
fn pasted_entry(line: &str) -> Option<(usize, &str)> {
    let start = line.find("\"outline\": {")?;
    let mut depth = 0usize;
    for (index, letter) in line[start..].char_indices() {
        match letter {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((start, &line[start..start + index + 1]));
                }
            }
            _ => {}
        }
    }
    None
}

/// What follows a pasted entry in a cut line.
const ENTRY_PLACE: &str = " in constraints.json";

/// The least room a cut line's head keeps before a pasted entry (the line
/// then runs past `NEXT_LINE_CHARS` rather than lose the entry).
const ENTRY_HEAD_CHARS: usize = 64;

/// `flat` cut to `room` characters, its pasted entry (if it has one that
/// the cut would lose) kept whole after the cut head.
fn cut_keeping_entry(flat: &str, room: usize) -> String {
    let short = cut(flat, room);
    let Some((start, entry)) = pasted_entry(flat) else {
        return short;
    };
    if short.contains(entry) {
        return short;
    }
    let taken = entry.chars().count() + ENTRY_PLACE.len() + 1;
    let head = cut(
        flat[..start].trim_end(),
        room.saturating_sub(taken).max(ENTRY_HEAD_CHARS),
    );
    // The head ends with ` ...` unless the entry followed it directly.
    let head = if head.ends_with(" ...") {
        head
    } else {
        format!("{} ...", head.trim_end_matches([' ', ',', ';', ':', '.']))
    };
    format!("{head} {entry}{ENTRY_PLACE}")
}

/// The reference to the full lines: `(next_actions[3])`, a run as
/// `[7-10]`, others as `[0,13,14]`.
fn reference(key: &str, indices: &[usize]) -> String {
    let run = indices.len() > 2 && indices.windows(2).all(|pair| pair[1] == pair[0] + 1);
    let list = if run {
        format!("{}-{}", indices[0], indices[indices.len() - 1])
    } else {
        indices
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",")
    };
    format!(" ({key}[{list}])")
}

/// `head`, then as many of `subjects` as fit in `room`, the others
/// counted.
fn listed(head: &str, subjects: &[String], room: usize) -> String {
    // Each subject once (several pairs of one net, several pours of one
    // layer), in the order of their first lines.
    let mut once: Vec<&String> = Vec::new();
    for subject in subjects {
        if !subject.is_empty() && !once.contains(&subject) {
            once.push(subject);
        }
    }
    let subjects = once;
    if subjects.is_empty() {
        return head.to_string();
    }
    let mut line = format!("{head}: ");
    for (index, subject) in subjects.iter().enumerate() {
        let left = subjects.len() - index;
        let more = format!("{left} more");
        let separator = if index == 0 { "" } else { ", " };
        // Room for this subject and, unless it is the last, for the count
        // of the others.
        let after = if left == 1 { 0 } else { ", 99 more".len() };
        if line.chars().count() + separator.len() + subject.chars().count() + after > room {
            if index == 0 {
                return head.to_string();
            }
            line.push_str(separator);
            line.push_str(&more);
            return line;
        }
        line.push_str(separator);
        line.push_str(subject);
    }
    line
}

struct Entry {
    rank: Rank,
    family: Option<Family>,
    indices: Vec<usize>,
    subjects: Vec<String>,
}

/// The lines to print for `actions` (a report's `next_actions`, stored
/// under `key`): ranked, short, merged and folded as the module says. An
/// action that fits is printed as it is; every other line names the
/// entries of `key` that have the full text.
pub fn next_lines(actions: &[String], key: &str) -> Vec<String> {
    let mut entries: Vec<Entry> = Vec::new();
    for (index, action) in actions.iter().enumerate() {
        let found = family(action);
        let rank = match rank(action) {
            Rank::Verdict => found.as_ref().map_or(Rank::Verdict, |found| found.0.rank()),
            other => other,
        };
        let merged = match rank {
            Rank::Inherited => entries
                .iter_mut()
                .find(|entry| entry.rank == Rank::Inherited),
            _ => found.as_ref().and_then(|(family, _)| {
                entries
                    .iter_mut()
                    .find(|entry| entry.rank == rank && entry.family == Some(*family))
            }),
        };
        let subject = match rank {
            Rank::Inherited => inherited_gist(action),
            _ => found
                .as_ref()
                .map_or_else(String::new, |found| found.1.clone()),
        };
        match merged {
            Some(entry) => {
                entry.indices.push(index);
                entry.subjects.push(subject);
            }
            None => entries.push(Entry {
                rank,
                family: found.map(|found| found.0),
                indices: vec![index],
                subjects: vec![subject],
            }),
        }
    }
    entries.sort_by_key(|entry| entry.rank);
    entries
        .iter()
        .map(|entry| {
            let named = reference(key, &entry.indices);
            let room = NEXT_LINE_CHARS.saturating_sub(named.chars().count());
            if entry.rank == Rank::Inherited {
                let head = match entry.indices.len() {
                    1 => "nothing to do: 1 finding is the input's own".to_string(),
                    count => format!("nothing to do: {count} findings are the input's own"),
                };
                return format!("{}{named}", listed(&head, &entry.subjects, room));
            }
            let action = &actions[entry.indices[0]];
            match entry.family {
                Some(family) if entry.indices.len() > 1 => {
                    format!(
                        "{}{named}",
                        listed(&family.head(entry.indices.len()), &entry.subjects, room)
                    )
                }
                _ if action.chars().count() <= NEXT_LINE_CHARS && !action.contains('\n') => {
                    action.clone()
                }
                _ => {
                    let flat = action.replace('\n', " ");
                    format!("{}{named}", cut_keeping_entry(&flat, room))
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(actions: &[&str]) -> Vec<String> {
        let actions: Vec<String> = actions.iter().map(|line| line.to_string()).collect();
        next_lines(&actions, NEXT_ACTIONS_KEY)
    }

    const PARITY: &str = "review the schematic parity findings (footprint_symbol_field_mismatch 44) in /home/agent/run1/result/drc.json against the current schematic and PCB";
    const OPEN: &str = "connections are open: diagnostics.hot_spots (10) says where nets fought for room, KiCad's unconnected items are on +3V3 (3), /ICE_DONE (3), GND (3), /+1.2V_CORE (2), /ICE_10|PB (2), /ICE_26 (2), /ICE_SCK (2), /ICE_SI (2), 22 more; `pcb-maker inspect-routing-run` on this output names each open net's pads, rules and KiCad's findings";
    const MISSED: &str = "constraints missed (board-layout.json's constraints[] records distances and violations): check a closer legal pose or angle for each named body at its target pin, subject to the existing holds and clearances";
    const POUR_FRONT: &str = "the GND pour is in many pieces (GND on F.Cu: 35 pieces, the largest 8 % of the pour, copper on 32 %, 490 mm of other nets' tracks on the layer): a keep_whole region under any part of six pads or more would cover other nets' pads on F.Cu";
    const POUR_INNER: &str = "the GND pour is in many pieces (GND on In1.Cu: 18 pieces, the largest 30 % of the pour, copper on 39 %, 493 mm of other nets' tracks on the layer): \"keep_whole\" in its add_pours entry keeps other nets' tracks and vias out of it";
    const POUR_SUPPLY: &str = "the +3V3 pour is in many pieces (+3V3 on In2.Cu: 11 pieces, the largest 18 % of the pour, copper on 46 %, 363 mm of other nets' tracks on the layer): \"keep_whole\" in its add_pours entry keeps other nets' tracks and vias out of it";
    const LATTICE: &str = "the finer lattice (0.075 mm) was not tried: projected 680 s of routing exceeds refine_budget_seconds (463 s); \"refine_budget_seconds\": 681 or more in the router config tries it";
    const HELD: &str = "review held placement: 3 pairs of fixed parts overlap (J1 and SW1 (courtyards), J2 and SW1 (courtyards), J3 and SW2 (courtyards)). The placer keeps their poses. Inspect the held poses and pad locations in KiCad.";
    const MARKS: &str = "nothing to do (the input's): 9 fixed parts lie on 97 of the board's texts and silkscreen graphics (J2 on 43, J3 on 42, H4 on 2, J1 on 2, H3 on 2, and 4 more): all stay where the input put them (input_observations has each part's marks)";

    #[test]
    fn a_short_action_is_printed_as_it_is() {
        assert_eq!(
            lines(&["further rungs of the attempt ladder did not run: its work bound was reached"]),
            ["further rungs of the attempt ladder did not run: its work bound was reached"]
        );
        assert!(lines(&[]).is_empty());
    }

    #[test]
    fn a_long_action_is_cut_at_a_clause_and_names_its_entry() {
        let printed = lines(&[LATTICE, OPEN]);
        assert_eq!(
            printed[0],
            "the finer lattice (0.075 mm) was not tried: projected 680 s of routing exceeds refine_budget_seconds (463 s) ... (next_actions[0])"
        );
        assert!(printed[1].starts_with("connections are open: diagnostics.hot_spots (10) says"));
        assert!(
            printed[1].ends_with(" ... (next_actions[1])"),
            "{printed:?}"
        );
        for line in &printed {
            assert!(line.chars().count() <= NEXT_LINE_CHARS, "{line}");
        }
    }

    #[test]
    fn the_lines_of_one_kind_merge_into_one_with_their_count() {
        let printed = lines(&[POUR_FRONT, POUR_INNER, MISSED, POUR_SUPPLY]);
        assert_eq!(printed.len(), 2);
        assert!(printed[0].starts_with("constraints missed"));
        assert_eq!(
            printed[1],
            "3 pours are in many pieces: GND on F.Cu: 35 pieces, GND on In1.Cu: 18 pieces, +3V3 on In2.Cu: 11 pieces (next_actions[0,1,3])"
        );
        // One of a kind is no merge: its own words, cut.
        assert!(lines(&[POUR_FRONT])[0].starts_with("the GND pour is in many pieces"));
    }

    #[test]
    fn unconnected_items_merge_into_their_nets() {
        let printed = lines(&[
            "fix the findings and release again",
            "unconnected_items: Pad 2 [GND] of C24 on F.Cu at (75.82, 91.60); Track [GND] on In2.Cu, length 0.9546 mm at (74.72, 91.12)",
            "unconnected_items: Pad 1 [/XIN] of C1 on F.Cu at (68.88, 103.50); Pad 20 [/XIN] of U3 on F.Cu at (69.76, 105.50)",
            "unconnected_items: Pad 9 [GND] of U3 on F.Cu at (70.00, 100.00); Zone [GND] on In1.Cu",
        ]);
        assert_eq!(
            printed,
            [
                "fix the findings and release again",
                "3 unconnected items (KiCad's pairs) on: GND, /XIN (next_actions[1-3])",
            ]
        );
    }

    #[test]
    fn a_merged_line_counts_the_subjects_that_do_not_fit() {
        let widths: Vec<String> = (0..30)
            .map(|net| {
                format!(
                    "/Supplies/RAIL_{net} uses 8.817 mm of track below its class PWR preferred width of 0.6 mm. See class_track_widths."
                )
            })
            .collect();
        let printed = next_lines(&widths, NEXT_ACTIONS_KEY);
        assert_eq!(printed.len(), 1);
        assert!(
            printed[0].starts_with(
                "30 nets run track below their class's preferred width: /Supplies/RAIL_0, "
            ),
            "{printed:?}"
        );
        assert!(printed[0].ends_with(" more (next_actions[0-29])"));
        assert!(printed[0].chars().count() <= NEXT_LINE_CHARS);
    }

    #[test]
    fn what_decides_the_verdict_comes_before_quality_and_the_inputs_own_last() {
        let printed = lines(&[
            PARITY,
            OPEN,
            POUR_FRONT,
            POUR_INNER,
            LATTICE,
            HELD,
            MARKS,
            "KiCad's check did not run (PCB_SKIP_NATIVE or skip_native_verification): the router's own count is no verdict",
        ]);
        let starts: Vec<&str> = printed
            .iter()
            .map(|line| line.split(':').next().unwrap())
            .collect();
        assert_eq!(
            starts,
            [
                "KiCad's check did not run (PCB_SKIP_NATIVE or skip_native_verification)",
                "connections are open",
                "the finer lattice (0.075 mm) was not tried",
                "2 pours are in many pieces",
                "nothing to do",
            ]
        );
        assert_eq!(
            printed[4],
            "nothing to do: 3 findings are the input's own: schematic parity findings (footprint_symbol_field_mismatch 44), 2 more (next_actions[0,5,6])"
        );
    }

    /// Trial 2026-12-03: after a refused continuation stdout had no line
    /// with "reuse", and all 348 parts had moved.
    #[test]
    fn a_refused_continuation_is_said_first_with_why_and_what_it_cost() {
        let refused = crate::verdict::reuse_refused_line(
            "KiCad's check of the current input reached the DRC finding cap for clearance",
            559.4,
        );
        let printed = lines(&["connections are open: 11 nets", &refused]);
        assert!(printed[0].starts_with(crate::verdict::REUSE_REFUSED));
        assert!(printed[0].contains("(559 s of work lost, every part and track is new): "));
        assert!(printed[0].contains("KiCad's check of the current input"));
        assert!(refused.contains("finding cap for clearance"));
    }

    #[test]
    fn a_line_no_kind_claims_keeps_its_place_among_the_first() {
        let printed = lines(&[POUR_FRONT, "an action nobody has classified", MARKS]);
        assert_eq!(printed[0], "an action nobody has classified");
        assert!(
            printed[2].starts_with(
                "nothing to do: 1 finding is the input's own: 9 fixed parts lie on 97"
            )
        );
    }

    #[test]
    fn the_folded_observations_of_a_verdict_are_the_inputs_own() {
        let actions = crate::verdict::with_input_observations(
            vec!["route the board".to_string()],
            &[
                "fixed parts C1 and C2 overlap".to_string(),
                "fixed part J3 lies on 2 of the board's texts: they stay where the input put them"
                    .to_string(),
            ],
        );
        assert!(
            actions[1..]
                .iter()
                .all(|line| rank(line) == Rank::Inherited)
        );
        assert_eq!(next_lines(&actions, NEXT_ACTIONS_KEY).len(), 2);
    }

    #[test]
    fn a_rules_line_starts_with_its_name_and_count() {
        assert_eq!(
            rule_and_count("clearance 40 (clearance 0.2000 mm; actual 0.1500 mm)"),
            Some("clearance 40")
        );
        assert_eq!(rule_and_count("hot spot 0 (diagnostics"), None);
        assert_eq!(rule_and_count("parts lie on 4 of"), None);
    }

    /// The place check's line after the search by placing (2026-12-10: the
    /// printed line ended before the entry it tells the agent to use).
    #[test]
    fn a_cut_line_keeps_the_outline_entry_it_gives_whole() {
        const ENTRY: &str =
            "\"outline\": {\"width\": 125.0, \"height\": 62.5, \"x\": 100.0, \"y\": 80.25}";
        let action = format!(
            "use an outline of 125.0 x 62.5 mm (room.fitted_outline): a placement on 125.0 x 62.5 mm gave every part a place (now 100.0 x 50.0 mm; the tool placed on larger rectangles, the room's estimate first, then the outline's aspect with a quarter more area each time: 110.0 x 55.0 mm 3 without a place, 125.0 x 62.5 mm 0): {ENTRY} in constraints.json gives that placement; the rectangle keeps the outline's left and top edges where they are"
        );
        let printed = lines(&[&action]);
        assert_eq!(
            printed[0],
            format!(
                "use an outline of 125.0 x 62.5 mm (room.fitted_outline) ... {ENTRY} in constraints.json (next_actions[0])"
            )
        );
        // The head keeps its room and the entry is whole: the line may run a
        // little past the aim, and a long entry further.
        assert!(
            printed[0].chars().count() <= NEXT_LINE_CHARS + 8,
            "{printed:?}"
        );
        let long = action.replace(
            "80.25",
            "80.123456789012345678901234567890123456789012345678901234567890",
        );
        let printed = lines(&[&long]);
        assert!(printed[0].contains("80.123456789012345678901234567890123456789012345678901234567890} in constraints.json (next_actions[0])"), "{printed:?}");
        // The supplied Edge.Cuts' line, where the entry is one edit of several.
        let edits = format!(
            "review available room and movable constraints within the input PCB's supplied Edge.Cuts: looser region, edge, row and keepout entries in constraints.json where they bound the unplaced parts; where the board's size is yours to change, a larger board, which replaces the supplied Edge.Cuts with a rectangle: a placement on 125.0 x 62.5 mm gave every part a place (now 100.0 x 50.0 mm): {ENTRY} in constraints.json gives that placement (room.fitted_outline)"
        );
        let printed = lines(&[&edits]);
        assert!(
            printed[0].ends_with(&format!(
                " ... {ENTRY} in constraints.json (next_actions[0])"
            )),
            "{printed:?}"
        );
        // A line without an entry, and one whose entry the cut keeps, are as before.
        assert_eq!(cut_keeping_entry(LATTICE, 140), cut(LATTICE, 140));
        let early = format!(
            "{ENTRY} in constraints.json is the outline; {}",
            "more words ".repeat(30)
        );
        assert_eq!(cut_keeping_entry(&early, 140), cut(&early, 140));
    }

    #[test]
    fn a_cut_keeps_whole_characters() {
        let text = "é".repeat(400);
        assert!(cut(&text, 50).chars().count() <= 50);
    }
}
