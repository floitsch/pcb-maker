# Copyright (C) 2026 Florian Loitsch.
"""Pools the area census reports (<dir>/<board>.json): the gap from each
movable part's body to the nearest other body on its side, by pair kind."""
import json, sys, collections
d0 = sys.argv[1]
boards = sys.argv[2:]
pool = collections.defaultdict(list)
kinds = {}
def q(v, x):
    v = sorted(v)
    return v[round(x * (len(v) - 1))] if v else float('nan')
print("board clearance | pair: n, overlap, <clearance (touching), <0.5, p10 p25 p50 p75")
for b in boards:
    d = json.load(open(f'{d0}/{b}.json'))
    parts = {p['reference']: p for p in d['parts']}
    c = d['clearance_mm']
    per = collections.defaultdict(list)
    for p in d['parts']:
        if p['held'] or p.get('gap_mm') is None or p['hollow']:
            continue
        o = parts.get(p['nearest'])
        if o is None or p['angle'] % 90 or o['angle'] % 90:
            continue
        k = '-'.join(sorted([p['kind'], o['kind']]))
        per[k].append(p['gap_mm'])
        pool[k].append((p['gap_mm'], c))
    for k, v in sorted(per.items()):
        print(f"{b:12s} {c:.3f} | {k:12s} n {len(v):3d} overlap {sum(g < -0.005 for g in v):3d} touch {sum(-0.005 <= g < c - 0.005 for g in v):3d} under0.5 {sum(g < 0.495 for g in v):3d} | {q(v,.1):6.2f} {q(v,.25):6.2f} {q(v,.5):6.2f} {q(v,.75):6.2f}")
print("pooled")
for k, v in sorted(pool.items()):
    g = [x for x, _ in v]
    n = len(g)
    print(f"{k:12s} n {n:4d} overlap {sum(x < -0.005 for x in g)/n:5.0%} under clearance {sum(-0.005 <= x < c - 0.005 for x, c in v)/n:5.0%} clearance..0.5 {sum(c - 0.005 <= x < 0.495 for x, c in v)/n:5.0%} >=0.5 {sum(x >= 0.495 for x in g)/n:5.0%} | p10 {q(g,.1):.2f} p25 {q(g,.25):.2f} p50 {q(g,.5):.2f} p75 {q(g,.75):.2f} p90 {q(g,.9):.2f}")
