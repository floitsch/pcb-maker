// Copyright (C) 2026 Florian Loitsch.

//! The design review (docs/design-review.md, docs/agents/review.md): the
//! questionable design choices the tool can tell from a board file, as a
//! list of findings. Each finding has a rule (a stable id), a severity,
//! what and where, why it matters, what to do and the entry that accepts
//! it. A review never changes a verdict: it informs.
//!
//! The rules live in `review/` by group; each reads the `Context` (the
//! parts, tracks, vias, zones and outline, read once) and pushes `Raw`
//! findings. `review_board` runs the rules the profile turns on, takes
//! the accepted findings out (`review.json`, `Accepted`) and orders the
//! rest. Nothing here ranks boards: there is no score.

use super::*;

mod dfm;
mod emc;
mod mech;
mod power;
mod service;

/// The format of `review.json` and of the findings file.
pub const REVIEW_VERSION: u32 = 1;

/// The file of accepted findings, kept with the project.
pub const REVIEW_FILE: &str = "review.json";

/// The findings file a run writes into its output directory.
pub const REVIEW_FINDINGS_FILE: &str = "review-findings.json";

/// What the board is for: decides which rules run and how grave some are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KiCadReviewProfile {
    /// A board for oneself: a few copies, soldered or assembled once.
    #[default]
    Personal,
    /// A product: assembled in volume, tested, sold. Adds the rules of
    /// volume assembly, test access and protection at the connectors.
    Commercial,
}

impl KiCadReviewProfile {
    pub fn name(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Commercial => "commercial",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "personal" => Some(Self::Personal),
            "commercial" => Some(Self::Commercial),
            _ => None,
        }
    }
}

/// How likely a finding is a problem. Ordered: the gravest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KiCadReviewSeverity {
    /// Wrong on most boards: fix it or know why not.
    LikelyProblem,
    /// Often a problem, sometimes meant: look at it once.
    WorthALook,
    /// A habit of good boards that this one does not follow.
    Note,
}

impl KiCadReviewSeverity {
    pub fn name(self) -> &'static str {
        match self {
            Self::LikelyProblem => "likely-problem",
            Self::WorthALook => "worth-a-look",
            Self::Note => "note",
        }
    }
}

use KiCadReviewSeverity::{LikelyProblem, Note, WorthALook};

/// The groups, in the order they are printed.
pub const REVIEW_GROUPS: [(&str, &str); 6] = [
    ("power", "electrical and power"),
    ("emc", "signal integrity and EMC"),
    ("dfm", "manufacturing and assembly"),
    ("mech", "mechanical"),
    ("test", "test and service"),
    ("doc", "documentation"),
];

/// A rule of the review. Its group is the part of its id before the dot.
pub struct KiCadReviewRule {
    pub id: &'static str,
    /// What it reports, in a few words.
    pub title: &'static str,
    /// Why it matters, in one sentence.
    pub why: &'static str,
    /// What to do about a finding.
    pub fix: &'static str,
    /// Runs only for a commercial board.
    pub commercial_only: bool,
    run: fn(&Context, &mut Vec<Raw>),
}

impl KiCadReviewRule {
    pub fn group(&self) -> &'static str {
        self.id.split('.').next().unwrap_or("")
    }
}

const fn rule(
    id: &'static str,
    title: &'static str,
    why: &'static str,
    fix: &'static str,
    run: fn(&Context, &mut Vec<Raw>),
) -> KiCadReviewRule {
    KiCadReviewRule {
        id,
        title,
        why,
        fix,
        commercial_only: false,
        run,
    }
}

const fn commercial(mut rule: KiCadReviewRule) -> KiCadReviewRule {
    rule.commercial_only = true;
    rule
}

fn nothing(_: &Context, _: &mut Vec<Raw>) {}

/// The rule the layer above fills in from the project's rules (which nets
/// are on a power path needs the net classes): listed here so that it can
/// be switched off and accepted like any other.
pub const THIN_TRACK_RULE: &str = "power.thin-track";
/// The rule the layer above fills in from the pairs' pad orders.
pub const PAIR_ORDER_RULE: &str = "emc.pair-crossed-ends";

/// Every rule, in the order of the documentation.
pub static REVIEW_RULES: [KiCadReviewRule; 29] = [
    rule(
        THIN_TRACK_RULE,
        "a power path's narrowest track carries little current",
        "A power path carries what its narrowest stretch carries: over that current the stretch heats up and drops voltage.",
        "Hold the current the net carries against the finding's figure; where it is more, give the net a class with a track width (router config net_classes) or widen the stretch, else accept it.",
        nothing,
    ),
    rule(
        "power.decoupling-far",
        "an IC has no decoupling capacitor near its supply pins",
        "The capacitor supplies the IC's switching current through the inductance of the path between them; far away it does little.",
        "A finding of an IC: move a capacitor of the rail to its supply pin (a near entry in constraints.json holds it there). A finding of a rail (fewer capacitors than ICs, or none): add capacitors in the schematic, or accept it where the ICs are slow or share one by intent.",
        power::decoupling_far,
    ),
    rule(
        "power.usb-c-cc",
        "a USB-C receptacle's CC pins cannot tell a source to supply power",
        "A USB-C source turns VBUS on only when it sees 5.1 kOhm to ground on a CC pin; two pins on one resistor fail with marked cables, open pins get no power from a C-to-C cable.",
        "Give CC1 and CC2 each their own 5.1 kOhm resistor to ground (a device), or their own pull-up or controller (a source).",
        power::usb_c_cc,
    ),
    rule(
        "power.i2c-pull-up",
        "an I2C bus has no pull-up resistor on the board",
        "I2C lines are open drain: without a pull-up the bus stays low, and a microcontroller's internal pull-up is too weak for more than slow, short buses.",
        "Add a pull-up (2.2 to 10 kOhm) per line to the bus supply, or accept the finding when a module or the other board has them.",
        power::i2c_pull_up,
    ),
    rule(
        "power.switch-inductor-far",
        "a switching converter's inductor is far from its switch pin",
        "The switch node carries the converter's full edge: a long one radiates and couples into everything beside it.",
        "Place the inductor at the switch pin and keep the node's copper short and compact.",
        power::switch_inductor_far,
    ),
    rule(
        "power.exposed-pad-no-vias",
        "an exposed pad has no vias to the other layers",
        "A power part's exposed pad sheds its heat into the board; on one layer alone it has a fraction of the copper its datasheet assumes.",
        "Put a grid of vias in the pad (0.3 mm drill at about 1.2 mm pitch, per the datasheet) to a pour on the other side or an inner plane.",
        power::exposed_pad_no_vias,
    ),
    rule(
        "power.mains-clearance",
        "copper of a mains net is close to other copper",
        "Between mains and anything a person can touch the safety standards ask for millimetres of creepage, far more than a board's ordinary clearance.",
        "Keep 2.5 mm between mains nets and other copper and twice that to anything a person can touch, or cut a slot; the product's safety standard decides the figures.",
        power::mains_clearance,
    ),
    rule(
        "emc.plane-gap",
        "a fast signal crosses a gap in its reference plane",
        "The return current follows the track on the plane beside it; at a gap it detours, and the loop that makes radiates and picks up noise.",
        "Route the track over unbroken ground, move the tracks that cut the plane, or close the gap; a stitching capacitor or via beside the crossing is the lesser fix.",
        emc::plane_gap,
    ),
    rule(
        "emc.no-ground-pour",
        "a board with ICs has no ground pour or plane",
        "Without a plane every signal's return current takes the ground tracks, in loops that radiate and couple.",
        "Pour ground on one layer (the router config's add_pours) and keep it as whole as the routing allows.",
        emc::no_ground_pour,
    ),
    rule(
        "emc.crystal-far",
        "a crystal is far from the pins it drives",
        "The oscillator's tracks are high-impedance and pick up noise; long ones add stray capacitance that detunes the crystal and can keep it from starting.",
        "Place the crystal and its load capacitors at the oscillator pins.",
        emc::crystal_far,
    ),
    rule(
        "emc.track-under-crystal",
        "other signals run under a crystal on its own layer",
        "A track under the crystal couples into the oscillator's high-impedance nodes, and the oscillator into the track.",
        "Route the tracks around the crystal and leave ground under it.",
        emc::track_under_crystal,
    ),
    rule(
        "emc.antenna-not-at-edge",
        "an antenna or radio module sits away from every board edge",
        "A board antenna needs free space: with copper and parts around it its range drops by a large factor.",
        "Place the module with its antenna at or over a board edge, with no copper under the antenna on any layer (an edge entry in constraints.json).",
        emc::antenna_not_at_edge,
    ),
    rule(
        "emc.pair-skew",
        "the two lines of a differential pair differ in length by more than the interface tolerates",
        "A length difference turns part of the differential signal into common mode, which radiates, and at high rates closes the eye.",
        "Match the lengths near the mismatched end (the route does it where the shorter line has room; verdict.diff_pairs.pairs[].skew_note says why not), or accept it for a link that runs slower than the tolerance assumes (USB at full speed).",
        emc::pair_skew,
    ),
    rule(
        "emc.pair-apart",
        "the two lines of a fast differential pair run apart",
        "Apart, the two lines are two single-ended tracks: each picks up and radiates on its own, and the impedance the interface asks of the pair is not there.",
        "Route the two lines side by side (the route's verdict.diff_pairs names why it did not: often the pads at one end, or series parts standing apart), or accept it for a link that runs slowly.",
        emc::pair_apart,
    ),
    rule(
        PAIR_ORDER_RULE,
        "a differential pair's two ends hold their pads in opposite orders",
        "The two lines must cross on the way, which costs vias or a detour and breaks the pair's coupling.",
        "Swap the two pins at one end in the schematic where the part allows it (many receivers can invert a pair), or accept the crossing.",
        nothing,
    ),
    rule(
        "emc.usb-no-esd",
        "a USB connector's data lines have no ESD protection",
        "A cable brings discharges of several kilovolts straight to the data pins of the IC behind the connector.",
        "Add a low-capacitance TVS array at the connector, between it and the IC.",
        emc::usb_no_esd,
    ),
    rule(
        "emc.esd-far",
        "an ESD protector is far from the connector it guards",
        "The discharge must reach the protector before the IC: the track between connector and protector radiates the pulse into the board.",
        "Place the protector at the connector's pins, with the signal passing over its pads.",
        emc::esd_far,
    ),
    rule(
        "dfm.via-in-pad",
        "an open via sits in a small SMD pad, or in any SMD pad where the router config forbids it",
        "Solder runs down the hole during reflow and leaves the joint starved or the part tilted.",
        "Move the via beside the pad, or have the fab fill and cap it (via_in_pad in the router config writes such vias).",
        dfm::via_in_pad,
    ),
    commercial(rule(
        "dfm.tombstone",
        "a small two-pad part has very unequal copper at its pads",
        "The pad with less copper melts first and its surface tension can stand the part on end.",
        "Bring a track of the same width to both pads, or connect the pad in the pour through thermal relief.",
        dfm::tombstone,
    )),
    rule(
        "dfm.solid-through-hole",
        "through-hole pads join a pour without thermal relief",
        "The pour pulls the iron's heat away: the joint stays cold or takes long enough to lift the pad.",
        "Connect the pads through thermal relief (the zone's pad connection), unless the pad carries a current that needs the solid joint.",
        dfm::solid_through_hole,
    ),
    rule(
        "dfm.fine-features",
        "the board needs finer features than the standard service of common fabs",
        "Tracks, holes and rings under the standard limits cost more, take longer or are refused, depending on the fab.",
        "Check the fab's capabilities for the named feature, or widen it where the board has the room.",
        dfm::fine_features,
    ),
    commercial(rule(
        "dfm.fiducials",
        "a side with SMD parts has fewer than two fiducials",
        "The placement machine finds the board by its fiducials; without them it uses pads or holes, which is less exact and some assemblers refuse.",
        "Add three fiducials per assembled side (1 mm copper dot, 2 mm mask opening) in a non-symmetric pattern, or ask the assembler whether the panel's are enough.",
        dfm::fiducials,
    )),
    commercial(rule(
        "dfm.few-parts-on-second-side",
        "a few SMD parts make the second side an assembly pass of its own",
        "A second side is a second stencil, a second pass and a second reflow for the whole lot.",
        "Move the few parts to the main side if they fit there.",
        dfm::few_parts_on_second_side,
    )),
    rule(
        "mech.connector-not-at-edge",
        "a connector with a plug side does not face out at a board edge",
        "A plug that cannot reach its connector, or a cable that crosses the board, is found only when the board is in hand.",
        "Place the connector at the edge with its opening outwards (an edge entry in constraints.json), or accept it for a connector used inside the case.",
        mech::connector_not_at_edge,
    ),
    rule(
        "mech.mounting-hole-clearance",
        "copper or parts lie under a mounting screw's head",
        "The screw head or a washer cuts through the solder mask into the tracks, or does not seat because of a part.",
        "Keep tracks of other nets and parts out of the head's circle (about 1.8 times the hole's diameter).",
        mech::mounting_hole_clearance,
    ),
    rule(
        "mech.no-mounting-holes",
        "a board of some size has no mounting holes",
        "A board held only by its connectors takes every plug's force in its solder joints.",
        "Add mounting holes (the footprints in constraints.json's add), or accept it for a board that is held by its case or its headers.",
        mech::no_mounting_holes,
    ),
    rule(
        "test.debug-access",
        "a microcontroller's debug pins reach no connector or test point",
        "Without access to the debug or programming pins the part cannot be flashed or debugged once soldered.",
        "Bring the pins to a header, a Tag-Connect footprint or test points.",
        service::debug_access,
    ),
    commercial(rule(
        "test.probe-access",
        "most nets have no test point or through-hole pad to probe",
        "A test fixture needs a place to land on each net; without it a fault in production is found late, at function test, or not at all.",
        "Add test points (1 mm pads on one side, 2.54 mm apart where there is room) to the supplies and the signals worth testing.",
        service::probe_access,
    )),
    rule(
        "doc.no-revision",
        "the board carries no name with a revision or date",
        "Two revisions of a board that look alike get mixed up on the bench, and the wrong firmware or parts go on.",
        "Put the board's name and revision on the silkscreen or in copper (a text with ${REVISION} follows the title block).",
        service::no_revision,
    ),
];

/// The rule of an id.
pub fn review_rule(id: &str) -> Option<&'static KiCadReviewRule> {
    REVIEW_RULES.iter().find(|rule| rule.id == id)
}

/// A finding as a rule makes it.
pub(super) struct Raw {
    pub rule: &'static str,
    pub severity: KiCadReviewSeverity,
    /// What it is about, as the accepted entry names it: a part
    /// (`U3`), a pin (`U3:5`), a pad (`U1.39`), a net (`USB_D+`, a rail `+3V3`), a part
    /// and a net (`U3 +3V3`), `board`.
    pub object: String,
    pub what: String,
    pub nets: Vec<String>,
    pub parts: Vec<String>,
    pub layer: Option<String>,
    pub at: Option<[f64; 2]>,
    /// This finding's own advice, for the rule's.
    pub fix: Option<String>,
}

impl Raw {
    pub(super) fn new(
        rule: &'static str,
        severity: KiCadReviewSeverity,
        object: impl Into<String>,
        what: impl Into<String>,
    ) -> Self {
        Self {
            rule,
            severity,
            object: object.into(),
            what: what.into(),
            nets: Vec::new(),
            parts: Vec::new(),
            layer: None,
            at: None,
            fix: None,
        }
    }

    /// What to do about this finding, where the rule's own advice does not
    /// hold for it.
    pub(super) fn fix(mut self, fix: &str) -> Self {
        self.fix = Some(fix.to_string());
        self
    }

    pub(super) fn nets<S: Into<String>>(mut self, nets: impl IntoIterator<Item = S>) -> Self {
        self.nets = nets.into_iter().map(Into::into).collect();
        self
    }

    pub(super) fn parts<S: Into<String>>(mut self, parts: impl IntoIterator<Item = S>) -> Self {
        self.parts = parts.into_iter().map(Into::into).collect();
        self
    }

    pub(super) fn layer(mut self, layer: &str) -> Self {
        self.layer = Some(layer.to_string());
        self
    }

    pub(super) fn at(mut self, at: [f64; 2]) -> Self {
        self.at = Some([round(at[0]), round(at[1])]);
        self
    }
}

/// A finding of the review, as it is written and printed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KiCadReviewFinding {
    pub rule: String,
    pub group: String,
    pub severity: KiCadReviewSeverity,
    pub object: String,
    pub what: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub nets: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// A place on the board, in the board file's millimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    pub why: String,
    pub fix: String,
    /// Where the rule is described.
    pub doc: String,
    /// The entry that accepts this finding in `review.json`'s `accept`
    /// (its reason left to fill in).
    pub accept: KiCadReviewAccept,
}

/// An accepted finding: a rule for the whole board, or a rule and the
/// object of one finding, with the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KiCadReviewAccept {
    pub rule: String,
    /// The finding's `object`; absent: every finding of the rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    pub reason: String,
}

/// `review.json`: the profile, the rules switched off and the accepted
/// findings of one project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KiCadReviewSettings {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// What the board is for: `personal` (the default) or `commercial`.
    #[serde(default, rename = "product", skip_serializing_if = "Option::is_none")]
    pub profile: Option<KiCadReviewProfile>,
    /// Rule ids that do not run on this board.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accept: Vec<KiCadReviewAccept>,
}

impl KiCadReviewSettings {
    /// Reads and checks a `review.json`: the version, the rule ids and a
    /// reason on every accepted entry. The errors are the input's.
    pub fn read(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|error| {
            exit::input_error(format!("failed to read {}: {error}", path.display()))
        })?;
        let settings: Self = serde_json::from_str(&text)
            .map_err(|error| exit::input_error(format!("{}: {error}", path.display())))?;
        settings
            .check()
            .map_err(|error| exit::input_error(format!("{}: {error}", path.display())))?;
        Ok(settings)
    }

    fn check(&self) -> Result<(), String> {
        if self.version != REVIEW_VERSION {
            return Err(format!(
                "version {} is not read by this pcb-maker (it reads version {REVIEW_VERSION})",
                self.version
            ));
        }
        let known = |id: &str, place: &str| {
            review_rule(id).map(|_| ()).ok_or_else(|| {
                let group = id.split('.').next().unwrap_or("");
                let near: Vec<&str> = REVIEW_RULES
                    .iter()
                    .filter(|rule| rule.group() == group)
                    .map(|rule| rule.id)
                    .collect();
                if near.is_empty() {
                    format!(
                        "{place} names the rule {id:?}, which this pcb-maker does not have (docs/agents/review.md lists the rules)"
                    )
                } else {
                    format!(
                        "{place} names the rule {id:?}, which this pcb-maker does not have; the rules of its group: {}",
                        near.join(", ")
                    )
                }
            })
        };
        for id in &self.off {
            known(id, "off")?;
        }
        for (index, entry) in self.accept.iter().enumerate() {
            known(&entry.rule, &format!("accept[{index}]"))?;
            if entry.reason.trim().is_empty() {
                return Err(format!(
                    "accept[{index}] ({}) has an empty reason: say why the finding is accepted, for whoever reads the board next",
                    entry.rule
                ));
            }
        }
        Ok(())
    }
}

/// How the findings count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct KiCadReviewSummary {
    pub findings: usize,
    pub likely_problem: usize,
    pub worth_a_look: usize,
    pub note: usize,
    /// Findings an entry of `accept` took out.
    pub accepted: usize,
    /// Findings per group (`power`, `emc`, `dfm`, `mech`, `test`, `doc`).
    pub by_group: BTreeMap<String, usize>,
}

/// A rule that did not run, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KiCadReviewNotRun {
    pub rule: String,
    pub reason: String,
}

/// The review of one board.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KiCadReview {
    pub schema_version: u32,
    pub board_id: String,
    #[serde(rename = "product")]
    pub profile: KiCadReviewProfile,
    /// The `review.json` that was read, if there was one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_file: Option<String>,
    pub summary: KiCadReviewSummary,
    /// The findings: the gravest first, then by group, rule and object.
    pub findings: Vec<KiCadReviewFinding>,
    /// Accepted findings per rule (counts only).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub accepted: BTreeMap<String, usize>,
    /// Entries of `accept` that match no finding any more: remove them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stale: Vec<KiCadReviewAccept>,
    /// The rules that ran.
    pub rules: Vec<String>,
    /// Rules switched off in `review.json`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
    /// Rules that could not judge this board (no stored zone fill, ...).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_run: Vec<KiCadReviewNotRun>,
}

/// A via of the board with its net and span.
pub(super) struct Via {
    pub at: [f64; 2],
    pub size: f64,
    pub drill: f64,
    pub net: Option<String>,
}

/// One stored fill polygon of a zone.
pub(super) struct Fill {
    pub layer: String,
    pub points: Vec<[f64; 2]>,
    pub bounds: [f64; 4],
}

impl Fill {
    pub(super) fn contains(&self, point: [f64; 2]) -> bool {
        point[0] >= self.bounds[0]
            && point[0] <= self.bounds[2]
            && point[1] >= self.bounds[1]
            && point[1] <= self.bounds[3]
            && point_in_polygon(point, &self.points)
    }

    pub(super) fn area(&self) -> f64 {
        let n = self.points.len();
        (0..n)
            .map(|i| {
                let (a, b) = (self.points[i], self.points[(i + 1) % n]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            .abs()
            / 2.0
    }
}

/// A copper zone (no keepout, no teardrop).
pub(super) struct Zone {
    pub net: Option<String>,
    /// Pads join it solid (`connect_pads yes`); `thru_hole_only`: SMD
    /// pads solid, through-hole pads through thermal relief.
    pub solid: bool,
    pub fills: Vec<Fill>,
}

/// What the rules read, made once per board.
pub(super) struct Context<'a> {
    pub pcb: &'a Expr,
    pub parts: Vec<Part>,
    /// The footprints, parallel to `parts`.
    pub footprints: Vec<&'a Expr>,
    pub tracks: Vec<Track>,
    pub vias: Vec<Via>,
    pub board_vias: Vec<BoardVia>,
    /// The copper layers from front to back.
    pub copper: Vec<String>,
    /// The outline and the cutouts as closed loops.
    pub edges: Vec<Vec<[f64; 2]>>,
    pub board: Option<[f64; 4]>,
    pub rails: BTreeSet<String>,
    pub zones: Vec<Zone>,
    pub profile: KiCadReviewProfile,
    /// The run that routed the board had `via_in_pad: false`.
    pub no_vias_in_pads: bool,
    /// Per net, its pads as (part, pad) indices.
    pub net_pads: BTreeMap<String, Vec<(usize, usize)>>,
    /// Rules that could not judge the board, noted while they ran.
    pub not_run: std::cell::RefCell<Vec<KiCadReviewNotRun>>,
}

fn bounds_of(points: &[[f64; 2]]) -> [f64; 4] {
    points.iter().fold(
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
}

fn zones_of(pcb: &Expr, names: &NetNames) -> Vec<Zone> {
    let codes = net_codes(pcb);
    let mut zones = Vec::new();
    for zone in pcb
        .children()
        .iter()
        .filter(|item| item.head() == Some("zone"))
    {
        let teardrop = zone
            .child("attr")
            .is_some_and(|attr| attr.child("teardrop").is_some());
        if zone.child("keepout").is_some() || teardrop {
            continue;
        }
        let layers = zone_layers(zone);
        let net = form_atom(zone, "net_name", 1)
            .filter(|name| !name.is_empty())
            .or_else(|| item_net(zone, &codes))
            .filter(|name| !name.is_empty())
            .map(|raw| names.normalize(raw).to_string());
        let solid = zone
            .child("connect_pads")
            .and_then(|connect| connect.children().get(1))
            .and_then(Expr::atom)
            == Some("yes");
        let mut fills = Vec::new();
        for fill in zone
            .children()
            .iter()
            .filter(|item| item.head() == Some("filled_polygon"))
        {
            let Some(layer) = form_atom(fill, "layer", 1)
                .map(str::to_string)
                .or_else(|| layers.first().cloned())
            else {
                continue;
            };
            let Ok(points) = outline::pts_points(fill) else {
                continue;
            };
            if points.len() < 3 {
                continue;
            }
            let bounds = bounds_of(&points);
            fills.push(Fill {
                layer,
                points,
                bounds,
            });
        }
        zones.push(Zone { net, solid, fills });
    }
    zones
}

fn vias_of(pcb: &Expr, names: &NetNames) -> Vec<Via> {
    let codes = net_codes(pcb);
    pcb.children()
        .iter()
        .filter(|item| item.head() == Some("via"))
        .filter_map(|item| {
            let at = form_at(item).ok()?;
            Some(Via {
                at: [at[0], at[1]],
                size: form_f64(item, "size", 1).unwrap_or(0.0),
                drill: form_f64(item, "drill", 1).unwrap_or(0.0),
                net: item_net(item, &codes).map(|raw| names.normalize(raw).to_string()),
            })
        })
        .collect()
}

fn copper_layers(pcb: &Expr) -> Vec<String> {
    pcb.child("layers")
        .map(Expr::children)
        .unwrap_or_default()
        .iter()
        .filter_map(|layer| layer.children().get(1).and_then(Expr::atom))
        .filter(|name| name.ends_with(".Cu"))
        .map(str::to_string)
        .collect()
}

impl<'a> Context<'a> {
    fn of(
        pcb: &'a Expr,
        profile: KiCadReviewProfile,
        no_vias_in_pads: bool,
    ) -> Result<Self, String> {
        let names = NetNames::of(pcb);
        let parts = parts_of(pcb, &names)?;
        let footprints: Vec<&Expr> = pcb
            .children()
            .iter()
            .filter(|item| item.head() == Some("footprint"))
            .collect();
        let (tracks, board_vias) = tracks_and_vias_of(pcb, &names)?;
        let (edges, board) = match outline::board_loops(pcb) {
            Ok(loops) => {
                let board = bounds_of(&loops.outline);
                let mut edges = vec![loops.outline];
                edges.extend(loops.cutouts);
                (edges, Some(board))
            }
            Err(_) => (Vec::new(), None),
        };
        let rails = supply_rails(&parts);
        let mut net_pads: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
        for (p, part) in parts.iter().enumerate() {
            for (q, pad) in part.pads.iter().enumerate() {
                if let Some(net) = &pad.net {
                    net_pads.entry(net.clone()).or_default().push((p, q));
                }
            }
        }
        Ok(Self {
            pcb,
            footprints,
            tracks,
            vias: vias_of(pcb, &names),
            board_vias,
            copper: copper_layers(pcb),
            edges,
            board,
            rails,
            zones: zones_of(pcb, &names),
            profile,
            no_vias_in_pads,
            net_pads,
            parts,
            not_run: std::cell::RefCell::new(Vec::new()),
        })
    }

    pub(super) fn commercial(&self) -> bool {
        self.profile == KiCadReviewProfile::Commercial
    }

    /// The parts that are fitted and have pads.
    pub(super) fn fitted(&self) -> impl Iterator<Item = &Part> {
        self.parts
            .iter()
            .filter(|part| !part.unfitted && !part.pads.is_empty())
    }

    /// The pads of a net with their parts.
    pub(super) fn pads_of(&self, net: &str) -> impl Iterator<Item = (&Part, &Pad)> {
        self.net_pads
            .get(net)
            .into_iter()
            .flatten()
            .map(|(p, q)| (&self.parts[*p], &self.parts[*p].pads[*q]))
    }

    /// The distance from a point to the nearest board edge (the outline
    /// or a cutout); `None` without an outline.
    pub(super) fn edge_distance(&self, point: [f64; 2]) -> Option<f64> {
        self.edges
            .iter()
            .flat_map(|edge| (0..edge.len()).map(move |i| (edge[i], edge[(i + 1) % edge.len()])))
            .map(|(a, b)| point_segment_distance_squared(point, a, b))
            .reduce(f64::min)
            .map(f64::sqrt)
    }

    /// The gap between a box and the nearest board edge, from the box's
    /// corners and side middles (0 for a box that reaches over the edge).
    pub(super) fn box_edge_gap(&self, b: [f64; 4]) -> Option<f64> {
        let (mx, my) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        let outline = self.edges.first()?;
        let points = [
            [b[0], b[1]],
            [b[2], b[1]],
            [b[2], b[3]],
            [b[0], b[3]],
            [mx, b[1]],
            [mx, b[3]],
            [b[0], my],
            [b[2], my],
        ];
        if points
            .iter()
            .any(|point| !point_in_polygon(*point, outline))
        {
            return Some(0.0);
        }
        points
            .iter()
            .filter_map(|point| self.edge_distance(*point))
            .reduce(f64::min)
    }

    pub(super) fn skip(&self, rule: &str, reason: &str) {
        self.not_run.borrow_mut().push(KiCadReviewNotRun {
            rule: rule.to_string(),
            reason: reason.to_string(),
        });
    }
}

/// A footprint's pads with their kind and drill, parallel to its part's.
pub(super) fn holes_of(footprint: &Expr) -> Vec<(&str, f64)> {
    footprint
        .children()
        .iter()
        .filter(|child| child.head() == Some("pad"))
        .map(|pad| {
            let kind = pad.children().get(2).and_then(Expr::atom).unwrap_or("");
            let drill = pad.child("drill").map_or(0.0, |drill| {
                drill
                    .children()
                    .iter()
                    .skip(1)
                    .filter_map(Expr::atom)
                    .filter_map(|text| text.parse::<f64>().ok())
                    .fold(0.0, f64::max)
            });
            (kind, drill)
        })
        .collect()
}

/// A length for a message: one decimal, no trailing zero.
pub(super) fn mm(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_string()
}

/// A width for a message: three decimals, trailing zeros dropped.
pub(super) fn fine(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `items` as a list for a message: the first `limit`, then how many more.
pub(super) fn listed(items: &[String], limit: usize) -> String {
    let mut text = items
        .iter()
        .take(limit)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if items.len() > limit {
        text.push_str(&format!(" and {} more", items.len() - limit));
    }
    text
}

/// Where a rule is described.
fn doc_anchor(rule: &str) -> String {
    format!("docs/agents/review.md#{}", rule.replace('.', "-"))
}

/// The findings of `pcb` under `settings`, with `extra` findings of the
/// layer above (the rules it fills in) judged like the others.
/// `no_vias_in_pads`: the board was routed with `via_in_pad: false`.
pub fn review_board(
    pcb: &Expr,
    board_id: &str,
    settings: &KiCadReviewSettings,
    profile: KiCadReviewProfile,
    no_vias_in_pads: bool,
    extra: Vec<KiCadReviewExtra>,
) -> Result<KiCadReview, String> {
    let context = Context::of(pcb, profile, no_vias_in_pads)?;
    let mut raw = Vec::new();
    let mut rules = Vec::new();
    let mut off = Vec::new();
    for rule in &REVIEW_RULES {
        if rule.commercial_only && profile != KiCadReviewProfile::Commercial {
            continue;
        }
        if settings.off.iter().any(|id| id == rule.id) {
            off.push(rule.id.to_string());
            continue;
        }
        rules.push(rule.id.to_string());
        (rule.run)(&context, &mut raw);
    }
    for finding in extra {
        let Some(rule) = review_rule(&finding.rule) else {
            continue;
        };
        if !rules.iter().any(|id| id == rule.id) {
            continue;
        }
        raw.push(Raw {
            rule: rule.id,
            severity: finding.severity,
            object: finding.object,
            what: finding.what,
            nets: finding.nets,
            parts: finding.parts,
            layer: finding.layer,
            at: finding.at.map(|at| [round(at[0]), round(at[1])]),
            fix: None,
        });
    }
    let mut used = vec![false; settings.accept.len()];
    let mut accepted: BTreeMap<String, usize> = BTreeMap::new();
    let mut findings = Vec::new();
    for finding in raw {
        let matching: Vec<usize> = settings
            .accept
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry.rule == finding.rule
                    && entry
                        .object
                        .as_ref()
                        .is_none_or(|object| *object == finding.object)
            })
            .map(|(index, _)| index)
            .collect();
        if !matching.is_empty() {
            for index in matching {
                used[index] = true;
            }
            *accepted.entry(finding.rule.to_string()).or_default() += 1;
            continue;
        }
        let rule = review_rule(finding.rule).expect("a finding names its rule");
        findings.push(KiCadReviewFinding {
            rule: rule.id.to_string(),
            group: rule.group().to_string(),
            severity: finding.severity,
            accept: KiCadReviewAccept {
                rule: rule.id.to_string(),
                object: Some(finding.object.clone()),
                reason: String::new(),
            },
            object: finding.object,
            what: finding.what,
            nets: finding.nets,
            parts: finding.parts,
            layer: finding.layer,
            at: finding.at,
            why: rule.why.to_string(),
            fix: finding.fix.unwrap_or_else(|| rule.fix.to_string()),
            doc: doc_anchor(rule.id),
        });
    }
    let group_rank = |group: &str| {
        REVIEW_GROUPS
            .iter()
            .position(|(id, _)| *id == group)
            .unwrap_or(REVIEW_GROUPS.len())
    };
    findings.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| group_rank(&a.group).cmp(&group_rank(&b.group)))
            .then_with(|| a.rule.cmp(&b.rule))
            .then_with(|| natural(&a.object).cmp(&natural(&b.object)))
            .then_with(|| a.what.cmp(&b.what))
    });
    // An entry of a rule that did not run (switched off, the other
    // profile's) is not stale: it may match again when the rule runs.
    let stale = settings
        .accept
        .iter()
        .zip(&used)
        .filter(|(entry, used)| !**used && rules.contains(&entry.rule))
        .map(|(entry, _)| entry.clone())
        .collect();
    let mut summary = KiCadReviewSummary {
        findings: findings.len(),
        accepted: accepted.values().sum(),
        ..Default::default()
    };
    for finding in &findings {
        match finding.severity {
            LikelyProblem => summary.likely_problem += 1,
            WorthALook => summary.worth_a_look += 1,
            Note => summary.note += 1,
        }
        *summary.by_group.entry(finding.group.clone()).or_default() += 1;
    }
    let mut not_run = context.not_run.into_inner();
    not_run.sort_by(|a, b| a.rule.cmp(&b.rule));
    not_run.dedup();
    Ok(KiCadReview {
        schema_version: REVIEW_VERSION,
        board_id: board_id.to_string(),
        profile,
        review_file: None,
        summary,
        findings,
        accepted,
        stale,
        rules,
        off,
        not_run,
    })
}

/// A finding the layer above adds for a rule it fills in.
pub struct KiCadReviewExtra {
    pub rule: String,
    pub severity: KiCadReviewSeverity,
    pub object: String,
    pub what: String,
    pub nets: Vec<String>,
    pub parts: Vec<String>,
    pub layer: Option<String>,
    pub at: Option<[f64; 2]>,
}

/// A key that orders `R2` before `R10`: the text split into runs of
/// digits and of other characters.
fn natural(text: &str) -> Vec<(String, u64)> {
    let mut key = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let split = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let (word, tail) = rest.split_at(split);
        let digits = tail
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(tail.len());
        let (number, tail) = tail.split_at(digits);
        key.push((word.to_string(), number.parse().unwrap_or(0)));
        rest = tail;
    }
    key
}

/// The review of `<directory>/<board_id>.kicad_pcb` with the project's
/// `review.json` (`settings_file`, or the one beside the board when there
/// is one). `profile` overrides the file's.
pub fn review_kicad_board(
    directory: &Path,
    board_id: &str,
    settings_file: Option<&Path>,
    profile: Option<KiCadReviewProfile>,
    extra: impl FnOnce(&Expr) -> Vec<KiCadReviewExtra>,
) -> Result<KiCadReview, String> {
    let board_path = directory.join(format!("{board_id}.kicad_pcb"));
    let text = fs::read_to_string(&board_path)
        .map_err(|error| format!("failed to read {}: {error}", board_path.display()))?;
    let pcb = parse(&text)?;
    let beside = directory.join(REVIEW_FILE);
    let file = settings_file
        .map(Path::to_path_buf)
        .or_else(|| beside.is_file().then_some(beside));
    let settings = match &file {
        Some(path) => KiCadReviewSettings::read(path)?,
        None => KiCadReviewSettings {
            version: REVIEW_VERSION,
            ..Default::default()
        },
    };
    let profile = profile.or(settings.profile).unwrap_or_default();
    let extra = extra(&pcb);
    let mut review = review_board(
        &pcb,
        board_id,
        &settings,
        profile,
        pcb_kicad_check::native_report::keeps_vias_out_of_pads(directory),
        extra,
    )?;
    review.review_file = file.map(|path| path.display().to_string());
    Ok(review)
}

impl KiCadReview {
    /// The first line: the counts.
    pub fn headline(&self) -> String {
        let summary = &self.summary;
        let mut line = format!(
            "review ({}): {} finding{}",
            self.profile.name(),
            summary.findings,
            if summary.findings == 1 { "" } else { "s" }
        );
        if summary.findings > 0 {
            let mut parts = Vec::new();
            for (count, name) in [
                (summary.likely_problem, "likely-problem"),
                (summary.worth_a_look, "worth-a-look"),
                (summary.note, "note"),
            ] {
                if count > 0 {
                    parts.push(format!("{count} {name}"));
                }
            }
            line.push_str(&format!(" ({})", parts.join(", ")));
            let groups: Vec<String> = REVIEW_GROUPS
                .iter()
                .filter_map(|(group, _)| {
                    summary
                        .by_group
                        .get(*group)
                        .map(|count| format!("{group} {count}"))
                })
                .collect();
            line.push_str(&format!("; by group: {}", groups.join(", ")));
        }
        if summary.accepted > 0 {
            line.push_str(&format!("; {} accepted", summary.accepted));
        }
        if !self.off.is_empty() {
            line.push_str(&format!(
                "; {} rule{} off",
                self.off.len(),
                if self.off.len() == 1 { "" } else { "s" }
            ));
        }
        line
    }

    /// The line of the stale entries, if there are any.
    pub fn stale_line(&self) -> Option<String> {
        if self.stale.is_empty() {
            return None;
        }
        let entries: Vec<String> = self
            .stale
            .iter()
            .map(|entry| match &entry.object {
                Some(object) => format!("{} {object}", entry.rule),
                None => entry.rule.clone(),
            })
            .collect();
        Some(format!(
            "review: {} accepted entr{} of {REVIEW_FILE} match{} nothing any more (remove {}): {}",
            entries.len(),
            if entries.len() == 1 { "y" } else { "ies" },
            if entries.len() == 1 { "es" } else { "" },
            if entries.len() == 1 { "it" } else { "them" },
            listed(&entries, 8)
        ))
    }

    /// The full list as text: the counts, then every finding with why,
    /// what to do and the entry that accepts it.
    pub fn text(&self) -> Vec<String> {
        let mut lines = vec![self.headline()];
        for finding in &self.findings {
            lines.push(format!(
                "{} {} {}: {}",
                finding.severity.name(),
                finding.rule,
                finding.object,
                finding.what
            ));
            lines.push(format!("  why: {}", finding.why));
            lines.push(format!("  do: {}", finding.fix));
            lines.push(format!(
                "  accept: {} ({})",
                serde_json::to_string(&finding.accept).unwrap_or_default(),
                finding.doc
            ));
        }
        lines.extend(self.stale_line());
        for skipped in &self.not_run {
            lines.push(format!(
                "review: {} did not run: {}",
                skipped.rule, skipped.reason
            ));
        }
        lines
    }

    /// The few lines a layout, a route and a release print: the counts,
    /// the gravest `worst` findings and where the full list is.
    pub fn brief(&self, worst: usize, findings_file: Option<&Path>) -> Vec<String> {
        let mut lines = vec![self.headline()];
        for finding in self.findings.iter().take(worst) {
            lines.push(format!(
                "review: {} {} {}: {}",
                finding.severity.name(),
                finding.rule,
                finding.object,
                finding.what
            ));
        }
        lines.extend(self.stale_line());
        if self.summary.findings > 0 {
            let place = findings_file.map_or(String::new(), |path| {
                format!("the full list is in {}; ", path.display())
            });
            lines.push(format!(
                "review: {place}findings inform and never change the verdict; accept one with its reason in {REVIEW_FILE} (docs/agents/review.md)"
            ));
        }
        lines
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A pad of a test footprint: name, kind, dx, dy, w, h, net, extra
    /// forms.
    pub(super) type TestPad<'a> = (&'a str, &'a str, f64, f64, f64, f64, &'a str, &'a str);

    /// A two-layer board of 40 x 30 mm at (100, 100) with `items` on it.
    pub(super) fn board(items: &str) -> String {
        format!(
            r#"(kicad_pcb (version 20241229) (generator "test")
  (general (thickness 1.6))
  (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (5 "F.SilkS" user) (25 "Edge.Cuts" user))
  (gr_rect (start 100 100) (end 140 130) (layer "Edge.Cuts") (stroke (width 0.1) (type default)) (fill no))
{items})"#
        )
    }

    /// A footprint `reference` at (`x`, `y`) with `pads`: (name, kind,
    /// dx, dy, w, h, net, extra forms).
    pub(super) fn footprint(
        name: &str,
        reference: &str,
        value: &str,
        x: f64,
        y: f64,
        pads: &[TestPad],
    ) -> String {
        let mut text = format!(
            "  (footprint \"{name}\" (layer \"F.Cu\") (at {x} {y})\n    (property \"Reference\" \"{reference}\" (at 0 -2) (layer \"F.SilkS\"))\n    (property \"Value\" \"{value}\" (at 0 2) (layer \"F.Fab\"))\n"
        );
        for (pad, kind, dx, dy, w, h, net, extra) in pads {
            let (layers, drill) = if *kind == "smd" {
                ("\"F.Cu\" \"F.Mask\" \"F.Paste\"", String::new())
            } else {
                (
                    "\"*.Cu\" \"*.Mask\"",
                    format!(" (drill {})", w.min(*h) * 0.6),
                )
            };
            let net = if net.is_empty() {
                String::new()
            } else {
                format!(" (net \"{net}\")")
            };
            text.push_str(&format!(
                "    (pad \"{pad}\" {kind} rect (at {dx} {dy}) (size {w} {h}){drill} (layers {layers}){net} {extra})\n"
            ));
        }
        text.push_str("  )\n");
        text
    }

    pub(super) fn track(net: &str, layer: &str, a: [f64; 2], b: [f64; 2], width: f64) -> String {
        format!(
            "  (segment (start {} {}) (end {} {}) (width {width}) (layer \"{layer}\") (net \"{net}\"))\n",
            a[0], a[1], b[0], b[1]
        )
    }

    pub(super) fn via(net: &str, at: [f64; 2]) -> String {
        format!(
            "  (via (at {} {}) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") (net \"{net}\"))\n",
            at[0], at[1]
        )
    }

    /// A zone of `net` on `layer` whose fill is the box `b`.
    pub(super) fn zone(net: &str, layer: &str, b: [f64; 4], connect: &str) -> String {
        format!(
            "  (zone (net \"{net}\") (net_name \"{net}\") (layer \"{layer}\") (connect_pads {connect} (clearance 0.2))\n    (polygon (pts (xy {0} {1}) (xy {2} {1}) (xy {2} {3}) (xy {0} {3})))\n    (filled_polygon (layer \"{layer}\") (pts (xy {0} {1}) (xy {2} {1}) (xy {2} {3}) (xy {0} {3}))))\n",
            b[0], b[1], b[2], b[3]
        )
    }

    pub(super) fn review(text: &str, profile: KiCadReviewProfile) -> KiCadReview {
        review_with(text, profile, &settings(&[], &[]))
    }

    pub(super) fn settings(off: &[&str], accept: &[(&str, Option<&str>)]) -> KiCadReviewSettings {
        KiCadReviewSettings {
            version: REVIEW_VERSION,
            comment: None,
            profile: None,
            off: off.iter().map(|id| id.to_string()).collect(),
            accept: accept
                .iter()
                .map(|(rule, object)| KiCadReviewAccept {
                    rule: rule.to_string(),
                    object: object.map(str::to_string),
                    reason: "meant".into(),
                })
                .collect(),
        }
    }

    pub(super) fn review_with(
        text: &str,
        profile: KiCadReviewProfile,
        settings: &KiCadReviewSettings,
    ) -> KiCadReview {
        let pcb = parse(text).unwrap();
        review_board(&pcb, "t", settings, profile, false, Vec::new()).unwrap()
    }

    /// The review of a board routed with `via_in_pad: false`.
    pub(super) fn review_without_vias_in_pads(text: &str) -> KiCadReview {
        let pcb = parse(text).unwrap();
        let profile = KiCadReviewProfile::Personal;
        review_board(&pcb, "t", &settings(&[], &[]), profile, true, Vec::new()).unwrap()
    }

    /// The objects of the findings of `rule`.
    pub(super) fn objects(review: &KiCadReview, rule: &str) -> Vec<String> {
        review
            .findings
            .iter()
            .filter(|finding| finding.rule == rule)
            .map(|finding| finding.object.clone())
            .collect()
    }

    /// A USB-C receptacle whose CC pins share one net: one likely problem.
    fn cc_board() -> String {
        board(&footprint(
            "Connector_USB:USB_C_Receptacle_HRO_TYPE-C-31-M-12",
            "J1",
            "USB_C",
            101.0,
            110.0,
            &[
                ("A5", "smd", 0.0, 0.0, 0.3, 1.0, "CC", ""),
                ("B5", "smd", 1.0, 0.0, 0.3, 1.0, "CC", ""),
                ("A4", "smd", 2.0, 0.0, 0.3, 1.0, "VBUS", ""),
            ],
        ))
    }

    #[test]
    fn rule_ids_are_unique_and_grouped() {
        let mut ids = BTreeSet::new();
        for rule in &REVIEW_RULES {
            assert!(ids.insert(rule.id), "{} twice", rule.id);
            assert!(
                REVIEW_GROUPS
                    .iter()
                    .any(|(group, _)| *group == rule.group()),
                "{} has no group",
                rule.id
            );
            assert!(
                rule.why.ends_with('.') && rule.fix.ends_with('.'),
                "{}",
                rule.id
            );
        }
    }

    #[test]
    fn an_accepted_finding_is_counted_and_not_reported() {
        let text = cc_board();
        let plain = review(&text, KiCadReviewProfile::Personal);
        assert_eq!(objects(&plain, "power.usb-c-cc"), ["J1"]);
        assert_eq!(plain.findings[0].severity, LikelyProblem);
        assert_eq!(plain.findings[0].accept.object.as_deref(), Some("J1"));
        // By rule and object, and by rule alone.
        for object in [Some("J1"), None] {
            let accepted = review_with(
                &text,
                KiCadReviewProfile::Personal,
                &settings(&[], &[("power.usb-c-cc", object)]),
            );
            assert!(objects(&accepted, "power.usb-c-cc").is_empty());
            assert_eq!(accepted.accepted.get("power.usb-c-cc"), Some(&1));
            assert_eq!(accepted.summary.accepted, 1);
            assert!(accepted.stale.is_empty());
        }
    }

    #[test]
    fn an_entry_that_matches_nothing_is_stale_and_an_off_rule_does_not_run() {
        let text = cc_board();
        let stale = review_with(
            &text,
            KiCadReviewProfile::Personal,
            &settings(&[], &[("power.usb-c-cc", Some("J7"))]),
        );
        assert_eq!(objects(&stale, "power.usb-c-cc"), ["J1"]);
        assert_eq!(stale.stale.len(), 1);
        assert!(stale.stale_line().unwrap().contains("power.usb-c-cc J7"));
        let off = review_with(
            &text,
            KiCadReviewProfile::Personal,
            &settings(&["power.usb-c-cc"], &[("power.usb-c-cc", Some("J7"))]),
        );
        assert!(objects(&off, "power.usb-c-cc").is_empty());
        assert_eq!(off.off, ["power.usb-c-cc"]);
        // The entry of a rule that did not run is not called stale.
        assert!(off.stale.is_empty());
    }

    #[test]
    fn settings_are_checked() {
        let parse = |text: &str| {
            serde_json::from_str::<KiCadReviewSettings>(text)
                .map_err(|error| error.to_string())
                .and_then(|settings| settings.check())
        };
        assert!(parse(r#"{"version": 1}"#).is_ok());
        assert!(
            parse(r#"{"version": 1, "product": "commercial", "off": ["doc.no-revision"]}"#).is_ok()
        );
        assert!(
            parse(r#"{"version": 2}"#)
                .unwrap_err()
                .contains("version 2")
        );
        assert!(
            parse(r#"{"version": 1, "of": []}"#)
                .unwrap_err()
                .contains("unknown field")
        );
        assert!(
            parse(r#"{"version": 1, "off": ["power.usb"]}"#)
                .unwrap_err()
                .contains("power.usb-c-cc")
        );
        assert!(
            parse(r#"{"version": 1, "accept": [{"rule": "power.usb-c-cc", "reason": " "}]}"#)
                .unwrap_err()
                .contains("empty reason")
        );
    }

    #[test]
    fn findings_come_in_a_fixed_order() {
        let text = cc_board();
        let a = review(&text, KiCadReviewProfile::Commercial);
        let b = review(&text, KiCadReviewProfile::Commercial);
        assert_eq!(a, b);
        let severities: Vec<_> = a.findings.iter().map(|finding| finding.severity).collect();
        let mut sorted = severities.clone();
        sorted.sort();
        assert_eq!(severities, sorted);
        assert_eq!(natural("R2").cmp(&natural("R10")), std::cmp::Ordering::Less);
        assert!(a.headline().starts_with("review (commercial): "));
    }
}
