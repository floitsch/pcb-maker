#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The layouts of one tag as a table: table.py <scratch> <tag> [binary]
(the binary computes the designers' outlines once, into designers.json).
Per board and factor: the outline, its area over the parts' area with
spacing and over the designer's, parts on the back, the verdict, open
connections, vias, track mm, work and wall seconds."""
import json
import re
import subprocess
import sys
from pathlib import Path

scratch, tag = Path(sys.argv[1]), sys.argv[2]
boards = json.loads((scratch / "all.json").read_text())
designers_file = scratch / "designers.json"
designers = json.loads(designers_file.read_text()) if designers_file.exists() else {}
if len(sys.argv) > 3:
    for name, facts in boards.items():
        if name in designers:
            continue
        designer = Path(facts["designer"])
        out = subprocess.run([sys.argv[3], "describe-kicad-board", str(designer.parent), designer.stem],
                             capture_output=True, text=True)
        if out.returncode != 0:
            continue
        outline = json.loads(out.stdout)["outline"]
        points = outline.get("points") or []
        area = abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(points, points[1:] + points[:1]))) / 2
        designers[name] = {"width": round(outline["width"], 1), "height": round(outline["height"], 1),
                           "area": round(area or outline["width"] * outline["height"], 1)}
    designers_file.write_text(json.dumps(designers, indent=1))


def row(name, factor):
    base = scratch / "runs" / tag / f"{name}-{factor}"
    rc = Path(f"{base}.rc")
    if not rc.exists():
        return None
    exit_code, wall = rc.read_text().split()[1], rc.read_text().split()[3]
    verdict_file = base / "verdict.json"
    if not verdict_file.exists():
        return f"| {name} | {factor} | | | | | | exit {exit_code}, no verdict | | | | | {wall} |"
    verdict = json.loads(verdict_file.read_text())
    sized = verdict.get("sized_outline") or {}
    size = sized.get("size_mm") or (verdict.get("room") or {}).get("outline_mm") or [0, 0]
    area = size[0] * size[1]
    parts = sized.get("parts_mm2") or 0
    designer = designers.get(name, {}).get("area")
    copper = verdict.get("saved_copper") or {}
    back = ""
    placer = base / "placed/board-placer.json"
    if placer.exists():
        report = json.loads(placer.read_text())
        sides = report.get("sides") or {}
        back = sides.get("moved_to_back", "")
        back = len(back) if isinstance(back, list) else back
    unplaced = len(verdict.get("unplaced") or [])
    status = verdict.get("status")
    what = status if not unplaced else f"{unplaced} without a place"
    first = ""
    out = Path(f"{base}.out")
    if out.exists():
        found = re.search(r"first route [0-9.]+s: (\d+) open", out.read_text())
        first = found.group(1) if found else ""
    attempt = sized.get("compact_attempt")
    tried = ""
    if sized.get("compact"):
        tried = "the compact size"
    elif attempt:
        tried = (f"the designers' size after {attempt['size_mm'][0]:g} x {attempt['size_mm'][1]:g}: "
                 f"{attempt['outcome']} ({attempt['work_seconds']:.0f} s)")
    return (f"| {name} | {factor} | {size[0]:g} x {size[1]:g} | {area / parts if parts else 0:.2f} | "
            f"{area / designer if designer else 0:.2f} | {back} | {first} | {what} | "
            f"{verdict.get('kicad_unconnected_items', verdict.get('open_connections'))} | {copper.get('vias', '')} | "
            f"{copper.get('track_length_mm', 0):.0f} | {verdict.get('work_seconds') or 0:.0f} | {wall} |"
            + (f" {tried} |" if tried else ""))


print("| Board | Factor | Outline mm | Area / parts | Area / designer | Back | First route open | Verdict | Open | Vias | mm | Work s | Wall s |")
print("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |")
for name, facts in sorted(boards.items(), key=lambda item: item[1]["parts"]):
    for factor in ("default", "1.5", "1.25", "1.0", "1.0s"):
        line = row(name, factor)
        if line:
            print(line)
