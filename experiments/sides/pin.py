#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The 22 projects with the compact size pinned: pin.py <compact-outline
scratch> <tag> <sides scratch> copies each project to <sides scratch>/in/<name>
with `"outline": {"width", "height"}` set to the compact size the run <tag>
laid out or attempted (boards whose compact size was not tried are left
out), and writes <sides scratch>/pinned.json (name -> project, board id)."""
import json
import shutil
import sys
from pathlib import Path

source, tag, scratch = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])
boards = json.loads((source / "all.json").read_text())
pinned = {}
for name, facts in boards.items():
    verdict = json.loads((source / "runs" / tag / f"{name}-default" / "verdict.json").read_text())
    sized = verdict.get("sized_outline") or {}
    size = sized["size_mm"] if sized.get("compact") else (sized.get("compact_attempt") or {}).get("size_mm")
    if not size:
        continue
    project = scratch / "in" / name
    if project.exists():
        shutil.rmtree(project)
    shutil.copytree(facts["project"], project, symlinks=True)
    constraints = json.loads((project / "constraints.json").read_text())
    constraints["outline"] = {"width": size[0], "height": size[1]}
    (project / "constraints.json").write_text(json.dumps(constraints, indent=1))
    pinned[name] = {"project": str(project), "board_id": facts["board_id"], "size": size}
(scratch / "pinned.json").write_text(json.dumps(pinned, indent=1))
print(len(pinned), "pinned")
