// Copyright (C) 2026 Florian Loitsch.

//! Which surface-mount parts go on the back when the front cannot hold
//! them all: chosen before the placement, from the netlist.
//!
//! The tool acts when the room says the front lacks area for its parts
//! (`room.utilization` over `room.target_utilization`, the level the room
//! sizes outlines to and reports missing area by). The choice has no
//! level of its own, so a board the tool sized for one side stays on one.
//!
//! The choice is a two-way partition of the parts that may change sides.
//! Enough of them move for both sides to end equally full, and among the
//! sets of that area the one that leaves the fewest small nets with pads
//! on both sides: a part moves with the parts it shares small nets with.
//! Rails, pours and buses (`SMALL_NET_PARTS`) do not count: a capacitor
//! between two rails costs nothing on either side.

use super::alternate_side::{permitted, rear_candidates, side_smd, unheld};
use super::*;
use crate::kicad_nets::glob_matches;

/// A net with more parts than this is a rail or a bus: it reaches both
/// sides whatever the choice.
const SMALL_NET_PARTS: usize = 8;

/// A part with this many pads is a large IC and stays on the front, the
/// side of the main parts, as connectors do: on the designers' boards that
/// use both sides, 46 of 54 such parts are on the front; what they put on
/// the back are the passives and the small ICs. (ecad-viewer video: with
/// its five QFPs of 100 and 160 pins on the back, between the sockets'
/// pins, their pads were where the open connections gathered.)
const LARGE_IC_PADS: usize = 32;

/// The passes of the refinement after the first choice.
const REFINE_PASSES: usize = 4;
/// The share of the wanted area the refinement's moves may leave it by.
const REFINE_SLACK: f64 = 0.05;

/// What the sides of a board looked like before the placement and what
/// the tool did about them (`sides` in board-placer.json): present when a
/// side was over the target or the tool moved parts.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct KiCadSides {
    /// `room.utilization` with the sides as the input and the constraints
    /// give them (front, back).
    pub given: [f64; 2],
    /// The same after the tool's choice: `room.utilization`.
    pub utilization: [f64; 2],
    /// Both sides' parts over both sides' usable area.
    pub pooled: f64,
    /// The share of each side (front, back) that the pin fields of the
    /// other side's through-hole parts take, after the choice. Not in
    /// `utilization`; the tool counts it when it balances the sides.
    pub pin_fields: [f64; 2],
    pub target: f64,
    /// Parts the tool put on the back (`back_side_assignments`).
    pub moved_to_back: usize,
    /// Nets with surface-mount pads on both sides, after the choice.
    pub nets_on_both_sides: usize,
    /// Why the tool moved no part although a side is over the target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_because: Option<String>,
    /// For one-sided assembly: the entries to add to the constraints'
    /// `front` list. They match the parts that were free to move and no
    /// other part (a pattern where one fits, else the references).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub front_only: Vec<String>,
}

impl KiCadSides {
    /// The line a command prints (`next_actions`).
    pub fn line(&self) -> String {
        let percent = |share: f64| (share * 100.0).round();
        if self.moved_to_back > 0 {
            format!(
                "the tool put {} surface-mount parts on the back: the front alone was {:.0} % full (the room's target is {:.0} %), now front {:.0} % and back {:.0} %{}, {} nets have pads on both sides (board-placer.json: sides, back_side_assignments). For one-sided assembly add sides.front_only of board-placer.json to the constraints' front list ({}); to restrict the choice name the parts that may move in placer.allow_back",
                self.moved_to_back,
                percent(self.given[0]),
                percent(self.target),
                percent(self.utilization[0]),
                percent(self.utilization[1]),
                if self.pin_fields[1] >= 0.005 {
                    format!(
                        " beside the pins of the front's through-hole parts ({:.0} % of the back)",
                        percent(self.pin_fields[1])
                    )
                } else {
                    String::new()
                },
                self.nets_on_both_sides,
                serde_json::json!({ "front": self.front_only }),
            )
        } else {
            let (full, other) = if self.given[0] >= self.given[1] {
                ("front", "back")
            } else {
                ("back", "front")
            };
            format!(
                "the {full} side is {:.0} % full and the {other} {:.0} % (both sides pooled {:.0} %, target {:.0} %; board-placer.json: sides) and the tool moved no part: {}",
                percent(self.given[0].max(self.given[1])),
                percent(self.given[0].min(self.given[1])),
                percent(self.pooled),
                percent(self.target),
                self.left_because.as_deref().unwrap_or("no reason recorded"),
            )
        }
    }
}

/// The parts the tool puts on the back, and why it left the sides when it
/// moved none although the front is over the target.
pub(super) struct SideChoice {
    pub moved: Vec<String>,
    pub left_because: Option<String>,
    /// `KiCadSides::front_only`, when parts moved.
    pub front_only: Vec<String>,
    /// The room with the sides as given.
    pub given: crate::placement_room::KiCadRoom,
}

/// A connector or a switch by its reference or its footprint's name: a
/// part someone reaches, whose side is a mechanical decision.
fn reached_by_hand(footprint: &Expr) -> bool {
    let reference = crate::kicad_nets::footprint_reference(footprint).unwrap_or_default();
    let library = footprint
        .children()
        .get(1)
        .and_then(Expr::atom)
        .unwrap_or_default();
    let upper = reference.to_ascii_uppercase();
    let prefix = upper.trim_end_matches(|c: char| c.is_ascii_digit());
    let library_lower = library.to_ascii_lowercase();
    crate::board_placer::skeleton::skeleton_connector(&reference, library)
        || matches!(prefix, "SW" | "S" | "BTN" | "BT" | "KEY")
        || ["switch", "button", "battery"]
            .iter()
            .any(|word| library_lower.contains(word))
}

/// Puts front-side surface-mount parts of `pcb` on the back when the
/// front is over the room's target (or two parts cannot share a side
/// around a region), and returns their references.
///
/// Who may move: a part nothing holds (`rear_candidates`) that is not
/// `exclude`. With `allowed` empty the tool decides by itself: connectors
/// switches and large ICs stay, and it acts only on a board whose free parts are all
/// on the front (a free part on the back says the sides were chosen).
/// With `allowed` given, exactly the parts it names may move, as before.
pub(super) fn assign_sides(
    pcb: &mut Expr,
    lowered: &LoweredPlacement,
    allowed: &[String],
    exclude: Option<&str>,
) -> Result<SideChoice, String> {
    let problem = &lowered.problem;
    let room = crate::placement_room::room(problem, &lowered.references, false);
    let pair = core::legal::region_pair_conflict(problem);
    let over = room.utilization[0] > room.target_utilization;
    if !over && pair.is_none() {
        return Ok(SideChoice {
            moved: Vec::new(),
            left_because: None,
            front_only: Vec::new(),
            given: room,
        });
    }
    let left = |why: &str| {
        Ok(SideChoice {
            moved: Vec::new(),
            left_because: Some(why.into()),
            front_only: Vec::new(),
            given: room.clone(),
        })
    };
    let footprints: Vec<&Expr> = pcb
        .children()
        .iter()
        .filter(|form| form.head() == Some("footprint"))
        .collect();
    // Left to the tool: not a part someone reaches, not a large IC, and no
    // slot or mark of the board that would stay behind on the other side.
    let left_to_tool = |index: usize| {
        !reached_by_hand(footprints[index])
            && problem.components[index].pads.len() < LARGE_IC_PADS
            && problem.components[index].slots.is_empty()
            && !lowered
                .attached_marks
                .iter()
                .any(|&(_, part)| part == index)
    };
    // A back-side part the tool could have put there says the sides were
    // chosen; a connector or a panel's repeated reference says nothing.
    if allowed.is_empty()
        && let Some(chosen) = (0..problem.components.len().min(footprints.len())).find(|&index| {
            problem.components[index].side == core::Side::Back
                && unheld(problem, index)
                && problem.components[index].hollow.is_empty()
                && side_smd(footprints[index], 'B')
                && left_to_tool(index)
                && lowered
                    .references
                    .iter()
                    .filter(|other| **other == lowered.references[index])
                    .count()
                    == 1
        })
    {
        return left(&format!(
            "the input has free parts on the back ({} among them), so its sides stand; name the parts the tool may move in placer.allow_back",
            lowered.references[chosen]
        ));
    }
    let candidates: Vec<(usize, usize, f64)> = rear_candidates(pcb, lowered)
        .filter(|(index, _, _)| {
            let reference = lowered.references[*index].as_str();
            Some(reference) != exclude
                && if allowed.is_empty() {
                    left_to_tool(*index)
                } else {
                    permitted(allowed, reference)
                }
        })
        .collect();
    if candidates.is_empty() {
        return left(if allowed.is_empty() {
            "no surface-mount part is free to change sides (each is held, constrained, a connector, a switch or a large IC, named in front, or shares its reference with another footprint)"
        } else {
            "placer.allow_back names no front-side surface-mount part that is free to change sides"
        });
    }
    // Both sides equally full: (front - t) / usable_front = (back + t) / usable_back.
    // The back's share includes the pin fields of the front's through-hole
    // parts (`pin_fields`): no part and no escape fits among them.
    let [usable_front, usable_back] = room.usable_mm2;
    let [pins_front, pins_back] = pin_fields(problem);
    let wanted = if usable_front + usable_back > 0.0 {
        (((room.parts_mm2[0] + pins_front) * usable_back
            - (room.parts_mm2[1] + pins_back) * usable_front)
            / (usable_front + usable_back))
            .max(0.0)
    } else {
        0.0
    };
    let mut partition = Partition::new(lowered, &candidates);
    let mut transferred = 0.0;
    if let Some(pair) = pair {
        // The pair's part that may move goes first: moving unrelated parts
        // cannot resolve the proven conflict.
        let Some(slot) = [pair.region_part, pair.other_part]
            .into_iter()
            .find_map(|wanted| candidates.iter().position(|(index, _, _)| *index == wanted))
        else {
            return left(
                "two parts cannot share a side around a region and neither is free to change sides",
            );
        };
        partition.flip(slot);
        partition.locked[slot] = true;
        transferred += candidates[slot].2;
    }
    if over && wanted > transferred {
        // A second start, the largest parts first: where one part of few
        // nets carries the area (a display over half the board), the
        // growth by nets passes it by until it no longer fits the area
        // wanted, and sends every small part instead. The start that
        // leaves fewer nets spanning stands, where it moves at least as
        // much area as the other or comes within the refinement's slack
        // of the area wanted.
        let mut by_area = partition.clone();
        let mut carried = transferred;
        by_area.grow_largest(&candidates, wanted, &mut carried);
        by_area.refine(&candidates, wanted, &mut carried);
        partition.grow(&candidates, wanted, &mut transferred);
        partition.refine(&candidates, wanted, &mut transferred);
        if by_area.spanning() < partition.spanning()
            && (carried >= transferred || carried >= (1.0 - REFINE_SLACK) * wanted)
        {
            partition = by_area;
        }
    }
    let selected: Vec<_> = (0..candidates.len())
        .filter(|&slot| partition.back[slot])
        .collect();
    let mut moved = Vec::new();
    let Expr::List(items) = pcb else {
        return Err("PCB root is not a list".into());
    };
    for slot in selected {
        let (index, item_index, _) = candidates[slot];
        pcb_kicad_file::flip::flip_footprint(&mut items[item_index])?;
        moved.push(lowered.references[index].clone());
    }
    moved.sort();
    if moved.is_empty() {
        return left("the back is no emptier than the front");
    }
    Ok(SideChoice {
        moved,
        left_because: None,
        front_only: front_only(&lowered.references, &candidates),
        given: room,
    })
}

/// The area the movable through-hole parts take on the side they are not
/// mounted on, per side (front, back): for each the box around its holes
/// and plated pads there (`far_side`) with the spacing, at most its body.
/// `room.parts_mm2` counts such a part on its own side only, but its pins
/// cross every copper layer: a part between a socket's pin rows has no way
/// out on any of them. A board of sockets and connectors on the front has
/// a back that is as full as the pin fields are large.
pub(super) fn pin_fields(problem: &core::Problem) -> [f64; 2] {
    let mut fields = [0.0f64; 2];
    for component in &problem.components {
        if component.fixed || component.copper_only || component.far_side.is_empty() {
            continue;
        }
        let other = match component.side {
            core::Side::Front => 1,
            core::Side::Back => 0,
            core::Side::Both | core::Side::Neither => continue,
        };
        let bounds = component.far_side.iter().fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |bounds, pin| {
                [
                    bounds[0].min(pin[0]),
                    bounds[1].min(pin[1]),
                    bounds[2].max(pin[2]),
                    bounds[3].max(pin[3]),
                ]
            },
        );
        let field =
            (bounds[2] - bounds[0] + problem.spacing) * (bounds[3] - bounds[1] + problem.spacing);
        let body =
            (component.body_size[0] + problem.spacing) * (component.body_size[1] + problem.spacing);
        fields[other] += field.min(body);
    }
    fields
}

/// The `front` entries that hold exactly the candidates on the front: per
/// reference prefix the pattern `PREFIX*` when it matches candidates only,
/// else the candidates' references.
fn front_only(references: &[String], candidates: &[(usize, usize, f64)]) -> Vec<String> {
    let free: BTreeSet<usize> = candidates.iter().map(|(index, _, _)| *index).collect();
    let mut by_prefix: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for &index in &free {
        let reference = references[index].as_str();
        let letters = reference
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(reference.len());
        by_prefix
            .entry(&reference[..letters])
            .or_default()
            .push(index);
    }
    let mut entries = Vec::new();
    for (prefix, parts) in by_prefix {
        let pattern = format!("{prefix}*");
        if !prefix.is_empty()
            && references.iter().enumerate().all(|(index, reference)| {
                !glob_matches(&pattern, reference) || free.contains(&index)
            })
        {
            entries.push(pattern);
        } else {
            entries.extend(parts.into_iter().map(|index| {
                references[index]
                    .chars()
                    .flat_map(|c| {
                        matches!(c, '*' | '?' | '\\')
                            .then_some('\\')
                            .into_iter()
                            .chain([c])
                    })
                    .collect::<String>()
            }));
        }
    }
    entries
}

/// Writes `source` to `output` with every back-side surface-mount
/// footprint flipped to the front that has a net, is not locked and whose
/// reference no pattern of `keep` matches: a board as a schematic import
/// leaves it, for the free-sides benchmark tasks. Returns the flipped
/// references.
pub fn front_kicad_footprints(
    source: &Path,
    output: &Path,
    keep: &[String],
) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(source)
        .map_err(|error| format!("failed to read {}: {error}", source.display()))?;
    let mut pcb =
        parse(&text).map_err(|error| format!("failed to parse {}: {error}", source.display()))?;
    let Expr::List(items) = &mut pcb else {
        return Err(format!("{} is not a kicad_pcb document", source.display()));
    };
    let mut flipped = Vec::new();
    for footprint in items
        .iter_mut()
        .filter(|item| item.head() == Some("footprint"))
    {
        let reference = crate::kicad_nets::footprint_reference(footprint).unwrap_or_default();
        if side_smd(footprint, 'B')
            && !crate::kicad_nets::footprint_locked(footprint)
            && !permitted(keep, &reference)
        {
            pcb_kicad_file::flip::flip_footprint(footprint)?;
            flipped.push(reference);
        }
    }
    fs::write(output, format!("{}\n", encode(&pcb)))
        .map_err(|error| format!("failed to write {}: {error}", output.display()))?;
    Ok(flipped)
}

/// The report of the sides: `given` is the room before the tool's choice,
/// `lowered` the board after it.
pub(super) fn sides_report(lowered: &LoweredPlacement, choice: &SideChoice) -> Option<KiCadSides> {
    let given = &choice.given;
    let target = given.target_utilization;
    if choice.moved.is_empty() && given.utilization.iter().all(|share| *share <= target) {
        return None;
    }
    let room = if choice.moved.is_empty() {
        given.clone()
    } else {
        crate::placement_room::room(&lowered.problem, &lowered.references, false)
    };
    let usable: f64 = room.usable_mm2.iter().sum();
    let pooled = if usable > 0.0 {
        (room.parts_mm2.iter().sum::<f64>() / usable * 1000.0).round() / 1000.0
    } else {
        0.0
    };
    let left_because = choice.moved.is_empty().then(|| {
        choice.left_because.clone().unwrap_or_else(|| {
            if given.utilization[0] <= target {
                "the tool moves parts from the front only; name parts in the constraints' front list to move them".into()
            } else {
                "the sides were settled before this check".into()
            }
        })
    });
    let pins = pin_fields(&lowered.problem);
    let pin_share = [0, 1].map(|side| {
        if room.usable_mm2[side] > 0.0 {
            (pins[side] / room.usable_mm2[side] * 1000.0).round() / 1000.0
        } else {
            0.0
        }
    });
    Some(KiCadSides {
        given: given.utilization,
        utilization: room.utilization,
        pooled,
        pin_fields: pin_share,
        target,
        moved_to_back: choice.moved.len(),
        nets_on_both_sides: nets_on_both_sides(&lowered.problem),
        left_because,
        front_only: choice.front_only.clone(),
    })
}

/// Nets with surface-mount pads on both sides (a drilled pad is on both
/// and makes no net span).
pub(crate) fn nets_on_both_sides(problem: &core::Problem) -> usize {
    let mut sides = vec![[false; 2]; problem.net_weights.len()];
    for component in &problem.components {
        let side = match component.side {
            core::Side::Front => 0,
            core::Side::Back => 1,
            core::Side::Both | core::Side::Neither => continue,
        };
        for pin in &component.pins {
            if let Some(net) = sides.get_mut(pin.net) {
                net[side] = true;
            }
        }
    }
    sides.iter().filter(|net| net[0] && net[1]).count()
}

/// The two-way partition: the candidates' sides, and per small net how
/// many of its surface-mount parts lie on each side.
#[derive(Clone)]
struct Partition {
    /// Per candidate (by its place in the candidates): on the back.
    back: Vec<bool>,
    /// Per candidate: not moved again (the region pair's part, and the
    /// parts a refinement pass has moved).
    locked: Vec<bool>,
    /// Per candidate: its small nets.
    nets: Vec<Vec<usize>>,
    /// Per small net: its parts on the front and on the back.
    count: Vec<[usize; 2]>,
    /// Per candidate: its pads, for the order among equal gains.
    pins: Vec<usize>,
}

impl Partition {
    fn new(lowered: &LoweredPlacement, candidates: &[(usize, usize, f64)]) -> Self {
        let problem = &lowered.problem;
        let mut parts: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); problem.net_weights.len()];
        for (index, component) in problem.components.iter().enumerate() {
            if component.copper_only {
                continue;
            }
            for pin in &component.pins {
                if let Some(net) = parts.get_mut(pin.net) {
                    net.insert(index);
                }
            }
        }
        let slot_of: BTreeMap<usize, usize> = candidates
            .iter()
            .enumerate()
            .map(|(slot, (index, _, _))| (*index, slot))
            .collect();
        let mut nets = vec![Vec::new(); candidates.len()];
        let mut count = Vec::new();
        for (net, members) in parts.iter().enumerate() {
            if members.len() < 2
                || members.len() > SMALL_NET_PARTS
                || lowered.poured.get(net).copied().unwrap_or(false)
            {
                continue;
            }
            let mut sides = [0usize; 2];
            let mut slots = Vec::new();
            for &member in members {
                match problem.components[member].side {
                    core::Side::Front => sides[0] += 1,
                    core::Side::Back => sides[1] += 1,
                    core::Side::Both | core::Side::Neither => continue,
                }
                if let Some(&slot) = slot_of.get(&member) {
                    slots.push(slot);
                }
            }
            if slots.is_empty() || sides[0] + sides[1] < 2 {
                continue;
            }
            for slot in slots {
                nets[slot].push(count.len());
            }
            count.push(sides);
        }
        Partition {
            back: vec![false; candidates.len()],
            locked: vec![false; candidates.len()],
            nets,
            count,
            pins: candidates
                .iter()
                .map(|(index, _, _)| problem.components[*index].pins.len())
                .collect(),
        }
    }

    /// The nets that stop spanning less the nets that start to when the
    /// candidate changes sides.
    fn gain(&self, slot: usize) -> i64 {
        let (from, to) = if self.back[slot] { (1, 0) } else { (0, 1) };
        self.nets[slot]
            .iter()
            .map(|&net| {
                let count = self.count[net];
                i64::from(count[to] > 0) - i64::from(count[from] > 1)
            })
            .sum()
    }

    fn flip(&mut self, slot: usize) {
        let (from, to) = if self.back[slot] { (1, 0) } else { (0, 1) };
        for &net in &self.nets[slot] {
            self.count[net][from] -= 1;
            self.count[net][to] += 1;
        }
        self.back[slot] = !self.back[slot];
    }

    /// The first choice: one part after the other goes to the back, each
    /// time the one that leaves the fewest nets spanning (a part whose
    /// neighbours went before it goes with them), small parts first among
    /// equals, until `wanted` area has moved.
    fn grow(&mut self, candidates: &[(usize, usize, f64)], wanted: f64, transferred: &mut f64) {
        while *transferred < wanted {
            let best = (0..candidates.len())
                .filter(|&slot| {
                    !self.back[slot]
                        && !self.locked[slot]
                        // A part may pass the wanted area by half its own.
                        && *transferred + candidates[slot].2 / 2.0 <= wanted
                })
                .max_by_key(|&slot| {
                    (
                        self.gain(slot),
                        std::cmp::Reverse(self.pins[slot]),
                        std::cmp::Reverse(slot),
                    )
                });
            let Some(slot) = best else { break };
            self.flip(slot);
            *transferred += candidates[slot].2;
        }
    }

    /// The other first choice: the largest part that still fits the area
    /// goes to the back, then the next, until `wanted` area has moved
    /// (the one that leaves fewer nets spanning first among equals).
    fn grow_largest(
        &mut self,
        candidates: &[(usize, usize, f64)],
        wanted: f64,
        transferred: &mut f64,
    ) {
        while *transferred < wanted {
            let best = (0..candidates.len())
                .filter(|&slot| {
                    !self.back[slot]
                        && !self.locked[slot]
                        && *transferred + candidates[slot].2 / 2.0 <= wanted
                })
                .max_by(|&a, &b| {
                    candidates[a]
                        .2
                        .total_cmp(&candidates[b].2)
                        .then(self.gain(a).cmp(&self.gain(b)))
                        .then(b.cmp(&a))
                });
            let Some(slot) = best else { break };
            self.flip(slot);
            *transferred += candidates[slot].2;
        }
    }

    /// The small nets with parts on both sides.
    fn spanning(&self) -> usize {
        self.count
            .iter()
            .filter(|count| count[0] > 0 && count[1] > 0)
            .count()
    }

    /// Fiduccia-Mattheyses passes: every free candidate changes sides once,
    /// best gain first, while the moved area stays within a twentieth of
    /// `wanted` (or as near as the first choice came); the pass keeps the
    /// prefix of its moves with the fewest spanning nets.
    fn refine(&mut self, candidates: &[(usize, usize, f64)], wanted: f64, transferred: &mut f64) {
        let slack = REFINE_SLACK * wanted;
        let low = (wanted - slack).min(*transferred);
        let high = (wanted + slack).max(*transferred);
        let pinned = self.locked.clone();
        for _ in 0..REFINE_PASSES {
            let mut moves = Vec::new();
            let (mut total, mut best, mut best_len) = (0i64, 0i64, 0usize);
            let mut area = *transferred;
            loop {
                let next = (0..candidates.len())
                    .filter(|&slot| {
                        let after = if self.back[slot] {
                            area - candidates[slot].2
                        } else {
                            area + candidates[slot].2
                        };
                        !self.locked[slot] && (low..=high).contains(&after)
                    })
                    .max_by_key(|&slot| {
                        (
                            self.gain(slot),
                            std::cmp::Reverse(self.pins[slot]),
                            std::cmp::Reverse(slot),
                        )
                    });
                let Some(slot) = next else { break };
                total += self.gain(slot);
                area += if self.back[slot] {
                    -candidates[slot].2
                } else {
                    candidates[slot].2
                };
                self.flip(slot);
                self.locked[slot] = true;
                moves.push(slot);
                if total > best {
                    best = total;
                    best_len = moves.len();
                }
                // A pass that has lost this much does not come back.
                if total < best - 64 {
                    break;
                }
            }
            for &slot in moves[best_len..].iter().rev() {
                self.flip(slot);
            }
            *transferred = (0..candidates.len())
                .filter(|&slot| self.back[slot])
                .map(|slot| candidates[slot].2)
                .sum();
            self.locked.clone_from(&pinned);
            if best == 0 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two ICs, each with three resistors on nets of their own, one net
    /// between the ICs and a connector, and a ground too wide to count.
    fn board() -> Expr {
        let mut footprints = String::new();
        for (ic, net) in [("U1", "A"), ("U2", "B")] {
            footprints.push_str(&format!(
                r#"(footprint "Lib:IC" (layer "F.Cu") (at 8 5)
                    (property "Reference" "{ic}")
                    (fp_rect (start -3 -3) (end 3 3) (layer "F.CrtYd"))
                    (pad "1" smd rect (at -2 -2) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "{net}1"))
                    (pad "2" smd rect (at -2 0) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "{net}2"))
                    (pad "3" smd rect (at -2 2) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "{net}3"))
                    (pad "4" smd rect (at 2 -2) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND"))
                    (pad "5" smd rect (at 2 2) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "IO")))"#
            ));
        }
        for (index, net) in ["A1", "A2", "A3", "B1", "B2", "B3"].iter().enumerate() {
            footprints.push_str(&format!(
                r#"(footprint "Lib:R" (layer "F.Cu") (at 8 5)
                    (property "Reference" "R{}")
                    (fp_rect (start -1.5 -1) (end 1.5 1) (layer "F.CrtYd"))
                    (pad "1" smd rect (at -1 0) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "{net}"))
                    (pad "2" smd rect (at 1 0) (size 0.5 0.5) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND")))"#,
                index + 1
            ));
        }
        footprints.push_str(
            r#"(footprint "Lib:Header" (layer "F.Cu") (at 8 5)
                (property "Reference" "J1")
                (fp_rect (start -1 -0.5) (end 1 0.5) (layer "F.CrtYd"))
                (pad "1" smd rect (at -0.5 0) (size 0.4 0.4) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "IO"))
                (pad "2" smd rect (at 0.5 0) (size 0.4 0.4) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND")))"#,
        );
        parse(&format!(
            r#"(kicad_pcb (version 20240108) (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
                (gr_rect (start 0 0) (end 16 11) (layer "Edge.Cuts")) {footprints})"#
        ))
        .unwrap()
    }

    fn config() -> KiCadBoardPlacerConfig {
        KiCadBoardPlacerConfig {
            constraints: Some(KiCadConstraintsSource::Inline(
                serde_json::from_value(serde_json::json!({"version": 1, "move_all": true}))
                    .unwrap(),
            )),
            ..Default::default()
        }
    }

    #[test]
    fn an_over_full_front_sends_one_ic_with_its_resistors_to_the_back() {
        let mut pcb = board();
        let lowered = lower_placement(&pcb, &config()).unwrap();
        let choice = assign_sides(&mut pcb, &lowered, &[], None).unwrap();
        assert!(choice.given.utilization[0] > choice.given.target_utilization);
        // One whole cluster: only the net between the ICs spans the sides
        // (and the ground, which every choice splits). The connector stays.
        assert_eq!(choice.moved, ["R1", "R2", "R3", "U1"]);
        let after = lower_placement(&pcb, &config()).unwrap();
        let report = sides_report(&after, &choice).unwrap();
        assert_eq!(report.moved_to_back, 4);
        assert_eq!(report.nets_on_both_sides, 2);
        assert!(report.utilization[0] < report.given[0]);
        assert!(report.utilization[1] > 0.0);
        let line = report.line();
        assert!(
            line.starts_with("the tool put 4 surface-mount parts on the back")
                && line.contains(r#"{"front":["R*","U*"]}"#),
            "{line}"
        );
    }

    /// A display as large as every other part together, on two nets of
    /// one IC (Bus Pirate 6: a display over 47 % of the board on twelve
    /// pads, which the designer has on the back; grown by nets alone the
    /// choice sent the 206 small parts there and left the display).
    #[test]
    fn one_large_part_of_few_nets_goes_to_the_back_alone() {
        let display = r#"(footprint "Lib:Display" (layer "F.Cu") (at 8 5)
                (property "Reference" "LCD1")
                (fp_rect (start -7.25 -4.75) (end 7.25 4.75) (layer "F.CrtYd"))
                (pad "1" smd rect (at -0.5 4) (size 0.4 0.4) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "B1"))
                (pad "2" smd rect (at 0.5 4) (size 0.4 0.4) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "B2")))"#;
        let mut pcb = parse(
            &encode(&board())
                .replacen(
                    "(footprint \"Lib:Header\"",
                    &format!("{display} (footprint \"Lib:Header\""),
                    1,
                )
                .replacen("(end 16 11)", "(end 30 12)", 1),
        )
        .unwrap();
        let lowered = lower_placement(&pcb, &config()).unwrap();
        let choice = assign_sides(&mut pcb, &lowered, &[], None).unwrap();
        assert!(choice.given.utilization[0] > choice.given.target_utilization);
        assert_eq!(choice.moved, ["LCD1"]);
        let after = lower_placement(&pcb, &config()).unwrap();
        let report = sides_report(&after, &choice).unwrap();
        // Its two nets span the sides; with every other candidate on the
        // back they did too, and the net at the connector with them.
        assert_eq!(report.nets_on_both_sides, 2);
    }

    /// A socket's pins take their field on the back: the back is that
    /// full before any part moves there, so fewer parts move than the
    /// room's numbers alone would send.
    #[test]
    fn a_through_hole_parts_pin_field_counts_on_the_back() {
        let socket = r#"(footprint "Lib:Socket" (layer "F.Cu") (at 8 5)
                (property "Reference" "XS1")
                (fp_rect (start -4 -3) (end 4 3) (layer "F.CrtYd"))
                (pad "1" thru_hole circle (at -3 -2) (size 1 1) (drill 0.6) (layers "*.Cu" "*.Mask") (net 1 "A1"))
                (pad "2" thru_hole circle (at 3 -2) (size 1 1) (drill 0.6) (layers "*.Cu" "*.Mask") (net 1 "B1"))
                (pad "3" thru_hole circle (at -3 2) (size 1 1) (drill 0.6) (layers "*.Cu" "*.Mask") (net 1 "GND"))
                (pad "4" thru_hole circle (at 3 2) (size 1 1) (drill 0.6) (layers "*.Cu" "*.Mask") (net 1 "IO")))"#;
        let mut pcb = parse(&encode(&board()).replacen(
            "(footprint \"Lib:Header\"",
            &format!("{socket} (footprint \"Lib:Header\""),
            1,
        ))
        .unwrap();
        let lowered = lower_placement(&pcb, &config()).unwrap();
        let [front, back] = pin_fields(&lowered.problem);
        assert_eq!(front, 0.0);
        // The box around the four pads (7 x 5 mm) with the spacing, less
        // than the body's 8 x 6 mm with it.
        let spacing = lowered.problem.spacing;
        assert!(
            (back - (7.0 + spacing) * (5.0 + spacing)).abs() < 1e-6,
            "{back}"
        );
        let room = crate::placement_room::room(&lowered.problem, &lowered.references, false);
        assert_eq!(
            room.parts_mm2[1], 0.0,
            "the room counts it on the front only"
        );
        let without_pins =
            (room.parts_mm2[0] * room.usable_mm2[1]) / (room.usable_mm2[0] + room.usable_mm2[1]);
        let choice = assign_sides(&mut pcb, &lowered, &[], None).unwrap();
        assert!(!choice.moved.is_empty());
        let moved: f64 = choice
            .moved
            .iter()
            .map(|reference| {
                let index = lowered
                    .references
                    .iter()
                    .position(|other| other == reference)
                    .unwrap();
                let [width, height] = lowered.problem.components[index].body_size;
                (width + spacing) * (height + spacing)
            })
            .sum();
        assert!(moved < without_pins, "{moved} of {without_pins}");
        let after = lower_placement(&pcb, &config()).unwrap();
        let report = sides_report(&after, &choice).unwrap();
        assert!(report.pin_fields[1] > 0.0 && report.pin_fields[0] == 0.0);
        assert!(
            report
                .line()
                .contains("beside the pins of the front's through-hole parts")
        );
    }

    /// An IC of 32 pads stays on the front although moving it would cost
    /// no net (all its pads are on the ground).
    #[test]
    fn a_large_ic_stays_on_the_front() {
        let pads: String = (0..32)
            .map(|pad| {
                format!(
                    r#"(pad "{}" smd rect (at {} {}) (size 0.2 0.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND"))"#,
                    pad + 1,
                    -2.0 + 0.5 * (pad % 8) as f64,
                    -1.0 + 0.6 * (pad / 8) as f64,
                )
            })
            .collect();
        let large = format!(
            r#"(footprint "Lib:QFP" (layer "F.Cu") (at 8 5)
                (property "Reference" "U9")
                (fp_rect (start -3 -2) (end 3 2) (layer "F.CrtYd")) {pads})"#
        );
        let mut pcb = parse(&encode(&board()).replacen(
            "(footprint \"Lib:Header\"",
            &format!("{large} (footprint \"Lib:Header\""),
            1,
        ))
        .unwrap();
        let lowered = lower_placement(&pcb, &config()).unwrap();
        let choice = assign_sides(&mut pcb, &lowered, &[], None).unwrap();
        assert!(!choice.moved.is_empty());
        assert!(
            !choice.moved.contains(&"U9".to_string()),
            "{:?}",
            choice.moved
        );
        assert!(!choice.front_only.iter().any(|entry| entry == "U*"));
        // Named in allow_back it may move, as any part the user names.
        let mut pcb = parse(&encode(&board()).replacen(
            "(footprint \"Lib:Header\"",
            &format!("{large} (footprint \"Lib:Header\""),
            1,
        ))
        .unwrap();
        let choice = assign_sides(&mut pcb, &lowered, &["U9".into()], None).unwrap();
        assert_eq!(choice.moved, ["U9"]);
    }

    #[test]
    fn a_free_part_on_the_back_says_the_sides_were_chosen() {
        let mut pcb = board();
        let Expr::List(items) = &mut pcb else {
            unreachable!()
        };
        let r6 = items
            .iter_mut()
            .rfind(|item| crate::kicad_nets::footprint_reference(item).as_deref() == Some("R6"))
            .unwrap();
        pcb_kicad_file::flip::flip_footprint(r6).unwrap();
        let before = encode(&pcb);
        let lowered = lower_placement(&pcb, &config()).unwrap();
        let choice = assign_sides(&mut pcb, &lowered, &[], None).unwrap();
        assert!(choice.moved.is_empty());
        assert_eq!(encode(&pcb), before);
        let report = sides_report(&lowered, &choice).unwrap();
        let line = report.line();
        assert!(
            line.starts_with("the front side is ")
                && line
                    .contains("the tool moved no part: the input has free parts on the back (R6"),
            "{line}"
        );
        // Named in allow_back, the resistors may move all the same, and
        // only they.
        let allowed = ["R*".to_string()];
        let choice = assign_sides(&mut pcb, &lowered, &allowed, None).unwrap();
        assert!(!choice.moved.is_empty());
        assert!(choice.moved.iter().all(|part| part.starts_with('R')));
    }

    #[test]
    fn a_board_with_room_on_the_front_is_left_and_reports_nothing() {
        let text = encode(&board()).replace("(end 16 11)", "(end 40 30)");
        let mut pcb = parse(&text).unwrap();
        let lowered = lower_placement(&pcb, &config()).unwrap();
        let choice = assign_sides(&mut pcb, &lowered, &[], None).unwrap();
        assert!(choice.moved.is_empty());
        assert_eq!(encode(&pcb), text);
        assert!(sides_report(&lowered, &choice).is_none());
    }
}
