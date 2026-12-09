#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The automatic planes two binaries plan over a night's tiers
(docs/experiments/supply-planes.md): every board with two inner layers and
no copper zone is started in route mode and stopped at the lattice line.

    plan_census.py MAIN-BINARY CHANGED-BINARY NIGHT-DIR OUT.txt TOUCHED.txt [TIER ...]

OUT.txt gets `<tier> <board>: <main's line> | <the change's line>` per such
board; TOUCHED.txt the designer-tier tasks whose two lines differ.
"""
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def plan(binary, project, board, config, scratch):
    out = scratch / "out"
    shutil.rmtree(out, ignore_errors=True)
    command = [binary, "route-kicad-board", str(project), board, str(out), config, "--reference", "none"]
    environment = dict(os.environ, RAYON_NUM_THREADS="1")
    process = subprocess.Popen(command, stderr=subprocess.PIPE, stdout=subprocess.DEVNULL, text=True, env=environment)
    line, start = "none", time.time()
    for text in process.stderr:
        if text.startswith("automatic planes:"):
            line = text.strip()[len("automatic planes: "):]
            break
        if text.startswith(("lattice:", "ladder:", "route:")) or time.time() - start > 60:
            break
    process.kill()
    process.wait()
    return line


def candidate(board):
    text = board.read_text(errors="replace")
    if '"In2.Cu"' not in text:
        return False
    index = 0
    while True:
        index = text.find("(zone", index)
        if index < 0:
            return True
        if "(keepout" not in text[index:index + 600]:
            return False
        index += 5


def main():
    main_binary, changed, night, target, touched = sys.argv[1], sys.argv[2], Path(sys.argv[3]), Path(sys.argv[4]), Path(sys.argv[5])
    tiers = sys.argv[6:] or ["designer", "expansion", "sweep"]
    scratch = Path(tempfile.mkdtemp(dir=target.parent))
    names = []
    with target.open("w") as output:
        for tier in tiers:
            for work in sorted((night / tier).iterdir()):
                project = next((work / name for name in ("placed", "source") if (work / name).is_dir()), None)
                if project is None:
                    continue
                boards = sorted(project.glob("*.kicad_pcb"))
                if len(boards) != 1 or not candidate(boards[0]):
                    continue
                config = str(work / "router.json") if (work / "router.json").exists() else "auto"
                lines = [plan(binary, project, boards[0].stem, config, scratch) for binary in (main_binary, changed)]
                mark = "same" if lines[0] == lines[1] else "CHANGED"
                print(f"{tier} {work.name}: {mark}: {lines[0]} | {lines[1]}", file=output, flush=True)
                if lines[0] != lines[1] and work.name not in names:
                    names.append(work.name)
    shutil.rmtree(scratch, ignore_errors=True)
    touched.write_text("".join(name + "\n" for name in names))
    Path(str(target) + ".done").touch()


if __name__ == "__main__":
    main()
