# Copyright (C) 2026 Florian Loitsch.
"""One run of stress.sh: stress_run.py <binary> <out dir> "<run>\t<loaded>\t<list line>".

Routes or lays out the line's board into <out>/<name>-<mode>-t<threads>/<run>
with an empty DRC cache of its own and prints one JSON row: the hashes of
the board written (and of a layout's placement), the exit code, KiCad's
unconnected items and the wall-clock cuts the run noted."""
import glob
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys

binary, out, job = sys.argv[1:4]
run, loaded, line = job.split("\t", 2)
fields = line.split()
board = None
if fields[-1].startswith("board="):
    board = fields.pop()[len("board="):]
mode, threads, name, project, router = fields[:5]
layout = fields[5] if mode == "layout" else None
if board is None:
    boards = sorted(glob.glob(os.path.join(project, "*.kicad_pcb")))
    board = os.path.basename(boards[0])[: -len(".kicad_pcb")]
work = os.path.join(out, f"{name}-{mode}-t{threads}", run)
shutil.rmtree(work, ignore_errors=True)
os.makedirs(work)
if router != "auto":
    config = json.load(open(router))
    # The benchmark's prepared configurations skip KiCad's check: the
    # repairs after the route are part of what is compared here.
    config.pop("skip_native_verification", None)
    router = os.path.join(work, "router.json")
    json.dump(config, open(router, "w"))
if mode == "route":
    result = os.path.join(work, "route")
    command = [binary, "route-kicad-board", project, board, result, router, "--reference", "none"]
else:
    result = os.path.join(work, "layout", "result")
    command = [binary, "layout-kicad-board", project, board, os.path.join(work, "layout"), router, layout]
env = dict(os.environ, RAYON_NUM_THREADS=threads, PCB_MAKER_CACHE_DIR=os.path.join(work, "cache"))
with open(os.path.join(work, "run.log"), "w") as log:
    code = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, env=env).returncode
shutil.rmtree(os.path.join(work, "cache"), ignore_errors=True)


def sha(path):
    try:
        return hashlib.sha256(open(path, "rb").read()).hexdigest()[:12]
    except OSError:
        return None


row = {"name": name, "mode": mode, "threads": int(threads), "run": int(run), "loaded": loaded == "1",
       "exit": code, "sha": sha(os.path.join(result, board + ".kicad_pcb"))}
if mode == "layout":
    row["placed"] = sha(os.path.join(work, "layout", "placed", board + ".kicad_pcb"))
try:
    # A layout's verdict lies beside its result directory.
    verdict = json.load(open(os.path.join(result if mode == "route" else os.path.dirname(result), "verdict.json")))
    row["unconnected"] = verdict.get("kicad_unconnected_items")
    row["work"] = round(verdict.get("work_seconds") or 0, 1)
except (OSError, ValueError):
    pass
text = open(os.path.join(work, "run.log"), errors="replace").read()
row["cut"] = sorted(set(re.findall(r"^wall guard: the wall clock cut the run short \(([^:]+):", text, re.M)))
# Keep what a difference is diagnosed from; drop the rest.
keep = {board + ".kicad_pcb", "verdict.json", "open-repair.json"}
for directory, _, files in os.walk(os.path.join(work, "layout") if mode == "layout" else result):
    for file in files:
        if file not in keep and not file.startswith("drc"):
            os.remove(os.path.join(directory, file))
print(json.dumps(row), flush=True)
