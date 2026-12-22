# Design review: which advice the tool checks, and why

`review-kicad-board` lists questionable design choices of a board
([agents/review.md](agents/review.md) is the user's page: how to read a
finding, how to accept one, every rule). This page is the judgement
behind it: the layout advice that circulates (application notes, fab
guides, the EMC writers, checklists), each tip with a verdict, and how
often each rule fires on designers' boards and on ours.

## How a tip was judged

| Class | Meaning | Count |
| --- | --- | ---: |
| **a** | Sound, and the board file shows it: a rule of the review. | 25 |
| **a, later** | Sound and detectable, not in the review yet. | 10 |
| **DRC** | Sound, and KiCad's check already says it against the project's rules: not repeated. | 8 |
| **b** | Sound, but not detectable from what the tool has (currents, the stack-up, edge rates, the case, the designer's intent). | 15 |
| **c** | Cargo cult, outdated, or true only in a corner that the usual statement leaves out. | 18 |

76 tips, each counted by the verdict on the tip as it is usually stated.
Four of the **b** and **c** tips have a rule for the part of them that
holds (an open via in a pad, a through-hole pad solid in a pour, probe
access on a product, the narrowest track of a power path), so the review
has 29 rules. Three things decided a verdict:

1. **Is there a mechanism?** A tip with physics behind it (the return
   current follows the track) is kept; a tip that survives only as a
   number (20H, 3W) is asked what the number was for.
2. **Can the board file tell?** The review reads parts, pads, nets,
   tracks, vias, zones with their stored fill, the outline and the
   texts. It does not know currents, edge rates, part heights or the
   case. A rule that would guess at those is left out.
3. **What do designers' boards do?** Every rule was run on 109
   designers' boards (below). A rule that fires on most of them is
   wrong, too strict, or a note: it was changed until it was not, or it
   is a note, or it is a commercial-only rule that says so.

Sources are the pages the numbers were taken from where a page could be
read; "not reached" says where a primary source could not be (the IPC
standards themselves, Analog Devices' tutorials, Henry Ott's site and
KiCad's library convention pages were not readable when this was
written, so their figures come through secondary sources and are marked).

## The tips

### Return paths and grounding

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| Keep an unbroken ground plane under fast signals; never route them across a slot or a split. | **a**: `emc.plane-gap` | The return current of a fast edge flows in the plane directly beside the track; a gap makes it detour, and the loop radiates. The rule looks for a gap the return cannot pass within 2.5 mm, so a via's clearance hole is not a finding. | [TI SCAA082A](https://www.ti.com/lit/an/scaa082a/scaa082a.pdf), [TI SPRAAR7](https://ti.com/lit/spraar7) |
| A board with ICs needs a ground plane or pour. | **a**: `emc.no-ground-pour` | Without one every return runs in ground tracks; two layers with a pour is the least. | [TI SCAA082A](https://www.ti.com/lit/an/scaa082a/scaa082a.pdf) |
| Split the analog and digital ground planes and join them at one point. | **c** as a default | The same notes that describe the split say to prefer one continuous plane and to partition the parts instead; a split is harmless only while nothing crosses it. What goes wrong is detectable: a signal over the split is a `emc.plane-gap` finding. | [TI SLYT512](https://ti.com/lit/pdf/SLYT512), [Cadence](https://resources.pcb.cadence.com/blog/2021-should-you-ever-separate-analog-and-digital-ground-planes); Ott's own page not reached |
| Star ground. | **c** on a board with a plane | A low-frequency technique (audio, power returns). Above some hundred kHz the plane is the lower impedance and a star is a set of loops. | [TI SLYT512](https://ti.com/lit/pdf/SLYT512) |
| Put a ground via beside every signal via that changes its reference plane (within 200 mil). | **a, later** | Sound: the return has to change planes too. Needs which planes a layer refers to; the pieces are there (`emc.plane-gap` builds them). | [TI SPRAAR7](https://ti.com/lit/spraar7) |
| Do not let rows of vias merge their clearance holes into a slot. | **a, later** | Sound, and the stored fill shows it. The gap rule excludes hole clearances on purpose (under a ball grid they leave no way round and designers' boards are full of them); a slot of merged holes needs its own measure. | [TI SCAA082A](https://www.ti.com/lit/an/scaa082a/scaa082a.pdf) |
| Remove dead copper and pour islands. | **DRC** | KiCad removes islands by the zone's setting and reports `isolated_copper`. | [Microchip AVR040](https://onlinedocs.microchip.com/oxy/GUID-26060FFF-4EA0-483D-BCBB-39AF46A5A76C-en-US-6/GUID-3351AEE9-DDD5-4583-8492-53634B5FD77C.html) |
| Stitch ground pours with vias every lambda/20. | **c** as a general rule, **b** where it matters | Lambda/20 of what frequency: on a microcontroller board below a GHz it comes to centimetres and says nothing; near an antenna or an RF line it is sound, and the frequency is not on the board. Nordic asks for 5 mm on its radio boards. | [Nordic](https://devzone.nordicsemi.com/guides/hardware-design-test-and-measuring/b/nrf5x/posts/general-pcb-design-guidelines-for-nrf52-series), [Altium](https://resources.altium.com/p/everything-you-need-know-about-stitching-vias) |
| The 20H rule: pull the power plane back from the board edge by 20 plane spacings. | **c** | Addresses fringing of a power/ground plane pair at its resonances; with thin modern dielectrics and decoupling it changes little, and it does nothing on a board without a plane pair. | [Altium, the rules-of-thumb debate](https://resources.altium.com/p/great-pcb-layout-rules-thumb-debate-rages) |
| The 3W rule: space tracks three widths apart. | **c** as stated, **b** as meant | Crosstalk depends on the spacing over the height above the plane, not over the track width: 3W over a thick two-layer board is still coupled, and under a thin prepreg it is more than needed. Needs the stack-up. | [LearnEMC](https://learnemc.com/qotw-250929) |
| Guard traces between sensitive tracks. | **c** on digital boards | A guard trace without stitching vias at a fraction of the rise length resonates and can couple more than it shields; with a plane close by, spacing does the same. It has a place on high-impedance analog nodes, which the board file does not mark. | [Johnson](https://www.sigcon.com/Pubs/news/15_02.htm), [Altium](https://resources.altium.com/p/guard-traces-hit-or-myth) |

### Corners, etching, teardrops

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| Never use 90-degree corners. | **c** | The extra capacitance of a right-angle bend matters above some 10 GHz; no reflection, no radiation and no etching problem at the frequencies of these boards. 45 degrees is a habit that costs nothing, not a rule. | [Johnson](https://sigcon.com/Pubs/edn/bigbadbend.htm), [Bogatin](https://www.signalintegrityjournal.com/articles/2104-should-worry-about-90-degree-bends-in-circuit-board-traces) |
| Avoid acid traps (acute angles). | **c**, outdated | From the time of dip etching; with today's spray etching and photo-activated etchants fabs do not report it. | [Cadence](https://resources.pcb.cadence.com/blog/are-acid-traps-still-a-problem-for-pcbs) |
| Teardrops everywhere. | **c** as "everywhere", **b** where they help | They help where drill wander can break a small annular ring off its track and on flex; on a rigid board with ordinary rings they change nothing, and on impedance-controlled pairs they are a discontinuity. | [Altium](https://resources.altium.com/p/how-to-increase-design-yield-quality-with-teardrops), [Altium](https://resources.altium.com/p/should-you-place-teardrops-differential-pairs) |

### Decoupling

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| A decoupling capacitor close to the IC's supply pins. | **a**: `power.decoupling-far` | The loop between capacitor and pin is the inductance that limits it. No source gives a distance ("as close as possible"); the rule asks for one capacitor of the rail within 15 mm of the IC, where at 10 mm it still fired on half the designers' boards. Whose fault a far IC is depends on the rail: with a capacitor per IC or more it is the placement's and reported per IC; with fewer capacitors than ICs (or none) it is the schematic's and reported once for the rail as a note, with the counts ("+3V3 has 1 decoupling capacitor for 7 ICs"). | [TI SCAA082A](https://www.ti.com/lit/an/scaa082a/scaa082a.pdf) |
| Input and output capacitors at a regulator. | **a**: the same rule | A regulator is an IC with two rails; any capacitor of the rail counts, bulk ones too. | [TI SNVA021C](https://www.ti.com/lit/pdf/snva021) |
| One capacitor per power pin. | **b** | Depends on the package and on whether there is a plane pair: over planes, several pins share capacitors. The rule above asks per IC and rail, and says nothing of a rail with fewer capacitors than ICs while each IC has one within 15 mm. | [Altium](https://resources.altium.com/p/when-does-decoupling-capacitor-location-matter-pcb) |
| Value ladders: 100 nF + 10 nF + 1 nF at each pin. | **c** | From leaded capacitors, where the small value had the lower inductance. In one SMD package size the inductance is the same, and unequal values add an anti-resonance between them; several of one value is the better default. | [Altium, power integrity myths](https://resources.altium.com/p/5-power-integrity-myths-ac-edition) |
| The track must pass the capacitor before the pin; the via comes after the capacitor. | **c** as stated | What counts is the loop inductance of capacitor, vias and plane; with planes the order is irrelevant. | [Intel](https://www.intel.com/content/www/us/en/docs/programmable/683073/current/mounting-inductance.html) |

### Crystals

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| Crystal and load capacitors at the oscillator pins. | **a**: `emc.crystal-far` | High-impedance nodes; stray capacitance detunes and noise couples in. No source gives a length; the designers' median is 6 mm, the rule fires over 12 mm. | [ST AN2867](https://www.st.com/resource/en/application_note/an2867-oscillator-design-guide-for-stm32-microcontrollers-stmicroelectronics.pdf) |
| No traces under a crystal. | **a**: `emc.track-under-crystal`, narrowed | Sound on the crystal's own layer and on the next one when no plane lies between; under a ground plane a track does no harm. The rule reports the crystal's own layer only. | [ST AN2867](https://www.st.com/resource/en/application_note/an2867-oscillator-design-guide-for-stm32-microcontrollers-stmicroelectronics.pdf) |
| A guard ring around the crystal. | **b** | Helps only when tied to the oscillator's ground at one place; whether a ring of copper is that is not readable. | [ST AN2867](https://www.st.com/resource/en/application_note/an2867-oscillator-design-guide-for-stm32-microcontrollers-stmicroelectronics.pdf) |
| A crystal needs its two load capacitors. | **a, later** | Detectable from the netlist; some parts have them inside (several radio chips), so it needs a list or a note-level rule. | [ST AN2867](https://www.st.com/resource/en/application_note/an2867-oscillator-design-guide-for-stm32-microcontrollers-stmicroelectronics.pdf) |

### Interfaces

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| USB-C: CC1 and CC2 each need their own 5.1 kOhm to ground. | **a**: `power.usb-c-cc` | A netlist fact, and the best-known USB-C mistake: on one shared resistor a marked cable pulls the pair below the detection threshold. | [Benson Leung](https://people.kernel.org/bleung/how-to-design-a-proper-usb-c-power-sink-hint-not-the-way-raspberry-pi-4) |
| Match a differential pair's lengths (USB 2.0 high speed: 50 mil). | **a**: `emc.pair-skew`, a note at the interface's tolerance | The tolerance is the one the route matches a pair to and reports it against (`verdict.diff_pairs.pairs[].skew_within`): USB 2.0 1.1 mm, HDMI 0.75 mm, Ethernet 0.25 mm, the gigabit lanes 0.15 mm, none for CAN and RS-485 (docs/router.md, "Length matching by default"), so the review and the verdict say the same of a pair, on a designer's board as on ours. It judges pairs that run side by side; one that runs apart is the next row's. Until 2026-12-16 it noted every interface at 3.8 mm. USB's figure is the high-speed one and the board does not say the speed: a note, to accept at full speed. A project's own skew rule is KiCad's to check. | [TI SPRAAR7](https://ti.com/lit/spraar7); the Toradex Layout Design Guide through docs/experiments/length-match.md |
| Route a differential pair's two lines side by side. | **a** for fast interfaces: `emc.pair-apart` | Apart, the lines are two single-ended tracks without the pair's impedance and common-mode rejection. Reported for a recognised pair of an interface that tolerates under 1 mm of skew (HDMI, Ethernet, the gigabit lanes) with under a fifth of its track side by side, the verdict's `single-ended`. Not for USB 2.0: at full speed, and at high speed over the centimetres of a small board, two separate lines work; no designer's board of the benchmark set routes a fast pair apart, and at least one routes USB 2.0 so. | [TI SPRAAR7](https://ti.com/lit/spraar7) |
| A pair's pins should be in the same order at both ends. | **a**: `emc.pair-crossed-ends` | Otherwise the lines cross: vias or a detour. The tool's own finding (the pair-order verdict). | [routing.md](agents/routing.md) |
| ESD protection at every external connector, placed at the connector. | **a**: `emc.usb-no-esd`, `emc.esd-far` | The protector must see the discharge before the IC. Missing protection is a note on a personal board and worth a look on a product; only USB is recognised so far. | [TI SLVA680](https://ti.com/lit/pdf/slva680) |
| I2C needs pull-ups. | **a**: `power.i2c-pull-up`, a note | A netlist fact; a note because a module on the bus often brings them. | [TI SLVA689](https://ti.com/lit/SLVA689) |
| 90 ohm (USB) or 100 ohm (Ethernet) differential impedance. | **b** | Needs the stack-up's dielectric; a release already says when a board asks for controlled impedance. | [TI SPRAAR7](https://ti.com/lit/spraar7), [TI SNLA387](https://ti.com/lit/pdf/snla387) |
| No stubs and few vias on fast pairs. | **a, later** | Detectable from the tracks; KiCad reports dangling tracks, not a branch to a test pad. | [TI SPRAAR7](https://ti.com/lit/spraar7) |
| Ethernet: no plane under the magnetics, short MDI pairs. | **a, later** | The void is readable from the fills once the magnetics are recognised. | [TI SNLA387](https://ti.com/lit/pdf/snla387) |
| CAN and RS-485: 120 ohm at both ends of the bus, short stubs. | **b** | Which node ends the bus is not on the board. | [TI SLLA270](https://www.ti.com/lit/slla270) |
| Series termination at the driver. | **b** | Needs edge rate and length against it. | [TI SCAA082A](https://www.ti.com/lit/an/scaa082a/scaa082a.pdf) |

### Power and heat

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| Size tracks for their current (IPC-2221 / IPC-2152). | **b** for the current, **a** for the narrowest stretch: `power.thin-track`, a note | The current is not on the board, so no width is "too thin" for certain. What the board shows is the narrowest stretch of a power path, and IPC-2221's formula says what that carries: the note gives the width, its length and the current at a 10 K rise, where that is under 0.7 A (a track under 0.19 mm), for the reader to hold against the net's current. The same statement for a net drawn thin throughout and for one that necks down: until 2026-12-16 only the neck was reported, so a designer's thin net was silent and the tool's, widened in part, was not. The limit sits under the common 0.2 mm track (0.74 A), so a 100 mA rail at the default width is not named; at 1 A (0.3 mm and under) the rule fired on 75 of 109 designers' boards. | [DigiKey's calculator](https://www.digikey.ca/en/resources/conversion-calculators/conversion-calculator-pcb-trace-width), [Altium](https://resources.altium.com/p/ipc-2221-vs-2152-truth-about-pcb-trace-current-ratings); the standards not reached |
| One via per ampere (or per 0.5 A). | **c** as a number, **b** | No source stands behind the figure; measurements show a via runs at the temperature of the track that feeds it. | [Brooks and Adam](https://signalintegrityjournal.com/articles/1459-vias-are-cooler-than-we-think) |
| Switching converter: inductor at the switch pin, small switch node, input capacitor at the IC. | **a**: `power.switch-inductor-far`; the capacitor by `power.decoupling-far` | The switch node carries the full edge. Recognised by a pin named `SW`, `LX`, `PH`. | [TI SNVA021C](https://www.ti.com/lit/pdf/snva021) |
| Keep the feedback track away from the inductor and the switch node. | **a, later** | Detectable once the feedback net is recognised (`FB` pin). | [TI SNVA021C](https://www.ti.com/lit/pdf/snva021) |
| Thermal vias in an exposed pad. | **a**: `power.exposed-pad-no-vias`, a note | Whether the part runs warm is not on the board; that the pad has no path to the other layers is. Where the config keeps vias out of pads (`via_in_pad: false`) the note says so. | [TI SLUA271](https://www.ti.com/document-viewer/lit/html/SLUA271C/GUID-EDDF3AA8-434E-4E96-BCD0-E0AA61AF97F3), [TI SLOA122](https://ti.com/lit/sloa122) |
| Creepage and clearance around mains. | **a**: `power.mains-clearance` | By net names only (`AC_L`, `MAINS`, `230V`); 2.5 mm is the usual rule of thumb, and the figure could be confirmed only through a secondary table. The product's standard decides. | [smps.us](https://smps.us/pcbtracespacing.html), [EMA's table](https://www.ema-eda.com/ema-resources/blog/pcb-clearance-and-creepage-distance-table/) |
| IPC-2221 spacing against voltage for low voltages. | **DRC** | The project's clearance rule; voltages are not on the board. | [EMA's table](https://www.ema-eda.com/ema-resources/blog/pcb-clearance-and-creepage-distance-table/) |
| Reverse-polarity protection, fuses at the input. | **b** | A circuit decision; its absence can be meant. | no primary source reached |
| Balance copper between layers against warping. | **b**, **c** for small boards | A concern of large, thin or heavy-copper boards. | [Sierra Circuits](https://www.protoexpress.com/blog/balanced-copper-distribution-and-copper-weight-in-pcbs/) |

### Antennas

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| A board antenna at the edge, with free space around it. | **a**: `emc.antenna-not-at-edge` | For modules and chip antennas, not for bare radio chips or module variants with an antenna connector. | [Espressif](https://docs.espressif.com/projects/esp-hardware-design-guidelines/en/latest/esp32/pcb-layout-design.html), [TE AN-00502](https://www.te.com/content/dam/te-com/documents/appliances/global/AN-00502_170103%20-%20Proper%20PCB%20Design%20for%20Embedded%20Antennas.pdf) |
| No copper under the antenna on any layer. | **a, later** | Sound. Which part of a module's footprint is the antenna is not in the footprint (KiCad's library marks it as a drawing, not a rule area), so it needs a table per module family. | [Espressif](https://docs.espressif.com/projects/esp-hardware-design-guidelines/en/latest/esp32/pcb-layout-design.html) |
| 50 ohm feed line, a matching network at the antenna. | **b** | Stack-up and intent. | [TE AN-00502](https://www.te.com/content/dam/te-com/documents/appliances/global/AN-00502_170103%20-%20Proper%20PCB%20Design%20for%20Embedded%20Antennas.pdf) |

### Manufacturing and assembly

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| Via-in-pad is always bad. | **c** as "always", **a** for open vias: `dfm.via-in-pad`, a note | An open via in a small pad wicks solder; filled and capped it is the standard way under fine-pitch parts. 60 of 109 designers' boards have some, hence a note. With `via_in_pad: false` in the run's config the project has said it reflows open vias: each via over any SMD pad is then a likely problem of its own, exposed pads included. | [Würth](https://www.we-online.com/files/pdf1/design-guide-plugging-filling-tenting-cbt-en.pdf) |
| Tent all vias / never tent vias. | **c** either way | A fab option with trade-offs (trapped chemistry in half-tented vias against solder shorts beside pads); the board file does not reliably carry it. | [Altium](https://resources.altium.com/p/when-use-tented-vias-your-pcb-layout) |
| Thermal relief on every pad. | **c** as "every", **a** for through-hole pads: `dfm.solid-through-hole` | Reflow heats the whole board, so SMD pads solid in a pour are fine, and a power pad needs its copper. A through-hole pad solid in a plane is what an iron cannot heat. | [Altium](https://resources.altium.com/p/common-smt-process-defects-to-avoid-during-soldering) |
| Equal copper at both pads of small passives (tombstoning). | **a**: `dfm.tombstone`, commercial only, one note | A real but weak effect next to paste volume and the reflow profile; 73 of 109 designers' boards have unequal tracks somewhere. Kept for products, where yield is counted, as one line. | [Suntron](https://www.globalspec.com/Suntron/ref/FinalTombstone0402Whitepaper.pdf), [Cadence](https://resources.academic.cadence.com/pcb-design-and-analysis-resources/a-look-at-factors-causing-tombstoning) |
| Stay inside the fab's standard capabilities. | **a**: `dfm.fine-features`, a note | Against the common prototype fabs' tables: tracks under 0.1 mm, drills under 0.2 mm, rings under 0.1 mm. The project's own minimums are KiCad's to check. | [JLCPCB](https://jlcpcb.com/capabilities/pcb-capabilities), [PCBWay](https://www.pcbway.com/capabilities.html), [OSH Park](https://docs.oshpark.com/services/two-layer/), [Aisler](https://community.aisler.net/t/4-layer-1-6mm-enig-design-rules/3733) |
| Copper back from the board edge (0.2 to 0.4 mm). | **DRC** | `copper_edge_clearance` with the project's value. | [Eurocircuits](https://www.eurocircuits.com/technical-guidelines/pcb-design-guidelines/copper-layers/) |
| No solder-mask slivers. | **DRC** | `solder_mask_bridge`. | [Eurocircuits](https://www.eurocircuits.com/technical-guidelines/pcb-design-guidelines/soldermask/) |
| No silkscreen on pads; text at least 0.8 to 1 mm high and 0.15 mm thick. | **DRC** | `silk_over_copper`, `silk_overlap`, `text_height`, `text_thickness`; `repair-kicad-silkscreen` moves the texts. | [Eurocircuits](https://www.eurocircuits.com/technical-guidelines/pcb-design-guidelines/legend-print/), [KLC F5.1](https://klc.kicad.org/footprint/f5/f5.1/) (not reached) |
| Courtyards must not overlap (IPC-7351). | **DRC** | `courtyards_overlap`. | [KLC F5.3](https://klc.kicad.org/footprint/f5/f5.3/) (not reached) |
| Annular rings by IPC class. | **DRC** | The project's `annular_width`; rings under 0.1 mm are named by `dfm.fine-features`. | [Altium](https://resources.altium.com/p/meeting-standards-ipc-6012-class-3-annular-ring) |
| Three fiducials per assembled side. | **a**: `dfm.fiducials`, commercial only | The assembler's machine needs them, or puts its own on the panel's rails; a board soldered by hand needs none. 98 of 109 designers' boards have fewer than two, which is why a personal board is not asked. | [JLCPCB](https://jlcpcb.com/help/article/how-to-add-edge-rails-fiducials-for-pcb-assembly-order), [PCBWay](https://pcbway.com/helpcenter/design_instruction/PCB_Panelization__Breakaway_Rails__Fiducial_Marks__Tooling_Holes.html) |
| Tooling holes and panel rails. | **b**, the panel's | Added with the panel, by the fab or by `panels.md`'s panel; not a property of one board. | [PCBWay](https://pcbway.com/helpcenter/design_instruction/PCB_Panelization__Breakaway_Rails__Fiducial_Marks__Tooling_Holes.html) |
| SMD parts on one side where possible. | **a**: `dfm.few-parts-on-second-side`, commercial only | Only the case that is cheap to fix: a handful of parts that make a second pass. | [Altium](https://resources.altium.com/p/dfa-guidelines-efficient-pcb-design) |
| Spacing between parts for the assembler. | **DRC** for courtyards, **b** beyond | Assemblers' tables differ by a factor of six. | [TI SLYA054](https://ti.com/lit/pdf/SLYA054), [Sierra Circuits](https://www.protoexpress.com/kb/dfa-rules/) |
| All polarised parts in one orientation. | **c** for machine assembly | Helps a person inspecting by eye; machines and optical inspection do not care, and it costs routing. `score-kicad-board` has the measure for who wants it. | no primary source reached |
| Ceramic capacitors away from the board edge and break lines, long side parallel to the line. | **b** for now | Sound (flex cracks), but where the break line is depends on the panel, and the manufacturers' pages on the orientation could not be read. | [TDK](https://www.mouser.com/pdfdocs/TDK-FlexCrack-Countermeasures.pdf) (not reached) |
| Use few different drill sizes. | **c**, outdated | No fab reached prices by drill count. | [JLCPCB](https://jlcpcb.com/capabilities/pcb-capabilities) |

### Mechanical

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| Keep copper and parts out from under screw heads. | **a**: `mech.mounting-hole-clearance` | The head cuts the mask. The circle is 0.875 times the hole's diameter (an M3 pan head). | [Wevolver](https://www.wevolver.com/article/mounting-holes-and-what-to-watch-out-for), [DesignSpark](https://www.rs-online.com/designspark/mounting-holes-how-to-set-copper-pour-clearance) |
| A board needs mounting holes. | **a**: `mech.no-mounting-holes`, a note | From 50 x 50 mm; smaller boards are often held by a header or a case. | [Wevolver](https://www.wevolver.com/article/mounting-holes-and-what-to-watch-out-for) |
| Plate and ground the mounting holes (or do not). | **b** | Depends on the chassis and the grounding concept. | [Altium](https://resources.altium.com/p/pcb-grounding-techniques-for-plated-pcb-mounting-holes), [Cadence](https://resources.pcb.cadence.com/blog/should-you-use-plated-or-non-plated-pcb-mounting-holes) |
| Connectors at the edge, opening outwards. | **a**: `mech.connector-not-at-edge` | For plug-in connectors with a recognisable opening. | the tool's own edge constraints, [constraints.md](constraints.md) |
| Mind tall parts under the lid and beside connectors. | **b** | Heights are in 3D models, not in the board file. | no primary source reached |
| Parts 3 to 5 mm from the edge for the conveyor. | **b**, the panel's | Rails solve it; `score-kicad-board` lists the parts near the edge. | [JLCPCB](https://jlcpcb.com/help/article/how-to-add-edge-rails-fiducials-for-pcb-assembly-order) |

### Test, service, documentation

| Tip | Verdict | Reasoning | Source |
| --- | --- | --- | --- |
| A test point on every net. | **c** for a small board, **a** as coverage: `test.probe-access`, commercial only | In-circuit test wants it; a hobby board does not, and on oscillator and fast nets test pads do harm. The rule fires when more than half the nets have no place to probe at all. | [ICT guidelines](https://www.smtnet.com/library/files/upload/Design_guidelines_for_in-circuit_testability.pdf), [ST AN2867](https://www.st.com/resource/en/application_note/an2867-oscillator-design-guide-for-stm32-microcontrollers-stmicroelectronics.pdf) |
| Test pads of 0.9 mm or more, 2.54 mm apart, on one side. | **a, later** | Detectable; only for boards that have test points and a fixture in mind. | [ICT guidelines](https://www.smtnet.com/library/files/upload/Design_guidelines_for_in-circuit_testability.pdf) |
| The programming or debug port must be reachable. | **a**: `test.debug-access` | Where the schematic names the pins (`SWDIO`, `UPDI`, `TCK`); a part whose pins are named by port is not seen. | no primary source reached; every checklist has it |
| A ground point for the scope probe. | **a, later** | Detectable (a through-hole ground pad or a test point); not yet a rule. | no primary source reached |
| Reference designators on the silkscreen, readable beside their part. | **a, later** | Hidden references are readable from the file; dense professional boards hide them on purpose, so at most a note. | [KLC F5.1](https://klc.kicad.org/footprint/f5/f5.1/) (not reached) |
| Pin 1 and polarity marks on the silkscreen. | **b** | The footprint's drawing; telling a mark from an outline is not reliable. | [KLC F5.2](https://klc.kicad.org/footprint/f5/f5.2/) (not reached) |
| Board name, revision and date on the board. | **a**: `doc.no-revision`, a note | Readable from the texts. Half the designers' boards have none. | no primary source reached; every checklist has it |

## How often the rules fire

`review-kicad-board` on the designers' boards of the 109 benchmark
boards and on this tool's layouts of the same boards (the night of
2026-12-16, main `526be5ee`, 108 with a result; the review of main
`6886d184` with the three rules as changed on 2026-12-16). "Ours only":
boards where the rule fires on our layout and not on the designer's.

| Rule | Designers: boards | findings | Ours: boards | findings | Ours only |
| --- | ---: | ---: | ---: | ---: | ---: |
| `power.thin-track` | 29 | 120 | 55 | 324 | 27 |
| `power.decoupling-far` | 64 | 247 | 77 | 365 | 15 |
| `power.usb-c-cc` | 2 | 3 | 2 | 3 | 0 |
| `power.i2c-pull-up` | 19 | 59 | 19 | 59 | 0 |
| `power.switch-inductor-far` | 3 | 12 | 7 | 17 | 5 |
| `power.exposed-pad-no-vias` | 19 | 41 | 22 | 59 | 9 |
| `power.mains-clearance` | 0 | 0 | 0 | 0 | 0 |
| `emc.plane-gap` | 34 | 111 | 36 | 89 | 17 |
| `emc.no-ground-pour` | 2 | 2 | 0 | 0 | 0 |
| `emc.crystal-far` | 7 | 29 | 12 | 30 | 7 |
| `emc.track-under-crystal` | 14 | 27 | 20 | 55 | 8 |
| `emc.antenna-not-at-edge` | 1 | 1 | 3 | 3 | 3 |
| `emc.pair-skew` | 0 | 0 | 9 | 13 | 9 |
| `emc.pair-apart` | 0 | 0 | 3 | 12 | 3 |
| `emc.pair-crossed-ends` | 11 | 36 | 11 | 36 | 0 |
| `emc.usb-no-esd` | 13 | 17 | 13 | 17 | 0 |
| `emc.esd-far` | 7 | 12 | 11 | 17 | 8 |
| `dfm.via-in-pad` | 60 | 103 | 0 | 0 | 0 |
| `dfm.solid-through-hole` | 24 | 39 | 12 | 24 | 2 |
| `dfm.fine-features` | 20 | 24 | 15 | 18 | 0 |
| `mech.connector-not-at-edge` | 1 | 1 | 2 | 10 | 1 |
| `mech.mounting-hole-clearance` | 15 | 64 | 19 | 73 | 6 |
| `mech.no-mounting-holes` | 10 | 10 | 9 | 9 | 0 |
| `test.debug-access` | 5 | 6 | 5 | 6 | 0 |
| `doc.no-revision` | 53 | 53 | 61 | 61 | 9 |
| commercial only: `dfm.tombstone` | 73 | 73 | 70 | 70 | 2 |
| commercial only: `dfm.fiducials` | 98 | 155 | 97 | 154 | 0 |
| commercial only: `dfm.few-parts-on-second-side` | 16 | 16 | 16 | 16 | 0 |
| commercial only: `test.probe-access` | 44 | 44 | 43 | 43 | 0 |

A designer's board has 6 findings at the median (personal; 18 at the
90th percentile), ours 10 (27). Three of the 109 designers' boards have
none. By severity the designers' boards have 2 likely problems, 374
worth a look and 641 notes; ours 2, 526 and 772.

The three rules changed on 2026-12-16, on the same boards with the
review before the change (main `6886d184`):

| Rule | Designers: boards | findings | Ours: boards | findings | Ours only |
| --- | ---: | ---: | ---: | ---: | ---: |
| `power.thin-track`, a neck only | 33 | 87 | 78 | 413 | 47 |
| `power.thin-track`, the narrowest stretch under 0.7 A | 29 | 120 | 55 | 324 | 27 |
| `power.decoupling-far`, per IC | 64 | 277 | 77 | 390 | 15 |
| `power.decoupling-far`, per IC or per rail | 64 | 247 | 77 | 365 | 15 |
| `emc.pair-skew`, 3.8 mm for every pair | 1 | 1 | 9 | 10 | 9 |
| `emc.pair-skew`, the interface's tolerance, side by side | 0 | 0 | 9 | 13 | 9 |
| `emc.pair-apart` (new) | 0 | 0 | 3 | 12 | 3 |

What the table says about the rules:

- **`power.thin-track` is one statement for both now.** As a neck it
  fired on 47 of our layouts and not on the designers' boards of them,
  39 of 221 such findings on nets the designer draws just as thin at one
  width (docs/experiments/power-width.md). As the narrowest stretch it
  fires on 29 designers' boards and 55 of ours, 27 ours only: what is
  left is a difference in the copper. Our power paths have 2 mm or more
  under 0.13 mm on 46 layouts, the designers' on 12 boards; the route
  leaves a power path at its class's width where the wider track has no
  room. By limit, designers' boards and ours: 0.3 mm and under (1 A) 75
  and 83, 0.2 mm and under (0.74 A) 55 and 72, under 0.19 mm (0.7 A, the
  rule) 29 and 55, under 0.13 mm (0.55 A) 12 and 46.
- **`power.decoupling-far` still fires on 64 designers' boards**: on 27
  for an IC far from the capacitors of a rail that has one per IC (82
  findings, worth-a-look), on 16 for a rail with fewer capacitors than
  ICs (26 notes) and on 42 for a rail with no capacitor at all (139
  notes). On ours: 53 layouts and 193 findings for an IC, 20 and 34 for
  a rail with too few, 41 and 138 for a rail with none. The night's
  layouts are from before the placement dealt one small capacitor per IC
  (merge e18ea68e, removed again on 2026-12-19:
  docs/experiments/decap-place.md), so the count per IC on ours is that
  of the placement without it. The rails without any
  capacitor are most of the designers' findings, nearly all with one
  IC on the rail (139 notes per rail against 148 per IC before): they
  are notes, and the first candidate to narrow.
- **The pair rules find nothing on the designers' boards**: no
  recognised pair that runs side by side there is over its interface's
  tolerance, and no fast pair runs apart. The one finding at 3.8 mm was a
  USB 2.0 pair routed as two lines, 4.9 mm apart in length: not a
  finding any more. Ours: 13 pairs on 9 layouts side by
  side and over the tolerance (8 of them USB 2.0 between 1.4 and 6.8 mm,
  which the verdict reports as not within), and 12 fast pairs apart on 3
  layouts (Ethernet and PCI Express on a carrier board, a camera lane,
  a USB 3 pair).
- **`doc.no-revision` fires on half the boards** and is a note for that
  reason.
- **`dfm.via-in-pad` fires on 60 designers' boards and on none of ours**:
  the router keeps vias out of small pads.
- **`power.mains-clearance` never fired**: no benchmark board has a net
  named like mains. The rule is tested on its fixture only.
- The first versions of several rules fired on most boards and were
  changed: a thin supply (78 boards) became a neck in a power path and
  then the narrowest stretch under a current; a tombstone finding per
  part (1,512 findings) became one commercial note; a connector with a
  plug side (52 boards, key switches among them) became a plug-in
  connector by its footprint; gaps of a via's clearance hole were taken
  out of `emc.plane-gap`.

Rules that fire on more than a third of the designers' boards, and why
each stays as it is for now:

| Rule | Designers' boards | Judgement |
| --- | ---: | --- |
| `power.decoupling-far` | 64 (59 %) | Nags. 42 of the boards have it for a rail without any capacitor, mostly true and harmless; without those notes it would fire on 38. Narrowing the no-capacitor case (only rails with two ICs or more, or only digital ICs) is the next step. |
| `dfm.via-in-pad` | 60 (55 %) | A note, and true: whether the vias are filled is not in the board file. Acceptable as a note; the size of pad that counts as small could be lowered. |
| `doc.no-revision` | 53 (49 %) | A note, one line per board, true. Stays. |
| commercial only: `dfm.fiducials` | 98 (90 %) | The benchmark boards are not products; on a product the question is right. Stays commercial only. |
| commercial only: `dfm.tombstone` | 73 (67 %) | One note per board on a weak effect. The weakest rule of the review: a candidate to drop or to bound by the copper ratio. |
| commercial only: `test.probe-access` | 44 (40 %) | As fiducials: right for a product, and the benchmark boards are none. |

`emc.plane-gap` (34 boards, 31 %) and `power.thin-track` (29, 27 %) are
just under a third.

Where ours fires and the designer's does not is where our layouts are
worse than the designers' in a way a reviewer would name:
`power.thin-track` (27 boards: a power path left at its class's width
where the designer's is wider), `emc.plane-gap` (17),
`power.decoupling-far` (15), `emc.pair-skew` (9),
`power.exposed-pad-no-vias` (9: the designers' thermal vias are not
carried over), `doc.no-revision` (9), `emc.track-under-crystal` (8),
`emc.esd-far` (8), `emc.crystal-far` (7), `mech.mounting-hole-clearance`
(6), `power.switch-inductor-far` (5), `emc.antenna-not-at-edge` (3),
`emc.pair-apart` (3).
