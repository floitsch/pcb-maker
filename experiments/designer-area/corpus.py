# Copyright (C) 2026 Florian Loitsch.
"""The area census over the benchmark's designer boards with two binaries,
and what differs between them per footprint (body, hollow) and in the room:
corpus.py <binary-before> <binary-after> <out-dir> [--jobs N]"""
import json, subprocess, sys, pathlib, concurrent.futures
ROOT = pathlib.Path('/home/flo/programming/pcb-maker')
before, after, out = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
jobs = int(sys.argv[sys.argv.index('--jobs') + 1]) if '--jobs' in sys.argv else 6
tasks = json.load(open(ROOT / 'benchmarks/agent-tasks/tasks/v7/tasks.json'))
tasks = tasks['tasks'] if isinstance(tasks, dict) else tasks
seen = {}
for t in tasks:
    seen.setdefault((t['directory'], t['board_id']), t['name'])
def run(item):
    (directory, board), name = item
    res = {}
    for tag, binary in (('before', before), ('after', after)):
        o = out / tag / f'{name}.json'
        o.parent.mkdir(parents=True, exist_ok=True)
        if not o.exists():
            subprocess.run([binary, 'area-kicad-board', directory, board, str(o)], capture_output=True, timeout=1200,
                           env={'RAYON_NUM_THREADS': '1', 'PATH': '/usr/bin:/bin', 'HOME': str(pathlib.Path.home())})
        try: res[tag] = json.load(open(o))
        except Exception: res[tag] = None
    return name, res
changed = 0; total = 0
with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
    for name, res in pool.map(run, seen.items()):
        a, b = res['before'], res['after']
        if a is None or b is None:
            print(f'{name}: no report ({"before" if a is None else ""} {"after" if b is None else ""})'); continue
        total += 1
        pa = {(p['reference'], i): p for i, p in enumerate(a['parts'])}
        pb = {(p['reference'], i): p for i, p in enumerate(b['parts'])}
        diffs = []
        for k, p in pa.items():
            q = pb.get(k)
            if q is None: diffs.append(f'{k[0]} gone'); continue
            if p['hollow'] != q['hollow'] or any(abs(x - y) > 1e-6 for x, y in zip(p['body_mm'], q['body_mm'])):
                diffs.append(f"{k[0]} ({'held' if p['held'] else 'movable'}, {p['pads']} pads) body {p['body_mm'][0]:.1f} x {p['body_mm'][1]:.1f} hollow {p['hollow']} -> {q['body_mm'][0]:.1f} x {q['body_mm'][1]:.1f} hollow {q['hollow']}")
        if diffs or a['room']['utilization'] != b['room']['utilization']:
            changed += 1
            print(f"{name}: room {a['room']['utilization']} -> {b['room']['utilization']}; " + '; '.join(diffs[:8]) + (f' ... {len(diffs)} parts' if len(diffs) > 8 else ''))
print(f'{changed} of {total} boards differ')
