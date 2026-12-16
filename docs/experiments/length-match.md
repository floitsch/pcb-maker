# Length matching without a rule (2026-12-16)

An agent that lays out a board with USB, HDMI or MIPI got pairs whose two
nets differed in length by millimetres unless the project carried a custom
`skew` rule, and nothing said which of its buses wanted their lines
matched. This package makes the pair half happen by itself and reports
the group half.

Branch `length-match` from main `b2144eea`. Tools and outputs:
`build/scratch/length-match/` (`scripts/route1.sh`, `batch.sh`,
`collect.py`, `boards.txt`, `runs/before` and `runs/after`,
`survey-groups.txt`, `ref/guide.txt`: the text of the Toradex guide).

## What existed

- **Only with a custom rule.** `project_rules::length_rules` lowers the
  `.kicad_dru` rules' `length` and `skew` constraints per net and layer;
  `board_router/lengths.rs` (`match_lengths`, in every attempt that is
  written, and `finish_lengths` on a layout's own routes) meanders a net
  below a `length` minimum, or further below its `skew` group's longest
  net than the maximum, on its straight tracks (bumps of at most 1 mm,
  every clearance checked by the core's `verify`), writes KiCad tuning
  patterns and reports per net in the verdict's `lengths`. A net class
  has no length or skew in KiCad, and no config setting asks for a
  length: `length_matching` (on) only switches the rules' matching.
- **Pairs.** A pair routed coupled by the pair router with a `skew` rule
  is matched inside it (`diff_pairs/skew.rs`). The default's pass after
  the route (`pair_pass.rs`) only refuses a coupled route that leaves the
  lengths further apart than before and than 3.8 mm; the verdict has
  `track_skew_mm` per pair and the review's `emc.pair-skew` notes a pair
  over 3.8 mm. Nothing lengthened a recognised pair without a rule.
- **It works where the rule is.** The fixtures: `lengths.rs`'s tests
  (`meanders_lengthen_a_net_to_its_rule_and_the_skew_to_the_longest`,
  `lengths_count_as_kicads_qa_board_measures_them`, six more; all pass on
  this branch). Two real boards of the night of 2026-12-16 carry such
  rules: Sisu_SSE-9 (a `skew` of 0.5 mm on its USB pairs on two inner
  layers; the sweep's layout: 11 nets, 3 meandered by 18.2 mm in all, 9
  within the rule; the designer's placement: 8 of 11 within, none
  meandered) and oro's link (`ULPI_exact_length`, a `length` window of
  0.2 mm on 12 nets; the designer's placement: 11 meandered by 53.6 mm,
  11 of 12 within; the sweep's layout: 9 meandered by 64.7 mm, 6 of 12
  within, the others short of room).

## What the default does now

docs/router.md, "Length matching by default"; `board_router/length_pass.rs`.
After the route and the pairs' pass, a recognised pair that runs side by
side (`coupled` or `partly coupled` by the copper), whose two nets each
join the same two parts by two pads, and whose track lengths are further
apart than its interface tolerates, gets `lengths.rs`'s meander on the
shorter net: on its lead outside the coupled run first, else on the run,
down to half the tolerance. KiCad checks the lengthened board (a route
with every track kept); it replaces the routed one only with no more
unconnected items and no more errors of any type, and the pairs nearer
in length. Refused with several pairs, they are tried one by one (four
checks at most). There is no setting for it: a custom rule on the nets
decides for them, `"length_matching": false` leaves the report and adds
no meander, `"diff_pairs": false` and `diff_pair_exclusions` take a pair
out.

## The judged list of interfaces

Figures: the Toradex Layout Design Guide (V1.0 and later, sections 7.1 to
7.13; it converts at about 150 um/ps), read on 2026-12-16
(`build/scratch/length-match/ref/guide.txt`), except where said.

**Within a pair: lengthened by default.**

| interface (as recognised) | tolerance | source |
|---|---:|---|
| USB (2.0) | 1.1 mm | the guide's USB 2.0 "max intra-pair skew" 7.5 ps. TI's SPRAAR7 says 50 mil; the review's note stays at three times that (3.8 mm) |
| USB with a SuperSpeed name (`SSTX`, `SSRX`, `USB3`) | 0.15 mm | the guide's USB 3.0, 1 ps |
| HDMI (TMDS, DVI) | 0.75 mm | the guide's HDMI/DVI, 5 ps |
| Ethernet (MDI) | 0.25 mm | the guide's Ethernet, 1.6 ps |
| PCI Express, SATA, MIPI, LVDS | 0.15 mm | the guide, 1 ps each |
| DisplayPort main link | 0.15 mm | the guide has no DisplayPort; taken as PCI Express and USB 3 (the same class of lane). Ours |
| a serial lane, a differential clock (speed unknown), SGMII | 0.15 mm | taken as a gigabit lane. Ours: the cost of being wrong is a bump of a fraction of a millimetre |
| CAN, RS-485, DisplayPort AUX | none | a bit is 100 ns and more (CAN FD 5 Mbit/s: 200 ns); a millimetre is 7 ps. Lengthening would be cargo cult |

Not lengthened whatever the interface, and said in the pair's
`skew_note`: a pair routed single-ended (its skew is the placement's and
the route's: on the boards below these are 2 to 10 mm, meanders of that
size beside an uncoupled pair buy nothing), and a pair with a branch to a
third part (a USB line through a protection array's pads: the nets'
track lengths are no path lengths).

**Groups: recognised and reported, not lengthened.**

| group | recognised by | tolerance | source |
|---|---|---:|---|
| MIPI CSI-2/DSI lanes against the clock lane | the recognised MIPI pairs of one link (the name up to the lane) | 1.5 mm | the guide, clock to data 10 ps |
| LVDS display lanes against the clock pair | the recognised LVDS pairs of one link | 0.5 mm | the guide, 3.5 ps, "depends on LVDS frequency" |
| HDMI lanes | the recognised HDMI pairs of one link | 22 mm | the guide, clock to data 150 ps |
| an SD, SDIO or eMMC bus | a word that says it (`SD`, `SDIO`, `MMC`, `EMMC`, `SDMMC`), `CLK`, `CMD` and four data lines or more | 15 mm | the guide, data to clock 100 ps at 52 MHz; 20 ps (3 mm) at SDR104 |
| an RGMII direction | the word `RGMII`, the direction's clock and four data lines | 15 mm | ours: 100 ps of the +-500 ps RGMII 2.0 gives the transmitter. The guide has no RGMII figure and vendors' notes are tighter |

Why reported and not lengthened: the names say the interface and not the
speed. An SD bus at 25 MHz tolerates ten times what SDR104 does, an LVDS
panel at 40 MHz far more than one at 150 MHz, and a tool that meanders
every such bus to the fast figure spends board area on most boards for
nothing. Second, the group's lengths are track lengths: a line with a
pull-up or a test point has a stub, and a meander sized to that is
wrong. The recognition itself held up: over the 166 routed boards of the
night of 2026-12-16 (sweep and expansion) it finds 24 groups on 8 boards (jetson's seven CSI
links and two TMDS links, byrantech's three HDMI links, krishveercard's
CSI, DSI, HDMI and SD, five SD buses elsewhere) and no group that is not
one (`survey-groups.txt`). A group over its tolerance gets a next action
that spells out the `.kicad_dru` skew rule; with the rule, the existing
`match_lengths` meanders it.

**Not matched, not reported.**

| bus | why |
|---|---|
| I2C, SMBus | 100 kHz to 3.4 MHz, open drain; the guide gives no skew for it |
| SPI, QSPI at MCU speeds, UART, JTAG, SWD | clock periods of 10 ns and more against 7 ps per millimetre; a board-sized difference is a few percent of a period |
| keyboard matrices, GPIO buses | no timing relation at all |
| parallel RGB to a display, parallel camera | the guide: 100 ps (15 mm) at the fastest pixel clocks, "can be relaxed for lower"; at the 10 to 50 MHz these boards run it is tens of millimetres. Not recognised; a custom rule matches it |
| PCI Express, USB 3, SATA, DisplayPort lane to lane | each lane recovers its own clock; the guide allows 240 mm between them |
| Ethernet MDI pair to pair | the guide: 330 ps, 50 mm |
| DDR byte lanes with their strobe | needs matching (tenths of a millimetre), and is not recognised: no board of the corpus carries DDR with names to test a recogniser on, and a default nobody measured is not offered. A custom `skew` rule per lane does it |

## Measurements

Route mode, `--strip`, 400 s of ladder work, 2 threads, a cold cache per
run, four side by side; the placements of the night of 2026-12-16's sweep
(tux: the expansion tier's source; irtoy and upduino: the trials'
placements). `before` is `build/bin/pcb-maker-main-526be5ee`, `after`
this branch at `420e416d` (the later commits change a group's name and
texts only).

| board | pairs (side by side) | before: status, unconnected, KiCad errors, work s | after | board file | lengthened: skew before -> after (tolerance), mm | over and not lengthened | groups (spread / tolerance, mm) |
|---|---|---|---|---|---|---|---|
| keyboar | 1 (0) | complete, 0, 2, 138 | complete, 0, 2, 138 | identical | - | 1 single-ended | - |
| pixelwave | 1 (1) | complete, 0, 0, 242 | complete, 0, 0, 242 | identical | - | 1 a branch to a third part | - |
| midas2 | 2 (1) | complete, 0, 4, 252 | complete, 0, 4, 252 | identical | - | - | - |
| zpn | 12 (7) | complete, 0, 9, 378 | complete, 0, 9, 380 | changed | /USBh_DP (USB): 2.762 -> 0.55 (1.1)<br>/USBi_DP (USB): 1.274 -> 0.55 (1.1)<br>/USBp_DP (USB): 1.912 -> 0.55 (1.1) | 3 a branch to a third part, 4 single-ended | an SD or eMMC bus /SDIO: 31.289 / 15.0 |
| framework | 11 (2) | complete, 0, 24, 416 | complete, 0, 24, 418 | changed | /TC1_TX1+ (a serial lane): 0.601 -> 0.075 (0.15)<br>/TC1_TX2+ (a serial lane): 0.24 -> 0.075 (0.15) | 8 single-ended | - |
| recamera | 5 (1) | complete, 0, 23, 361 | complete, 0, 23, 363 | changed | CAM_RX0_CLKP (a serial lane): 1.207 -> 0.075 (0.15) | 2 single-ended | - |
| smartspin | 9 (4) | incomplete, 17, 18, 428 | incomplete, 17, 18, 428 | identical | - | 4 single-ended, 1 a branch to a third part | - |
| tux | 2 (0) | incomplete, no check, no check, 360 | incomplete, no check, no check, 360 | identical | - | 1 single-ended | - |
| 1337pcb | 3 (0) | complete, 0, 0, 324 | complete, 0, 0, 324 | identical | - | 3 single-ended | - |
| midas21 | 2 (2) | complete, 0, 4, 248 | complete, 0, 4, 248 | identical | - | - | - |
| irtoy | 0 (0) | complete, 0, 0, 0 | complete, 0, 0, 0 | identical | - | - | - |
| upduino | 0 (0) | incomplete, 46, 65, 422 | incomplete, 46, 65, 422 | identical | - | - | - |

- **Completion and errors.** Every board has the same status, the same
  unconnected items and the same KiCad errors before and after; the work
  grows by the check's 2 s where a meander was tried.
- **Identity.** The nine boards without a lengthened pair, the two
  without any recognised pair or group among them (irtoy, upduino), have
  byte-identical board files. The three others differ by the meanders.
- **Yield.** Six pairs on three boards were lengthened, all six within
  their tolerance afterwards (to half of it, as aimed), all kept by KiCad
  at the first check. 0.2 to 2.2 mm of meander each.
- **Most pairs over their tolerance are not the meander's to mend.** Of
  the 28 pairs still over it, 23 are routed single-ended and 5 have a branch to
  a third part (USB through a protection array or a second connector);
  the verdict says which. The first is the placement's and the pairs'
  pass's subject (docs/experiments/pairs-default.md), the second needs
  path lengths, which the tool does not measure for a branched net.
- **Groups.** One of the twelve boards has one (zpn's SDIO bus, 31.3 mm
  of spread against 15 mm): reported with the rule to add. Over the 166
  routed boards of the night: the survey above.
- **The fixture** (`tests/pairs_default.rs`, `tests/fixtures/diffpair`):
  the LVDS pair routed 3.2 mm apart ends 0.075 mm apart with a tuning
  pattern that KiCad accepts; the USB pair (0.005 mm) is left alone.
- **Not run:** jetson and byrantech's motherboard (the boards with HDMI
  and MIPI pairs and groups; 76 and 57 pairs, a route of 430 s and more
  each) and a layout. The layout's call is the same function with the
  ledger's checks; it is compiled and not exercised here.

## What is left

- A pair's `coupled_share` in the report is measured before the meander;
  a meander on the coupled run lowers it slightly.
- Lengths are track lengths without vias. A pair whose nets change
  layers a different number of times is off by a via's height each.
- The review's `emc.pair-skew` still notes at 3.8 mm whatever the
  interface. With the verdict's `skew_within` per pair it could take the
  interface's figure; it was left as it is so that the review's counts
  in docs/design-review.md stay comparable.
- A meander is placed where `meander_net` finds room, the lead first.
  It does not yet choose the end where the lengths part.
- Groups by default for the interfaces whose speed a part's name could
  settle (a MIPI camera connector, an LVDS serialiser) were not tried.
