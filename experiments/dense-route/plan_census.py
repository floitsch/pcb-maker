#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The grid arrays' fan-out plans over a night's route tiers
(docs/experiments/dense-route.md): each board's lowering is started with
PCB_ROUTER_BGA_FANOUT_WHY and stopped at the lattice line.

    plan_census.py BINARY NIGHT-DIR OUT.txt [TIER ...]

Prints `<tier> <board>: <plan line>` per grid array; boards without one
print nothing.
"""
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def plans(binary, project, board, config, scratch):
    out = scratch / "out"
    shutil.rmtree(out, ignore_errors=True)
    command = [binary, "route-kicad-board", str(project), board, str(out), config, "--reference", "none"]
    environment = dict(os.environ, PCB_ROUTER_BGA_FANOUT_WHY="1", RAYON_NUM_THREADS="1")
    process = subprocess.Popen(command, stderr=subprocess.PIPE, stdout=subprocess.DEVNULL, text=True, env=environment)
    lines, start = [], time.time()
    for line in process.stderr:
        if line.startswith("bga fan-out"):
            lines.append(line.strip())
        if line.startswith(("lattice:", "ladder: 1 of", "route:")) or time.time() - start > 60:
            break
    process.kill()
    process.wait()
    return lines


def main():
    binary, night, target = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
    tiers = sys.argv[4:] or ["designer", "expansion"]
    scratch = Path(tempfile.mkdtemp(dir=target.parent))
    with target.open("w") as output:
        for tier in tiers:
            for work in sorted((night / tier).iterdir()):
                project = next((work / name for name in ("placed", "source") if (work / name).is_dir()), None)
                if project is None:
                    continue
                boards = sorted(project.glob("*.kicad_pcb"))
                if len(boards) != 1:
                    continue
                config = str(work / "router.json") if (work / "router.json").exists() else "auto"
                for line in plans(binary, project, boards[0].stem, config, scratch):
                    print(f"{tier} {work.name}: {line}", file=output, flush=True)
    shutil.rmtree(scratch, ignore_errors=True)
    Path(str(target) + ".done").touch()


if __name__ == "__main__":
    main()
