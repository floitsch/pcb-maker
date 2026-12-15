#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The arms side by side: arms.py <sides scratch> <tag>...
Per board and arm: parts the tool put on the back, the sides' fill, nets
with pads on both sides, the verdict with KiCad's open items, vias, work."""
import json
import sys
from pathlib import Path

scratch, tags = Path(sys.argv[1]), sys.argv[2:]
pinned = json.loads((scratch / "pinned.json").read_text())


def read(tag, name):
    out = scratch / "runs" / tag / name
    if not (out / "verdict.json").exists() or not (scratch / "runs" / tag / f"{name}.rc").exists():
        return None
    verdict = json.loads((out / "verdict.json").read_text())
    placer = out / "placed/board-placer.json"
    sides = (json.loads(placer.read_text()).get("sides") or {}) if placer.exists() else {}
    room = verdict.get("room") or {}
    return {"back": sides.get("moved_to_back", 0), "fill": room.get("utilization") or [0, 0],
            "both": sides.get("nets_on_both_sides", 0), "status": verdict.get("status"),
            "open": verdict.get("kicad_unconnected_items"), "unplaced": len(verdict.get("unplaced") or []),
            "new": len(verdict.get("new_findings") or []),
            "vias": (verdict.get("saved_copper") or {}).get("vias"), "work": verdict.get("work_seconds") or 0}


def cell(run):
    if run is None:
        return "missing | | | "
    what = run["status"] if not run["unplaced"] else f"{run['unplaced']} without a place"
    if run["status"] != "complete":
        what += f", {run['open']} open, {run['new']} new findings"
    return (f"{run['back']} | {run['fill'][0] * 100:.0f} / {run['fill'][1] * 100:.0f} %, {run['both']} | {what} | "
            f"{run['vias']}, {run['work']:.0f}")


print("| Board | Outline mm | " + " | ".join(f"{tag}: back | front / back, nets on both | verdict | vias, work s" for tag in tags) + " |")
print("| --- " * (2 + 4 * len(tags)) + "|")
totals = {tag: [0, 0, 0, 0.0] for tag in tags}
for name, facts in pinned.items():
    runs = [read(tag, name) for tag in tags]
    if all(run is None for run in runs):
        continue
    print(f"| {name} | {facts['size'][0]:g} x {facts['size'][1]:g} | " + " | ".join(cell(run) for run in runs) + " |")
    for tag, run in zip(tags, runs):
        if run:
            totals[tag][0] += 1
            totals[tag][1] += run["status"] == "complete"
            totals[tag][2] += run["back"]
            totals[tag][3] += run["work"]
print()
for tag, (count, complete, back, work) in totals.items():
    print(f"{tag}: {complete} of {count} complete, {back} parts on the back, work {work:.0f} s")
