# Copyright (C) 2026 Florian Loitsch.
"""The place checks of the trial's boards with two binaries side by side:
evidence.py <tag-before> <tag-after> [<tag-after-2> ...] (runs/<tag>/<board>-<path>)"""
import json, sys, os, glob, filecmp
before, afters = sys.argv[1], sys.argv[2:]
def cell(tag, name):
    rc = f'runs/{tag}/{name}.rc'
    if not os.path.exists(rc): return None
    line = open(rc).read().split()
    code, wall = line[1], line[3]
    try: d = json.load(open(f'runs/{tag}/{name}/board-placer.json'))
    except Exception: return f'exit {code}, no report ({wall} s)'
    without = sorted(set(d['unplaced']) | set(d['illegal']))
    back = sum(1 for f in d['footprints'] if f['side'] == 'back')
    moved = len(d.get('back_side_assignments') or [])
    missed = sum(1 for c in d.get('constraints', []) if not c['satisfied'])
    text = 'pass' if code == '0' else f'exit {code}'
    if without: text += f", {len(without)} without a place ({', '.join(without)})"
    if missed: text += f', {missed} constraints missed'
    text += f', {back} of {len(d["footprints"])} on the back'
    if moved: text += f' ({moved} by the tool)'
    return text + f', {wall} s'
def same(name):
    a = glob.glob(f'runs/{before}/{name}/*.kicad_pcb')
    for t in afters:
        b = glob.glob(f'runs/{t}/{name}/*.kicad_pcb')
        if a and b:
            return 'identical' if filecmp.cmp(a[0], b[0], shallow=False) else 'differs'
    return 'not both run'
print(f'| Board, path | main | this branch | Placed board |')
print('| --- | --- | --- | --- |')
for b in 'nrfmicro irtoy otterpill diybms upduino xesc bp6 duel kolibri'.split():
    for p in ('a', 'c', 't5'):
        name = f'{b}-{p}'
        a = cell(before, name)
        after = next((c for c in (cell(t, name) for t in afters) if c), None)
        if a is None and after is None: continue
        print(f"| {b} {p.upper() if p != 't5' else '(trial 5)'} | {a or 'not run'} | {after or 'not run'} | {same(name)} |")
