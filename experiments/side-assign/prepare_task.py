#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Prepares one layout task of benchmarks/agent-tasks as run.py does (copy,
strip, unplace, constraints), without running it: a project directory for
place checks.

    prepare_task.py TASKS.json NAME OUT-DIR --binary PCB-MAKER [--free-sides]

Prints the project directory and the board id. With --free-sides the free
back-side surface-mount parts go to the front (run.py --free-sides).
"""
import argparse
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "benchmarks/agent-tasks"))
import run  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tasks", type=Path)
    parser.add_argument("name")
    parser.add_argument("output", type=Path)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--free-sides", action="store_true")
    arguments = parser.parse_args()
    task = next(task for task in json.loads(arguments.tasks.read_text())["tasks"] if task["name"] == arguments.name)
    source = arguments.output
    if source.exists():
        shutil.rmtree(source)
    shutil.copytree(run.task_directory(task), source, ignore=run.COPY_IGNORE)
    board = source / f"{task['board_id']}.kicad_pcb"
    run.harness_common.run_group(run.strip_command(arguments.binary, board, board), capture_output=True, check=True)
    constraints = json.loads((arguments.tasks.parent / task["constraints"]).read_text()) if task.get("constraints") else {}
    if task.get("unplace"):
        outline = constraints.get("outline", {})
        point = task.get("stack_at") or [outline.get("x", 0) + outline.get("width", 40) / 2,
                                          outline.get("y", 0) + outline.get("height", 40) / 2]
        netless, _ = run.unplace(board, point, task.get("remove_outline", False), set(constraints.get("fixed", [])))
        escaped = [re.sub(r"([*?\\])", r"\\\1", r) for r in netless]
        constraints["fixed"] = constraints.get("fixed", []) + [r for r in escaped if r not in constraints.get("fixed", [])]
    flipped = None
    if arguments.free_sides:
        keep = run.sides_kept(constraints)
        done = run.harness_common.run_group(
            [str(arguments.binary), "front-kicad-footprints", str(board), str(board)] + (["--keep", ",".join(keep)] if keep else []),
            capture_output=True, text=True, check=True)
        flipped = len(json.loads(done.stdout)["flipped"])
    (source / "constraints.json").write_text(json.dumps(constraints))
    (source / "layout.json").write_text(json.dumps({"placer": run.merge_settings({"constraints": "constraints.json"},
                                                                                 task.get("placer", {}))}))
    print(json.dumps({"project": str(source), "board_id": task["board_id"], "flipped": flipped}))


if __name__ == "__main__":
    main()
