# Copyright (C) 2026 Florian Loitsch.
"""The side choice on the tasks' prepared boards with two binaries: how
many parts each sends to the back (the line `prepare_board` prints):
sides.py <binary-before> <binary-after> <run.py output>"""
import json, subprocess, sys, pathlib, re, tempfile
ROOT = pathlib.Path('/home/flo/programming/pcb-maker')
before, after, sources = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
tasks = json.load(open(ROOT / 'benchmarks/agent-tasks/tasks/v7/tasks.json'))
tasks = tasks['tasks'] if isinstance(tasks, dict) else tasks
tmp = pathlib.Path(tempfile.mkdtemp())
(tmp / 'placer.json').write_text('{"constraints": "constraints.json"}')
ran = chose = differ = 0
for t in tasks:
    source = sources / t['name'] / 'source'
    if not (source / 'constraints.json').exists(): continue
    counts = []
    for binary in (before, after):
        done = subprocess.run([binary, 'area-kicad-board', str(source), t['board_id'], str(tmp / 'out.json'), '--placer', str(tmp / 'placer.json')],
                              capture_output=True, text=True, timeout=1200, env={'RAYON_NUM_THREADS': '1', 'PATH': '/usr/bin:/bin'})
        m = re.search(r'selected the back side for (\d+) SMD', done.stderr)
        counts.append(int(m.group(1)) if m else 0)
    ran += 1; chose += counts[0] > 0 or counts[1] > 0
    if counts[0] != counts[1]:
        differ += 1
        print(f"{t['name']}: {counts[0]} -> {counts[1]}")
print(f'{ran} boards, the tool chooses sides on {chose}, {differ} with another count')
