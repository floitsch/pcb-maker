# Copyright (C) 2026 Florian Loitsch.
"""A layout's verdict in one line: layouts.py <runs/<tag>/<name>-layout> ..."""
import json, sys, os, re, math, glob
for d in sys.argv[1:]:
    rc = open(d + '.rc').read().strip() if os.path.exists(d + '.rc') else 'no rc'
    try: v = json.load(open(d + '/verdict.json'))
    except Exception: print(d, rc, 'no verdict'); continue
    pcb = glob.glob(d + '/result/*.kicad_pcb')
    vias = length = None
    if pcb:
        s = open(pcb[0]).read()
        vias = len(re.findall(r'\(via\b', s))
        length = round(sum(math.hypot(float(a) - float(c), float(b) - float(e)) for a, b, c, e in re.findall(r'\(segment\s*\(start ([-\d.]+) ([-\d.]+)\)\s*\(end ([-\d.]+) ([-\d.]+)\)', s)))
    try:
        b = json.load(open(d + '/placed/board-placer.json'))
        back = f"{sum(1 for f in b['footprints'] if f['side'] == 'back')} of {len(b['footprints'])} on the back, outline {b['room']['outline_mm'][0]:.1f} x {b['room']['outline_mm'][1]:.1f} mm"
    except Exception: back = ''
    print(f"{d}: {rc}; {v.get('status')}; unconnected {v.get('kicad_unconnected_items')}; new errors {v.get('new_findings_strict') or v.get('new_findings') or {}}; vias {vias}, {length} mm; {back}; {str(v.get('reason'))[:200]}")
