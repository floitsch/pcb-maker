# Copyright (C) 2026 Florian Loitsch.
"""The breakdown table of docs/experiments/designer-area.md from the area
census reports: table.py <dir> <board>..."""
import json, sys
d0 = sys.argv[1]
print("| Board | Outline mm2 | Edge band | Held parts | Movable: pads | tight body | body | + clearance | + spacing | on the grid | room.utilization as placed | All parts on the front, with spacing (a schematic's start) | The same, bodies alone |")
print("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |")
tot = None
for b in sys.argv[2:]:
    d = json.load(open(f'{d0}/{b}.json'))
    o = d['outline_mm2']
    # The fuller side as the room counts it.
    side = 0 if d['room']['utilization'][0] >= d['room']['utilization'][1] else 1
    s = d['sides'][side]
    sp = d['spacing_mm']
    band = s['edge_band_mm2']
    allsp = sum((p['body_mm'][0] + sp) * (p['body_mm'][1] + sp) for p in d['parts'])
    allb = sum(p['body_mm'][0] * p['body_mm'][1] for p in d['parts'])
    pc = lambda v: f"{100 * v / o:.0f} %"
    name = b + (" (back)" if side else "")
    print(f"| {name} | {o:.0f} | {pc(band)} | {pc(s['held_mm2'])} | {pc(s['pads_mm2'])} | {pc(s['tight_mm2'])} | {pc(s['body_mm2'])} | {pc(s['body_clearance_mm2'])} | {pc(s['body_spacing_mm2'])} | {pc(s['body_grid_mm2'])} | {100 * d['room']['utilization'][side]:.0f} % | {100 * allsp / (o - band):.0f} % | {100 * allb / o:.0f} % |")
    row = [s['body_mm2'], s['body_clearance_mm2'], s['body_spacing_mm2'], s['body_grid_mm2'], s['tight_mm2'], s['pads_mm2']]
    tot = row if tot is None else [a + b for a, b in zip(tot, row)]
print(f"\nsummed over the boards, movable parts of the fuller side: body {tot[0]:.0f} mm2 = 1; pads {tot[5]/tot[0]:.2f}, tight {tot[4]/tot[0]:.2f}, + clearance {tot[1]/tot[0]:.2f}, + spacing {tot[2]/tot[0]:.2f}, on the grid {tot[3]/tot[0]:.2f}")
