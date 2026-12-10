#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Imports the schematic tier's 12 boards as a first user would (the
import's own constraints: every part movable, `"outline": {}`), without
the tier's constraints and the designer's outline:

    prep.py <binary> <output directory>

Writes <output>/<short name>/project and <output>/boards.json (name, board
id, layers, project, the designer's outline box in mm)."""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.append(str(ROOT / "benchmarks/agent-tasks"))
import schematic  # noqa: E402

binary, output = sys.argv[1], Path(sys.argv[2])
tier = json.loads((ROOT / "benchmarks/agent-tasks/schematic.json").read_text())
tasks = {task["name"]: task for task in json.loads((ROOT / tier["tasks"]).read_text())["tasks"]}
boards = {}
for name, facts in tier["boards"].items():
    task = tasks[name]
    directory = Path(task["directory"])
    if not directory.is_absolute():
        directory = ROOT / directory
    board_id = task["board_id"]
    short = name.split("__")[-1]
    work = output / short
    if work.exists():
        print(short, "exists, skipped")
    else:
        work.mkdir(parents=True)
        record = json.loads((schematic.STORE / name / "schematic.json").read_text())
        report, steps, error = schematic.import_schematic(binary, record, work, board_id, facts["layers"],
                                                          directory / f"{board_id}.kicad_pcb")
        print(short, "exit", steps.get("exit"), error or "", "missing", report and report.get("missing_parts"))
    boards[short] = {"name": name, "board_id": board_id, "layers": facts["layers"],
                     "project": str(work / "project"), "designer": str(directory / f"{board_id}.kicad_pcb")}
(output / "boards.json").write_text(json.dumps(boards, indent=1))
