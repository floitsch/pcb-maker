#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""lane.py <board.kicad_pcb>...: per TMDS chain end (the FPGA's and the socket's pair pads) of the
tester's board: the other parts' pads on the same side inside the lane in front of the two pads
(from the pads' tips out to 3 mm along the way out, as wide as the pads' span plus 0.5 mm either
side), with how far out the nearest lies."""
import math, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from geom import parse, footprints
REACH, SIDE = 3.0, 0.5

def way_out(fp, pads):
    xs = [p['x'] - p['w'] / 2 for p in fp['pads']] + [p['x'] + p['w'] / 2 for p in fp['pads']]
    ys = [p['y'] - p['h'] / 2 for p in fp['pads']] + [p['y'] + p['h'] / 2 for p in fp['pads']]
    box = (min(xs), min(ys), max(xs), max(ys))
    mx = sum(p['x'] for p in pads) / len(pads); my = sum(p['y'] for p in pads) / len(pads)
    edges = [(mx - box[0], (-1, 0)), (box[2] - mx, (1, 0)), (my - box[1], (0, -1)), (box[3] - my, (0, 1))]
    near = min(e[0] for e in edges)
    apart = math.hypot(pads[0]['x'] - pads[1]['x'], pads[0]['y'] - pads[1]['y'])
    out = [0.0, 0.0]
    for d, n in edges:
        if d <= near + apart / 2: out = [out[0] + n[0], out[1] + n[1]]
    l = math.hypot(*out); return (out[0] / l, out[1] / l), (mx, my)

def report(path):
    fps = footprints(parse(open(path).read()))
    rows = []
    for name in ('d0', 'd1', 'd2', 'clk'):
        for end, p, n in (('U1', f'/tmds_{name}_p', f'/tmds_{name}_n'), ('J6', f'/HDMI_{name.upper()}_P', f'/HDMI_{name.upper()}_N')):
            fp = fps[end]
            pads = [pad for pad in fp['pads'] if pad['net'] in (p, n)]
            out, mid = way_out(fp, pads)
            across = (-out[1], out[0])
            # the pads' extent along and across the way out
            def extent(pad, axis):
                c = pad['x'] * axis[0] + pad['y'] * axis[1]
                h = abs(pad['w'] / 2 * axis[0]) + abs(pad['h'] / 2 * axis[1])
                return c - h, c + h
            tip = max(extent(pad, out)[1] for pad in pads)
            lo = min(extent(pad, across)[0] for pad in pads) - SIDE; hi = max(extent(pad, across)[1] for pad in pads) + SIDE
            inside = []
            for other in fps.values():
                if other['ref'] == end or other['layer'] != fp['layer']:
                    if other['ref'] == end or not any(pad['kind'] == 'thru_hole' for pad in other['pads']):
                        continue
                for pad in other['pads']:
                    if other['layer'] != fp['layer'] and pad['kind'] != 'thru_hole':
                        continue
                    a0, a1 = extent(pad, out); c0, c1 = extent(pad, across)
                    if a1 > tip and a0 < tip + REACH and c1 > lo and c0 < hi:
                        inside.append((max(0.0, a0 - tip), f"{other['ref']}.{pad['pad']} {pad['net']}"))
            inside.sort()
            rows.append((name, end, inside))
    return rows

if __name__ == '__main__':
    for path in sys.argv[1:]:
        print(f'### {path}')
        for name, end, inside in report(path):
            print(f"{name} {end}: " + ('clear' if not inside else '; '.join(f'{what} at {d:.2f} mm' for d, what in inside[:4])))
