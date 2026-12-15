#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The sides of two tags of layouts: backs.py <compact-outline scratch> <before> <after>
Per board: the parts on the back of each routed board (those with pads,
counted from the board itself), the outline over the designer's area, the
verdict and work, and what the after side's compact attempts left; then
the boards on one side, the parts on the back and the completions."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from census import footprints  # noqa: E402

scratch, tags = Path(sys.argv[1]), sys.argv[2:4]
boards = json.loads((scratch / "all.json").read_text())
designers = json.loads((scratch / "designers.json").read_text())


def read(tag, name):
    out = scratch / "runs" / tag / f"{name}-default"
    if not (out / "verdict.json").exists():
        return None
    verdict = json.loads((out / "verdict.json").read_text())
    sized = verdict.get("sized_outline") or {}
    size = sized.get("size_mm") or (verdict.get("room") or {}).get("outline_mm") or [0, 0]
    files = sorted((out / "result").glob("*.kicad_pcb"))
    parts = footprints(files[0]) if files else {}
    return {"size": size, "status": verdict.get("status"), "open": verdict.get("kicad_unconnected_items"),
            "work": verdict.get("work_seconds") or 0, "back": sum(part["layer"] == "B.Cu" for part in parts.values()),
            "compact": sized.get("compact", False), "attempt": sized.get("compact_attempt")}


def cell(run, designer):
    what = run["status"] + (f", {run['open']} open" if run["status"] != "complete" and run["open"] else "")
    return (f"{run['size'][0]:g} x {run['size'][1]:g} | {run['size'][0] * run['size'][1] / designer:.2f} | "
            f"{run['back']} | {what} | {run['work']:.0f}")


def note(run):
    attempt = run["attempt"]
    if run["compact"] and not attempt:
        return "compact, one side" if run["back"] == 0 else "compact"
    if run["compact"]:
        return f"compact, both sides after one side left {attempt['outcome']} ({attempt['work_seconds']:.0f} s)"
    if attempt:
        before = attempt.get("before")
        first = f"one side left {before['outcome']}; both sides left " if before else "left "
        return f"designers' size: compact {first}{attempt['outcome']} ({attempt['work_seconds']:.0f} s)"
    return "designers' size, compact not tried"


print("| Board | Parts | " + " | ".join(f"{tag}: outline mm | / designer | on the back | verdict | work s" for tag in tags)
      + f" | {tags[1]}: the size and sides |")
print("| --- " * 13 + "|")
rows = []
for name, facts in sorted(boards.items(), key=lambda item: item[1]["parts"]):
    runs = [read(tag, name) for tag in tags]
    if None in runs:
        print(f"| {name} | {facts['parts']} | not both run |")
        continue
    designer = designers[name]["area"]
    print(f"| {name} | {facts['parts']} | {cell(runs[0], designer)} | {cell(runs[1], designer)} | {note(runs[1])} |")
    rows.append(runs)
print()
for side, tag in enumerate(tags):
    runs = [row[side] for row in rows]
    print(f"{tag}: {sum(run['status'] == 'complete' for run in runs)} of {len(runs)} complete, "
          f"{sum(run['back'] == 0 for run in runs)} boards on one side, {sum(run['back'] for run in runs)} parts on the back, "
          f"area {sum(run['size'][0] * run['size'][1] for run in runs):.0f} mm2, work {sum(run['work'] for run in runs):.0f} s")
