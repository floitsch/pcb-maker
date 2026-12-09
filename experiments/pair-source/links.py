#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""links.py <run-dir>...: per TMDS chain of the tester's board and per link (FPGA -> resistors,
resistors -> socket): the track length of the two nets, the share of it that runs coupled (a point
of one net's track within 1.5 x (width + gap) of the other net's track on the same layer, sampled
every 0.05 mm, both nets pooled), the router's own word (board-router.json's diff_pairs.pairs[]),
and whether KiCad left the nets open. A run-dir is a layout's or a route's output (result/ or the
directory itself holds fructus.kicad_pcb)."""
import json, math, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from geom import parse, find, footprints

STEP = 0.05

def tracks(board):
    out = {}
    for seg in find(board, 'segment'):
        s, e = find(seg, 'start')[0], find(seg, 'end')[0]
        net = find(seg, 'net')[0][-1]
        layer = find(seg, 'layer')[0][1]
        out.setdefault(net, []).append((layer, (float(s[1]), float(s[2])), (float(e[1]), float(e[2])), float(find(seg, 'width')[0][1])))
    return out

def distance(p, a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    l2 = dx * dx + dy * dy
    t = 0 if l2 == 0 else max(0, min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2))
    return math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy)

def coupled(mine, other, reach):
    total = near = 0.0
    for layer, a, b, _ in mine:
        length = math.hypot(b[0] - a[0], b[1] - a[1])
        steps = max(1, int(length / STEP))
        for i in range(steps):
            t = (i + 0.5) / steps
            p = (a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]))
            total += length / steps
            if any(l == layer and distance(p, c, d) <= reach for l, c, d, _ in other):
                near += length / steps
    return total, near

def report(run):
    root = run
    for sub in ('result', '.'):
        path = os.path.join(run, sub, 'fructus.kicad_pcb')
        if os.path.exists(path):
            root = os.path.join(run, sub); break
    board = parse(open(path).read())
    segs = tracks(board)
    router = None
    for name in ('board-layout.json', 'board-router.json'):
        p = os.path.join(run, name)
        if os.path.exists(p):
            data = json.load(open(p)); router = data.get('routed', data) if name == 'board-layout.json' else data; break
    pairs = {p['positive'].lstrip('/'): p for p in (router or {}).get('diff_pairs', {}).get('pairs', [])}
    open_nets = {}
    drc = os.path.join(root, 'drc.json')
    unconnected = None
    if os.path.exists(drc):
        d = json.load(open(drc)); unconnected = len(d.get('unconnected_items', []))
        for item in d.get('unconnected_items', []):
            for it in item.get('items', []):
                desc = it.get('description', '')
                if '[' in desc:
                    net = desc.split('[')[1].split(']')[0]
                    open_nets[net] = open_nets.get(net, 0) + 1
    rows = []
    for name in ('d0', 'd1', 'd2', 'clk'):
        for stage, (p, n) in (('FPGA->R', (f'/tmds_{name}_p', f'/tmds_{name}_n')), ('R->J6', (f'/HDMI_{name.upper()}_P', f'/HDMI_{name.upper()}_N'))):
            a, b = segs.get(p, []), segs.get(n, [])
            width, gap = 0.2, 0.25
            reach = 1.5 * (width + gap)
            ta, na = coupled(a, b, reach); tb, nb = coupled(b, a, reach)
            total = ta + tb
            entry = pairs.get(p.lstrip('/'))
            if entry is None:
                word = 'not planned (no pair by name)'
            elif entry.get('links_coupled', 0) > 0:
                word = f"coupled {entry.get('coupled_mm', 0):.1f} mm, uncoupled {entry.get('uncoupled_mm', 0):.1f}, skew {entry.get('skew_mm', 0):.1f}"
            else:
                word = '; '.join(entry.get('why', [])) or 'fell back'
            is_open = any(net in (p, n) or net in (p.lstrip('/'), n.lstrip('/')) for net in open_nets)
            rows.append((name, stage, ta / 2 + tb / 2, (na + nb) / total if total else 0.0, 'open' if is_open else '', word))
    return rows, unconnected

if __name__ == '__main__':
    for run in sys.argv[1:]:
        rows, unconnected = report(run)
        print(f'### {run} (KiCad unconnected: {unconnected})')
        print('| pair | link | track a line (mm) | parallel share | open | router |')
        print('| --- | --- | ---: | ---: | --- | --- |')
        for name, stage, length, share, is_open, word in rows:
            print(f'| {name} | {stage} | {length:.1f} | {share:.2f} | {is_open} | {word} |')
