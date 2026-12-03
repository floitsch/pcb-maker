// Copyright (C) 2026 Florian Loitsch.

//! A footprint's own copper graphics where they wall its pads: an
//! antenna's feed inside the antenna's polygon, a microphone's ground pads
//! on its ground ring.
//!
//! KiCad 10.0.7's rule, established with kicad-cli on hand-made boards
//! (one footprint each, Default clearance 0.2 mm, a class of 0.5 mm for
//! the nets `A*`) and on the designer boards that have such graphics
//! (osprey's and WLED_Matrix's inverted-F antennas, reCamera's MIC1, the
//! laptop keyboard's meander antenna):
//!
//! - A copper graphic of a footprint (`fp_line`, `fp_arc`, `fp_rect`,
//!   `fp_circle`, `fp_poly`) is copper of no net, whatever it touches,
//!   unless the footprint is a net tie (`net_tie_pad_groups`, footprint.rs
//!   `net_tie_copper`). Touching a pad does not give it the pad's net, and
//!   being of the same footprint changes nothing.
//! - It never conducts: two pads of one net joined only by the graphic stay
//!   unconnected, and a track of the pad's net ending on the graphic and
//!   not on the pad reaches no pad.
//! - Against a pad of its own footprint that it touches or overlaps, KiCad
//!   reports a `clearance` finding at 0 mm (or `shorting_items`, by the
//!   order KiCad takes the pair in: osprey's PTH pad, reCamera's pads),
//!   with the larger of the pad's class clearance and Default's: the pad
//!   was born in violation, and run.py's strict rule and the verdict set
//!   such a finding apart as the footprint's own (`footprint_own`).
//! - Against a track or a via of any net, the touching pad's net included,
//!   it reports `shorting_items` where they touch and `clearance` where
//!   they come nearer than the larger of Default's clearance and the other
//!   net's class clearance. The touching pad's class does not carry over:
//!   a Default track 0.35 mm from a graphic that touches a pad of the 0.5 mm
//!   class has no finding.
//! - A graphic touching pads of two nets (an inverted-F antenna's feed and
//!   ground) is no different: a clearance finding against each pad, no
//!   finding that the two nets short, no connection between them.
//! - Its DRC measures an unfilled `fp_circle` by its centre line, whatever
//!   its stroke: a track 0.05 mm outside a 0.45 mm ring's copper has no
//!   finding, one crossing the ring a `clearance` at the distance to the
//!   centre line (reCamera's MIC1). The lowering keeps the stroke: it is
//!   copper on the board.
//!
//! So a pad that its own footprint's copper walls in (no point of it keeps
//! a track's clearance from that copper) cannot be connected without a
//! finding: the track touches the graphic. The designers' boards carry
//! that finding (osprey: shorting_items, its feed track against the
//! antenna's polygon; reCamera: shorting_items against the ring, and three
//! of MIC1's four ground pads left open; the keyboard: clearance at 0 mm
//! against the meander). The lowering keeps every such graphic copper of no
//! net, as KiCad does, and gives a walled pad exits as the designer's
//! track takes them (`Builder::own_copper_exits`): straight corridors from
//! the pad's centre through the graphic, the graphic's copper inside them
//! copper of the pad's net (`exit_copper`), wide enough for the track of
//! its class with its clearance from the rest, and
//! fenced (`exit_fence`) so that the track crosses the graphic along the
//! corridor's axis and keeps its clearance from the graphic everywhere
//! else. The graphic outside the corridors stays copper of no net, every
//! via keeps clear of all of it, the footprint's own mask opening over it
//! (a ring bared for its gasket) is cut back alike, and the net's pours
//! keep out of the corridors (KiCad's fill keeps its clearance from the
//! graphic, so a pour reaches no walled pad through it). A pad with a point
//! that keeps the clearance, or with a copper layer the graphics leave
//! free, gets no corridor: nothing changes for it. A graphic touching pads
//! of two nets gets each walled pad's corridors in that pad's net, never
//! one near the other net's pad; the rest of it stays no net's, so the
//! model never joins the two nets, and KiCad finds no short between them
//! (osprey's feed and ground).
//!
//! A pad walled by another pad of its footprint: a Kelvin sense resistor's
//! sense pads, 0.15 mm strips inside its solder pads (cynthion's
//! `R_0603_1608Metric_Current_Sense`, `(net_tie_pad_groups "1, 2" "3, 4")`).
//! Two pads of one footprint and of two nets whose copper touches are
//! joined by the footprint itself (`OwnCopper::mates`), declared a net tie
//! or not. kicad-cli 10.0.8 on hand-made boards of that footprint
//! (docs/experiments/net-ties.md: 5 rotations, 3 runs each):
//!
//! - Declared, the two pads have no finding against each other; undeclared
//!   they are a `shorting_items` (and a `solder_mask_bridge`) from the
//!   start, the footprint's own.
//! - A track of the inner pad's net that starts on that pad and leaves
//!   across the outer pad's edge: no finding where the outer pad is a
//!   rectangle. Where it is a rounded rectangle (cynthion's), KiCad
//!   reports `shorting_items` for the same track in about half of the
//!   cases, differently from run to run on one file (80, 83 and 94 of 180
//!   tracks in three runs): its net-tie exclusion asks whether the
//!   collision's position lies in the track's own pad, and that position
//!   is not stable for a compound pad shape. The designer's board has 4
//!   such findings on its 8 sense tracks.
//! - A track of that net near the outer pad that does not touch the inner
//!   pad is a `clearance` finding (always for the rounded rectangle), and
//!   one that crosses the outer pad from outside a `shorting_items`.
//! - Undeclared, every such track is a `shorting_items`.
//!
//! So the inner pad gets the same exits as a pad walled by a graphic:
//! straight corridors from its centre across the pad that walls it, fenced
//! so that its track crosses along the axis. The outer pad's copper is cut
//! back by the corridors for the model only (it stays that pad's terminal
//! and its net passes the fence; no copper of the inner pad's net is laid
//! in them), and every via keeps out of them. What KiCad reports between
//! the outer pad and the crossing is the footprint's (`WalledPad`).

use super::footprint::Footprint;
use super::*;
use pcb_router as core;

/// How far a corridor reaches past what its track needs, at its sides and
/// beyond its outer end: room for the lattice node that ends the track, as
/// a net tie's carve leaves (footprint.rs, `NET_TIE_MARGIN`).
const EXIT_MARGIN: f64 = 0.1;

/// The directions tried from a walled pad's centre.
const EXIT_DIRECTIONS: usize = 32;

/// How far from the pad's centre a corridor may reach before it leaves the
/// graphic with its clearance (mm).
const EXIT_REACH: f64 = 3.0;

/// The step of the search along a direction and of a pad's sampling (mm).
const EXIT_STEP: f64 = 0.01;

/// At most this many corridors per pad and layer: the shortest way out and
/// others at least `EXIT_SPREAD` radians from every one taken, no longer
/// than twice the shortest and 0.2 mm (a short way out may lead into a
/// pocket of the graphic).
const EXITS_PER_PAD: usize = 4;
const EXIT_SPREAD: f64 = std::f64::consts::FRAC_PI_4;

/// One way out of a walled pad: a straight corridor from its centre,
/// copper of its net on one layer, `radius` wide on each side: the track's
/// `clearance` and `half_width` and `EXIT_MARGIN`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Exit {
    /// The walled pad's number, and its centre is `start`.
    pub pad: String,
    pub layer: usize,
    pub net: core::NetId,
    pub start: [f64; 2],
    pub end: [f64; 2],
    pub radius: f64,
    pub clearance: f64,
    pub half_width: f64,
    /// The copper (obstacles) of the footprint's pads that wall the pad
    /// with the footprint's graphics (`OwnCopper::mates`).
    pub mates: Vec<usize>,
}

/// A pad the lowering wired through its own footprint's copper: what the
/// verdict needs to tell the crossing KiCad reports there from any other
/// contact with the graphic (`KiCadWalledPad`).
#[derive(Clone, Debug, PartialEq)]
pub struct WalledPad {
    /// The footprint's reference and the pad's number.
    pub reference: String,
    pub pad: String,
    /// The pad's net, by name.
    pub net: String,
    /// The copper layer of its corridors.
    pub layer: usize,
    /// The graphics its corridors cut: uuid (None where the file gives
    /// none) and kind (`fp_poly`); and the footprint's pads of other nets
    /// they cut (`OwnCopper::mates`), kind `pad <number>`.
    pub graphics: Vec<(Option<String>, String)>,
    /// Its corridors: start (the pad's centre), end, half width.
    pub corridors: Vec<([f64; 2], [f64; 2], f64)>,
    /// The footprint's pads (numbers) that those graphics touch: a net tie
    /// of them is KiCad's own way to let their nets touch the graphic.
    pub touching: Vec<String>,
    /// Whether the footprint declares the pad and the pads that wall it
    /// one net tie group (`net_tie_pad_groups`); false for a pad walled by
    /// graphics only.
    pub tie_declared: bool,
}

/// A footprint with copper graphics of its own (not a net tie's) or with
/// touching pads of different nets, queued by `Builder::footprint` until
/// every footprint's pads are known.
pub(crate) struct OwnCopper {
    pub reference: String,
    /// Its copper graphics, by obstacle index.
    pub graphics: Vec<usize>,
    /// Per graphic, its uuid and kind (`Footprint::own_copper_ids`).
    pub graphic_ids: Vec<(Option<String>, String)>,
    /// The mask openings its graphics queued (`Footprint::graphic_openings`).
    pub openings: std::ops::Range<usize>,
    /// Its pads with copper: number, centre, copper obstacles.
    pub pads: Vec<(String, [f64; 2], Vec<usize>)>,
    /// Per pad, its uuid (`Footprint::pad_ids`).
    pub pad_ids: Vec<Option<String>>,
    /// Per pad, the footprint's pads (indices into `pads`) of another net
    /// whose copper touches or overlaps its copper on a layer: the
    /// footprint joins the two nets there (a net tie's pads, a Kelvin
    /// resistor's sense pad inside its solder pad).
    pub mates: Vec<Vec<usize>>,
    /// The footprint's declared net tie groups, by pad number.
    pub tie_groups: Vec<Vec<String>>,
}

impl OwnCopper {
    /// The footprint's own copper, once its pads are lowered; None without
    /// any.
    pub(super) fn of(footprint: &Footprint, obstacles: &[core::Obstacle]) -> Option<Self> {
        let mates = pad_mates(footprint, obstacles);
        (!footprint.own_copper.is_empty() || mates.iter().any(|mates| !mates.is_empty())).then(
            || Self {
                reference: footprint.reference.clone(),
                graphics: footprint.own_copper.clone(),
                graphic_ids: footprint.own_copper_ids.clone(),
                openings: footprint.graphic_openings.clone(),
                pads: footprint
                    .pads
                    .iter()
                    .zip(&footprint.copper)
                    .map(|(pad, copper)| (pad.number.clone(), pad.center, copper.clone()))
                    .collect(),
                pad_ids: footprint.pad_ids.clone(),
                mates,
                tie_groups: footprint.tie_groups.clone(),
            },
        )
    }

    /// Whether the footprint declares pad `pad` and all of `mates` (indices
    /// into `pads`) one net tie group.
    fn declares(&self, pad: usize, mates: &[usize]) -> bool {
        !mates.is_empty()
            && self.tie_groups.iter().any(|group| {
                std::iter::once(&pad)
                    .chain(mates)
                    .all(|&index| group.contains(&self.pads[index].0))
            })
    }
}

/// Per pad of `footprint`, its pads of another net whose copper touches its
/// own on a shared layer (`OwnCopper::mates`).
fn pad_mates(footprint: &Footprint, obstacles: &[core::Obstacle]) -> Vec<Vec<usize>> {
    let mut mates = vec![Vec::new(); footprint.pads.len()];
    let inside = |a: &PadBox, b: &PadBox| {
        (0..2).all(|axis| a.bounds[0][axis] <= b.bounds[1][axis] + 1.0e-6)
            && (0..2).all(|axis| b.bounds[0][axis] <= a.bounds[1][axis] + 1.0e-6)
    };
    for first in 0..footprint.pads.len() {
        for second in first + 1..footprint.pads.len() {
            if !inside(&footprint.pads[first], &footprint.pads[second]) {
                continue;
            }
            let touch = footprint.copper[first].iter().any(|&a| {
                let a = &obstacles[a];
                footprint.copper[second].iter().any(|&b| {
                    let b = &obstacles[b];
                    a.net.is_some()
                        && b.net.is_some()
                        && a.net != b.net
                        && a.layers & b.layers != 0
                        && core::verify::shape_distance(&a.shape, &b.shape) <= 1.0e-6
                })
            });
            if touch {
                mates[first].push(second);
                mates[second].push(first);
            }
        }
    }
    mates
}

impl Builder {
    /// The queued footprints' own copper (`own_copper_exits`), once every
    /// footprint and the board's copper graphics are lowered: a pad
    /// another item's copper of its net touches is connected through it to
    /// KiCad already.
    pub(super) fn place_own_copper_exits(&mut self, ctx: &Context) {
        for footprint in std::mem::take(&mut self.own_copper) {
            self.own_copper_exits(ctx, &footprint);
        }
    }

    /// The exits of the footprint's pads that its own copper graphics wall
    /// in (the module's doc), and the graphics cut back around them: each
    /// graphic a corridor crosses keeps its place among the obstacles as
    /// what lies outside the corridors (on the corridors' layers; a copy
    /// keeps its other layers), a vias-only copy of the whole of it keeps
    /// every via clear, the footprint's own mask openings are cut back
    /// alike, and each corridor is copper of its pad's net and a pour
    /// keepout.
    pub(super) fn own_copper_exits(&mut self, ctx: &Context, footprint: &OwnCopper) {
        if footprint.graphics.is_empty() && footprint.mates.iter().all(Vec::is_empty) {
            return;
        }
        let debug = std::env::var_os("PCB_ROUTER_DEBUG").is_some();
        if debug {
            self.print_touching_pads(footprint);
        }
        // `walled_pad_exits` false: walled pads stay walled (dead pads).
        if ctx.config.walled_pad_exits == Some(false) {
            return;
        }
        let exits = self.walled_pad_exits(ctx, footprint);
        if exits.is_empty() {
            return;
        }
        self.record_walled_pads(footprint, &exits);
        if debug {
            for exit in &exits {
                eprintln!(
                    "{} own copper: exit of net {} on layer {} from {:?} to {:?}, radius {:.3}",
                    footprint.reference, exit.net, exit.layer, exit.start, exit.end, exit.radius
                );
            }
        }
        // Each corridor's fence, from the graphics as they are: the
        // corridor lets its track through the graphic along its axis, not
        // beside it.
        let fences: Vec<(Option<core::Shape>, Option<core::Shape>)> = exits
            .iter()
            .map(|exit| {
                let shapes = |walls: &mut dyn Iterator<Item = &usize>| -> Vec<&core::Shape> {
                    walls
                        .map(|&wall| &self.obstacles[wall])
                        .filter(|wall| wall.layers & (1 << exit.layer) != 0)
                        .map(|wall| &wall.shape)
                        .collect()
                };
                let graphics = shapes(&mut footprint.graphics.iter());
                let walls = shapes(&mut footprint.graphics.iter().chain(&exit.mates));
                let strips: Vec<&Exit> = exits
                    .iter()
                    .filter(|other| other.layer == exit.layer)
                    .collect();
                // Only a graphic's copper becomes the pad's net's: a pad's
                // stays its own.
                (
                    exit_fence(exit, &walls, &strips),
                    exit_copper(exit, &graphics),
                )
            })
            .collect();
        for &index in &footprint.graphics {
            let graphic = &self.obstacles[index];
            let crossing: Vec<&Exit> = exits
                .iter()
                .filter(|exit| {
                    graphic.layers & (1 << exit.layer) != 0
                        && graphic.shape.distance_to_segment(exit.start, exit.end) < exit.radius
                })
                .collect();
            if crossing.is_empty() {
                continue;
            }
            let cut_layers = crossing
                .iter()
                .fold(0, |mask, exit| mask | (1 << exit.layer));
            let original = graphic.clone();
            let cuts: Vec<([f64; 2], [f64; 2], f64)> = crossing
                .iter()
                .map(|exit| (exit.start, exit.end, exit.radius))
                .collect();
            let rest = cut_corridors(&original.shape, &cuts);
            let graphic = &mut self.obstacles[index];
            graphic.layers = original.layers & cut_layers;
            match rest {
                Some(shape) => graphic.shape = shape,
                // Nothing left outside the corridors: the vias-only copy
                // below keeps the vias out, the corridors the other nets.
                None => {
                    graphic.blocks_tracks = false;
                    graphic.blocks_vias = false;
                }
            }
            if original.layers & !cut_layers != 0 {
                self.obstacles.push(core::Obstacle {
                    layers: original.layers & !cut_layers,
                    ..original.clone()
                });
            }
            self.obstacles.push(core::Obstacle {
                layers: cut_layers,
                blocks_tracks: false,
                blocks_vias: true,
                label: format!("{} (vias)", original.label),
                ..original
            });
        }
        self.cut_mates(&exits);
        // The footprint's own mask openings over the graphic (reCamera's
        // MIC1 bares its ring) would keep the track out of the corridor
        // too: they are cut back by the corridor and the reach a track
        // keeps from an opening (mask.rs, `place_mask_openings`).
        for opening in &mut self.mask_openings[footprint.openings.clone()] {
            let reach = (ctx.mask.pad_mask_reach + opening.margin)
                .max(ctx.mask.mask_to_copper + opening.expansion);
            let cuts: Vec<([f64; 2], [f64; 2], f64)> = exits
                .iter()
                .filter(|exit| exit.layer == opening.layer)
                .map(|exit| (exit.start, exit.end, exit.radius + reach))
                .collect();
            if cuts.is_empty() {
                continue;
            }
            opening.shapes = std::mem::take(&mut opening.shapes)
                .into_iter()
                .filter_map(|shape| {
                    let crossed = cuts.iter().any(|(start, end, radius)| {
                        shape.distance_to_segment(*start, *end) < *radius
                    });
                    if crossed {
                        cut_corridors(&shape, &cuts)
                    } else {
                        Some(shape)
                    }
                })
                .collect();
        }
        for (exit, (fence, copper)) in exits.into_iter().zip(fences) {
            if let Some(fence) = fence {
                self.obstacles.push(core::Obstacle {
                    shape: fence,
                    layers: 1 << exit.layer,
                    kind: core::ObstacleKind::Keepout,
                    // The pad that walls the exit's pad is its own net's
                    // everywhere: the fence is the crossing net's.
                    net: self.mates_net(&exit),
                    clearance: 0.0,
                    clearance_override: None,
                    plated: false,
                    blocks_tracks: true,
                    blocks_vias: true,
                    label: format!("{} copper exit fence", footprint.reference),
                });
            }
            self.pour_keepouts.push((
                1 << exit.layer,
                capsule_polygon(exit.start, exit.end, exit.radius),
            ));
            let Some(shape) = copper else {
                continue;
            };
            self.obstacles.push(core::Obstacle {
                shape,
                layers: 1 << exit.layer,
                kind: core::ObstacleKind::Copper,
                net: Some(exit.net),
                clearance: ctx.no_net_clearance,
                clearance_override: None,
                plated: false,
                blocks_tracks: true,
                blocks_vias: true,
                label: format!("{} copper exit", footprint.reference),
            });
        }
    }

    /// The one net of the pads that wall `exit`'s pad (`Exit::mates`), None
    /// without such pads or with several nets.
    fn mates_net(&self, exit: &Exit) -> Option<core::NetId> {
        let mut nets = exit.mates.iter().map(|&mate| self.obstacles[mate].net);
        let first = nets.next()?;
        nets.all(|net| net == first).then_some(first).flatten()
    }

    /// The pads that wall `exits`' pads (`Exit::mates`), cut back by the
    /// corridors that cross them: the pad keeps its obstacle (its
    /// terminal's copper) as what lies outside the corridors, and a keepout
    /// over each corridor keeps every via out of the pad's copper there. A
    /// pad a corridor would leave nothing of stays whole.
    fn cut_mates(&mut self, exits: &[Exit]) {
        let mates: BTreeSet<usize> = exits
            .iter()
            .flat_map(|exit| exit.mates.iter().copied())
            .collect();
        for index in mates {
            let pad = &self.obstacles[index];
            let crossing: Vec<&Exit> = exits
                .iter()
                .filter(|exit| {
                    exit.mates.contains(&index)
                        && pad.layers == 1 << exit.layer
                        && pad.shape.distance_to_segment(exit.start, exit.end) < exit.radius
                })
                .collect();
            let cuts: Vec<([f64; 2], [f64; 2], f64)> = crossing
                .iter()
                .map(|exit| (exit.start, exit.end, exit.radius))
                .collect();
            if cuts.is_empty() {
                continue;
            }
            let Some(rest) = cut_corridors(&pad.shape, &cuts) else {
                continue;
            };
            let layers = pad.layers;
            let label = format!("{} (vias)", pad.label);
            self.obstacles[index].shape = rest;
            for (start, end, radius) in cuts {
                self.obstacles.push(core::Obstacle {
                    shape: core::Shape::Polygon {
                        points: capsule_polygon(start, end, radius),
                    },
                    layers,
                    kind: core::ObstacleKind::Keepout,
                    net: None,
                    clearance: 0.0,
                    clearance_override: None,
                    plated: false,
                    blocks_tracks: false,
                    blocks_vias: true,
                    label: label.clone(),
                });
            }
        }
    }

    /// The walled pads of `exits`, one per pad and layer, with the
    /// graphics and pads their corridors cut (`WalledPad`).
    fn record_walled_pads(&mut self, footprint: &OwnCopper, exits: &[Exit]) {
        let mut pads: Vec<WalledPad> = Vec::new();
        for exit in exits {
            let position = pads
                .iter()
                .position(|pad| pad.pad == exit.pad && pad.layer == exit.layer)
                .unwrap_or_else(|| {
                    pads.push(WalledPad {
                        reference: footprint.reference.clone(),
                        pad: exit.pad.clone(),
                        net: self.nets[exit.net as usize].name.clone(),
                        layer: exit.layer,
                        graphics: Vec::new(),
                        corridors: Vec::new(),
                        touching: Vec::new(),
                        tie_declared: false,
                    });
                    pads.len() - 1
                });
            let pad = &mut pads[position];
            pad.corridors.push((exit.start, exit.end, exit.radius));
            for (&index, id) in footprint.graphics.iter().zip(&footprint.graphic_ids) {
                let graphic = &self.obstacles[index];
                if graphic.layers & (1 << exit.layer) != 0
                    && graphic.shape.distance_to_segment(exit.start, exit.end) < exit.radius
                    && !pad.graphics.contains(id)
                {
                    pad.graphics.push(id.clone());
                }
            }
        }
        // The pads that wall it: KiCad names them by uuid as it does the
        // graphics, and a net tie of them with the pad is the footprint's
        // way to say so.
        for pad in &mut pads {
            let Some(own) = footprint
                .pads
                .iter()
                .position(|(number, _, _)| *number == pad.pad)
            else {
                continue;
            };
            let mates: Vec<usize> = footprint.mates[own]
                .iter()
                .copied()
                .filter(|&mate| {
                    footprint.pads[mate].2.iter().any(|&copper| {
                        exits.iter().any(|exit| {
                            exit.pad == pad.pad
                                && exit.layer == pad.layer
                                && exit.mates.contains(&copper)
                        })
                    })
                })
                .collect();
            if mates.is_empty() {
                continue;
            }
            pad.tie_declared = footprint.declares(own, &mates);
            pad.touching.push(pad.pad.clone());
            for mate in mates {
                let number = &footprint.pads[mate].0;
                pad.graphics
                    .push((footprint.pad_ids[mate].clone(), format!("pad {number}")));
                if !pad.touching.contains(number) {
                    pad.touching.push(number.clone());
                }
            }
        }
        for pad in &mut pads {
            let graphics: Vec<&core::Obstacle> = footprint
                .graphics
                .iter()
                .zip(&footprint.graphic_ids)
                .filter(|(_, id)| pad.graphics.contains(id))
                .map(|(&index, _)| &self.obstacles[index])
                .collect();
            for (number, _, copper) in &footprint.pads {
                let touches = copper.iter().any(|&index| {
                    let copper = &self.obstacles[index];
                    graphics.iter().any(|graphic| {
                        graphic.layers & copper.layers != 0
                            && core::verify::shape_distance(&graphic.shape, &copper.shape) <= 1.0e-6
                    })
                });
                if touches && !pad.touching.contains(number) {
                    pad.touching.push(number.clone());
                }
            }
        }
        self.walled_pads.extend(pads);
    }

    /// With `PCB_ROUTER_DEBUG`: one line per pad of the footprint that its
    /// own copper graphics touch, for a census of the boards.
    fn print_touching_pads(&self, footprint: &OwnCopper) {
        for (number, _, copper) in &footprint.pads {
            let touching = copper.iter().any(|&index| {
                let copper = &self.obstacles[index];
                footprint.graphics.iter().any(|&graphic| {
                    let graphic = &self.obstacles[graphic];
                    graphic.layers & copper.layers != 0
                        && graphic.shape.aabb().intersects(copper.shape.aabb())
                        && core::verify::shape_distance(&graphic.shape, &copper.shape) <= 1.0e-6
                })
            });
            if touching {
                let net = self.obstacles[copper[0]]
                    .net
                    .map(|net| self.nets[net as usize].name.clone());
                eprintln!(
                    "{} own copper: touches pad {number} of net {net:?}",
                    footprint.reference
                );
            }
        }
    }

    /// Whether copper of `net` outside the footprint touches the pad's
    /// `copper`: another footprint's pad over it (the laptop keyboard's
    /// C10.2 on its antenna's feed pad), or a board graphic of the net
    /// (Batch_1's GND and feed rectangles at its antenna's pads), joins it
    /// to KiCad without a track, so it gets no exit.
    fn joined_elsewhere(&self, footprint: &OwnCopper, copper: &[usize], net: core::NetId) -> bool {
        let own: BTreeSet<usize> = footprint
            .pads
            .iter()
            .flat_map(|(_, _, copper)| copper.iter().copied())
            .collect();
        copper.iter().any(|&index| {
            let pad = &self.obstacles[index];
            let bounds = pad.shape.aabb();
            self.obstacles
                .iter()
                .enumerate()
                .any(|(other_index, other)| {
                    other.net == Some(net)
                        && other.kind == core::ObstacleKind::Copper
                        && !own.contains(&other_index)
                        && other.layers & pad.layers != 0
                        && other.shape.aabb().intersects(bounds)
                        && core::verify::shape_distance(&other.shape, &pad.shape) <= 1.0e-6
                })
        })
    }

    /// The exits of the footprint's walled pads: a pad of a net whose every
    /// copper layer the footprint's own graphics wall (`free_point` finds
    /// no point on it for its class's track), on each of those layers.
    fn walled_pad_exits(&self, ctx: &Context, footprint: &OwnCopper) -> Vec<Exit> {
        let mut exits = Vec::new();
        for (pad, (number, center, copper)) in footprint.pads.iter().enumerate() {
            let Some(net) = self.obstacles[copper[0]].net else {
                continue;
            };
            // The footprint's pads of other nets that touch it wall it as
            // its graphics do, where they lie on one layer only.
            let mates: Vec<usize> = footprint.mates[pad]
                .iter()
                .flat_map(|&mate| footprint.pads[mate].2.iter().copied())
                .filter(|&mate| self.obstacles[mate].layers.count_ones() == 1)
                .collect();
            if footprint.graphics.is_empty() && mates.is_empty() {
                continue;
            }
            if self.joined_elsewhere(footprint, copper, net) {
                continue;
            }
            let class = &self.classes[self.nets[net as usize].class];
            let half_width = class.trace_width / 2.0;
            let need = class.clearance.max(ctx.no_net_clearance) + half_width;
            let mut walled: Vec<(usize, Vec<&core::Shape>)> = Vec::new();
            let mut free = false;
            'layers: for &index in copper {
                let copper = &self.obstacles[index];
                for layer in 0..ctx.layers.len() {
                    if copper.layers & (1 << layer) == 0 {
                        continue;
                    }
                    let reach = copper.shape.aabb().inflated(need + half_width);
                    let walls: Vec<&core::Shape> = footprint
                        .graphics
                        .iter()
                        .chain(&mates)
                        .map(|&graphic| &self.obstacles[graphic])
                        .filter(|graphic| {
                            graphic.layers & (1 << layer) != 0
                                && graphic.shape.aabb().intersects(reach)
                        })
                        .map(|graphic| &graphic.shape)
                        .collect();
                    if walls.is_empty() || free_point(&copper.shape, &walls, need, half_width) {
                        free = true;
                        break 'layers;
                    }
                    walled.push((layer, walls));
                }
            }
            if free || walled.is_empty() {
                continue;
            }
            // Another net's pad of the footprint is no way out.
            let others: Vec<&core::Shape> = footprint
                .pads
                .iter()
                .flat_map(|(_, _, copper)| copper)
                .filter(|index| !mates.contains(index))
                .map(|&index| &self.obstacles[index])
                .filter(|other| other.net != Some(net))
                .map(|other| &other.shape)
                .collect();
            for (layer, walls) in walled {
                for (start, end) in pad_exits(*center, &walls, &others, need) {
                    exits.push(Exit {
                        pad: number.clone(),
                        layer,
                        net,
                        start,
                        end,
                        radius: need + EXIT_MARGIN,
                        clearance: need - half_width,
                        half_width,
                        mates: mates
                            .iter()
                            .copied()
                            .filter(|&mate| self.obstacles[mate].layers == 1 << layer)
                            .collect(),
                    });
                }
            }
        }
        exits
    }
}

/// Whether a track of `half_width` may end on `pad` keeping `need` (its
/// clearance plus its half width) from every one of `walls`: a point within
/// `half_width` of the pad's copper (the track's end then touches it) at
/// least `need` from each wall, sampled every `EXIT_STEP` (coarser on a
/// large pad).
pub(super) fn free_point(
    pad: &core::Shape,
    walls: &[&core::Shape],
    need: f64,
    half_width: f64,
) -> bool {
    let bounds = pad.aabb().inflated(half_width);
    let width = bounds.maximum[0] - bounds.minimum[0];
    let height = bounds.maximum[1] - bounds.minimum[1];
    let step = EXIT_STEP.max(width.max(height) / 400.0);
    let columns = (width / step).ceil() as usize;
    let rows = (height / step).ceil() as usize;
    (0..=rows).any(|row| {
        let y = bounds.minimum[1] + row as f64 * step;
        (0..=columns).any(|column| {
            let point = [bounds.minimum[0] + column as f64 * step, y];
            pad.distance_to_point(point) <= half_width
                && walls
                    .iter()
                    .all(|wall| wall.distance_to_point(point) >= need - 1.0e-9)
        })
    })
}

/// The corridors out of a walled pad at `center`: for each of
/// `EXIT_DIRECTIONS` directions the first point at least `need` from every
/// one of `walls`, not nearer than `need + EXIT_MARGIN` to any of `others`
/// on the way; the shortest and up to `EXITS_PER_PAD - 1` more (the
/// constants' doc), each from the centre to `EXIT_MARGIN` beyond that
/// point.
pub(super) fn pad_exits(
    center: [f64; 2],
    walls: &[&core::Shape],
    others: &[&core::Shape],
    need: f64,
) -> Vec<([f64; 2], [f64; 2])> {
    let radius = need + EXIT_MARGIN;
    let mut ways: Vec<(f64, f64, [f64; 2])> = Vec::new();
    for direction in 0..EXIT_DIRECTIONS {
        let angle = direction as f64 * std::f64::consts::TAU / EXIT_DIRECTIONS as f64;
        let (sin, cos) = angle.sin_cos();
        let unit = [cos, sin];
        let at = |distance: f64| {
            [
                center[0] + unit[0] * distance,
                center[1] + unit[1] * distance,
            ]
        };
        let Some(out) = (0..=(EXIT_REACH / EXIT_STEP) as usize)
            .map(|step| step as f64 * EXIT_STEP)
            .find(|&distance| {
                let point = at(distance);
                walls
                    .iter()
                    .all(|wall| wall.distance_to_point(point) >= need - 1.0e-9)
            })
        else {
            continue;
        };
        let end = at(out + EXIT_MARGIN);
        if others
            .iter()
            .any(|other| other.distance_to_segment(center, end) < radius)
        {
            continue;
        }
        ways.push((out, angle, end));
    }
    ways.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let Some(&(shortest, _, _)) = ways.first() else {
        return Vec::new();
    };
    let longest = (2.0 * shortest).max(shortest + 0.2);
    let mut taken: Vec<(f64, [f64; 2])> = Vec::new();
    for (out, angle, end) in ways {
        if taken.len() == EXITS_PER_PAD || out > longest + 1.0e-9 {
            break;
        }
        let apart = taken.iter().all(|(other, _)| {
            let turn = (angle - other).rem_euclid(std::f64::consts::TAU);
            turn.min(std::f64::consts::TAU - turn) >= EXIT_SPREAD - 1.0e-9
        });
        if apart {
            taken.push((angle, end));
        }
    }
    taken.into_iter().map(|(_, end)| (center, end)).collect()
}

/// The fence of `exit` through `walls`: where its net's track would come
/// nearer than its clearance to the copper the corridor cuts out of them
/// anywhere but along the corridor's axis (a track turning inside the
/// corridor, or hugging the cut edge beyond the graphic: KiCad's clearance
/// findings against the graphic). Its cells (of 0.02 mm) within the
/// clearance of a wall and within the corridor grown by it, and wholly
/// beyond the track's reach (`EXIT_MARGIN` and its half width) of the
/// crossing part of the axis (`crossed`) of every corridor of `strips`
/// (the corridors on its layer, so that one fence never closes another's
/// axis): a keepout its track's copper may touch, not enter. Points within the clearance of the walls outside the
/// corridor are kept from the track by what is left of the walls already.
pub(super) fn exit_fence(
    exit: &Exit,
    walls: &[&core::Shape],
    strips: &[&Exit],
) -> Option<core::Shape> {
    let step = 0.02_f64;
    let half_diagonal = step * std::f64::consts::FRAC_1_SQRT_2;
    let reach = exit.radius + exit.clearance;
    let bounds = core::Shape::Capsule {
        start: exit.start,
        end: exit.end,
        radius: reach,
    }
    .aabb();
    let columns = ((bounds.maximum[0] - bounds.minimum[0]) / step).ceil() as usize;
    let rows = ((bounds.maximum[1] - bounds.minimum[1]) / step).ceil() as usize;
    let mut parts: Vec<core::Shape> = Vec::new();
    for row in 0..rows {
        let y = bounds.minimum[1] + (row as f64 + 0.5) * step;
        let mut run: Option<usize> = None;
        for column in 0..=columns {
            let kept = column < columns && {
                let point = [bounds.minimum[0] + (column as f64 + 0.5) * step, y];
                let axis = core::geometry::point_segment_distance(point, exit.start, exit.end);
                axis < reach + half_diagonal
                    && strips.iter().all(|strip| {
                        core::geometry::point_segment_distance(point, strip.start, crossed(strip))
                            >= EXIT_MARGIN + strip.half_width + half_diagonal
                    })
                    && walls
                        .iter()
                        .any(|wall| wall.distance_to_point(point) < exit.clearance + half_diagonal)
            };
            match (kept, run) {
                (true, None) => run = Some(column),
                (false, Some(first)) => {
                    let left = bounds.minimum[0] + first as f64 * step;
                    let right = bounds.minimum[0] + column as f64 * step;
                    let (top, bottom) = (y - step / 2.0, y + step / 2.0);
                    parts.push(core::Shape::Polygon {
                        points: vec![[left, top], [right, top], [right, bottom], [left, bottom]],
                    });
                    run = None;
                }
                _ => {}
            }
        }
    }
    match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(core::Shape::Union { parts }),
    }
}

/// The copper `exit` cuts out of `walls`, as copper of the pad's net: the
/// cells (of 0.02 mm) within the corridor that may touch a wall (within
/// half a cell's diagonal), as rectangles per row; None where none does.
/// Only the graphic's own copper: beyond the graphic the corridor is free
/// board, which other nets and the net's own pour keep their usual
/// distance from (the corridor as a whole would let the net's pour touch
/// copper of the net that overlaps the pad, a connection KiCad's fill does
/// not make: Batch_1's GND pieces around its antenna's ground pads).
pub(super) fn exit_copper(exit: &Exit, walls: &[&core::Shape]) -> Option<core::Shape> {
    let step = 0.02_f64;
    let half_diagonal = step * std::f64::consts::FRAC_1_SQRT_2;
    let bounds = core::Shape::Capsule {
        start: exit.start,
        end: exit.end,
        radius: exit.radius,
    }
    .aabb();
    let columns = ((bounds.maximum[0] - bounds.minimum[0]) / step).ceil() as usize;
    let rows = ((bounds.maximum[1] - bounds.minimum[1]) / step).ceil() as usize;
    let mut parts: Vec<core::Shape> = Vec::new();
    for row in 0..rows {
        let y = bounds.minimum[1] + (row as f64 + 0.5) * step;
        let mut run: Option<usize> = None;
        for column in 0..=columns {
            let kept = column < columns && {
                let point = [bounds.minimum[0] + (column as f64 + 0.5) * step, y];
                core::geometry::point_segment_distance(point, exit.start, exit.end)
                    < exit.radius + half_diagonal
                    && walls
                        .iter()
                        .any(|wall| wall.distance_to_point(point) <= half_diagonal)
            };
            match (kept, run) {
                (true, None) => run = Some(column),
                (false, Some(first)) => {
                    let left = bounds.minimum[0] + first as f64 * step;
                    let right = bounds.minimum[0] + column as f64 * step;
                    let (top, bottom) = (y - step / 2.0, y + step / 2.0);
                    parts.push(core::Shape::Polygon {
                        points: vec![[left, top], [right, top], [right, bottom], [left, bottom]],
                    });
                    run = None;
                }
                _ => {}
            }
        }
    }
    match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(core::Shape::Union { parts }),
    }
}

/// Where `exit`'s axis has left the walls with its track's clearance: its
/// end less `EXIT_MARGIN` (`pad_exits`). Beyond it the track keeps its
/// clearance like any other: the fence spares only the crossing.
fn crossed(exit: &Exit) -> [f64; 2] {
    let along = [exit.end[0] - exit.start[0], exit.end[1] - exit.start[1]];
    let length = along[0].hypot(along[1]);
    if length <= EXIT_MARGIN {
        return exit.start;
    }
    let scale = (length - EXIT_MARGIN) / length;
    [
        exit.start[0] + along[0] * scale,
        exit.start[1] + along[1] * scale,
    ]
}

/// `shape` less the corridors `cuts` (start, end, radius): its cells (of
/// 0.02 mm, coarser for a large shape) that may touch it and lie wholly
/// outside every corridor, as rectangles per row; None when nothing is
/// left. The cells cover the shape's edge (a cell is kept when its centre
/// is within half its diagonal of the shape), so the rest is never smaller
/// than the shape outside the corridors: other nets keep their clearance
/// from all of the graphic's copper.
pub(super) fn cut_corridors(
    shape: &core::Shape,
    cuts: &[([f64; 2], [f64; 2], f64)],
) -> Option<core::Shape> {
    let bounds = shape.aabb();
    let mut step = 0.02_f64;
    let width = bounds.maximum[0] - bounds.minimum[0];
    let height = bounds.maximum[1] - bounds.minimum[1];
    while ((width / step).ceil() + 1.0) * ((height / step).ceil() + 1.0) > 250_000.0 {
        step *= 2.0;
    }
    let half_diagonal = step * std::f64::consts::FRAC_1_SQRT_2;
    // One cell more on each side: the cells cover the edge.
    let x0 = bounds.minimum[0] - step / 2.0;
    let y0 = bounds.minimum[1] - step / 2.0;
    let columns = ((width + step) / step).ceil() as usize;
    let rows = ((height + step) / step).ceil() as usize;
    let mut parts: Vec<core::Shape> = Vec::new();
    for row in 0..rows {
        let y = y0 + (row as f64 + 0.5) * step;
        let mut run: Option<usize> = None;
        for column in 0..=columns {
            let kept = column < columns && {
                let point = [x0 + (column as f64 + 0.5) * step, y];
                shape.distance_to_point(point) <= half_diagonal
                    && cuts.iter().all(|(start, end, radius)| {
                        core::geometry::point_segment_distance(point, *start, *end)
                            >= radius + half_diagonal
                    })
            };
            match (kept, run) {
                (true, None) => run = Some(column),
                (false, Some(first)) => {
                    let (left, right) = (x0 + first as f64 * step, x0 + column as f64 * step);
                    let (top, bottom) = (y - step / 2.0, y + step / 2.0);
                    parts.push(core::Shape::Polygon {
                        points: vec![[left, top], [right, top], [right, bottom], [left, bottom]],
                    });
                    run = None;
                }
                _ => {}
            }
        }
    }
    match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(core::Shape::Union { parts }),
    }
}

/// A polygon around the capsule (`start`, `end`, `radius`): each half disc
/// by the tangents at its ends and `EDGES` edges tangent to its arc, so the
/// polygon holds the whole capsule.
pub(super) fn capsule_polygon(start: [f64; 2], end: [f64; 2], radius: f64) -> Vec<[f64; 2]> {
    const EDGES: usize = 8;
    let step = std::f64::consts::PI / EDGES as f64;
    let outer = radius / (step / 2.0).cos();
    let angle = (end[1] - start[1]).atan2(end[0] - start[0]);
    let mut points = Vec::with_capacity(2 * EDGES + 4);
    let mut point = |center: [f64; 2], distance: f64, angle: f64| {
        let (sin, cos) = angle.sin_cos();
        points.push([center[0] + distance * cos, center[1] + distance * sin]);
    };
    for (center, from) in [
        (end, angle - std::f64::consts::FRAC_PI_2),
        (start, angle + std::f64::consts::FRAC_PI_2),
    ] {
        point(center, radius, from);
        for index in 0..EDGES {
            point(center, outer, from + (index as f64 + 0.5) * step);
        }
        point(center, radius, from + std::f64::consts::PI);
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-layer board of 20 x 20 mm with footprint U1 at (10, 10) of
    /// `items`, its lowering's builder (Default: 0.2 mm tracks and
    /// clearance, so a track needs 0.3 mm from no-net copper and a
    /// corridor is 0.4 mm wide each side) and the ids of the nets `/A`,
    /// `/B`.
    fn lowered(items: &str) -> (Builder, Option<core::NetId>, Option<core::NetId>) {
        lowered_with(items, "", None)
    }

    fn lowered_beside(
        items: &str,
        beside: &str,
    ) -> (Builder, Option<core::NetId>, Option<core::NetId>) {
        lowered_with(items, beside, None)
    }

    /// `lowered` with `beside` among the board's items and the setting
    /// `walled_pad_exits` at `exits`.
    fn lowered_with(
        items: &str,
        beside: &str,
        exits: Option<bool>,
    ) -> (Builder, Option<core::NetId>, Option<core::NetId>) {
        let pcb = parse(&format!(
            r#"(kicad_pcb (version 20240108)
              (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
              (net 0 "") (net 1 "/A") (net 2 "/B")
              (gr_rect (start 0 0) (end 20 20) (layer "Edge.Cuts"))
              (footprint "Test" (layer "F.Cu") (at 10 10)
                (property "Reference" "U1" (at 0 0) (layer "F.Fab"))
                {items})
              {beside})"#
        ))
        .unwrap();
        let config = KiCadBoardRouterConfig {
            default_rules: Some(KiCadConnectionRoutingRules {
                trace_width_mm: 0.2,
                clearance_mm: 0.2,
                via_size_mm: 0.6,
                via_drill_mm: 0.3,
            }),
            walled_pad_exits: exits,
            ..KiCadBoardRouterConfig::default()
        };
        let ctx = Context::new(&pcb, &config, true).unwrap();
        let mut builder = Builder::default();
        builder.board_items(&ctx).unwrap();
        builder.merge_pads();
        builder.place_copper_graphics();
        builder.place_own_copper_exits(&ctx);
        // The lowering's names lose the root sheet's slash.
        let a = builder.net_ids.get("A").copied();
        let b = builder.net_ids.get("B").copied();
        assert!(a.is_some());
        (builder, a, b)
    }

    fn pad(number: &str, at: [f64; 2], net: &str) -> String {
        format!(
            r#"(pad "{number}" smd rect (at {} {}) (size 0.5 0.5) (layers "F.Cu") (net {} "{net}"))"#,
            at[0],
            at[1],
            if net == "/A" { 1 } else { 2 }
        )
    }

    fn poly(x0: f64, y0: f64, x1: f64, y1: f64) -> String {
        format!(
            r#"(fp_poly (pts (xy {x0} {y0}) (xy {x1} {y0}) (xy {x1} {y1}) (xy {x0} {y1}))
              (stroke (width 0) (type solid)) (fill solid) (layer "F.Cu"))"#
        )
    }

    fn exits(builder: &Builder) -> Vec<&core::Obstacle> {
        builder
            .obstacles
            .iter()
            .filter(|obstacle| obstacle.label == "U1 copper exit")
            .collect()
    }

    fn graphic(builder: &Builder) -> &core::Obstacle {
        builder
            .obstacles
            .iter()
            .find(|obstacle| obstacle.label == "U1 copper fp_poly")
            .unwrap()
    }

    /// Every walled pad's corridors: start, end, half width.
    fn corridors(builder: &Builder) -> Vec<([f64; 2], [f64; 2], f64)> {
        builder
            .walled_pads
            .iter()
            .flat_map(|pad| pad.corridors.iter().copied())
            .collect()
    }

    /// Whether a track of 0.2 mm along each exit's axis keeps 0.2 mm from
    /// what is left of the graphic.
    fn exits_keep_clear(builder: &Builder) -> bool {
        let rest = &graphic(builder).shape;
        corridors(builder).iter().all(|&(start, end, _)| {
            (0..=20).all(|step| {
                let t = step as f64 / 20.0;
                let point = [
                    start[0] + t * (end[0] - start[0]),
                    start[1] + t * (end[1] - start[1]),
                ];
                rest.distance_to_point(point) >= 0.3 - 1.0e-9
            })
        })
    }

    #[test]
    fn a_graphic_walling_a_pad_of_one_net_gives_the_pad_exits_of_its_net() {
        // U1.1 inside the polygon, which reaches 1.5 mm to its right; U1.2
        // of /B away from it.
        let (builder, a, _) = lowered(&format!(
            "{} {} {}",
            poly(-0.4, -0.4, 1.5, 0.4),
            pad("1", [0.0, 0.0], "/A"),
            pad("2", [4.0, 0.0], "/B")
        ));
        let exits = exits(&builder);
        // Up, left and down 0.7 mm to leave it with the clearance, and a
        // diagonal 45 degrees from them; not to the right (1.8 mm).
        assert_eq!(exits.len(), 4);
        assert!(exits.iter().all(|exit| exit.net == a && exit.layers == 1));
        let corridors = corridors(&builder);
        assert_eq!(corridors.len(), 4);
        for (start, end, radius) in corridors {
            assert_eq!(start, [10.0, 10.0]);
            assert!((radius - 0.4).abs() < 1.0e-9);
            assert!(end[0] <= 10.0 + 1.0e-9, "{end:?}");
        }
        // The pad's net owns the graphic's copper in a corridor, not the
        // board beyond the graphic.
        assert!(exits.iter().any(|exit| exit.shape.contains([10.0, 10.3])));
        assert!(!exits.iter().any(|exit| exit.shape.contains([10.0, 10.6])));
        // What is left stays copper of no net where it was, cut back
        // around the corridors: the track in each keeps its clearance.
        let rest = graphic(&builder);
        assert_eq!(rest.net, None);
        assert!(rest.blocks_tracks);
        assert!(!rest.shape.contains([10.0, 10.3]));
        assert!(rest.shape.contains([11.3, 10.0]));
        assert!(exits_keep_clear(&builder));
        // A copy of the whole graphic keeps every via out.
        let vias = builder
            .obstacles
            .iter()
            .find(|obstacle| obstacle.label == "U1 copper fp_poly (vias)")
            .unwrap();
        assert!(!vias.blocks_tracks && vias.blocks_vias && vias.net.is_none());
        assert!(vias.shape.contains([10.0, 10.3]));
        // Each corridor's fence keeps the track on its axis through the
        // graphic: beside the axis it is a keepout, on it not.
        let fences: Vec<&core::Obstacle> = builder
            .obstacles
            .iter()
            .filter(|obstacle| obstacle.label == "U1 copper exit fence")
            .collect();
        assert_eq!(fences.len(), 4);
        assert!(
            fences
                .iter()
                .all(|fence| fence.kind == core::ObstacleKind::Keepout
                    && fence.net.is_none()
                    && !fence.shape.contains([10.0, 10.5])
                    && !fence.shape.contains([9.5, 10.0]))
        );
        assert!(
            fences
                .iter()
                .any(|fence| fence.shape.contains([10.3, 10.3]))
        );
        // The net's pours keep out of the corridors.
        assert_eq!(builder.pour_keepouts.len(), 4);
        assert!(core::geometry::point_in_polygon(
            [10.0, 10.5],
            &builder.pour_keepouts[0].1
        ));
    }

    #[test]
    fn a_graphic_that_walls_no_pad_stays_as_it_was() {
        // A polygon apart from U1.1, and one over the left end of U1.2,
        // whose right end keeps the clearance.
        let (builder, _, _) = lowered(&format!(
            "{} {} {} {}",
            poly(1.0, -0.4, 2.0, 0.4),
            pad("1", [0.0, 0.0], "/A"),
            poly(-0.6, 2.6, -0.1, 3.4),
            r#"(pad "2" smd rect (at 0 3) (size 1.4 0.5) (layers "F.Cu") (net 2 "/B"))"#
        ));
        assert!(exits(&builder).is_empty());
        assert!(builder.pour_keepouts.is_empty());
        let graphics: Vec<&core::Obstacle> = builder
            .obstacles
            .iter()
            .filter(|obstacle| obstacle.label.starts_with("U1 copper"))
            .collect();
        assert_eq!(graphics.len(), 2);
        assert!(graphics.iter().all(|graphic| graphic.net.is_none()
            && matches!(&graphic.shape, core::Shape::Polygon { points } if points.len() == 4)));
    }

    #[test]
    fn with_walled_pad_exits_off_a_walled_pad_stays_walled() {
        let items = format!(
            "{} {}",
            poly(-0.4, -0.4, 1.5, 0.4),
            pad("1", [0.0, 0.0], "/A")
        );
        let (builder, _, _) = lowered_with(&items, "", Some(false));
        assert!(exits(&builder).is_empty());
        assert!(builder.walled_pads.is_empty());
        assert!(matches!(
            graphic(&builder).shape,
            core::Shape::Polygon { .. }
        ));
        let (builder, _, _) = lowered_with(&items, "", Some(true));
        assert_eq!(builder.walled_pads.len(), 1);
        assert_eq!(builder.walled_pads[0].pad, "1");
        assert_eq!(builder.walled_pads[0].touching, ["1"]);
    }

    #[test]
    fn a_walled_pad_that_another_pad_of_its_net_touches_gets_no_exit() {
        // C1.1 of /A over U1.1: KiCad joins them without a track.
        let (builder, _, _) = lowered_beside(
            &format!(
                "{} {}",
                poly(-0.4, -0.4, 1.5, 0.4),
                pad("1", [0.0, 0.0], "/A")
            ),
            &format!(
                r#"(footprint "C" (layer "F.Cu") (at 9.7 10)
                  (property "Reference" "C1" (at 0 0) (layer "F.Fab")) {})"#,
                pad("1", [0.0, 0.0], "/A")
            ),
        );
        assert!(exits(&builder).is_empty());
        assert!(matches!(
            graphic(&builder).shape,
            core::Shape::Polygon { .. }
        ));
    }

    #[test]
    fn a_walled_pad_that_a_board_graphic_of_its_net_touches_gets_no_exit() {
        // A copper rectangle of /A drawn on the board to U1.1 (Batch_1's
        // feed): KiCad joins them without a track.
        let (builder, _, _) = lowered_beside(
            &format!(
                "{} {}",
                poly(-0.4, -0.4, 1.5, 0.4),
                pad("1", [0.0, 0.0], "/A")
            ),
            r#"(gr_rect (start 9.9 8) (end 10.1 10) (stroke (width 0) (type solid)) (fill solid)
                 (layer "F.Cu") (net 1 "/A"))"#,
        );
        assert!(exits(&builder).is_empty());
        assert!(builder.walled_pads.is_empty());
    }

    #[test]
    fn a_graphic_walling_pads_of_two_nets_gives_each_its_own_exits() {
        // An inverted-F antenna's feed (/A) and ground (/B) in one polygon.
        let (builder, a, b) = lowered(&format!(
            "{} {} {}",
            poly(-0.4, -0.4, 1.9, 0.4),
            pad("1", [0.0, 0.0], "/A"),
            pad("2", [1.5, 0.0], "/B")
        ));
        let exits = exits(&builder);
        let of = |net| -> Vec<&&core::Obstacle> {
            exits.iter().filter(|exit| exit.net == net).collect()
        };
        assert!(!of(a).is_empty() && !of(b).is_empty());
        assert_eq!(of(a).len() + of(b).len(), exits.len());
        // No exit of one net comes near the other net's pad: the model
        // never joins the two nets.
        let pads: Vec<&core::Obstacle> = builder
            .obstacles
            .iter()
            .filter(|obstacle| obstacle.label.starts_with("U1."))
            .collect();
        assert_eq!(pads.len(), 2);
        for walled in &builder.walled_pads {
            let net = builder.net_ids.get(&walled.net).copied();
            for &(start, end, radius) in &walled.corridors {
                for pad in pads.iter().filter(|pad| pad.net != net) {
                    assert!(pad.shape.distance_to_segment(start, end) >= radius - 1.0e-9);
                }
            }
        }
        let rest = graphic(&builder);
        assert_eq!(rest.net, None);
        // Between the pads the polygon stays no net's.
        assert!(rest.shape.contains([10.75, 10.0]));
        assert!(exits_keep_clear(&builder));
    }

    /// A Kelvin sense resistor's left half: solder pad 1 of /A, 0.8 x 0.95
    /// mm, and sense pad 2 of /B, a 0.15 x 0.5 mm strip inside it whose
    /// inner edge is flush with pad 1's (cynthion's
    /// R_0603_1608Metric_Current_Sense).
    fn kelvin(tie: &str) -> String {
        format!(
            r#"{tie}
            (pad "1" smd rect (at -0.825 0) (size 0.8 0.95) (layers "F.Cu") (net 1 "/A") (uuid "p1"))
            (pad "2" smd rect (at -0.5 0) (size 0.15 0.5) (layers "F.Cu") (net 2 "/B") (uuid "p2"))"#
        )
    }

    #[test]
    fn a_pad_inside_another_nets_pad_of_its_footprint_leaves_across_it() {
        for (tie, declared) in [(r#"(net_tie_pad_groups "1, 2")"#, true), ("", false)] {
            let (builder, a, b) = lowered(&kelvin(tie));
            // Pad 2 is walled by pad 1 and wired across it, declared or not.
            assert_eq!(builder.walled_pads.len(), 1, "{tie}");
            let walled = &builder.walled_pads[0];
            assert_eq!((walled.pad.as_str(), walled.net.as_str()), ("2", "B"));
            assert_eq!(
                walled.graphics,
                [(Some("p1".to_string()), "pad 1".to_string())]
            );
            assert_eq!(walled.touching, ["2", "1"]);
            assert_eq!(walled.tie_declared, declared);
            // One corridor leaves straight across the flush edge, into the
            // board to the pad's right.
            assert!(walled.corridors.iter().any(|(start, end, _)| {
                (start[0] - 9.5).abs() < 1.0e-9
                    && (end[1] - 10.0).abs() < 1.0e-9
                    && end[0] > 9.575 + 0.3
            }));
            // Pad 1 keeps its obstacle and its net, less the corridors: a
            // track of /B along that axis keeps its 0.3 mm from the rest,
            // and pad 1's far side is all there.
            let outer = builder
                .obstacles
                .iter()
                .find(|obstacle| obstacle.label == "U1.1")
                .unwrap();
            assert_eq!(outer.net, a);
            assert!(outer.shape.contains([8.9, 10.0]));
            assert!(outer.shape.contains([8.9, 10.4]));
            for step in 0..=10 {
                let point = [9.5 + 0.05 * step as f64, 10.0];
                assert!(outer.shape.distance_to_point(point) >= 0.3 - 1.0e-9);
            }
            // No copper of /B is laid in the corridors; their fences are
            // /A's (pad 1 is its own net's everywhere), and every via keeps
            // out of them.
            assert!(exits(&builder).is_empty());
            let fences: Vec<&core::Obstacle> = builder
                .obstacles
                .iter()
                .filter(|obstacle| obstacle.label == "U1 copper exit fence")
                .collect();
            assert!(!fences.is_empty());
            assert!(fences.iter().all(|fence| fence.net == a && fence.net != b));
            assert!(builder.obstacles.iter().any(|obstacle| {
                obstacle.label == "U1.1 (vias)"
                    && obstacle.blocks_vias
                    && !obstacle.blocks_tracks
                    && obstacle.shape.contains([9.6, 10.0])
            }));
        }
    }

    #[test]
    fn touching_pads_of_two_nets_with_a_free_side_stay_as_they_were() {
        // Two pads side by side that share an edge (a solder jumper bridged
        // in copper): each keeps a point clear of the other.
        let (builder, a, _) = lowered(
            r#"(net_tie_pad_groups "1, 2")
            (pad "1" smd rect (at -0.5 0) (size 1 1) (layers "F.Cu") (net 1 "/A"))
            (pad "2" smd rect (at 0.5 0) (size 1 1) (layers "F.Cu") (net 2 "/B"))"#,
        );
        assert!(builder.walled_pads.is_empty());
        let left = builder
            .obstacles
            .iter()
            .find(|obstacle| obstacle.label == "U1.1")
            .unwrap();
        assert_eq!(left.net, a);
        assert!(matches!(left.shape, core::Shape::Polygon { .. }));
        assert!(
            !builder
                .obstacles
                .iter()
                .any(|obstacle| obstacle.label.ends_with("fence"))
        );
    }

    #[test]
    fn with_walled_pad_exits_off_a_pad_inside_another_stays_walled() {
        let (builder, _, _) = lowered_with(&kelvin(""), "", Some(false));
        assert!(builder.walled_pads.is_empty());
    }

    #[test]
    fn a_capsule_polygon_holds_its_capsule() {
        let polygon = capsule_polygon([0.0, 0.0], [1.0, 1.0], 0.3);
        let capsule = core::Shape::Capsule {
            start: [0.0, 0.0],
            end: [1.0, 1.0],
            radius: 0.3,
        };
        for step in 0..64 {
            let angle = step as f64 * std::f64::consts::TAU / 64.0;
            for center in [[0.0, 0.0], [1.0, 1.0], [0.5, 0.5]] {
                let point = [
                    center[0] + 0.299 * angle.cos(),
                    center[1] + 0.299 * angle.sin(),
                ];
                assert!(capsule.contains(point));
                assert!(
                    core::geometry::point_in_polygon(point, &polygon),
                    "{point:?}"
                );
            }
        }
        assert!(!core::geometry::point_in_polygon([0.5, -0.5], &polygon));
    }
}
