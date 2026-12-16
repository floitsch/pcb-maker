#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Where a board's supply pins and decoupling capacitors ended, and why.

  pins.py <board.kicad_pcb> [board-placer.json] [-v]

Follows score-kicad-board's decoupling measure (crates/pcb-kicad-route/src/
quality.rs: every IC supply pin against the nearest capacitor of at most
1 uF on its rail, a regulator's pins against its bulk capacitors too, pad
centre to pad centre, within 3 mm) and reads KiCad 6 to 10 boards, so a
designer's board and ours are counted alike. The rails are approximated (a
net named like a rail or with a power-input pin): a pin or two can differ
from the score's count. With the placement's board-placer.json each supply
pin outside 3 mm gets a cause (no capacitor on its rail, not a pin the
tool pulls capacitors to, the rail's capacitors at other ICs, a capacitor
inside the pull's limit and over 3 mm, a capacitor pulled and outside its
limit, the nearest capacitor on the other side), and each capacitor where it
ended. -v lists the pins and capacitors (docs/experiments/decap-pins.md).
"""

import json
import math
import re
import sys
from collections import defaultdict


def parse(text):
    tokens = re.findall(r'"(?:\\.|[^"\\])*"|[()]|[^\s()]+', text)
    stack = [[]]
    for token in tokens:
        if token == '(':
            stack.append([])
        elif token == ')':
            done = stack.pop()
            stack[-1].append(done)
        elif token.startswith('"'):
            stack[-1].append(token[1:-1].replace('\\"', '"'))
        else:
            stack[-1].append(token)
    return stack[0][0]


def child(expr, head):
    for item in expr:
        if isinstance(item, list) and item and item[0] == head:
            return item
    return None


def children(expr, head):
    return [item for item in expr if isinstance(item, list) and item and item[0] == head]


def own_name(net):
    return net.rsplit('/', 1)[-1].upper()


def ground(net):
    name = own_name(net)
    return 'GND' in name or name == 'VSS' or name == '0V' or name.startswith('VSS')


def rail_name(net):
    name = own_name(net)
    rest = name.lstrip('+')
    number = rest.lstrip('0123456789.')
    voltage = len(number) < len(rest) and number.startswith('V')
    return name.startswith('+') or voltage or any(
        name.startswith(p) for p in
        ['VCC', 'VDD', 'VBUS', 'VIN', 'VBAT', 'VSYS', 'VIO', 'VREF', 'VDDA', 'AVCC', 'AVDD', 'DVDD', 'V+'])


def plain_capacitance(value):
    value = value.strip().replace('µ', 'u').replace('μ', 'u').rstrip('Ff').strip()
    m = re.search(r'[A-Za-z]', value)
    if not m:
        return None
    scale = {'p': 1e-12, 'n': 1e-9, 'u': 1e-6, 'm': 1e-3}.get(value[m.start()])
    if scale is None:
        return None
    whole, fraction = value[:m.start()], value[m.start() + 1:]
    fraction = re.match(r'\d*', fraction).group(0)
    try:
        return float(f'{whole}.{fraction}' if fraction else whole.strip()) * scale
    except ValueError:
        return None


def capacitance(value):
    got = plain_capacitance(value)
    if got is not None:
        return got
    for word in re.split(r'[_ /,;()]', value):
        if word[:1].isdigit():
            got = plain_capacitance(word)
            if got is not None:
                return got
    return None


def prefix(reference):
    return reference.rstrip('0123456789_')


class Part:
    pass


def load(path):
    pcb = parse(open(path).read())
    parts = []
    for fp in children(pcb, 'footprint'):
        part = Part()
        at = child(fp, 'at')
        part.x, part.y = float(at[1]), float(at[2])
        part.angle = float(at[3]) if len(at) > 3 else 0.0
        part.layer = child(fp, 'layer')[1]
        props = {p[1]: p[2] for p in children(fp, 'property') if len(p) > 2}
        for text in children(fp, 'fp_text'):
            if len(text) > 2 and text[1] in ('reference', 'value'):
                props.setdefault(text[1].capitalize(), text[2])
        part.reference = props.get('Reference', '')
        part.value = props.get('Value', '')
        attr = child(fp, 'attr') or []
        part.unfitted = 'dnp' in attr[1:]
        part.pads = []
        a = math.radians(part.angle)
        for pad in children(fp, 'pad'):
            pat = child(pad, 'at')
            px, py = float(pat[1]), float(pat[2])
            net = child(pad, 'net')
            name = None
            if net:
                name = net[2] if len(net) > 2 else net[1]
            pintype = child(pad, 'pintype')
            part.pads.append({
                'name': pad[1],
                'c': (part.x + px * math.cos(a) + py * math.sin(a),
                      part.y - px * math.sin(a) + py * math.cos(a)),
                'net': name or None,
                'power': bool(pintype) and pintype[1] == 'power_in',
                'pintype': pintype[1] if pintype else None,
            })
        parts.append(part)
    return parts


def is_ic(part):
    return prefix(part.reference) in ('U', 'IC') and len(part.pads) >= 3


def dist(a, b):
    return math.hypot(a[0] - b[0], a[1] - b[1])


def measure(parts):
    parts = [p for p in parts if not p.unfitted]
    power = defaultdict(int)
    for part in parts:
        for pad in part.pads:
            if pad['net']:
                power[pad['net']] += pad['power']
    # Approximates supply_widths::supply: named like a rail or a power input on it.
    rails = {net for net, n in power.items() if not ground(net) and (rail_name(net) or n > 0)}

    def regulator(part):
        return is_ic(part) and len(part.pads) <= 8 and len(
            {pad['net'] for pad in part.pads if pad['net'] in rails}) >= 2

    regulator_rails = {pad['net'] for part in parts if regulator(part) for pad in part.pads if pad['net'] in rails}
    caps = []  # (part, rail, pad centre, kind)
    for part in parts:
        if prefix(part.reference) != 'C' or len(part.pads) != 2:
            continue
        a, b = part.pads[0]['net'], part.pads[1]['net']
        if not a or not b:
            continue
        if a in rails and ground(b):
            hot = 0
        elif b in rails and ground(a):
            hot = 1
        else:
            continue
        net = part.pads[hot]['net']
        value = capacitance(part.value)
        small = value is None or value <= 1.0e-6 + 1e-12
        kind = 'small' if small else ('bulk' if net in regulator_rails else 'uncounted')
        caps.append((part, net, part.pads[hot]['c'], kind))
    pins = []  # (part, pad, nearest distance, nearest cap, regulator)
    for part in parts:
        if not is_ic(part):
            continue
        reg = regulator(part)
        for pad in part.pads:
            net = pad['net']
            if net not in rails or not (pad['power'] or rail_name(net)):
                continue
            best = None
            for cap, rail, centre, kind in caps:
                if rail != net or not (kind == 'small' or (kind == 'bulk' and reg)):
                    continue
                d = dist(centre, pad['c'])
                if best is None or d < best[0]:
                    best = (d, cap)
            pins.append((part, pad, best, reg))
    return rails, caps, pins


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('-')]
    verbose = '-v' in sys.argv
    parts = load(args[0])
    rails, caps, pins = measure(parts)
    counted = [c for c in caps if c[3] != 'uncounted']
    within = sum(1 for _, _, best, _ in pins if best and best[0] <= 3.0)
    print(f'measure: {len(pins)} supply pins, {len(counted)} capacitors counted '
          f'({sum(1 for c in caps if c[3] == "uncounted")} over 1 uF not counted), '
          f'pins within 3 mm {within} ({100 * within / max(1, len(pins)):.0f} %)')
    by_rail_pins = defaultdict(list)
    for part, pad, best, reg in pins:
        by_rail_pins[pad['net']].append((part, pad, best, reg))
    by_rail_caps = defaultdict(list)
    for cap, rail, centre, kind in caps:
        by_rail_caps[rail].append((cap, centre, kind))

    seats = {}
    anchors = set()
    if len(args) > 1:
        placer = json.load(open(args[1]))
        for seat in placer.get('decoupling', []):
            seats[seat['part']] = seat
            for candidate in seat['candidates']:
                anchors.add(candidate['pin_of'])

    # Per supply pin outside 3 mm: why.
    causes = defaultdict(list)
    side = {p.reference: p.layer for p in parts}
    for part, pad, best, reg in pins:
        name = f"{part.reference}:{pad['name']}"
        net = pad['net']
        if best and best[0] <= 3.0:
            causes['ok'].append(name)
            continue
        rail_caps = [c for c in by_rail_caps[net] if c[2] == 'small' or (c[2] == 'bulk' and reg)]
        if not rail_caps:
            causes['no capacitor on the rail (netlist)'].append(name)
            continue
        # Does a neighbour pin of the same IC and rail have one within 3 mm?
        # (the pins of one IC share capacitors when they are adjacent)
        if seats and name not in anchors:
            causes['pin is no anchor of the pull (not the first of its IC on the rail, or no seat)'].append(
                (name, round(best[0], 1)))
            continue
        # An anchor: how many of the rail's pulled capacitors ended nearest to it?
        mine = [s for s in seats.values() if s['pin_of'] == name]
        if seats and not mine:
            causes['anchor, the rail\'s capacitors all went to other ICs'].append((name, round(best[0], 1)))
            continue
        if best[1].layer != part.layer:
            causes['anchor, nearest capacitor on the other side'].append((name, round(best[0], 1)))
            continue
        if seats:
            nearest = min(mine, key=lambda s: s['distance_mm'])
            if nearest['distance_mm'] <= 3.6:
                causes['anchor, capacitor inside the 2.5 mm body limit but over 3 mm pad to pad'].append(
                    (name, round(best[0], 1)))
            else:
                causes['anchor, capacitor pulled but ended outside the limit'].append((name, round(best[0], 1)))
            continue
        causes['far'].append((name, round(best[0], 1)))
    print('supply pins by cause:')
    for cause, names in sorted(causes.items(), key=lambda kv: -len(kv[1])):
        print(f'  {len(names):3d}  {cause}' + (f': {names}' if verbose else ''))

    # Per capacitor.
    cap_causes = defaultdict(list)
    for cap, rail, centre, kind in caps:
        rail_pins = by_rail_pins[rail]
        seat = seats.get(cap.reference)
        value = cap.value
        if not rail_pins:
            cap_causes['no IC supply pin on its rail'].append(cap.reference)
            continue
        d, pin_part, pin = min(((dist(centre, pad['c']), part, pad) for part, pad, _, _ in rail_pins),
                               key=lambda t: t[0])
        where = f"{cap.reference}({value}) {d:.1f} from {pin_part.reference}:{pin['name']}"
        if seats and seat is None:
            cap_causes['not pulled by the tool (named by a constraint, fixed, or no anchor)'].append(where)
            continue
        if d <= 3.0:
            cap_causes['within 3 mm of a supply pin'].append(where)
            continue
        if cap.layer != pin_part.layer:
            cap_causes['over 3 mm, on the other side than the nearest pin\'s IC'].append(where)
            continue
        if seat:
            bulk = (plain_capacitance(value) or 0) >= 4.7e-6
            limit = (5.0 if bulk else 2.5) + 1.1
            if seat['distance_mm'] <= limit:
                cap_causes[f'relation kept ({"5" if bulk else "2.5"} mm from the body), over 3 mm pad to pad'].append(where)
            else:
                cap_causes['relation missed: pulled and ended outside its limit'].append(
                    where + f" (anchor {seat['pin_of']} {seat['distance_mm']})")
            continue
        cap_causes['over 3 mm'].append(where)
    print('capacitors (rail to ground) by where they ended:')
    for cause, names in sorted(cap_causes.items(), key=lambda kv: -len(kv[1])):
        print(f'  {len(names):3d}  {cause}' + (f': {names}' if verbose else ''))
    # Capacitors per anchor: how the pulled ones cluster.
    if seats:
        per = defaultdict(int)
        for seat in seats.values():
            per[seat['pin_of']] += 1
        print(f'pulled capacitors {len(seats)} over {len(per)} of {len(anchors)} anchor pins '
              f'(most at one pin: {max(per.values())}); supply pins in the measure {len(pins)}')
    if verbose:
        for rail in sorted(by_rail_pins):
            print(f'  rail {rail}: {len(by_rail_pins[rail])} pins, '
                  f'{[(c.reference, c.value, k) for c, _, k in by_rail_caps[rail]]}')
            for part, pad, best, reg in by_rail_pins[rail]:
                print(f"     {part.reference}:{pad['name']} {pad['pintype']} "
                      f"{'%.2f %s' % (best[0], best[1].reference) if best else None}")


if __name__ == '__main__':
    main()
