# Copyright (C) 2026 Florian Loitsch.
"""Per board, what a schematic's start counts that the designer's board
does not have on its fuller side: table2.py <dir-main-model> <dir> <board>..."""
import json, sys
d0, d1 = sys.argv[1], sys.argv[2]
print("| Board | All parts on the front, with spacing | The largest body | Bodies on the designer's other side | Bodies beyond the outline | room.utilization as placed (front, back) |")
print("| --- | --- | --- | --- | --- | --- |")
for b in sys.argv[3:]:
    a = json.load(open(f'{d0}/{b}.json')); d = json.load(open(f'{d1}/{b}.json'))
    o = d['outline_mm2']; sp = d['spacing_mm']; band = d['sides'][0]['edge_band_mm2']
    area = lambda p: p['body_mm'][0] * p['body_mm'][1]
    allsp = sum((p['body_mm'][0] + sp) * (p['body_mm'][1] + sp) for p in a['parts'])
    side = 0 if a['room']['utilization'][0] >= a['room']['utilization'][1] else 1
    other = 'front' if side else 'back'
    back = sum(area(p) for p in a['parts'] if p['side'] == other)
    over = sum(p['over_edge_mm2'] for p in d['parts'])
    big = max(a['parts'], key=area)
    print(f"| {b} | {100 * allsp / (o - band):.0f} % | {big['reference']}, {big['body_mm'][0]:.1f} x {big['body_mm'][1]:.1f} mm, {100 * area(big) / o:.0f} %{', held' if big['held'] else ''}{', on the ' + big['side'] if big['side'] != 'front' else ''} | {back:.0f} mm2, {100 * back / o:.0f} % | {over:.0f} mm2, {100 * over / o:.0f} % | {100 * a['room']['utilization'][0]:.0f} %, {100 * a['room']['utilization'][1]:.0f} % |")
