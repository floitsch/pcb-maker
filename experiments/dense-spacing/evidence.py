#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Room between and around dense parts, our placements against the designers'.

    evidence.py NIGHT-DIR OUT.json [--only NAME...]
    evidence.py --runs OUT.json DESIGNER-DIR RUN-DIR...

Per board of NIGHT-DIR/sweep with a board under NIGHT-DIR/designer: the dense
parts (at least 16 pads on signal nets, a signal net being one with pads on 2
to 8 footprints), per part its escape width e = N * pitch / (4 * layers) (a
side's quarter of the escapes laid side by side over the copper layers), the
free share of the ring of width e (and of 2 mm) around its pad box on its
side, and per pair of dense parts the gap between the pad boxes against
e_a + e_b; ours (layout/result) and the designer's (placed), and the open
pads of the part in our result. With --runs: the task directories of run.py
outputs (judge.sh's) against DESIGNER-DIR/<task>/placed, keyed RUN/TASK.
docs/experiments/dense-spacing.md.
"""
import json, math, re, sys
from collections import Counter, defaultdict
from multiprocessing import Pool
from pathlib import Path

TOKEN = re.compile(r'\(|\)|"(?:\\.|[^"\\])*"|[^\s()]+')


def parse(text):
    stack = [[]]
    for token in TOKEN.findall(text):
        if token == '(':
            stack.append([])
        elif token == ')':
            done = stack.pop()
            stack[-1].append(done)
        elif token[0] == '"':
            stack[-1].append(token[1:-1])
        else:
            stack[-1].append(token)
    return stack[0][0]


def child(node, name):
    for item in node:
        if isinstance(item, list) and item and item[0] == name:
            return item
    return None


def children(node, name):
    return [item for item in node if isinstance(item, list) and item and item[0] == name]


def rotate(x, y, degrees):
    # KiCad: a positive angle is counter-clockwise on screen with y down.
    a = math.radians(degrees)
    return x * math.cos(a) + y * math.sin(a), -x * math.sin(a) + y * math.cos(a)


def net_name(node, numbered):
    if node is None or len(node) < 2: return ''
    if len(node) > 2: return node[2]
    if re.fullmatch(r'\d+', node[1]) and int(node[1]) in numbered: return numbered[int(node[1])]
    return node[1]


def load(path):
    root = parse(open(path, errors='replace').read())
    numbered = {int(n[1]): n[2] for n in children(root, 'net') if len(n) > 2}
    layers = sum(1 for l in child(root, 'layers')[1:] if isinstance(l, list) and len(l) > 1 and str(l[1]).endswith('.Cu'))
    xs, ys = [], []
    for kind in ('gr_line', 'gr_rect', 'gr_arc', 'gr_poly', 'gr_circle'):
        for g in children(root, kind):
            layer = child(g, 'layer')
            if not layer or layer[1] != 'Edge.Cuts': continue
            for key in ('start', 'end', 'mid', 'center'):
                c = child(g, key)
                if c: xs.append(float(c[1])); ys.append(float(c[2]))
            pts = child(g, 'pts')
            if pts:
                for c in children(pts, 'xy'): xs.append(float(c[1])); ys.append(float(c[2]))
    out = []
    for f in children(root, 'footprint'):
        at = child(f, 'at'); fx, fy = float(at[1]), float(at[2]); fr = float(at[3]) if len(at) > 3 else 0.0
        ref = next((p[2] for p in children(f, 'property') if p[1] == 'Reference'), None)
        if ref is None: ref = next((p[2] for p in children(f, 'fp_text') if p[1] == 'reference'), None)
        uuid = child(f, 'uuid') or child(f, 'tstamp')
        pads = []
        for p in children(f, 'pad'):
            pat = child(p, 'at'); px, py = float(pat[1]), float(pat[2]); pr = float(pat[3]) if len(pat) > 3 else 0.0
            rx, ry = rotate(px, py, fr)
            size = child(p, 'size'); w, h = float(size[1]), float(size[2])
            if round(pr) % 180 == 90: w, h = h, w
            elif round(pr) % 90 != 0: w = h = max(w, h)
            pads.append(dict(name=p[1], kind=p[2], x=fx + rx, y=fy + ry, w=w, h=h, net=net_name(child(p, 'net'), numbered)))
        if not pads: continue
        box = (min(p['x'] - p['w'] / 2 for p in pads), min(p['y'] - p['h'] / 2 for p in pads),
               max(p['x'] + p['w'] / 2 for p in pads), max(p['y'] + p['h'] / 2 for p in pads))
        through = any(p['kind'] == 'thru_hole' for p in pads)
        out.append(dict(ref=ref, uuid=uuid[1] if uuid else None, layer=child(f, 'layer')[1], pads=pads, box=box, through=through))
    outline = (min(xs), min(ys), max(xs), max(ys)) if xs else None
    return out, layers, outline


def gap(a, b):
    dx = max(a[0] - b[2], b[0] - a[2], 0.0); dy = max(a[1] - b[3], b[1] - a[3], 0.0)
    return math.hypot(dx, dy)


def free_share(part, parts, outline, width, cell=0.2):
    """The share of the ring of `width` around the part's pad box that is on the board and off other parts' pad boxes."""
    x0, y0, x1, y1 = part['box']
    others = [q['box'] for q in parts if q is not part and (q['layer'] == part['layer'] or q['through'])
              and gap(q['box'], part['box']) < width]
    total = free = 0
    nx = int(math.ceil((x1 - x0 + 2 * width) / cell)); ny = int(math.ceil((y1 - y0 + 2 * width) / cell))
    for i in range(nx):
        x = x0 - width + (i + 0.5) * cell
        for j in range(ny):
            y = y0 - width + (j + 0.5) * cell
            if x0 <= x <= x1 and y0 <= y <= y1: continue
            total += 1
            if outline and not (outline[0] <= x <= outline[2] and outline[1] <= y <= outline[3]): continue
            if any(b[0] <= x <= b[2] and b[1] <= y <= b[3] for b in others): continue
            free += 1
    return free / total if total else 1.0


def signal_counts(parts):
    on = defaultdict(set)
    for i, f in enumerate(parts):
        for p in f['pads']:
            if p['net'] and not p['net'].startswith('unconnected'): on[p['net']].add(i)
    signal = {n for n, fs in on.items() if 2 <= len(fs) <= 8}
    return [sum(1 for p in f['pads'] if p['net'] in signal) for f in parts]


def board(arg):
    night, name = arg
    try:
        if isinstance(night, tuple):
            return name, measure_dirs(Path(night[0]), Path(night[1]), None)
        return name, measure(Path(night), name)
    except Exception as error:
        return name, dict(error=repr(error)[:200])


def measure(night, name):
    return measure_dirs(night / 'sweep' / name / 'layout' / 'result', night / 'designer' / name / 'placed',
                        night / 'designer' / name / 'route' / 'board-router.json')


def measure_dirs(ours_dir, theirs_dir, theirs_route):
    ours_board = next(iter(ours_dir.glob('*.kicad_pcb')), None); theirs_board = next(iter(theirs_dir.glob('*.kicad_pcb')), None)
    if ours_board is None or theirs_board is None: return None
    router = json.load(open(ours_dir / 'board-router.json'))
    placer = json.load(open(ours_dir / 'board-placer.json'))
    fixed = {f['uuid']: f['fixed'] for f in placer['footprints']}
    track = router['rules']['narrowest_track_mm']; clearance = router['rules']['minimums']['clearance_mm']
    try:
        classes = json.load(open(next(iter(ours_dir.glob('*.kicad_pro')))))['net_settings']['classes']
        default = next((c for c in classes if c.get('name') == 'Default'), classes[0])
        track = default.get('track_width') or track; clearance = default.get('clearance') or clearance
    except Exception:
        pass
    pitch = track + clearance
    designer_open = None
    if theirs_route is not None and theirs_route.exists():
        designer_open = (json.load(open(theirs_route)).get('native') or {}).get('selected_net_unconnected_items')
    open_pads = Counter()
    for n in router['nets']:
        for o in n.get('open', []):
            for pad in o.get('pads', []): open_pads[pad.split('.')[0]] += 1
    sides = {}
    for label, path in (('ours', ours_board), ('designer', theirs_board)):
        parts, layers, outline = load(path)
        counts = signal_counts(parts)
        sides[label] = (parts, layers, outline, counts)
    parts, layers, outline, counts = sides['ours']
    theirs = {f['uuid']: f for f in sides['designer'][0]}
    refs = Counter(f['ref'] for f in parts)
    dense = []
    for f, n in zip(parts, counts):
        if n < 16 or f['uuid'] not in theirs: continue
        f['n'] = n; f['e'] = n * pitch / (4 * layers); dense.append(f)
    out = dict(layers=layers, pitch=pitch, unconnected=(router.get('native') or {}).get('selected_net_unconnected_items'),
               designer_unconnected=designer_open, open_pads=sum(open_pads.values()), parts=[], pairs=[],
               copies=max(refs.values()) if refs else 1)
    for f in dense:
        g = theirs[f['uuid']]
        row = dict(ref=f['ref'], n=f['n'], pads=len(f['pads']), e=f['e'], fixed=bool(fixed.get(f['uuid'])),
                   size=(f['box'][2] - f['box'][0], f['box'][3] - f['box'][1]),
                   open=open_pads[f['ref']] / refs[f['ref']])
        for label, part, (all_parts, _, line, _) in (('ours', f, sides['ours']), ('designer', g, sides['designer'])):
            row[label] = dict(free_e=free_share(part, all_parts, line, max(f['e'], 0.4)), free_2=free_share(part, all_parts, line, 2.0),
                              nearest=min((gap(part['box'], q['box']) for q in all_parts if q is not part and (q['layer'] == part['layer'] or q['through'])), default=99.0))
        out['parts'].append(row)
    for i, a in enumerate(dense):
        for b in dense[i + 1:]:
            if fixed.get(a['uuid']) and fixed.get(b['uuid']): continue
            ga = gap(a['box'], b['box']); gb = gap(theirs[a['uuid']]['box'], theirs[b['uuid']]['box'])
            if min(ga, gb) > 4 * (a['e'] + b['e']) + 10: continue
            out['pairs'].append(dict(a=a['ref'], b=b['ref'], need=a['e'] + b['e'], ours=ga, designer=gb,
                                     same_side=a['layer'] == b['layer'],
                                     open=open_pads[a['ref']] / refs[a['ref']] + open_pads[b['ref']] / refs[b['ref']]))
    return out


def main():
    night = sys.argv[1]; target = sys.argv[2]
    if night == '--runs':
        # evidence.py --runs OUT.json DESIGNER-DIR RUN-DIR...: every task directory of the runs against the designer's board of its name
        designer = Path(sys.argv[3]); jobs = []
        for run in sys.argv[4:]:
            for task in sorted(Path(run).iterdir()):
                if (task / 'layout' / 'result').is_dir() and (designer / task.name / 'placed').is_dir():
                    jobs.append(((str(task / 'layout' / 'result'), str(designer / task.name / 'placed')), f"{Path(run).name}/{task.name}"))
        with Pool(8) as pool:
            results = dict(pool.map(board, jobs, chunksize=1))
        json.dump(results, open(target, 'w'), indent=1)
        print(len(results), 'runs;', sum(1 for r in results.values() if r and 'error' in r), 'errors')
        return
    only = sys.argv[4:] if len(sys.argv) > 3 and sys.argv[3] == '--only' else None
    names = sorted(p.name for p in (Path(night) / 'sweep').iterdir() if p.is_dir() and (only is None or p.name in only))
    with Pool(8) as pool:
        results = dict(pool.map(board, [(night, n) for n in names], chunksize=1))
    json.dump(results, open(target, 'w'), indent=1)
    print(len(results), 'boards;', sum(1 for r in results.values() if r and 'error' in r), 'errors;',
          sum(1 for r in results.values() if r and r.get('parts')), 'with dense parts')
    for n, r in results.items():
        if r and 'error' in r: print(n, r['error'])


if __name__ == '__main__':
    main()
