# Copyright (C) 2026 Florian Loitsch.
"""The short tier's direct runs side by side (run in the scratch directory): shortsum.py <tag-a> <tag-b>"""
import json, sys, glob, os, re, math, hashlib
def board(path):
    try: s = open(path).read()
    except Exception: return None, None
    vias = len(re.findall(r'\(via\b', s))
    length = 0.0
    for m in re.finditer(r'\(segment\s*\(start ([-\d.]+) ([-\d.]+)\)\s*\(end ([-\d.]+) ([-\d.]+)\)', s):
        x0, y0, x1, y1 = map(float, m.groups())
        length += math.hypot(x1 - x0, y1 - y0)
    return vias, round(length)
def row(tag, task):
    d = f'short/{tag}/{task}'
    try: v = json.load(open(f'{d}/verdict.json'))
    except Exception: return None
    pcb = glob.glob(f'{d}/result/*.kicad_pcb')
    vias, length = board(pcb[0]) if pcb else (None, None)
    new = v.get('new_findings_strict') or v.get('new_findings') or {}
    digest = hashlib.sha256(open(pcb[0], 'rb').read()).hexdigest()[:12] if pcb else None
    return dict(digest=digest, status=v.get('status'), exit=v.get('exit_code'), open=v.get('kicad_unconnected_items'),
                unplaced=len(v.get('unplaced') or []), new=sum(new.values()) if isinstance(new, dict) else new, vias=vias, length=length,
                rc=open(f'{d}.rc').read().strip() if os.path.exists(f'{d}.rc') else '')
a, b = sys.argv[1], sys.argv[2]
tasks = sorted({os.path.basename(p)[:-3] for t in (a, b) for p in glob.glob(f'short/{t}/*.rc')})
print(f"| Board | {a}: verdict, open, new errors, vias, mm | {b}: verdict, open, new errors, vias, mm | Routed board |")
print("| --- | --- | --- | --- |")
tot = {a: [0, 0, 0, 0], b: [0, 0, 0, 0]}
for task in tasks:
    cells = []; digests = []
    for t in (a, b):
        r = row(t, task)
        digests.append(r and r['digest'])
        if r is None: cells.append('no verdict'); continue
        cells.append(f"{r['status']}, {r['open']}, {r['new']}, {r['vias']}, {r['length']}")
        tot[t][0] += r['status'] == 'complete'; tot[t][1] += r['open'] or 0; tot[t][2] += r['vias'] or 0; tot[t][3] += r['length'] or 0
    same = 'not both run' if None in digests else ('identical' if digests[0] == digests[1] else 'differs')
    print(f"| {task} | {cells[0]} | {cells[1]} | {same} |")
print(f"| sum | {tot[a][0]} complete, {tot[a][1]} open, {tot[a][2]} vias, {tot[a][3]} mm | {tot[b][0]} complete, {tot[b][1]} open, {tot[b][2]} vias, {tot[b][3]} mm | |")
