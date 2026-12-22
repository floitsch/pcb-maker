# The design review

Answers: what `review-kicad-board` reports, how to read a finding, how to accept one so that it is not reported again, what the `personal` and `commercial` products turn on, and every rule with what it looks at.

Entry point and cookbook: [../agents.md](../agents.md). Why each rule is in and which well-known tips are left out on purpose: [../design-review.md](../design-review.md).

**Experimental** ([contract.md](contract.md)): the command, its JSON, `review.json` and the rule ids may change in any release.

## What it is

```sh
pcb-maker review-kicad-board <project-dir> <board-id> [<findings.json>] [--product personal|commercial] [--accepted <review.json>] [--json]
```

reads one board (a designer's, a placed board, a layout's `result/`) and
lists the questionable design choices it can tell from the board file:
things KiCad's DRC does not say, because they break no rule of the
project. It needs no KiCad and takes about a second.

A finding informs. It never makes a board `incomplete`, never changes an
exit code and never blocks `fab-kicad-board`. The command exits 0
whatever it finds (2 for a board or a `review.json` it cannot read).
There is no score: the review is a list.

`layout-kicad-board`, `route-kicad-board` and `fab-kicad-board` run the
same review on their result and print a few lines before the `verdict:`
line: the counts, the three gravest findings and where the full list is,

```text
review (personal): 4 findings (1 likely-problem, 2 worth-a-look, 1 note); by group: power 2, emc 1, doc 1; 2 accepted
review: likely-problem power.usb-c-cc J1: J1's CC1 and CC2 are joined on CC: ...
review: the full list is in out/review-findings.json; findings inform and never change the verdict; accept one with its reason in review.json (docs/agents/review.md)
```

and write `<out-dir>/review-findings.json` (the verdict's
`outputs.review` has the path).

## A finding

```text
worth-a-look power.decoupling-far U3 +3V3: U3's supply pin 5 on +3V3 has its nearest capacitor, C7, 21.4 mm away (over 15 mm); +3V3 has 4 capacitors for 3 ICs
  why: The capacitor supplies the IC's switching current through the inductance of the path between them; far away it does little.
  do: A finding of an IC: move a capacitor of the rail to its supply pin (a near entry in constraints.json holds it there). A finding of a rail (fewer capacitors than ICs, or none): add capacitors in the schematic, or accept it where the ICs are slow or share one by intent.
  accept: {"rule":"power.decoupling-far","object":"U3 +3V3","reason":""} (docs/agents/review.md#power-decoupling-far)
```

| Field (JSON) | What it is |
| --- | --- |
| `rule` | The rule's id, `<group>.<name>`. |
| `group` | `power`, `emc`, `dfm`, `mech`, `test`, `doc`. |
| `severity` | `likely-problem`: wrong on most boards, fix it or know why not. `worth-a-look`: often a problem, sometimes meant. `note`: a habit of good boards that this one does not follow. |
| `object` | What the finding is about, as `accept` names it: a part, a net (a rail), a part and a rail, `board`. |
| `what` | What was found, with the numbers. |
| `nets`, `parts`, `layer`, `at` | Where: `at` is a point in the board file's millimetres. Each is absent where it does not apply. |
| `why`, `fix` | Why it matters, in one sentence, and what to do. |
| `doc` | The rule's section below. |
| `accept` | The entry that accepts this finding; fill in the reason. |

The findings come in a fixed order: by severity, then group, rule and
object. The file also has `summary` (the counts), `accepted` (per rule),
`stale`, `rules` (those that ran), `off` and `not_run` (a rule that could
not judge this board, with the reason: the plane-gap rule on a board
whose zones are not filled).

## Accepting a finding: `review.json`

A finding you have looked at and mean to keep goes into `review.json`
in the project directory, beside the board:

```json
{
  "version": 1,
  "product": "personal",
  "off": ["doc.no-revision"],
  "accept": [
    {"rule": "power.decoupling-far", "object": "U3 +3V3", "reason": "C7 sits under the part on the back"},
    {"rule": "emc.usb-no-esd", "reason": "the port is inside the case, never hot-plugged"}
  ]
}
```

| Key | Meaning |
| --- | --- |
| `version` | 1. |
| `product` | `personal` (the default) or `commercial`; `--product` overrides it. |
| `off` | Rule ids that do not run on this board. Not counted, not listed. |
| `accept` | Entries of `rule`, `reason` (required, not empty) and `object`: with `object`, the one finding of that rule about it; without, every finding of the rule. |
| `comment` | Free text. |

An accepted finding is counted (`3 accepted` in the first line,
`accepted` per rule in the JSON) and not listed. An entry that matches
no finding any more is reported in one line as stale: the board changed,
remove the entry. An entry of a rule that did not run (switched off, or
a commercial rule on a personal board) is not called stale. Unknown
keys, unknown rule ids and an empty reason are input errors (exit 2), so
a mistyped entry is never silently ignored; an unknown rule id names the
rules of its group.

Three rules changed what they report on 2026-12-16, and with it some
objects; an entry written before that for a finding that no longer
exists in that form shows up as stale:

- `power.decoupling-far`: an entry `<IC> <rail>` still matches where the
  rail has a capacitor per IC or more. On a rail with fewer capacitors
  than ICs, or none, the finding is one per rail and its object is the
  rail (`+3V3`): replace the per-IC entries by one for the rail.
- `power.thin-track`: the object is the net as before. The finding is
  now about the net's narrowest stretch, so an entry keeps matching a
  net that is still reported; a net that only necked down from a wide
  track to 0.19 mm or more is no longer reported.
- `emc.pair-skew`: the object is the pair's positive net as before. A
  pair that runs apart is no longer reported here; a fast one is
  `emc.pair-apart`'s (same object, another rule: a new entry).

An entry without `object` and a rule in `off` work as before.

Why a file of its own and not `constraints.json`: constraints are an
input of the placement (a change there is a change request), an older
binary refuses a constraints file with a key it does not know, and a
designer's board that is only reviewed has no constraints at all.
`constraints.json` version 1 is unchanged.

A layout and a route read the input project's `review.json` and copy it
beside their result, so that `review-kicad-board` and `fab-kicad-board`
on the result count the same accepted findings.

## The product: personal or commercial

One choice, because the three things it stands for move together on the
boards this tool lays out: volume assembly, test in production, and a
product that strangers plug things into.

| | `personal` (default) | `commercial` |
| --- | --- | --- |
| Meant for | A few boards for oneself, hand-soldered or assembled once. | A product: assembled in volume, tested, sold. |
| Fiducials (`dfm.fiducials`) | not asked | asked per assembled side |
| Probe access (`test.probe-access`) | not asked | asked where most nets have none |
| A few parts on the second side (`dfm.few-parts-on-second-side`) | not asked | noted |
| Tombstone risks (`dfm.tombstone`) | not asked | noted |
| USB without ESD protection (`emc.usb-no-esd`) | note | worth-a-look |
| Mains clearance (`power.mains-clearance`) | worth-a-look | likely-problem |
| Solid through-hole pads (`dfm.solid-through-hole`) | worth-a-look (hand soldering) | note (wave or selective soldering copes) |

Everything else is the same for both. A hobby board is not told to add
fiducials; a product is.

## The rules


### Electrical and power

<a id="power-thin-track"></a>
**`power.thin-track`**: a power path's narrowest track carries little current. Severity: note. Object: the net.

A net on a power path (a power-output pin, an inductor, ferrite or fuse on it, or a sense resistor, diode, transistor, relay contact or cell between it and a supply: [routing.md](routing.md), supply widths) whose narrowest stretch of track (2 mm or more at that width or under it; less is a pad's entry, and a thin track that lies inside a wider one of the net is not counted) carries less than 0.7 A at a 10 K rise: a track under 0.19 mm. The finding gives the width, the length at it, the net's track length and the current, by IPC-2221's formula for an outer layer in 35 um copper (0.15 mm: 0.6 A; 0.127 mm: 0.5 A; 70 um copper carries 1.65 times as much, an inner layer half). The statement is the same for a net drawn thin throughout and for one that is wide elsewhere and necks down. The current the net carries is not on the board: hold it against the figure. A net in a net class of the project with a track width of its own is not judged (its width is the project's rule), one no narrower than the `min_track_width_mm` its class was given is not either, and a rail at the common 0.2 mm (0.74 A) is not named.

*Why:* A power path carries what its narrowest stretch carries: over that current the stretch heats up and drops voltage. *Do:* Hold the current the net carries against the finding's figure; where it is more, give the net a class with a track width (router config net_classes) or widen the stretch, else accept it.

<a id="power-decoupling-far"></a>
**`power.decoupling-far`**: an IC has no decoupling capacitor near its supply pins. Severity: worth-a-look for an IC; note for a rail. Object: `<IC> <rail>`, or the rail.

Per supply rail, the ICs (`U`, `IC`, three pads or more, fitted) whose every supply pin on the rail is more than 15 mm (pad centre to pad centre) from the nearest capacitor between that rail and ground. One capacitor per IC and rail is asked, not one per pin. What is reported depends on what the layout could do about it:

- The rail has a capacitor per IC or more: one finding per such IC (object `<IC> <rail>`, worth-a-look). A capacitor could stand at the IC: a fault of the placement.
- The rail has fewer capacitors than ICs: one note for the rail (object the rail, `+3V3`), "`+3V3` has 1 decoupling capacitor for 7 ICs, so 5 of them (...) have none within 15 mm". That is a fact of the schematic, which no placement repairs; it is not reported while every IC is within 15 mm of a capacitor.
- The rail has no capacitor at all: one note for the rail, naming the ICs, and only for pins the schematic types as power inputs.

*Why:* The capacitor supplies the IC's switching current through the inductance of the path between them; far away it does little. *Do:* A finding of an IC: move a capacitor of the rail to its supply pin (a near entry in constraints.json holds it there). A finding of a rail (fewer capacitors than ICs, or none): add capacitors in the schematic, or accept it where the ICs are slow or share one by intent.

<a id="power-usb-c-cc"></a>
**`power.usb-c-cc`**: a USB-C receptacle's CC pins cannot tell a source to supply power. Severity: likely-problem (joined), worth-a-look (open). Object: the connector.

A USB-C connector (by footprint or value) whose CC1 and CC2 (pin functions, else pads A5 and B5) share one net that is no ground or supply, or are connected to nothing while the connector's VBUS is used.

*Why:* A USB-C source turns VBUS on only when it sees 5.1 kOhm to ground on a CC pin; two pins on one resistor fail with marked cables, open pins get no power from a C-to-C cable. *Do:* Give CC1 and CC2 each their own 5.1 kOhm resistor to ground (a device), or their own pull-up or controller (a source).

<a id="power-i2c-pull-up"></a>
**`power.i2c-pull-up`**: an I2C bus has no pull-up resistor on the board. Severity: note. Object: the net.

A net whose name ends in a word `SDA` or `SCL` (`I2C1_SDA`, `SCL0`), with an IC pin on it and no resistor or resistor network.

*Why:* I2C lines are open drain: without a pull-up the bus stays low, and a microcontroller's internal pull-up is too weak for more than slow, short buses. *Do:* Add a pull-up (2.2 to 10 kOhm) per line to the bus supply, or accept the finding when a module or the other board has them.

<a id="power-switch-inductor-far"></a>
**`power.switch-inductor-far`**: a switching converter's inductor is far from its switch pin. Severity: worth-a-look. Object: the inductor.

A two-pad inductor with one pad on a node that is no rail and no ground, and an IC pin named `SW`, `LX`, `PH`, `BST` or `BOOT` on that node more than 8 mm away.

*Why:* The switch node carries the converter's full edge: a long one radiates and couples into everything beside it. *Do:* Place the inductor at the switch pin and keep the node's copper short and compact.

<a id="power-exposed-pad-no-vias"></a>
**`power.exposed-pad-no-vias`**: an exposed pad has no vias to the other layers. Severity: note. Object: the part.

An IC's exposed pad (the large pad inside its pin ring) of 4 mm2 or more on a ground or supply, on a board of two layers or more, with no via and no through-hole pad inside it. Whether the part runs warm is not on the board, hence a note. On a board routed with `via_in_pad: false` the finding says that the config keeps the vias out: it is no defect of the route, and the choice is yours.

*Why:* A power part's exposed pad sheds its heat into the board; on one layer alone it has a fraction of the copper its datasheet assumes. *Do:* Put a grid of vias in the pad (0.3 mm drill at about 1.2 mm pitch, per the datasheet) to a pour on the other side or an inner plane.

<a id="power-mains-clearance"></a>
**`power.mains-clearance`**: copper of a mains net is close to other copper. Severity: worth-a-look; likely-problem for a commercial board. Object: the mains net.

A net named like mains (`MAINS`, `NEUTRAL`, `LIVE`, `230V`, `120VAC`, `AC_L`, `AC_N`, ...) whose pads or tracks come within 2.5 mm of another net's that is not mains. The figure is the usual rule of thumb; the standard the product falls under decides. Pads and tracks are compared as boxes, which reads a diagonal track as slightly closer than it is.

*Why:* Between mains and anything a person can touch the safety standards ask for millimetres of creepage, far more than a board's ordinary clearance. *Do:* Keep 2.5 mm between mains nets and other copper and twice that to anything a person can touch, or cut a slot; the product's safety standard decides the figures.


### Signal integrity and EMC

<a id="emc-plane-gap"></a>
**`emc.plane-gap`**: a fast signal crosses a gap in its reference plane. Severity: worth-a-look. Object: the net.

A fast net by its name (USB data, a clock, a crystal net, a pair's line) whose track runs 0.5 mm or more over a place where the neighbouring copper layer's plane (zones whose stored fill covers 35 % of the board or more) has no copper, and the plane has none within 2.5 mm to either side of the track either, so that the return current has a detour. The clearance holes of vias and through-hole pads are not gaps. Needs the zones' fill stored in the file; without it the rule says that it did not run.

*Why:* The return current follows the track on the plane beside it; at a gap it detours, and the loop that makes radiates and picks up noise. *Do:* Route the track over unbroken ground, move the tracks that cut the plane, or close the gap; a stitching capacitor or via beside the crossing is the lesser fix.

<a id="emc-no-ground-pour"></a>
**`emc.no-ground-pour`**: a board with ICs has no ground pour or plane. Severity: worth-a-look. Object: `board`.

A board of two layers or more with an IC and a ground net, and no copper zone on a ground net.

*Why:* Without a plane every signal's return current takes the ground tracks, in loops that radiate and couple. *Do:* Pour ground on one layer (the router config's add_pours) and keep it as whole as the routing allows.

<a id="emc-crystal-far"></a>
**`emc.crystal-far`**: a crystal is far from the pins it drives. Severity: worth-a-look. Object: the crystal.

A crystal (`Y`, `X`, a crystal footprint; no oscillator module) whose pad is more than 12 mm from the nearest IC pin on its net.

*Why:* The oscillator's tracks are high-impedance and pick up noise; long ones add stray capacitance that detunes the crystal and can keep it from starting. *Do:* Place the crystal and its load capacitors at the oscillator pins.

<a id="emc-track-under-crystal"></a>
**`emc.track-under-crystal`**: other signals run under a crystal on its own layer. Severity: worth-a-look. Object: the crystal.

Tracks of nets that are neither the crystal's nor ground, on the crystal's own layer, inside its body by 0.3 mm or more. Tracks on another layer are not reported: with a ground plane between they do no harm.

*Why:* A track under the crystal couples into the oscillator's high-impedance nodes, and the oscillator into the track. *Do:* Route the tracks around the crystal and leave ground under it.

<a id="emc-antenna-not-at-edge"></a>
**`emc.antenna-not-at-edge`**: an antenna or radio module sits away from every board edge. Severity: worth-a-look. Object: the part.

A part with an antenna of its own (a radio module with a board antenna, a chip antenna; not a bare radio chip and not a module variant with an antenna connector such as `-1U` or `-32U`) whose body is more than 5 mm from every board edge.

*Why:* A board antenna needs free space: with copper and parts around it its range drops by a large factor. *Do:* Place the module with its antenna at or over a board edge, with no copper under the antenna on any layer (an edge entry in constraints.json).

<a id="emc-pair-skew"></a>
**`emc.pair-skew`**: the two lines of a differential pair differ in length by more than the interface tolerates. Severity: note. Object: the pair's positive net.

A pair the tool recognises (the nets' names or a part's pins say a differential interface: [routing.md](routing.md), `diff_pairs`; `describe-kicad-board` lists them), between the same two parts, that runs side by side (a fifth of each line's track or more beside the other: the verdict's `coupled` or `partly coupled`) and whose track lengths differ by more than its interface tolerates: USB 2.0 1.1 mm (the high-speed figure), HDMI 0.75 mm, Ethernet 0.25 mm, USB 3, SGMII, PCI Express, SATA, MIPI, LVDS, DisplayPort and a lane or clock of unknown speed 0.15 mm; CAN, RS-485 and DisplayPort's auxiliary channel are too slow to be judged. It is the tolerance the route matches the pair to and the number and limit its verdict gives per pair (`diff_pairs.pairs[].track_skew_mm`, `skew_tolerance_mm`, `skew_within`), so the review and the verdict say the same of a pair; the finding names the figure's source. A USB 2.0 pair at full speed does not care: accept it there. Two nets whose names merely end like a pair's (a display's `C1P`/`C1N`, a crystal's) are not judged, and a project's own skew rule is KiCad's to check. A pair whose lines run apart is not judged here: see `emc.pair-apart`.

*Why:* A length difference turns part of the differential signal into common mode, which radiates, and at high rates closes the eye. *Do:* Match the lengths near the mismatched end (the route does it where the shorter line has room; verdict.diff_pairs.pairs[].skew_note says why not), or accept it for a link that runs slower than the tolerance assumes (USB at full speed).

<a id="emc-pair-apart"></a>
**`emc.pair-apart`**: the two lines of a fast differential pair run apart. Severity: worth-a-look. Object: the pair's positive net.

A recognised pair between the same two parts, of an interface that tolerates less than 1 mm of skew (HDMI, Ethernet, USB 3, PCI Express, SATA, MIPI, LVDS, DisplayPort, a lane or clock of unknown speed), whose lines run side by side for less than a fifth of their track: the verdict's `single-ended`, whose `why` says what kept the route from coupling it. The finding gives the share and the lengths' difference. A USB 2.0 pair routed apart is not a finding (at full speed, and on the short runs of a small board at high speed, it works as two lines), and neither is its skew then; CAN and RS-485 are not judged.

*Why:* Apart, the two lines are two single-ended tracks: each picks up and radiates on its own, and the impedance the interface asks of the pair is not there. *Do:* Route the two lines side by side (the route's verdict.diff_pairs names why it did not: often the pads at one end, or series parts standing apart), or accept it for a link that runs slowly.

<a id="emc-pair-crossed-ends"></a>
**`emc.pair-crossed-ends`**: a differential pair's two ends hold their pads in opposite orders. Severity: note. Object: the pair's first net.

A pair between two parts whose pads sit in opposite orders at its two ends, so that the two lines must cross ([routing.md](routing.md)).

*Why:* The two lines must cross on the way, which costs vias or a detour and breaks the pair's coupling. *Do:* Swap the two pins at one end in the schematic where the part allows it (many receivers can invert a pair), or accept the crossing.

<a id="emc-usb-no-esd"></a>
**`emc.usb-no-esd`**: a USB connector's data lines have no ESD protection. Severity: note; worth-a-look for a commercial board. Object: the connector.

A USB connector's data pins (`D+`, `D-`, `DP`, `DM`) whose nets, and the nets one series resistor or ferrite further, have no ESD protector or diode.

*Why:* A cable brings discharges of several kilovolts straight to the data pins of the IC behind the connector. *Do:* Add a low-capacitance TVS array at the connector, between it and the IC.

<a id="emc-esd-far"></a>
**`emc.esd-far`**: an ESD protector is far from the connector it guards. Severity: worth-a-look. Object: the protector.

An ESD protector (by its value: `USBLC6`, `TPD4E`, `PESD`, `TVS`, ...) whose signal pads are more than 20 mm from the nearest connector pin on their nets.

*Why:* The discharge must reach the protector before the IC: the track between connector and protector radiates the pulse into the board. *Do:* Place the protector at the connector's pins, with the signal passing over its pads.


### Manufacturing and assembly

<a id="dfm-via-in-pad"></a>
**`dfm.via-in-pad`**: an open via sits in a small SMD pad, or in any SMD pad where the router config forbids it. Severity: note; likely-problem with `via_in_pad: false`. Object: the part, `board` where more than five parts have them; with `via_in_pad: false` the pad (`U1.39`).

A via that is not marked filled and capped, with its hole in an SMD pad under 2 mm of a fitted part (no test point, no exposed pad). More than five such parts are one finding.

On a board routed with `"via_in_pad": false` in the router config, every open via whose ring overlaps an SMD pad is a finding of its own, with the part, the pad's number, the via's position and its drill: large and exposed pads, unfitted parts and test points included. The router puts none there, so such a via came with the board (kept or pre-routed copper) or was added later. The review knows the setting from the board-router.json beside the board (`vias_in_pads.forbidden`), or the run-settings.json a repair command leaves in its place; a board without either is reviewed by the rule above.

*Why:* Solder runs down the hole during reflow and leaves the joint starved or the part tilted. *Do:* Move the via beside the pad, or have the fab fill and cap it (via_in_pad in the router config writes such vias).

<a id="dfm-tombstone"></a>
**`dfm.tombstone`**: a small two-pad part has very unequal copper at its pads. Severity: note (commercial boards only). Object: `board`.

Two-pad SMD parts of 0603 or smaller whose pads take tracks more than twice as wide on one side than the other, as one finding with their references.

*Why:* The pad with less copper melts first and its surface tension can stand the part on end. *Do:* Bring a track of the same width to both pads, or connect the pad in the pour through thermal relief.

<a id="dfm-solid-through-hole"></a>
**`dfm.solid-through-hole`**: through-hole pads join a pour without thermal relief. Severity: worth-a-look; note for a commercial board and where more than five parts have them. Object: the part, or `board`.

Through-hole pads (holes of 0.6 mm or more, no mounting holes) of fitted parts that join a stored fill of 400 mm2 or more solid: the zone connects pads solid, or the pad's own connection says so.

*Why:* The pour pulls the iron's heat away: the joint stays cold or takes long enough to lift the pad. *Do:* Connect the pads through thermal relief (the zone's pad connection), unless the pad carries a current that needs the solid joint.

<a id="dfm-fine-features"></a>
**`dfm.fine-features`**: the board needs finer features than the standard service of common fabs. Severity: note. Object: `track-width`, `via-drill`, `annular-ring`.

Tracks narrower than 0.1 mm, vias drilled under 0.2 mm, vias with an annular ring under 0.1 mm: each outside the standard service of at least one common prototype fab. One finding per kind with the count and the smallest.

*Why:* Tracks, holes and rings under the standard limits cost more, take longer or are refused, depending on the fab. *Do:* Check the fab's capabilities for the named feature, or widen it where the board has the room.

<a id="dfm-fiducials"></a>
**`dfm.fiducials`**: a side with SMD parts has fewer than two fiducials. Severity: note; worth-a-look with pads 0.5 mm apart or closer (commercial boards only). Object: `front`, `back`.

A side with fitted SMD parts and fewer than two fiducial footprints.

*Why:* The placement machine finds the board by its fiducials; without them it uses pads or holes, which is less exact and some assemblers refuse. *Do:* Add three fiducials per assembled side (1 mm copper dot, 2 mm mask opening) in a non-symmetric pattern, or ask the assembler whether the panel's are enough.

<a id="dfm-few-parts-on-second-side"></a>
**`dfm.few-parts-on-second-side`**: a few SMD parts make the second side an assembly pass of its own. Severity: note (commercial boards only). Object: `front`, `back`.

A side with one to five SMD parts while the other has ten times as many.

*Why:* A second side is a second stencil, a second pass and a second reflow for the whole lot. *Do:* Move the few parts to the main side if they fit there.


### Mechanical

<a id="mech-connector-not-at-edge"></a>
**`mech.connector-not-at-edge`**: a connector with a plug side does not face out at a board edge. Severity: worth-a-look. Object: the connector.

A plug-in connector (USB, a barrel or audio jack, RJ45, a card slot, by its footprint) whose body is more than 2 mm from every board edge, or that sits at an edge with its opening turned to the board.

*Why:* A plug that cannot reach its connector, or a cable that crosses the board, is found only when the board is in hand. *Do:* Place the connector at the edge with its opening outwards (an edge entry in constraints.json), or accept it for a connector used inside the case.

<a id="mech-mounting-hole-clearance"></a>
**`mech.mounting-hole-clearance`**: copper or parts lie under a mounting screw's head. Severity: worth-a-look. Object: the hole's part.

A mounting-hole footprint with a hole of 2 mm or more: tracks of other nets on the outer layers, or pads of other parts, within 0.875 times the hole's diameter of its centre (an M3 pan head over a 3.2 mm hole).

*Why:* The screw head or a washer cuts through the solder mask into the tracks, or does not seat because of a part. *Do:* Keep tracks of other nets and parts out of the head's circle (about 1.8 times the hole's diameter).

<a id="mech-no-mounting-holes"></a>
**`mech.no-mounting-holes`**: a board of some size has no mounting holes. Severity: note. Object: `board`.

A board of 2500 mm2 or more with both sides 30 mm or longer and no mounting-hole footprint, no unplated hole of 2 mm or more and no round cutout of a screw's size.

*Why:* A board held only by its connectors takes every plug's force in its solder joints. *Do:* Add mounting holes (the footprints in constraints.json's add), or accept it for a board that is held by its case or its headers.


### Test and service

<a id="test-debug-access"></a>
**`test.debug-access`**: a microcontroller's debug pins reach no connector or test point. Severity: worth-a-look. Object: the IC.

An IC whose pins named `SWDIO`, `SWCLK`, `SWDCLK`, `SWD`, `UPDI`, `TMS`, `TCK` (by their pin functions) all end at ICs: no connector, test point or through-hole pad on their nets, nor behind one series resistor. A part whose debug pins the schematic names by port (`PA13`) is not seen.

*Why:* Without access to the debug or programming pins the part cannot be flashed or debugged once soldered. *Do:* Bring the pins to a header, a Tag-Connect footprint or test points.

<a id="test-probe-access"></a>
**`test.probe-access`**: most nets have no test point or through-hole pad to probe. Severity: worth-a-look without any test point, else note (commercial boards only). Object: `board`.

More than half of the nets with two pads or more have no test point, connector pad or through-hole pad.

*Why:* A test fixture needs a place to land on each net; without it a fault in production is found late, at function test, or not at all. *Do:* Add test points (1 mm pads on one side, 2.54 mm apart where there is room) to the supplies and the signals worth testing.


### Documentation

<a id="doc-no-revision"></a>
**`doc.no-revision`**: the board carries no name with a revision or date. Severity: note. Object: `board`.

A board with three parts or more on which no text on silkscreen or copper names a revision, a version or a year (`rev B`, `v1.2`, `R3.5`, `2026`, `${REVISION}`).

*Why:* Two revisions of a board that look alike get mixed up on the bench, and the wrong firmware or parts go on. *Do:* Put the board's name and revision on the silkscreen or in copper (a text with ${REVISION} follows the title block).


## What the review does not do

- It does not repeat KiCad's DRC: clearances, mask bridges, silkscreen
  over pads, courtyards, annular rings against the project's rules,
  isolated copper and starved thermals are `drc-kicad-board`'s.
- It does not know currents, voltages (but for mains by name), edge
  rates, part heights or the case. Rules that would need them are left
  out ([../design-review.md](../design-review.md) lists them).
- It reads roles from names and footprints (a rail, a clock, a crystal,
  a USB connector). A board with unusual names gets fewer findings, not
  wrong ones; a wrong one is what `accept` is for.
- It does not fix anything.
