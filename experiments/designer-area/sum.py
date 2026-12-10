# Copyright (C) 2026 Florian Loitsch.
"""Place check summary of runs/<tag>: sum.py <tag>..."""
import json, sys, glob, os, re
for tag in sys.argv[1:]:
    print(f"== {tag}")
    for rc in sorted(glob.glob(f'runs/{tag}/*.rc')):
        name = os.path.basename(rc)[:-3]
        line = open(rc).read().strip()
        try:
            d = json.load(open(f'runs/{tag}/{name}/board-placer.json'))
        except Exception as e:
            print(name, line, 'no report'); continue
        fps = d['footprints']
        back = sum(1 for f in fps if f['side'] == 'back')
        moved = len(d.get('back_side_assignments') or [])
        un = d['unplaced']; il = d['illegal']
        missed = [c for c in d.get('constraints', []) if not c['satisfied']]
        r = d['room']
        fit = r.get('fitted_outline')
        print(f"{name:12s} {line:26s} parts {len(fps):3d} no place {len(set(un) | set(il)):3d} back {back:3d} (moved by the tool {moved:3d}) constraints missed {len(missed):2d} room {r['utilization']} fitted {fit and fit['size_mm']}")
