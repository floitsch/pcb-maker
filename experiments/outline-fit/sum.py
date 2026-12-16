#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The place checks of a tag (or two: before and after) as a table:
sum.py <tag> [<tag2>] [--detail]. With two tags the last column says
whether the placed boards are the same file."""
import hashlib
import json
import sys
from pathlib import Path

RUNS = Path("/home/flo/programming/pcb-maker/build/scratch/outline-fit/runs")
tags = [a for a in sys.argv[1:] if not a.startswith("--")]
detail = "--detail" in sys.argv


def load(tag, name):
    out = RUNS / tag / name
    rc = RUNS / tag / f"{name}.rc"
    if not rc.exists():
        return None
    code, wall = rc.read_text().split()[1], rc.read_text().split()[3]
    run = {"exit": code, "wall": wall, "unplaced": [], "missed": 0, "back": None, "hash": None, "parts": []}
    placer = out / "board-placer.json"
    if placer.exists():
        data = json.loads(placer.read_text())
        run["unplaced"] = data.get("unplaced") or []
        run["parts"] = data.get("unplaced_parts") or []
        run["room"] = data.get("room") or {}
        run["sides"] = data.get("sides") or {}
        run["level"] = {key: data.get(key) for key in ("edge_inset", "tight_bodies", "pad_clearance", "edge_rule_mm", "courtyard_spacing", "spacing_mm")}
        run["n"] = data.get("components")
    verdict = out / "verdict.json"
    if verdict.exists():
        data = json.loads(verdict.read_text())
        run["missed"] = len(data.get("constraints_missed") or [])
        run["reason"] = data.get("reason")
    boards = sorted(out.glob("*.kicad_pcb"))
    if boards:
        run["hash"] = hashlib.sha256(boards[0].read_bytes()).hexdigest()[:10]
    return run


def cell(run):
    if run is None:
        return "not run"
    text = "pass" if run["exit"] == "0" else f"exit {run['exit']}"
    if run["unplaced"]:
        text += f", {len(run['unplaced'])} without a place ({', '.join(sorted(run['unplaced'])[:8])}{' ...' if len(run['unplaced']) > 8 else ''})"
    if run["missed"]:
        text += f", {run['missed']} constraints missed"
    if run.get("sides", {}).get("moved_to_back"):
        text += f", {run['sides']['moved_to_back']} to the back"
    return text + f", {run['wall']} s"


names = sorted({p.name[:-3] for tag in tags for p in (RUNS / tag).glob("*.rc")})
totals = [[0, 0, 0] for _ in tags]
for name in names:
    runs = [load(tag, name) for tag in tags]
    row = [name] + [cell(run) for run in runs]
    for total, run in zip(totals, runs):
        if run:
            total[0] += 1
            total[1] += not run["unplaced"] and run["exit"] in ("0", "1") and run["hash"] is not None
            total[2] += len(run["unplaced"])
    if len(runs) == 2 and all(runs):
        row.append("identical" if runs[0]["hash"] == runs[1]["hash"] else "differs")
    print("| " + " | ".join(row) + " |")
    if detail:
        for run in runs:
            if run and run["unplaced"]:
                print("   level", run.get("level"), "room", {k: run["room"].get(k) for k in ("outline_mm", "utilization", "smallest_outline_mm", "limits")},
                      "fitted", (run["room"].get("fitted_outline") or {}).get("size_mm"), (run["room"].get("fitted_outline") or {}).get("placed"),
                      "sides", {k: run["sides"].get(k) for k in ("given", "utilization", "moved_to_back")})
                for part in run["parts"]:
                    print("    ", json.dumps(part)[:900])
for tag, total in zip(tags, totals):
    print(f"{tag}: {total[0]} checks, {total[1]} with every part placed, {total[2]} parts without a place")
