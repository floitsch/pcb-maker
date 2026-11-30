#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Whether a change moves the placements of the tier boards.

  identity.py <night-dir> <off-binary> <on-binary> <out-dir> [--seed N] [--slots N] [--only NAME...]

Runs the layout's place check (`place-kicad-board` with each board's
layout.json and router.json of a nightly's short tier and of the sweep
subset of experiments/keep-arrangement/sweep-subset.json, pinned work rates,
two threads) with both binaries and compares the placed boards byte for
byte. Prints one line per board: `same`, or `differs` with the number of
automatic decoupling seats the on side reports (board-placer.json's
`decoupling`).
"""
import argparse
import json
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def place(binary, run, work, seed):
    source = run / "source"
    board_id = next(source.glob("*.kicad_pcb")).stem
    done = work / "exit"
    if not done.exists():
        work.mkdir(parents=True, exist_ok=True)
        layout = json.loads((run / "layout.json").read_text())
        placer = dict(layout.get("placer", {}))
        placer["tuning"] = {**placer.get("tuning", {}), "seed": seed}
        (work / "layout.json").write_text(json.dumps({**layout, "placer": placer}))
        router = run / "router.json"
        command = [str(binary), "place-kicad-board", str(source), board_id, str(work / "placed"),
                   str(work / "layout.json"), "--router", str(router) if router.exists() else "auto"]
        env = dict(os.environ, RAYON_NUM_THREADS="2", PCB_WORK_RATE="3.15e6,150e6")
        with open(work / "place.log", "w") as log:
            status = subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, env=env).returncode
        done.write_text(str(status))
    return work / "placed" / f"{board_id}.kicad_pcb", int(done.read_text())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("night", type=Path)
    parser.add_argument("off", type=Path)
    parser.add_argument("on", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--slots", type=int, default=2)
    parser.add_argument("--only", nargs="*")
    args = parser.parse_args()
    subset = json.loads((ROOT / "experiments/keep-arrangement/sweep-subset.json").read_text())
    units = [("short", path.name) for path in sorted((args.night / "short").iterdir()) if (path / "source").is_dir()]
    units += [("sweep", name) for name in subset["failing"] + subset["passing"]]
    if args.only:
        units = [unit for unit in units if unit[1] in args.only]

    def one(unit):
        tier, board = unit
        run = args.night / tier / board
        if not (run / "source").is_dir():
            return f"{tier}/{board}: not in the night"
        sides = []
        for label, binary in (("off", args.off.resolve()), ("on", args.on.resolve())):
            sides.append(place(binary, run, (args.out / tier / board / f"s{args.seed}-{label}").resolve(), args.seed))
        (off, off_status), (on, on_status) = sides
        if not off.exists() or not on.exists():
            return f"{tier}/{board}: no placement (exit {off_status}, {on_status})"
        report = json.loads((on.parent / "board-placer.json").read_text())
        seats = len(report.get("decoupling", []))
        same = off.read_bytes() == on.read_bytes()
        return f"{tier}/{board}: {'same' if same else 'differs'} (exit {off_status}, {on_status}; {seats} seats)"

    with ThreadPoolExecutor(args.slots) as pool:
        for line in pool.map(one, units):
            print(line, flush=True)


if __name__ == "__main__":
    sys.exit(main())
