# Copyright (C) 2026 Florian Loitsch.
"""Scans boards for footprints without a courtyard that are excluded from
the BOM and have pads in rows: how many, and how many hold another
footprint's origin inside their pads' box."""
import re, sys, glob, math, collections
def blocks(s):
    out = []
    for m in re.finditer(r'\n\s*\((?:footprint|module) ', s):
        i = m.start() + m.group(0).index('(')
        depth = 0
        j = i
        instr = False
        while j < len(s):
            c = s[j]
            if instr:
                if c == '\\': j += 1
                elif c == '"': instr = False
            elif c == '"': instr = True
            elif c == '(': depth += 1
            elif c == ')':
                depth -= 1
                if depth == 0: break
            j += 1
        out.append(s[i:j + 1])
    return out
tot = collections.Counter()
rows = []
for f in sys.argv[1:]:
    try: s = open(f, errors='ignore').read()
    except Exception: continue
    if len(s) > 30_000_000: continue
    fps = []
    for b in blocks(s):
        at = re.search(r'\(at ([-\d.]+) ([-\d.]+)(?: ([-\d.]+))?\)', b)
        if not at: continue
        x, y, a = float(at.group(1)), float(at.group(2)), float(at.group(3) or 0)
        pads = [(float(p[0]), float(p[1])) for p in re.findall(r'\(pad "?[^\s"]*"? \w+ \w+\s*(?:locked\s*)?\(at ([-\d.]+) ([-\d.]+)', b)]
        attr = re.search(r'\(attr ([^)]*)\)', b)
        nm = re.match(r"\((?:footprint|module) \"?([^\s\"]+)", b); name = nm.group(1) if nm else "?"
        ref = re.search(r'(?:fp_text reference|property "Reference") "?([^\s"]+)', b)
        fps.append(dict(x=x, y=y, a=a, pads=pads, bom=bool(attr and 'exclude_from_bom' in attr.group(1)),
                        crt='.CrtYd' in b, name=name, ref=ref.group(1) if ref else '?', layer='B' if re.search(r'\(layer "?B\.Cu', b[:300]) else 'F'))
    for fp in fps:
        if fp['crt'] or len(fp['pads']) < 6: continue
        tot['courtless>=6pads'] += 1
        if not fp['bom']: continue
        tot['  excluded from bom'] += 1
        xs = [p[0] for p in fp['pads']]; ys = [p[1] for p in fp['pads']]
        box = (min(xs), min(ys), max(xs), max(ys))
        r = math.radians(fp['a'])
        inside = 0
        for o in fps:
            if o is fp: continue
            dx, dy = o['x'] - fp['x'], o['y'] - fp['y']
            lx = dx * math.cos(r) - dy * math.sin(r); ly = dx * math.sin(r) + dy * math.cos(r)
            if box[0] + 0.5 < lx < box[2] - 0.5 and box[1] + 0.5 < ly < box[3] - 0.5 and o['pads']:
                inside += 1
        rows.append((f.split('/')[-2][:40], fp['ref'], fp['name'][:40], len(fp['pads']), round(box[2]-box[0],1), round(box[3]-box[1],1), inside))
        if inside: tot['    with footprints inside its pads box'] += 1
for k, v in tot.items(): print(k, v)
for r in rows: print(r)
