#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Each IC's supply pins against its rail's capacitors on a board.

  seats.py <board.kicad_pcb> [-v]

Counts as the review's power.decoupling-far does (per IC and rail, the
nearest capacitor between the rail and ground to any of the IC's supply
pins on it, pad centre to pad centre; rails with no capacitor left out):
how many are over 15 mm (the rule), how many within 5 mm, the median; and
per supply pin the nearest capacitor of the rail: how many within 3 mm,
the median. Prints one JSON line (docs/experiments/decap-place.md).
"""

import json
import math
import statistics
import sys

sys.path.insert(0, __file__.rsplit('/', 1)[0])
import pins  # noqa: E402


def measure(path, verbose=False):
    parts = pins.load(path)
    capacitors = {}
    typed = set()
    for part in parts:
        for pad in part.pads:
            if pad.get('power') and pad['net']:
                typed.add(pad['net'])
    for part in parts:
        if pins.prefix(part.reference) != 'C' or len(part.pads) != 2 or part.unfitted:
            continue
        a, b = part.pads[0], part.pads[1]
        if not a['net'] or not b['net']:
            continue
        for rail, other in ((a, b), (b, a)):
            if pins.ground(other['net']) and not pins.ground(rail['net']):
                capacitors.setdefault(rail['net'], []).append((part.reference, rail['c']))
    per_ic, per_pin = [], []
    for part in parts:
        if pins.prefix(part.reference) not in ('U', 'IC') or len(part.pads) < 3 or part.unfitted:
            continue
        rails = {}
        for pad in part.pads:
            net = pad['net']
            if net and not pins.ground(net) and (pad.get('power') or pins.rail_name(net)) and net in capacitors:
                rails.setdefault(net, []).append(pad)
        for net, pads in rails.items():
            near = []
            for pad in pads:
                gap, capacitor = min((math.dist(pad['c'], c), ref) for ref, c in capacitors[net])
                near.append((gap, capacitor, pad['name']))
                per_pin.append(gap)
            per_ic.append((min(near)[0], part.reference, net, min(near)[1]))
    if verbose:
        for gap, ic, net, capacitor in sorted(per_ic, reverse=True):
            print(f'  {ic} {net}: {capacitor} {gap:.1f} mm', file=sys.stderr)
    gaps = [row[0] for row in per_ic]
    return {
        'ic_rails': len(gaps),
        'over_15mm': sum(g > 15 for g in gaps),
        'within_5mm': sum(g <= 5 for g in gaps),
        'ic_median_mm': round(statistics.median(gaps), 1) if gaps else None,
        'pins': len(per_pin),
        'pins_within_3mm': sum(g <= 3 for g in per_pin),
        'pin_median_mm': round(statistics.median(per_pin), 1) if per_pin else None,
    }


if __name__ == '__main__':
    print(json.dumps(measure(sys.argv[1], '-v' in sys.argv)))
