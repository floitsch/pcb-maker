#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The designers' placements by the placer's model at its last level
(legality.sh): legsum.py <tag> [--parts]. Per board the movable parts
illegal at the last level by cause; with --parts each part's conflicts."""
import collections
import json
import sys
from pathlib import Path

S = Path("/home/flo/programming/pcb-maker/build/scratch/outline-fit")
tag = sys.argv[1]
boards = json.loads((S / "in/boards.json").read_text())
total = collections.Counter()
on_boards = collections.Counter()
illegal_boards = 0
for name in boards:
    path = S / "legality" / tag / f"{name}.json"
    if not path.exists():
        print(f"| {name} | no report |")
        continue
    report = json.loads(path.read_text())
    last = report["levels"][-1]
    causes = collections.Counter()
    lines = []
    for part in report["parts"]:
        if last["index"] not in part["illegal_levels"]:
            continue
        kinds = sorted({conflict["cause"] + (" (fixed)" if conflict["other_fixed"] and conflict.get("edge_gap_mm") is None else "") for conflict in part["conflicts"]})
        causes[kinds[0] if kinds else "?"] += 1
        lines.append("    " + part["label"] + " " + part["side"] + ": " + "; ".join(
            f"{c['other']}: {c['cause']} [court {c.get('courtyard_gap_mm')}, body {c.get('body_gap_mm')}, pad {c.get('pad_gap_mm')}, edge {c.get('edge_gap_mm')}]"
            for c in part["conflicts"])[:600])
    total.update(causes)
    on_boards.update(causes.keys())
    illegal_boards += bool(causes)
    print(f"| {name} | {report['movable']} | {last['illegal']} | " + "; ".join(f"{n} {c}" for c, n in causes.most_common()) + " |")
    if "--parts" in sys.argv:
        print("\n".join(lines))
print(f"boards with an illegal part at the last level: {illegal_boards}")
for cause, count in total.most_common():
    print(f"{count} parts on {on_boards[cause]} boards: {cause}")
