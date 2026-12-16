#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Prints the place-check queue for a binary: queue.py <tag> <binary> [name ...]
(the 22 imports on the designers' outlines as <name>-c, the trial's eight
path A projects as <name>-a and, with the template written again by the
base binary, as <name>-a2), smallest boards first."""
import json
import shlex
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRATCH = Path("/home/flo/programming/pcb-maker/build/scratch")
tag, binary, only = sys.argv[1], sys.argv[2], sys.argv[3:]
boards = json.loads((SCRATCH / "outline-fit/in/boards.json").read_text())
sizes = json.loads((SCRATCH / "compact-outline/all.json").read_text())
jobs = []
for name, board in boards.items():
    jobs.append((sizes[name]["parts"], f"{name}-c", board["project"], board["board_id"]))
    if board["set"] == "trial 6":
        jobs.append((sizes[name]["parts"], f"{name}-a", str(SCRATCH / f"trial-1210/work/{name}/a/proj"), board["board_id"]))
        # The same with the constraints template of the base binary (in-a/).
        jobs.append((sizes[name]["parts"], f"{name}-a2", str(SCRATCH / f"outline-fit/in-a/{name}"), board["board_id"]))
for _, name, project, board_id in sorted(jobs):
    if only and name not in only:
        continue
    print(" ".join(shlex.quote(x) for x in ["bash", str(HERE / "pc.sh"), tag, binary, name, project, board_id]))
