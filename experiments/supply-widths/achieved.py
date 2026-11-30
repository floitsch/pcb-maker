# Copyright (C) 2026 Florian Loitsch.
"""The supply widths two runs of a tier achieved (docs/experiments/supply-widths.md).

python3 -I achieved.py <on output dir> <off output dir> [--boards]
(a tier's output directories, or one route's or layout's each)

Per board the supply nets are the on run's (`rules.supply_widths` of its
board-router.json: net, width, class width); both runs' written boards are
measured on them: the tracks' length, the share at the supply width or
more, and the length-weighted mean width."""
import glob
import json
import os
import re
import sys

SEGMENT = re.compile(
    r'\(segment\s+\(start ([-\d.]+) ([-\d.]+)\)\s+\(end ([-\d.]+) ([-\d.]+)\)\s+\(width ([\d.]+)\)\s+\(layer "[^"]+"\)\s+\(net "((?:[^"\\]|\\.)*)"\)')


def result(directory):
    """The written board and the router's report of a row's directory."""
    for sub in ("route", "layout/result", "result", "."):
        reports = glob.glob(os.path.join(directory, sub, "board-router.json"))
        boards = [b for b in glob.glob(os.path.join(directory, sub, "*.kicad_pcb"))]
        if reports and boards:
            return boards[0], reports[0]
    return None, None


def tracks(board):
    widths = {}
    for x0, y0, x1, y1, width, net in SEGMENT.findall(open(board).read()):
        length = ((float(x1) - float(x0)) ** 2 + (float(y1) - float(y0)) ** 2) ** 0.5
        widths.setdefault(net.lstrip("/"), []).append((float(width), length))
    return widths


def measure(board, supplies):
    total = wide = weighted = 0.0
    widths = tracks(board)
    for supply in supplies:
        for width, length in widths.get(supply["net"].lstrip("/"), []):
            total += length
            weighted += width * length
            if width >= supply["width_mm"] - 1e-6:
                wide += length
    return total, wide, weighted


on, off = sys.argv[1], sys.argv[2]
sums = {"on": [0.0, 0.0, 0.0], "off": [0.0, 0.0, 0.0]}
acted = nets = 0
rows = []
# One row's directory each (a route or a layout), or a tier's output.
single = result(on)[0] is not None
for directory in [on] if single else sorted(glob.glob(os.path.join(on, "*", ""))):
    name = os.path.basename(directory.rstrip("/"))
    board, report = result(directory)
    if not board:
        continue
    supplies = json.load(open(report)).get("rules", {}).get("supply_widths", [])
    if not supplies:
        continue
    other, _ = result(off if single else os.path.join(off, name))
    if not other:
        continue
    acted += 1
    nets += len(supplies)
    row = [name.split("__")[-1], len(supplies), "/".join(sorted({"%g" % s["width_mm"] for s in supplies})),
           "/".join(sorted({"%g" % s["class_width_mm"] for s in supplies}))]
    for arm, path in (("on", board), ("off", other)):
        total, wide, weighted = measure(path, supplies)
        for index, value in enumerate((total, wide, weighted)):
            sums[arm][index] += value
        row += ["%.0f" % total, "%.0f %%" % (100 * wide / total) if total else "-",
                "%.3f" % (weighted / total) if total else "-"]
    rows.append(row)
if "--boards" in sys.argv:
    print("| board | supply nets | width mm | class mm | on: mm of track | at the width | mean width | off: mm of track | at the width | mean width |")
    print("| --- | ---: | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |")
    for row in rows:
        print("| " + " | ".join(str(cell) for cell in row) + " |")
print("%d boards with supply nets routed wider, %d nets" % (acted, nets))
for arm in ("on", "off"):
    total, wide, weighted = sums[arm]
    print("%s: %.0f mm of supply track, %.1f %% at the supply width or more, mean width %.3f mm" % (
        arm, total, 100 * wide / max(total, 1e-9), weighted / max(total, 1e-9)))
