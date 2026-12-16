#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The import's `edge` entries at the designers' own poses:

    edges.py <binary> <tag> [--table]

For each of the 22 imports with an edge entry, `legality-kicad-board
--poses <the designer's board>` (its `edge_entries`: the body against the
nearest edge of the outline's box, against the outline's side where it
stands, the pads against the outline), with the entries on "any" named
"left" so that no placement runs to choose an edge (the measurement is of
the nearest edge whatever the entry names). Six at once, one thread each.
--table prints the entries of an earlier run."""
import json
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

S = Path("/home/flo/programming/pcb-maker/build/scratch/outline-fit")
binary, tag = sys.argv[1], sys.argv[2]
out = S / "edges" / tag
out.mkdir(parents=True, exist_ok=True)
boards = json.loads((S / "in/boards.json").read_text())


def run(item):
    name, board = item
    constraints = json.loads((Path(board["project"]) / "constraints.json").read_text())
    if not constraints.get("edge"):
        return name, None
    for entry in constraints["edge"]:
        if entry["edge"] == "any":
            entry["edge"] = "left"
    (out / f"{name}.constraints.json").write_text(json.dumps(constraints))
    (out / f"{name}.placer.json").write_text(json.dumps({"constraints": str(out / f"{name}.constraints.json")}))
    done = subprocess.run([binary, "legality-kicad-board", board["project"], board["board_id"], str(out / f"{name}.json"),
                           "--poses", board["designer"], "--placer", str(out / f"{name}.placer.json")],
                          capture_output=True, text=True, env={"RAYON_NUM_THREADS": "1", "PATH": "/usr/bin:/bin"})
    (out / f"{name}.err").write_text(done.stderr)
    return name, done.returncode


if "--table" not in sys.argv:
    with ThreadPoolExecutor(6) as pool:
        for name, code in pool.map(run, boards.items()):
            if code:
                print(name, "exit", code)
print("| Board | Part | Nearest edge | Body to the box's edge | Body to the outline's side | Pads to the outline |")
print("| --- | --- | --- | --- | --- | --- |")
for name in boards:
    path = out / f"{name}.json"
    if not path.exists():
        continue
    originals = {e["part"]: e for e in json.loads((Path(boards[name]["project"]) / "constraints.json").read_text())["edge"]}
    for entry in json.loads(path.read_text()).get("edge_entries", []):
        pad = entry.get("pad_gap_mm")
        print(f"| {name} | {entry['label']} | {entry['nearest']} | {entry['box_gap_mm']:.2f} | {entry['side_gap_mm']:.2f} | {'' if pad is None else f'{pad:.2f}'} |")
