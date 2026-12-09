#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Writes free-sides.json: the 12 two-sided boards of
docs/experiments/two-sided.md from the v7 tasks, plus cynthion (the trial's
import with the designer's outline and 33 parts held: every other part on
the front already) and pico-ice (the trial's project on the designer's
board). Run with `run.py --tasks free-sides.json --free-sides`.

    make_tasks.py --binary PCB-MAKER
"""
import argparse
import json
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
MAIN = Path("/home/flo/programming/pcb-maker")
V7 = ROOT / "benchmarks/agent-tasks/tasks/v7"
BOARDS = [
    "CRImier__MyKiCad__vaio_re",
    "GlasgowEmbedded__glasgow__glasgow__revC3",
    "Huaqiu-Electronics__ecad-viewer__video",
    "ISSUIUC__ISS-PCB__MIDAS-MK2.1__MIDAS-MK2.1-revA",
    "OpenDrone-hw__OpenESC-20x20__4in1-mini",
    "OpenDrone-hw__OpenESC-30x30__4in1",
    "OpenDrone-hw__OpenFC-Lite__OpenFC",
    "antmicro__jetson-nano-baseboard__jetson-nano-baseboard",
    "apfaudio__eurorack-pmod__eurorack-pmod-pcb",
    "bismarx-v1__Sumec-MiniSumo__SUMEC_MK_IV",
    "briskspirit__Sisu_SSE-9__Sisu_SSE-9",
    "thpoll83__PolyKybd__poly_kb_molecule_4x4",
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    arguments = parser.parse_args()
    by_name = {task["name"]: task for task in json.loads((V7 / "tasks.json").read_text())["tasks"]}
    tasks = []
    for name in BOARDS:
        task = dict(by_name[name])
        task["constraints"] = f"../../benchmarks/agent-tasks/tasks/v7/{task['constraints']}"
        tasks.append(task)
    cynthion = MAIN / "build/scratch/trial-1203/t2a/work"
    tasks.append({"name": "cynthion", "directory": str(cynthion), "board_id": "cynthion",
                  "constraints": str(cynthion / "constraints.json"), "router": {}})
    pico = MAIN / "build/scratch/trial-1128/proj"
    described = json.loads(subprocess.run([str(arguments.binary), "describe-kicad-board", str(pico), "pico-ice"],
                                          capture_output=True, text=True, check=True).stdout)
    low, high = described["outline"]["minimum"], described["outline"]["maximum"]
    tasks.append({"name": "pico-ice", "directory": str(pico), "board_id": "pico-ice", "designer_budget": True,
                  "unplace": True, "remove_outline": False,
                  "stack_at": [(low[0] + high[0]) / 2, (low[1] + high[1]) / 2],
                  "constraints": str(pico / "constraints.json"), "router": {}})
    (HERE / "free-sides.json").write_text(json.dumps({"comment": __doc__.splitlines()[0], "tasks": tasks}, indent=1))
    print(f"{len(tasks)} tasks")


if __name__ == "__main__":
    main()
