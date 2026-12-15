#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Two tags of layouts side by side, per board: compare.py <scratch> <before> <after>
(the outline, its area over the designer's, the verdict with KiCad's open
items, work seconds; the after side's area over the before side's and
what the compact attempt left), then the sums and medians."""
import json
import statistics
import sys
from pathlib import Path

scratch, before, after = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
boards = json.loads((scratch / "all.json").read_text())
designers = json.loads((scratch / "designers.json").read_text())


def read(tag, name):
    file = scratch / "runs" / tag / f"{name}-default" / "verdict.json"
    if not file.exists():
        return None
    verdict = json.loads(file.read_text())
    sized = verdict.get("sized_outline") or {}
    size = sized.get("size_mm") or (verdict.get("room") or {}).get("outline_mm") or [0, 0]
    return {"size": size, "area": size[0] * size[1], "status": verdict.get("status"),
            "open": verdict.get("kicad_unconnected_items"), "unplaced": len(verdict.get("unplaced") or []),
            "work": verdict.get("work_seconds") or 0, "compact": sized.get("compact", False),
            "attempt": sized.get("compact_attempt"), "vias": (verdict.get("saved_copper") or {}).get("vias")}


def cell(run, designer):
    what = run["status"] if not run["unplaced"] else f"{run['unplaced']} without a place"
    if run["status"] != "complete" and run["open"]:
        what += f", {run['open']} open"
    return f"{run['size'][0]:g} x {run['size'][1]:g} | {run['area'] / designer:.2f} | {what} | {run['work']:.0f}"


print(f"| Board | Parts | {before}: outline mm | / designer | verdict | work s | {after}: outline mm | / designer | verdict | work s "
      "| Area after / before | The compact size |")
print("| --- " * 12 + "|")
rows = []
for name, facts in sorted(boards.items(), key=lambda item: item[1]["parts"]):
    a, b = read(before, name), read(after, name)
    if a is None or b is None:
        print(f"| {name} | {facts['parts']} | {'missing' if a is None else 'run'} | | | | {'missing' if b is None else 'run'} | | | | | |")
        continue
    designer = designers[name]["area"]
    if b["compact"]:
        note = "kept"
    elif b["attempt"]:
        attempt = b["attempt"]
        note = (f"{attempt['size_mm'][0]:g} x {attempt['size_mm'][1]:g} left {attempt['outcome']} "
                f"({attempt['work_seconds']:.0f} s)")
    else:
        note = "not tried (the room's raise sets the size)"
    print(f"| {name} | {facts['parts']} | {cell(a, designer)} | {cell(b, designer)} | {b['area'] / a['area']:.2f} | {note} |")
    rows.append((a, b, designer))
if rows:
    done = lambda side: sum(run[side]["status"] == "complete" for run in rows)
    median = lambda values: statistics.median(values)
    print()
    print(f"complete: {before} {done(0)} of {len(rows)}, {after} {done(1)} of {len(rows)}; "
          f"lost: {sum(a['status'] == 'complete' and b['status'] != 'complete' for a, b, _ in rows)}, "
          f"gained: {sum(a['status'] != 'complete' and b['status'] == 'complete' for a, b, _ in rows)}")
    print(f"area after / before: median {median([b['area'] / a['area'] for a, b, _ in rows]):.2f}, "
          f"sum {sum(b['area'] for _, b, _ in rows) / sum(a['area'] for a, _, _ in rows):.2f}")
    print(f"area / designer, median: {before} {median([a['area'] / d for a, _, d in rows]):.2f}, "
          f"{after} {median([b['area'] / d for _, b, d in rows]):.2f}")
    print(f"work s: {before} sum {sum(a['work'] for a, _, _ in rows):.0f}, median {median([a['work'] for a, _, _ in rows]):.0f}; "
          f"{after} sum {sum(b['work'] for _, b, _ in rows):.0f}, median {median([b['work'] for _, b, _ in rows]):.0f}")
    kept = [(a, b) for a, b, _ in rows if b["compact"]]
    grown = [(a, b) for a, b, _ in rows if b["attempt"]]
    print(f"compact kept on {len(kept)} (work {sum(b['work'] for _, b in kept):.0f} s for {sum(a['work'] for a, _ in kept):.0f}), "
          f"grown on {len(grown)} (work {sum(b['work'] for _, b in grown):.0f} s for {sum(a['work'] for a, _ in grown):.0f}, "
          f"{sum(b['attempt']['work_seconds'] for _, b in grown):.0f} s of it the attempts)")
