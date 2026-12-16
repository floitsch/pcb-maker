#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Imports the 22 boards of docs/experiments/compact-outline.md on their
designers' outlines, parts unplaced (`import-kicad-netlist --outline-from
<the designer's board>`, the import's own constraints and nothing else):

    prep.py <binary> <output directory>

Writes <output>/<name>/project and <output>/boards.json (board id,
project, designer's board, layers)."""
import json
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRATCH = Path("/home/flo/programming/pcb-maker/build/scratch")
binary, output = sys.argv[1], Path(sys.argv[2])
boards = json.loads((SCRATCH / "compact-outline/all.json").read_text())
tier = json.loads((ROOT / "benchmarks/agent-tasks/schematic.json").read_text())
records = {name.split("__")[-1]: name for name in tier["boards"]}
TRIAL = {"nrfmicro": "nrfmicro", "irtoy": "bp5-ir-toy-v3-rev3", "otterpill": "OtterPill",
         "diybms": "ControllerCircuit", "upduino": "UPduino_v3.01", "xesc": "xESC2", "bp6": "6-REV2b",
         "duel": "RP2350 Duel"}
result = {}
for name, board in boards.items():
    work = output / name
    board_id = board["board_id"]
    designer = Path(board["designer"]).resolve()
    extra = []
    if name in records:
        store = ROOT / "benchmarks/real/external/github-sch" / records[name]
        record = json.loads((store / "schematic.json").read_text())
        schematic = store / record["schematic"]
        extra = ["--layers", str(board["layers"]), "--footprints-from", str(designer)]
    elif name in TRIAL:
        schematic = SCRATCH / f"trial-1210/work/{name}/src/{board_id}.kicad_sch"
        designer = SCRATCH / f"trial-1210/work/{name}/src/{board_id}.kicad_pcb"
    elif name == "kolibri":
        schematic = SCRATCH / "trial-1209/work/kolibri/src/kolibri_v0/kolibri.kicad_sch"
    else:
        schematic = SCRATCH / "compact-outline/in/aioc/src/kicad/k1-aioc/k1-aioc.kicad_sch"
    result[name] = {"board_id": board_id, "project": str(work / "project"), "designer": str(designer),
                    "layers": board["layers"], "set": board["set"]}
    if work.exists():
        print(name, "exists, skipped")
        continue
    work.mkdir(parents=True)
    command = [binary, "import-kicad-netlist", str(schematic), str(work / "project"), board_id,
               "--outline-from", str(designer)] + extra
    done = subprocess.run(command, capture_output=True, text=True)
    (work / "import.out").write_text(done.stdout)
    (work / "import.err").write_text(done.stderr)
    print(name, "exit", done.returncode, (done.stderr.strip().splitlines() or [""])[-1][:200])
(output / "boards.json").write_text(json.dumps(result, indent=1))
