#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""order.py <board.kicad_pcb>...: per pair chain with a row of two series parts on the tester's
board: for each of the row's two sides, how far its end is (the pads of the stage's nets on the end
part), whether that side faces the end, and whether the pads' order at the end matches the row's
(a planar route keeps left and right of its direction of travel: the order matches where the
positive pad is on the same side of the way out of the end's pads as of the way into the row)."""
import math, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from geom import parse, footprints

def cross(a, b): return a[0] * b[1] - a[1] * b[0]
def sub(a, b): return (a[0] - b[0], a[1] - b[1])
def unit(a):
    n = math.hypot(*a); return (a[0] / n, a[1] / n) if n > 1e-9 else (0.0, 0.0)

def way_out(fp, pads):
    """The way out of `pads` of footprint `fp`: away from the middle of all its pads."""
    cx = sum(p['x'] for p in fp['pads']) / len(fp['pads']); cy = sum(p['y'] for p in fp['pads']) / len(fp['pads'])
    mx = sum(p['x'] for p in pads) / len(pads); my = sum(p['y'] for p in pads) / len(pads)
    return unit((mx - cx, my - cy)), (mx, my)

def chains(fps):
    nets = {}
    for fp in fps.values():
        for pad in fp['pads']:
            nets.setdefault(pad['net'], []).append((fp['ref'], pad))
    out = []
    for name in ('d0', 'd1', 'd2', 'clk'):
        stages = [(f'/tmds_{name}_p', f'/tmds_{name}_n', 'U1'), (f'/HDMI_{name.upper()}_P', f'/HDMI_{name.upper()}_N', 'J6')]
        rp = [ref for ref, _ in nets[stages[0][0]] if ref != 'U1'][0]
        rn = [ref for ref, _ in nets[stages[0][1]] if ref != 'U1'][0]
        out.append((name, stages, rp, rn, nets))
    return out

def report(path):
    fps = footprints(parse(open(path).read()))
    rows = []
    for name, stages, rp, rn, nets in chains(fps):
        for p, n, end in stages:
            end_p = [pad for ref, pad in nets[p] if ref == end][0]
            end_n = [pad for ref, pad in nets[n] if ref == end][0]
            row_p = [pad for ref, pad in nets[p] if ref == rp][0]
            row_n = [pad for ref, pad in nets[n] if ref == rn][0]
            other_p = [pad for pad in fps[rp]['pads'] if pad['pad'] != row_p['pad']][0]
            out, mid_end = way_out(fps[end], [end_p, end_n])
            mid_row = ((row_p['x'] + row_n['x']) / 2, (row_p['y'] + row_n['y']) / 2)
            # into the row: from this side's pads to the other side's
            into = unit(sub((other_p['x'], other_p['y']), (row_p['x'], row_p['y'])))
            to_row = sub(mid_row, mid_end); dist = math.hypot(*to_row)
            faces = -(into[0] * -to_row[0] + into[1] * -to_row[1]) / dist  # cosine between the way into the row and the line end -> row
            at_end = cross(sub((end_n['x'], end_n['y']), (end_p['x'], end_p['y'])), out)
            at_row = cross(sub((row_n['x'], row_n['y']), (row_p['x'], row_p['y'])), into)
            off = math.degrees(math.acos(max(-1, min(1, (out[0] * to_row[0] + out[1] * to_row[1]) / dist))))
            rows.append((name, end, dist, off, faces, at_end * at_row > 0, f"{end}.{end_p['pad']}/{end_n['pad']}", math.hypot(end_p['x'] - end_n['x'], end_p['y'] - end_n['y'])))
    return rows

if __name__ == '__main__':
    for path in sys.argv[1:]:
        print(f'### {path}')
        print('| pair | end | pads (apart mm) | end to row (mm) | row off the pads\' way out (deg) | row faces the end (cos) | order |')
        print('| --- | --- | --- | ---: | ---: | ---: | --- |')
        for name, end, dist, off, faces, same, pads, apart in report(path):
            print(f"| {name} | {end} | {pads} ({apart:.2f}) | {dist:.1f} | {off:.0f} | {faces:.2f} | {'same' if same else 'mirrored'} |")
