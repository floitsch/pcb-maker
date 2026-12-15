# Differential pairs by default (2026-12-15)

A user who lays out a board with USB, Ethernet, HDMI, LVDS or CAN got the
pairs routed as two unrelated nets unless the router config said
`"diff_pairs": true` (trials of 2026-12-09 and 2026-12-10: "routed as
single nets on every board"), and the setting could cost the board its
completion. This package made coupling the default in the way the
measurements below support: the board is routed as always, and the pairs
the tool recognises are coupled afterwards where that makes the board no
worse.

Branch `pairs-default` from main `74e9e7af`. Tools and outputs:
`build/scratch/pairs-default/` (`scripts/pairs.py` measures pairs on any
board by geometry, `truth.py`, `truth2.py`, `recog.py`, `recog_table.py`
the designers' boards, `route1.sh`, `survey.sh`, `collect.py`,
`pairtable.py` the survey).

## Why pairs were off

The pair router (`board_router/diff_pairs/`) plans each pair's coupled
runs as links that are negotiated with every other net, and routes a pair
whose link fails as two ordinary nets afterwards. The earlier judges:

- always on, the expansion tier went from 556 to 576 unconnected
  (docs/router.md, "Differential pairs");
- antmicro's hdmi-mipi-bridge, complete on defaults, had 7 to 12
  unconnected with `diff_pairs` alone, 3 of 20 pairs coupled
  ([pair-coupling.md](pair-coupling.md));
- jetson's planned first route in a layout left 60 open where the
  unplanned one left 2;
- the links behind series parts cost 24 connections over nine placements
  ([pair-source.md](pair-source.md)).

So it lost completions, not work, and the loss was not confined to
pair-dense boards. The survey of this package says the same on current
main (route mode, `--strip`, 400 s of ladder work, 2 threads, a cold cache
per run; the placements of the night of 2026-12-15's sweep and of the
trials' boards):

| board | recognised pairs | off | on | fin |
|---|---:|---|---|---|
| 1337pcb | 3 | complete, 0 open, 175 s | complete, 0 open, 190 s | complete, 0 open, 324 s |
| capybully | 1 | complete, 0 open, 219 s | complete, 0 open, 390 s | complete, 0 open, 258 s |
| keyboar | 1 | complete, 0 open, 134 s | complete, 0 open, 134 s | complete, 0 open, 138 s |
| zpn | 13 | complete, 0 open, 258 s | complete, 0 open, 264 s | complete, 0 open, 378 s |
| midas21 | 2 | complete, 0 open, 233 s | complete, 0 open, 252 s | complete, 0 open, 248 s |
| quanta-stamp | 9 | complete, 0 open, 145 s | incomplete, 1 open, 380 s | complete, 0 open, 353 s |
| osprey | 2 | complete, 0 open, 353 s | incomplete, 2 open, 312 s | complete, 0 open, 369 s |
| protoesp | 1 | incomplete, 1 open, 378 s | incomplete, 2 open, 407 s | incomplete, 1 open, 383 s |
| katia | 6 | incomplete, 3 open, 421 s | incomplete, 4 open, 421 s | incomplete, 3 open, 421 s |
| jetson | 78 | incomplete, 5 open, 427 s | incomplete, 21 open, 433 s | incomplete, 5 open, 427 s |
| otterpill | 1 | incomplete, 11 open, 419 s | incomplete, 11 open, 418 s | incomplete, 11 open, 419 s |
| irtoy | 0 | complete, 0 open, 0 s | complete, 0 open, 0 s | complete, 0 open, 0 s |
| bp6 | 2 | incomplete, 60 open, 418 s | incomplete, 60 open, 418 s | incomplete, 60 open, 418 s |
| upduino | 0 | incomplete, 46 open, 422 s | incomplete, 46 open, 422 s | incomplete, 46 open, 422 s |
| aioc | 1 | complete, 0 open, 47 s | complete, 0 open, 146 s | complete, 0 open, 195 s |

`off` is `"diff_pairs": false`, `on` is `"diff_pairs": true` (both main
`74e9e7af`), `fin` is this branch with nothing set (the binary of
`5fada308`; the one commit after it changes only the second try of the
board routed again, which no run at 400 s reaches). With the setting on,
two boards that complete without it do not (Quanta75's stamp board 0 to 1
unconnected, osprey 0 to 2) and three more get worse (jetson 5 to 21,
protoesp 1 to 2, katia 3 to 4); where it holds the board it couples well
(zpn 8 of its 11 named pairs). The pair router is good enough to be
offered, and not good enough to be trusted with the board: hence the
incumbent.

## Recognition

Ground truth: the designer's copper. `pairs.py` gives per pair the share
of each net's track that runs beside the other net (same layer, within 20
degrees, the copper at most max(0.3 mm, 1.5 widths) apart; the smaller of
the two nets' shares), "coupled" from 0.5, "some" from 0.2. 223 boards (the
109 of the sweep and the 114 of the trials' upstream designs; 4 do not
parse, panel copies counted once).

**KiCad's name rule is not a recogniser.** It finds 657 routed pairs: 562
coupled by geometry, 46 some, 49 apart. But 258 of the coupled ones are
`C1P`/`C1N`, `C2P`/`C2N` on the poly_kybd boards: the charge-pump capacitor
nets of their OLED drivers, side by side because they join neighbouring
pins over a few millimetres. The rule also pairs `XTAL_P`/`XTAL_N`,
`PACK+`/`PACK-`, `SENSE+`/`SENSE-`, `SPK_P`/`SPK_N`, `DRV+`/`DRV-` and
op-amp inputs (`Net-(U10D-+)`). Geometry alone finds no pairs either:
1507 net pairs run coupled by the measure above, nearly all of them
neighbours in a bus (SWD, I2S, SDMMC, UART).

**The recogniser** (`pair_recognition.rs`): complementary names (KiCad's
rule, USB's `DP`/`DM`, a net KiCad named after a pin) with a word that
says a differential interface, or a part's complementary pins that say it
(a connector's, pins with a word of their own, or two parts agreeing);
supply, crystal, sense, speaker, microphone and LED names never. Against
the designers' copper:

| | pairs routed by the designer | coupled (share from 0.5) | some (from 0.2) | apart |
|---|---:|---:|---:|---:|
| recognised (350 by names, 31 by pins) | 381 | 286 | 48 | 47 |
| named by KiCad's rule, not recognised | 348 | 312 (258 of them `C1P`/`C1N` and the like) | 9 | 27 |

By interface (coupled / some / apart): USB 172 / 31 / 30, PCI Express
30 / 0 / 0, MIPI 18 / 0 / 0, a serial lane (`TX`, `RX`) 18 / 6 / 12,
DisplayPort 16 / 0 / 0, HDMI 13 / 4 / 0, Ethernet 12 / 0 / 2, a
differential clock 6 / 2 / 0, CAN 1 / 4 / 1, RS-485 0 / 1 / 2. 95 of the
219 boards have a recognised pair; 73 more recognised pairs have no track
on the designer's board.

Precision, by the designers' copper: 334 of 381 recognised pairs (88 %)
run coupled or partly coupled on the designer's board. Recall: of the 340
pairs KiCad's rule names that a designer routed coupled and that are not
charge-pump nets, 286 are recognised (84 %).

Every one of the pairs recognised and routed apart by the designer is a
real differential interface that the designer did not couple (USB data on
hobby boards and on three USB cable testers, two Ethernet stubs of 2.6 mm,
CAN and RS-485 buses); no recognised pair in the list is two unrelated
nets. A first version took a lone `D1+`/`D1-` on any part's pins for USB
and paired a card socket's lines through a protection array
(`/SD Card/VDD` with `/SD Card/DET`); pins now need a connector, a word of
their own or a second part. Not recognised and coupled by the designer:
glasgow's FPGA bank pairs (`Z0_P`), framework's `DPT0P`, analog pairs
(baseband I/Q, microphones, anti-alias filters), which a name that says
the interface, a custom rule or `"diff_pairs": true` still reach.

## What the default does

`board_router/pair_pass.rs`, docs/router.md, "The default: a pass after the
route". In short: the routed board is the incumbent. A probe (the
recognised pairs' copper off a copy, the pairs routed coupled between the
other tracks, no KiCad check, a few seconds of work) says which pairs can
couple at all. Where one can and the budget has work left, the board is
routed again from nothing with the recognised pairs as negotiated links;
where that is not kept, the pairs the probe coupled are committed alone,
between the tracks that are there. A candidate replaces the board only
where KiCad reports no more unconnected items and no more errors of any
type, and its pairs gain by the copper: 25 points more of each net's track
beside the other than the board had, the two lengths no further apart
than before or than 3.8 mm (the review's `emc.pair-skew` limit). So the
fallback is per pair and the tool's: a pair that does not couple keeps its
single-ended route, and a board that completes without pairs completes
with the default by construction.

Width and gap are the project's (a custom rule, the class's pair values,
else the net's width and clearance); the report says per pair where they
came from and, once, that the impedance is not controlled.

Per recognised pair, measured on the routed boards by `pairs.py` (the share of each net's track beside the other, the track lengths' difference, the median edge gap with the share of the coupled part that keeps it within 0.03 mm, the two nets' vias), and for `fin` the verdict's outcome and reason:

| board | pair | interface | off | on | fin |
|---|---|---|---|---|---|
| 1337pcb | /D+ / D- | USB (names) | 0.00, 9.9 mm, gap - (0.00), 2 vias | 0.26, 0.6 mm, gap 0.183 (0.25), 2 vias | 0.00, 9.9 mm, gap - (0.00), 2 vias; **single-ended**: fewer than two parts with the pair's pads side by side (its series parts stand apart, or i |
| 1337pcb | /PORT+ / PORT- | USB (pins) | 0.04, 4.9 mm, gap 0.254 (0.80), 3 vias | 0.41, 2.7 mm, gap 0.25 (0.96), 6 vias | 0.04, 4.9 mm, gap 0.254 (0.80), 3 vias; **single-ended**: its coupled route left the nets 19.7 mm apart in length (routed singly: 4.9 mm); kept as r |
| 1337pcb | /USB+ / USB- | USB (names) | 0.11, 1.9 mm, gap 0.1 (0.86), 4 vias | 0.00, 5.7 mm, gap - (0.00), 2 vias | 0.11, 1.9 mm, gap 0.1 (0.86), 4 vias; **single-ended**: fewer than two parts with the pair's pads side by side (its series parts stand apart, or i |
| capybully | D_P / D_N | USB (names) | 0.00, 4.7 mm, gap - (0.00), 2 vias | 0.00, 1.9 mm, gap - (0.00), 4 vias | 0.00, 4.7 mm, gap - (0.00), 2 vias; **single-ended**: its coupled route left the nets 11.6 mm apart in length (routed singly: 4.7 mm); kept as r |
| keyboar | /D+ / D- | USB (names) | 0.09, 8.3 mm, gap 0.28 (0.57), 2 vias | 0.09, 8.3 mm, gap 0.28 (0.57), 2 vias | 0.09, 8.3 mm, gap 0.28 (0.57), 2 vias; **single-ended**: fewer than two parts with the pair's pads side by side (its series parts stand apart, or i |
| zpn | /USBa_DP / USBa_DN | USB (names) | 0.62, 1.8 mm, gap 0.204 (0.98), 0 vias | 0.61, 3.2 mm, gap 0.25 (0.97), 8 vias | 0.62, 1.8 mm, gap 0.204 (0.98), 0 vias; **coupled** |
| zpn | /USBb_DP / USBb_DN | USB (names) | 0.63, 2.0 mm, gap 0.225 (0.99), 0 vias | 0.00, 0.1 mm, gap - (0.00), 2 vias | 0.63, 2.0 mm, gap 0.225 (0.99), 0 vias; **coupled** |
| zpn | /USBc_DP / USBc_DN | USB (names) | 0.10, 2.6 mm, gap 0.204 (0.73), 4 vias | 0.86, 0.0 mm, gap 0.25 (0.98), 0 vias | 0.10, 2.6 mm, gap 0.204 (0.73), 4 vias; **single-ended**: its coupled route had 22 % of a net's track beside the other, as routed it has 10 % (the p |
| zpn | /USBe_DP / USBe_DN | USB (names) | 0.00, 2.0 mm, gap - (0.00), 1 vias | 0.92, 0.3 mm, gap 0.25 (1.00), 6 vias | 0.00, 2.0 mm, gap - (0.00), 1 vias; **single-ended**: its coupled route had 22 % of a net's track beside the other, as routed it has 10 % (the p |
| zpn | /USBf_DP / USBf_DN | USB (names) | 0.77, 0.8 mm, gap 0.225 (0.60), 0 vias | 0.66, 3.2 mm, gap 0.25 (0.98), 6 vias | 0.77, 0.8 mm, gap 0.225 (0.60), 0 vias; **coupled** |
| zpn | /USBh_DP / USBh_DN | USB (names) | 0.40, 2.8 mm, gap 0.207 (0.97), 0 vias | 0.76, 0.0 mm, gap 0.25 (1.00), 0 vias | 0.40, 2.8 mm, gap 0.207 (0.97), 0 vias; **partly coupled**: link 1: the coupled run was not routed (the hard repair's budget ran out before it) |
| zpn | /USBi_DP / USBi_DN | USB (names) | 0.41, 1.3 mm, gap 0.204 (0.99), 4 vias | 0.90, 0.3 mm, gap 0.25 (0.99), 6 vias | 0.41, 1.3 mm, gap 0.204 (0.99), 4 vias; **partly coupled**: link 1: the coupled run was not routed (the hard repair's budget ran out before it) |
| zpn | /USBm_DP / USBm_DN | USB (names) | 0.00, 1.7 mm, gap - (0.00), 7 vias | 0.64, 2.9 mm, gap 0.25 (0.98), 8 vias | 0.00, 1.7 mm, gap - (0.00), 7 vias; **single-ended**: its coupled route had 22 % of a net's track beside the other, as routed it has 10 % (the p |
| zpn | /USBo_DP / USBo_DN | USB (names) | 0.08, 1.6 mm, gap 0.225 (1.00), 4 vias | 0.00, 6.5 mm, gap - (0.00), 4 vias | 0.08, 1.6 mm, gap 0.225 (1.00), 4 vias; **single-ended**: link 1: the coupled run was not routed (the hard repair's budget ran out before it) |
| zpn | /USBp_DP / USBp_DN | USB (names) | 0.27, 1.9 mm, gap 0.225 (1.00), 2 vias | 0.97, 0.5 mm, gap 0.25 (1.00), 6 vias | 0.27, 1.9 mm, gap 0.225 (1.00), 2 vias; **partly coupled**: link 1: the coupled run was not routed (the hard repair's budget ran out before it) |
| zpn | ESP_D+ / ESP_D- | USB (names) | 0.00, 0.0 mm, gap - (0.00), 0 vias | 0.94, 0.0 mm, gap 0.25 (0.99), 0 vias | 0.00, 0.0 mm, gap - (0.00), 0 vias; **single-ended**: its coupled route had 22 % of a net's track beside the other, as routed it has 10 % (the p |
| zpn | Net-(U6-USB_DP) / Net-(U6-USB_DM) | USB (names) | 0.76, 1.2 mm, gap 0.225 (0.98), 0 vias | 0.27, 1.3 mm, gap 0.204 (0.90), 0 vias | 0.76, 1.2 mm, gap 0.225 (0.98), 0 vias; **coupled** |
| zpn | unconnected-(J7-REFCLK+-Pad13) / unconnected-(J7-REFCLK--Pad11) | a differential clock (pins) | - | - | - |
| midas21 | /D+ / D- | USB (names) | 0.75, 0.0 mm, gap 0.173 (0.80), 0 vias | 0.64, 0.0 mm, gap 0.127 (0.95), 4 vias | 0.75, 0.0 mm, gap 0.173 (0.80), 0 vias; **coupled** |
| midas21 | /USB_D+ / USB_D- | USB (names) | 0.39, 0.3 mm, gap 0.173 (0.96), 0 vias | 0.95, 0.0 mm, gap 0.127 (0.94), 0 vias | 0.97, 0.0 mm, gap 0.127 (0.94), 0 vias; **coupled** |
| quanta-stamp | /USB2+ / USB2- | USB (names) | 0.00, 1.6 mm, gap - (0.00), 1 vias | 0.00, 2.2 mm, gap - (0.00), 1 vias | 0.00, 1.6 mm, gap - (0.00), 1 vias; **single-ended**: link 1: the coupled run was not routed (given up in the negotiation: no path) |
| quanta-stamp | /USB3+ / USB3- | USB (names) | 0.09, 1.4 mm, gap 0.35 (0.67), 0 vias | 0.19, 16.4 mm, gap 0.25 (1.00), 6 vias | 0.09, 1.4 mm, gap 0.35 (0.67), 0 vias; **single-ended**: no pair coupled once the other pairs kept their copper |
| quanta-stamp | /USB4+ / USB4- | USB (names) | 0.00, 3.8 mm, gap - (0.00), 4 vias | 0.61, 6.0 mm, gap 0.25 (0.99), 4 vias | 0.00, 3.8 mm, gap - (0.00), 4 vias; **single-ended**: link 1: the coupled run was not routed (given up in the negotiation: no path) |
| quanta-stamp | /USBUP+ / USBUP- | USB (names) | 0.05, 0.4 mm, gap 0.258 (1.00), 4 vias | 0.85, 0.0 mm, gap 0.25 (1.00), 4 vias | 0.05, 0.4 mm, gap 0.258 (1.00), 4 vias; **single-ended**: link 1: the coupled run was not routed (given up in the negotiation: no room) |
| quanta-stamp | USB1_D+ / USB1_D- | USB (names) | 0.00, 1.2 mm, gap - (0.00), 4 vias | 0.61, 3.2 mm, gap 0.25 (0.98), 10 vias | 0.00, 1.2 mm, gap - (0.00), 4 vias; **single-ended**: link 1: the coupled run was not routed (given up in the negotiation: no path) |
| quanta-stamp | USB2_D+ / USB2_D- | USB (names) | 0.00, 10.0 mm, gap - (0.00), 2 vias | 0.00, 10.9 mm, gap - (0.00), 2 vias | 0.00, 10.0 mm, gap - (0.00), 2 vias; **single-ended**: link 1: the coupled run was not routed (given up in the negotiation: no path) |
| quanta-stamp | USB3_D+ / USB3_D- | USB (names) | 0.00, 1.8 mm, gap - (0.00), 0 vias | 0.00, 0.0 mm, gap - (0.00), 4 vias | 0.00, 1.8 mm, gap - (0.00), 0 vias; **single-ended**: link 1: the coupled run was not routed (given up in the negotiation: no path) |
| quanta-stamp | USB4_D+ / USB4_D- | USB (names) | 0.00, 1.5 mm, gap - (0.00), 4 vias | 0.00, 4.4 mm, gap - (0.00), 4 vias | 0.00, 1.5 mm, gap - (0.00), 4 vias; **single-ended**: link 1: the coupled run was not routed (given up in the negotiation: no room) |
| quanta-stamp | USB_UP_D+ / USB_UP_D- | USB (names) | 0.00, 0.8 mm, gap - (0.00), 4 vias | 0.06, 7.6 mm, gap 0.238 (0.88), 4 vias | 0.00, 0.8 mm, gap - (0.00), 4 vias; **single-ended**: link 1: a pad's stub does not reach the run |
| osprey | USB-Di+ / USB-Di- | USB (names) | 0.15, 3.4 mm, gap 0.24 (0.85), 4 vias | 0.00, 2.9 mm, gap - (0.00), 2 vias | 0.15, 3.4 mm, gap 0.24 (0.85), 4 vias; **single-ended**: link 1: the coupled run was not routed (given up in the negotiation: no path) |
| osprey | USB-Do+ / USB-Do- | USB (names) | 0.00, 12.7 mm, gap - (0.00), 10 vias | 0.96, 0.0 mm, gap 0.135 (0.95), 4 vias | 0.00, 12.7 mm, gap - (0.00), 10 vias; **single-ended**: link 1: the coupled run was not routed (given up in the negotiation: no path) |
| protoesp | D+ / D- | USB (names) | 0.23, 5.1 mm, gap 0.227 (0.71), 1 vias | 0.22, 0.3 mm, gap 0.25 (0.93), 2 vias | 0.23, 5.1 mm, gap 0.227 (0.71), 1 vias; **partly coupled**: its coupled route had 24 % of a net's track beside the other, as routed it has 23 % (the p |
| katia | /Left Board/D+ / D- | USB (names) | 0.00, 10.2 mm, gap - (0.00), 4 vias | 0.00, 10.2 mm, gap - (0.00), 4 vias | 0.00, 10.2 mm, gap - (0.00), 4 vias; **single-ended**: the route used its budget of work, none was left for coupling: a larger budget (ladder_bud |
| katia | /Left Board/USB/DATA+ / DATA- | USB (names) | 0.05, 5.9 mm, gap 0.183 (0.67), 5 vias | 0.50, 0.5 mm, gap 0.102 (0.75), 4 vias | 0.05, 5.9 mm, gap 0.183 (0.67), 5 vias; **single-ended**: the route used its budget of work, none was left for coupling: a larger budget (ladder_bud |
| katia | /Right Board/D+ / D- | USB (names) | 0.00, 3.8 mm, gap - (0.00), 4 vias | 0.00, 3.8 mm, gap - (0.00), 4 vias | 0.00, 3.8 mm, gap - (0.00), 4 vias; **single-ended**: the route used its budget of work, none was left for coupling: a larger budget (ladder_bud |
| katia | /Right Board/USB/DATA+ / DATA- | USB (names) | - | 0.49, 0.6 mm, gap 0.102 (0.86), 4 vias | - |
| katia | Net-(U1-USB_DP) / Net-(U1-USB_DM) | USB (names) | 0.02, 11.3 mm, gap 0.297 (1.00), 4 vias | 0.02, 11.4 mm, gap 0.297 (1.00), 2 vias | 0.02, 11.3 mm, gap 0.297 (1.00), 4 vias; **single-ended**: the route used its budget of work, none was left for coupling: a larger budget (ladder_bud |
| katia | Net-(U2-USB_DP) / Net-(U2-USB_DM) | USB (names) | 0.00, 6.7 mm, gap - (0.00), 4 vias | 0.00, 7.6 mm, gap - (0.00), 5 vias | 0.00, 6.7 mm, gap - (0.00), 4 vias; **single-ended**: the route used its budget of work, none was left for coupling: a larger budget (ladder_bud |
| jetson | 78 pairs | (all) | 2 coupled, 6 partly, 67 single-ended of 75 routed; largest skew 25.4 mm | 16 coupled, 3 partly, 44 single-ended of 63 routed; largest skew 39.4 mm | 2 coupled, 6 partly, 67 single-ended of 75 routed; largest skew 25.4 mm |
| otterpill | USB_P / USB_N | USB (names) | 0.00, 27.5 mm, gap - (0.00), 8 vias | 0.00, 18.9 mm, gap - (0.00), 8 vias | 0.00, 27.5 mm, gap - (0.00), 8 vias; **single-ended**: the route used its budget of work, none was left for coupling: a larger budget (ladder_bud |
| bp6 | USB_D+ / USB_D- | USB (names) | 0.01, 0.4 mm, gap 0.287 (1.00), 2 vias | 0.01, 0.4 mm, gap 0.287 (1.00), 2 vias | 0.01, 0.4 mm, gap 0.287 (1.00), 2 vias; **single-ended**: the route used its budget of work, none was left for coupling: a larger budget (ladder_bud |
| bp6 | USB_P / USB_N | USB (names) | 0.00, 3.9 mm, gap - (0.00), 1 vias | 0.00, 3.9 mm, gap - (0.00), 1 vias | 0.00, 3.9 mm, gap - (0.00), 1 vias; **single-ended**: the route used its budget of work, none was left for coupling: a larger budget (ladder_bud |
| aioc | /USB-DP / USB-DN | USB (names) | 0.26, 0.9 mm, gap 0.28 (0.70), 1 vias | 0.27, 11.7 mm, gap 0.25 (1.00), 5 vias | 0.26, 0.9 mm, gap 0.28 (0.70), 1 vias; **partly coupled**: link 1: a pad's stub does not reach the run |

## What the measurements say

- **Completion.** `fin` equals `off` on every board in status and
  unconnected items: the incumbent rule holds on the boards that
  `"diff_pairs": true` breaks (Quanta75's stamp board, osprey) or worsens
  (jetson, protoesp, katia).
- **Yield on the tool's own placements is low, and the reason is the
  placement.** Of the 120 recognised pairs on the fifteen boards, by the copper: `off` 7
coupled and 12 partly, `on` 32 and 9, `fin` 8 and 11. 85 of the pairs are
on the five boards that end incomplete with their budget used (jetson's
78 among them), where nothing is tried. On the eight boards that complete
(32 pairs) `off` has 5 coupled and 5 partly, `on` 15 and 4 (and two of the
boards incomplete), `fin` 6 and 4: the pass replaced one board (midas21,
`/USB_D+` from 0.39 to 0.97 of its track beside its partner, the skew
0.3 to 0.0 mm). The reasons on the others, per pair: the coupled route
gained under 25 points of share (9), the coupled run was not routed (13),
no two parts with the pair's pads side by side (3), the lengths further
apart (2), a stub that does not reach the run (2). At 400 s the board is
routed again on three of the eight boards only (the route's own work has
to fit into what is left); at the default 1200 s:

| board | status, unconnected, work | recognised | coupled | partly | single-ended | the board kept |
|---|---|---:|---:|---:|---:|---|
| 1337pcb | complete, 0, 373 s | 3 | 0 | 2 | 1 | routed again with the pairs |
| aioc | complete, 0, 195 s | 1 | 0 | 1 | 0 | as routed |
| capybully | complete, 0, 607 s | 1 | 1 | 0 | 0 | routed again with the pairs |
| keyboar | complete, 0, 312 s | 1 | 0 | 0 | 1 | as routed |
| midas21 | complete, 0, 745 s | 2 | 2 | 0 | 0 | routed again with the pairs |
| osprey | complete, 0, 881 s | 2 | 0 | 0 | 2 | as routed |
| zpn | complete, 0, 1055 s | 12 | 4 | 3 | 5 | as routed |
| quanta-stamp | complete, 0, 778 s | 9 | 0 | 0 | 9 | as routed |

All eight complete, as without pairs. The board was routed again and kept
on three (1337pcb: `/D+` and `/USB+` partly coupled; capybully: its pair
coupled; midas21: both coupled); on Quanta75's stamp board the board
routed again had `/USB3+` coupled with its lengths 20.8 mm apart and was
not kept (at 400 s the same board came out with two pairs coupled, three
partly and `USB_UP_D+` 14.8 mm apart: also not kept); zpn's four coupled
and three partly coupled pairs are its ordinary routes, which run side by
side between neighbouring pins. The pair router couples a pair between two parts
  whose pads of the pair lie side by side. On these placements a pair's
  series resistors stand apart (1337pcb: R8 and R9 4 mm from each other),
  or the pair's pins at one part do (keyboar: a module with D+ on pin 1 and
  D- on pin 26), so the pair has no link ("fewer than two parts with the
  pair's pads side by side"), or its coupled route reaches the far pad by
  a detour and is refused for its skew or its share.
- **With the series parts side by side it couples.** The placer's
  `pair_rows` is on only with `"diff_pairs": true`. Layouts with
  `{"placer": {"pair_rows": true}}` and nothing else set, the sweep's
  projects, this branch:

| board | night, no rows: status, unconnected, work | with rows: status, unconnected, work | rows | recognised | coupled | partly | single-ended |
  |---|---|---|---|---:|---:|---:|---:|
  | pcb | complete, 0, 272 s | complete, 0, 462 s | 1 pairs' series parts as rows of two (R8 and R9 at 0.71 mm) | 3 | 2 | 0 | 1 |
  | zpn_devboard | complete, 0, 485 s | complete, 0, 1406 s | 1 pairs' series parts as rows of two (R10 and R11 at 0.95 mm) | 12 | 2 | 4 | 6 |
  | MIDAS-MK2.1-revA | complete, 0, 428 s | complete, 0, 689 s | none | 2 | 2 | 0 | 0 |
  | capybully | complete, 0, 609 s | complete, 0, 1114 s | none | 1 | 0 | 0 | 1 |

  All four complete. 0xCB-1337's `pcb` goes from none of its three USB
  pairs coupled (the default layout, `layout/1337`) to two; MIDAS-MK2.1
  has no series parts to row and couples both pairs by the default alone
  (the board routed again, skew 0.00 mm); zpn's placement changes with its
  one row; capybully's pair stays single-ended (its coupled route left the
  lengths 18.9 mm apart). Turning the rows on for recognised pairs by
  default is a placer default and needs that protocol (docs/handover.md,
  "Deciding a placer default"); it is not in this branch. Until then a
  pair's `why` names the setting.
- **On designers' placements** (eight boards of the expansion tier with
  recognised pairs, route mode with KiCad's check, 400 s of work, the
  final binary; `runs/dsg`):

| board | status, unconnected, work | recognised | coupled | partly | single-ended | the board kept |
  |---|---|---:|---:|---:|---:|---|
  | TokayEdge_Lite_Platform | complete, 0, 109 s | 1 | 0 | 1 | 0 | as routed |
  | ch32v003_rbo12864h-wfi | complete, 0, 20 s | 1 | 0 | 1 | 0 | as routed |
  | tuxkeychain | incomplete, 4, 375 s | 2 | 0 | 0 | 2 | as routed |
  | facade60_daughterboard | complete, 0, 230 s | 2 | 1 | 1 | 0 | routed again with the pairs |
  | Miniboard | incomplete, 5, 396 s | 2 | 0 | 0 | 2 | as routed |
  | flexypin-esp32c3-wroom-jig | complete, 0, 13 s | 2 | 0 | 1 | 1 | as routed |
  | atmega32u4-prototyping-board | complete, 0, 32 s | 2 | 0 | 1 | 1 | as routed |
  | proto | complete, 0, 31 s | 2 | 0 | 1 | 1 | as routed |

- **Work.** The probe costs a few seconds. The board routed again costs
  about one more route of the board where a pair has a link and the
  budget has the work, and is spent in vain where the result is not kept:
  route mode at 400 s, 1337pcb 175 to 324 s, zpn 258 to 378 s, aioc 47 to
  195 s; the layouts above against the night's, 272 to 462 s, 428 to 689 s
  and, with nothing coupled, capybully's 609 to 1114 s (the pass's 400 s
  and its KiCad checks). Nothing is spent on a board without a recognised
  pair, and nothing beyond the budget anywhere. The caps are
  `MOST_WORK` (`board_layout/pair_pass.rs`, 400 s) and half the ladder's
  budget in route mode (`src/agent_cli.rs`): the nightly's sweep will show
  what they cost over 109 boards.

## Identity

Boards without a recognised pair are not touched (`couple_pairs_after_route`
returns before it reads KiCad's report).

- Short tier, route mode with `--strip` on the placements of
  `build/nightly/2026-12-15/short`, 400 s, 2 threads, cold caches, main
  `74e9e7af` against the branch (binary of `0f0bb47f`; the later commits
  change the pass only), the four boards of the twelve without a recognised
  pair, sha256 of the routed board:

| board | main | branch | |
  |---|---|---|---|
  | bitshiftcrazy__spell_tome__spell_tome_bottom | `af84ae855ebb36b3` | `af84ae855ebb36b3` | identical |
  | duckyb__eternal-keypad__eternal-keypad | `cff6382cecac7b72` | `cff6382cecac7b72` | identical |
  | duckyb__urchin__main | `e49c5d52b52e16f5` | `e49c5d52b52e16f5` | identical |
  | tomunderwood99__CharlieBoard__Blue_Line | `9a160c66f08e9870` | `9a160c66f08e9870` | identical |

- Expansion tier (46 boards, route mode on the designer's placement,
  `run.py --tier expansion --jobs 6 --threads 1`), the final binary against
  the night of 2026-12-15 (main `6a7e9f8a`, whose routing code is this
  branch's base's: the commits between add the review only):

All 46 routed boards are byte-identical to the night's (sha256 of the
  routed board; `scripts/expcmp.py`), the 21 with recognised pairs
  included: the tier routes without KiCad's check
  (`skip_native_verification`, 30 s of work), and without KiCad's report
  the pass tries nothing and each pair's `why` says so. The nightly's
  expansion tier does not move with this branch. (Run with the binary of
  `5fada308`; the one commit after it changes the second try of the
  board routed again only.)

## The review

`emc.pair-skew` and `emc.pair-crossed-ends` (and "pair" as a fast net in
`emc.plane-gap`) take the recognised pairs instead of every pair of nets
with a polarity ending, so they judge what the default couples and the
verdict's `track_skew_mm` is the number `emc.pair-skew` compares with
3.8 mm. Firing on the 109 designers' boards and the night's layouts of
them (`build/scratch/pairs-default/review/fire-x9.txt`; before:
`build/scratch/design-review/fire5c.txt`):

| rule | designers: boards | findings | ours: boards | findings | ours only |
|---|---:|---:|---:|---:|---:|
| `emc.pair-skew`, before | 5 | 7 | 17 | 28 | 15 |
| `emc.pair-skew`, recognised pairs | 1 | 1 | 9 | 11 | 9 |
| `emc.plane-gap`, before | 38 | 152 | 41 | 166 | 18 |
| `emc.plane-gap`, recognised pairs | 34 | 111 | 39 | 131 | 18 |
| `emc.pair-crossed-ends` (its own pair list, unchanged) | 11 | 36 | 11 | 36 | 0 |

The layouts are the night's, routed without this branch's pass.

## Not verified, and what it would take

- **The yield is what the tables say: small.** The default is safe and
  tells the user what happened; on these boards it couples a pair here
  and there. Whether that is worth its work is the coordinator's call:
  the pass can be reduced to its probe and commit (a few seconds a board)
  by never routing the board again, at the cost of the three boards above
  that only that step couples.
- **No layout tier was run.** The layout path was exercised on one board
  (0xCB-1337 pcb: complete, the pass ran before the fill was saved, the
  fill saved, the verdict's pairs filled) and by the walkthrough (a board
  without pairs). The nightly is the broad judge: boards with recognised
  pairs will show new boards in its fingerprints and more work.
- **A reroute of the whole board replaces the report's numbers wholesale**
  (`routed` becomes the second route's result with the work summed). The
  verdict is computed from the adopted files; fields a layout sets on its
  own result before the pass (its lengths report, its pin lines) are the
  second route's afterwards. Not audited field by field.
- **The judgement counts KiCad's errors by type**, not by place: a route
  that trades one clearance error for another of the same type passes.
  The verdict's own rule (new findings against the reference) still judges
  the board afterwards.
- **Recognition was judged on 219 boards' names.** The word list is a list:
  an interface it lacks is not recognised (the remedy is a name, a custom
  rule or the setting), and `TX`/`RX`/`CLK` in a complementary name is
  taken for a pair wherever it stands.
- **Impedance** is not controlled and no stackup is read; the report says
  so and nothing more.
- **More coupled pairs** need the placement: pair rows for recognised
  pairs by default (above), the pair's pins' order at both ends
  (`emc.pair-crossed-ends`, [pair-source.md](pair-source.md)), and room in
  front of the pads. The pair router itself is unchanged by this package.

