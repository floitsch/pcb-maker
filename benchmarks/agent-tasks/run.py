#!/usr/bin/env python3
# Copyright (C) 2026 Toit contributors.
"""Runs the agent-style layout tasks of tasks.json.

    benchmarks/agent-tasks/run.py <output> [--only NAME...] [--binary PATH]
    benchmarks/agent-tasks/run.py <output> --tier quick --binary PATH
    benchmarks/agent-tasks/run.py <output> --tier short --binary PATH
    benchmarks/agent-tasks/run.py <output> --tier quick --route-from build/quick30-x782 --binary PATH
    benchmarks/agent-tasks/run.py <output> --tier quick --only A B --splice-from build/quick30-x782.log
    benchmarks/agent-tasks/run.py <output> --tier schematic --binary PATH
    benchmarks/agent-tasks/run.py <output> --tier expansion --jobs 8 --threads 1 --binary PATH
    benchmarks/agent-tasks/run.py <output> --tier designer --binary PATH
    benchmarks/agent-tasks/run.py <output> --tier endgame --jobs 3 --threads 2 --binary PATH

Each task copies a real board, strips its tracks, optionally stacks every
movable footprint at one point and removes the outline (a fresh netlist
import), and lays it out with `layout-kicad-board` from the task's
constraints. A task passes when every constraint holds (except the ones the
task lists as geometrically impossible), every connection is routed, and
native KiCad reports no unconnected item and no copper error beyond the
designer's board's count of its type (`pass`). The strict rule
(`pass_strict`, `new_findings_strict`) subtracts only the findings the
designer's board has at the same place: KiCad's DRC of the designer's board
with its tracks, vias and small zones stripped (what the fixed geometry
brings on its own; `strict_findings`), of a type it has at KiCad's cap only
those at the same place, since rule 4 every finding between items of
one footprint (`footprint_own`), and since rule 5 a track or via against a
footprint's own copper graphic that walls in a pad of its net
(`forced_by_footprint`); since rule 2 (`strict_rule`) neither a solder mask bridge between one
of our tracks and a designer's mask opening that bridges on the stripped
or the designer's own board already (`strict_mask_openings`, README.md
"How to measure"). `clean_without_subtraction` says the result has no error that counts
before any subtraction. `repairs` is the binary's verdict's (the
connection-width repair tracks, the pour mode kept; island stubs from
binaries before 2026-11-04).

Each row records the board's peak memory: `peak_rss_mb` for the process
tree (kicad-cli's DRC included, 2.2 GB on any board) and `layout_rss_mb` for
the layout process alone (the route process in route mode).

`--budget-scale` scales the layout's work budget (`total_seconds`,
`move_seconds`, `polish_seconds`; in route mode the router's
`ladder_budget_seconds`) and the harness's timeout (its fixed 300 s for
KiCad's checks stays). `--route-from <sweep>` routes each board's placement
from an earlier sweep (`<sweep>/<task>/layout/placed`) with
`route-kicad-board` instead of laying it out. `--splice-from <log>` copies
the rows of the boards not run (outside `--only`) from an earlier log,
marked `spliced`. `--tier schematic` starts each board from its schematic
instead (`import-kicad-netlist`, schematic.py; rows say where the flow
stopped). A task with `"mode": "route"` (the expansion tier) routes the
designer's own placement: run.py fetches its files at the pinned commit
when they are not there (verified against the task's SHA-256; never
without a licence), strips the tracks as the intake did and routes with
`route-kicad-board` and the task's `budget_seconds` of work (README.md,
"The expansion tier"). `--tier designer` routes every board on the
designer's own placement (designer_admitted; compare.py --gap joins it
with a layout run: README.md, "The designer tier"). `--tier endgame`
resumes frozen routed boards that a nightly left a few connections short
with their copper kept, then runs the local open repair (endgame_admitted;
README.md, "The endgame tier"). Every run
admits each board against the machine's memory ledger (harness_common.admit;
README.md, "How to measure"); `--lock` takes build/quick-tier.lock first and
waits for it (one tier at a time on the machine, the default until
2026-10-22). Every row has `mode` (layout, route or schematic); the run ends with
the pass line and a line of continuous objectives (README.md, "How to
measure"), also written to summary.json."""

import argparse
import fcntl
import hashlib
import json
import math
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path, PurePosixPath

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.append(str(HERE.parent))
from compare import (by_name, constraints_digest, normalised, normalised_line, objectives,  # noqa: E402
                     objectives_line, result_directory, rows_of, task_digest)
import compare  # noqa: E402
import harness_common  # noqa: E402
from harness_common import COSMETIC, counts_as_error, error_counts, file_sha256  # noqa: E402, F401
import quality  # noqa: E402
import schematic  # noqa: E402
import stored_copper  # noqa: E402
import tier_estimates  # noqa: E402
ROOT = HERE.parents[1]
# Benchmark tiers: subsets of a task list with their reasons (README.md).
TIERS = {"quick": HERE / "quick.json", "short": HERE / "short.json", "schematic": HERE / "schematic.json",
         "expansion": HERE / "expansion.json", "designer": HERE / "designer.json",
         "endgame": HERE / "endgame.json"}
# A tier's default parallelism (no --jobs and --threads given): this many
# search threads a board and the physical cores / this many boards at once.
# A layout is the same at any thread count, so this only sets the wall: the
# short tier on x1151 (2026-10-16, under the lock, one run each, all rows
# identical, none cut) took 448 s at 16 x 1, 401 s at 8 x 2, 570 s at 4 x 4
# and 482 s at 6 x 4; its longest board (WLED_Matrix: 433, 339 and 327 s)
# bounds it, and its placement pool and parallel batches gain from a second
# thread (README.md, "How to measure").
TIER_THREADS = 2
# The harness's timeout less this is scaled with the budget: KiCad's checks
# and the file work do not shrink with it.
FIXED_TIMEOUT_SECONDS = 300
# The harness's timeout without --timeout: at least this, else the binary's
# own wall-clock guard at its longest plus FIXED_TIMEOUT_SECONDS
# (scaled_timeout). The binary's guard is WALL_GUARD times the budget (a
# layout's wall_guard default, DEFAULT_WALL_GUARD in board_layout.rs; route
# mode's GUARD in router.rs: both 8), stretched by the machine's slowdown.
# The harness follows the binary and is no tighter stop: a row that runs
# into the wall clock is `cut` by its binary (exit 3, a result with what it
# has), not `killed` by the harness, and a loaded machine kills no honest
# row. The timeout only ends a binary that hangs past its own guard.
DEFAULT_TIMEOUT_SECONDS = 1800
WALL_GUARD = 8.0
# A binary stretches its wall-clock guards by the rate it applies over the
# one it measured at its start, at most this much (pcb-kicad-check's
# MAX_WALL_STRETCH, or PCB_WALL_STRETCH_MAX where that is a number of at
# least 1: wall_stretch_max; docs/router.md, "Determinism and the wall
# clock"): the harness's timeouts allow for it.
WALL_STRETCH_MAX = 4.0
WALL_STRETCH_VARIABLE = "PCB_WALL_STRETCH_MAX"
# The reference's work rates (search expansions and placement units a
# second of work stands for), which a binary applies by itself since
# 2026-12-04 whatever the machine's load (work_rate.rs; docs/router.md,
# "Determinism and the wall clock"). run.py sets nothing: rows then say
# work_rate_source `reference`. --work-rate (or PCB_WORK_RATE in run.py's
# environment) pins other rates for an experiment; a binary from before
# 2026-12-04 applied what it measured at its start and needs
# `--work-rate 3.15e6,150e6` to compare (its rows say `measured` otherwise,
# and run.py warns).
REFERENCE_WORK_RATE = "3.15e6,150e6"
# What a copy of a designer's project leaves out (the layout's source, the
# designer tier's placement, the designer's DRC with an old binary).
COPY_IGNORE = shutil.ignore_patterns(".history", "*-backups", "Gerbers", "packages3D", "*.pdf", "*.zip",
                                     "fp-info-cache")


def block_end(text, start):
    depth, quoted, escaped = 0, False, False
    for index in range(start, len(text)):
        character = text[index]
        if escaped:
            escaped = False
        elif quoted and character == "\\":
            escaped = True
        elif character == '"':
            quoted = not quoted
        elif not quoted:
            if character == "(":
                depth += 1
            elif character == ")":
                depth -= 1
                if depth == 0:
                    return index + 1
    raise ValueError("unbalanced expression")


def move_zones(block, dx, dy):
    """Shifts the points of a footprint's zones by (dx, dy): they are in
    board coordinates and go with the footprint (MokyaLora's U.FL left its
    keepout at the designer's place, where KiCad found our pads in it)."""
    pieces, last = [], 0
    for match in re.finditer(r"\(zone[\s\n]", block):
        if match.start() < last:
            continue
        end = block_end(block, match.start())
        zone = re.sub(r"\(xy ([-\d.eE+]+) ([-\d.eE+]+)\)",
                      lambda xy: f"(xy {round(float(xy.group(1)) + dx, 6)} {round(float(xy.group(2)) + dy, 6)})",
                      block[match.start():end])
        pieces += [block[last:match.start()], zone]
        last = end
    pieces.append(block[last:])
    return "".join(pieces)


# The board's texts and silkscreen graphics that label a movable part
# (docs/placer.md, "The board's own texts and silkscreen graphics"): the
# binary attaches a mark to the movable part it overlaps at the input, but
# a task stacks its movable parts at one point and parts sharing an origin
# claim nothing. A label left at the designer's spot was then an obstacle
# where the designer's part had been (OpenFC's 17 connectors and headers
# seated on their stale pin names). Moving the label with its part to the
# stack attaches it to nothing either (and blocks the stack's spot), so
# unplace drops such labels (`labels_dropped`); texts over fixed parts and
# over free space stay.
# What unplace does with them, in the rows and summary.json (`labels`):
# "dropped" since 2026-10-23; a row without it kept every label.
LABELS = "dropped"
MARK_LAYERS = ("F.SilkS", "B.SilkS", "F.Cu", "B.Cu")
SILK_LAYERS = ("F.SilkS", "B.SilkS")
MARK_TEXTS = ("gr_text", "gr_text_box")
MARK_GRAPHICS = ("gr_line", "gr_rect", "gr_arc", "gr_circle", "gr_poly", "gr_curve")
# The outline's graphics unplace drops with `remove_outline`.
OUTLINE_HEADS = ("gr_line", "gr_rect", "gr_arc", "gr_circle", "gr_poly")
# board_placer::marks: graphics within CLUSTER_GAP of each other are one
# mark; a cluster spanning more than FRAME_SHARE of the outline's width or
# height (a frame, an image behind every part) is none.
CLUSTER_GAP = 0.5
FRAME_SHARE = 0.8
# A stroke-font glyph's advance per text width (pcbnew's boxes: 0.54 for
# "iiii", 1.2 for "WWWW", 0.82 to 1.1 for labels like "GND" or "3V3").
GLYPH_ADVANCE = 0.95
LINE_PITCH = 1.62
SEXP_TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[()]|[^\s()"]+')
TOP_TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[()]')


def sexp(text):
    """One s-expression as nested lists; a quoted string keeps its quotes."""
    stack = [[]]
    for token in SEXP_TOKEN.findall(text):
        if token == "(":
            stack.append([])
        elif token == ")":
            done = stack.pop()
            stack[-1].append(done)
        else:
            stack[-1].append(token)
    return stack[0][0]


def top_level(text):
    """(start, end) of every child of the file's root expression."""
    spans, depth, start = [], 0, None
    for match in TOP_TOKEN.finditer(text):
        token = match.group()
        if token == "(":
            depth += 1
            if depth == 2:
                start = match.start()
        elif token == ")":
            if depth == 2:
                spans.append((start, match.end()))
            depth -= 1
    return spans


def child(node, head):
    return next((item for item in node[1:] if isinstance(item, list) and item and item[0] == head), None)


NUMBER = re.compile(r"-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?$")


def numbers(node, head):
    """The numbers of `node`'s child `head` (`(drill oval 1 2)`: 1, 2)."""
    found = child(node, head)
    return [float(value) for value in found[1:] if isinstance(value, str) and NUMBER.match(value)] if found else []


def unquote(atom):
    return atom[1:-1] if isinstance(atom, str) and atom.startswith('"') else atom


def placed(point, origin, angle):
    """A footprint-frame (or text-frame) point on the board: KiCad's y
    points down and angles turn counterclockwise on the screen."""
    radians = math.radians(angle)
    x, y = point
    return (origin[0] + x * math.cos(radians) + y * math.sin(radians),
            origin[1] - x * math.sin(radians) + y * math.cos(radians))


def box_of(points):
    xs, ys = [p[0] for p in points], [p[1] for p in points]
    return (min(xs), min(ys), max(xs), max(ys))


def grown(box, margin):
    return (box[0] - margin, box[1] - margin, box[2] + margin, box[3] + margin)


def overlap_area(a, b):
    width = min(a[2], b[2]) - max(a[0], b[0])
    height = min(a[3], b[3]) - max(a[1], b[1])
    return width * height if width > 0 and height > 0 else 0.0


def stroke_width(node):
    stroke = child(node, "stroke")
    return (numbers(stroke, "width") or [0.0])[0] if stroke else (numbers(node, "width") or [0.0])[0]


def corners(box):
    return [(box[0], box[1]), (box[2], box[1]), (box[2], box[3]), (box[0], box[3])]


def footprint_geometry(node):
    """(back, origin, body, far): the footprint's side, its origin, the box
    of its courtyard and pads on the board, and the boxes of its holes and
    of its pads with copper on the other side (board_placer's `far_boxes`
    and `far_copper`)."""
    at = numbers(node, "at")
    origin, angle = (at[0], at[1]), at[2] if len(at) > 2 else 0.0
    layer = child(node, "layer")
    back = bool(layer) and unquote(layer[1]).startswith("B.")
    other = "F.Cu" if back else "B.Cu"
    local, far = [], []
    for item in node[1:]:
        if not isinstance(item, list) or not item:
            continue
        if item[0] in ("fp_line", "fp_rect", "fp_arc", "fp_circle", "fp_poly"):
            item_layer = child(item, "layer")
            if not item_layer or not unquote(item_layer[1]).endswith("CrtYd"):
                continue
            if item[0] == "fp_circle":
                center, end = numbers(item, "center"), numbers(item, "end")
                if center and end:
                    radius = math.hypot(end[0] - center[0], end[1] - center[1])
                    local += corners((center[0] - radius, center[1] - radius, center[0] + radius, center[1] + radius))
            elif item[0] == "fp_poly":
                pts = child(item, "pts")
                local += [(float(xy[1]), float(xy[2])) for xy in (pts or [])[1:] if isinstance(xy, list) and xy[0] == "xy"]
            else:
                local += [tuple(numbers(item, key)[:2]) for key in ("start", "mid", "end") if len(numbers(item, key)) >= 2]
        elif item[0] == "pad":
            pad_at, size = numbers(item, "at"), numbers(item, "size")
            if len(pad_at) < 2 or len(size) < 2:
                continue
            drill = numbers(item, "drill")
            width, height = max(size[0], drill[0] if drill else 0.0), max(size[1], drill[-1] if drill else 0.0)
            turn = (pad_at[2] if len(pad_at) > 2 else 0.0) - angle
            pad = [placed(corner, (pad_at[0], pad_at[1]), turn)
                   for corner in corners((-width / 2, -height / 2, width / 2, height / 2))]
            local += pad
            layers = [unquote(value) for value in (child(item, "layers") or [])[1:]]
            if len(item) > 2 and item[2] in ("thru_hole", "np_thru_hole") or "*.Cu" in layers or other in layers:
                far.append(box_of([placed(corner, origin, angle) for corner in pad]))
    if not local:
        return None
    body = box_of([placed(corner, origin, angle) for corner in corners(box_of(local))])
    return back, origin, body, far


def hidden(node):
    for holder in (node, child(node, "effects") or []):
        if "hide" in holder[1:]:
            return True
        flag = child(holder, "hide") if holder else None
        if flag and (len(flag) < 2 or flag[1] != "no"):
            return True
    return False


def text_boxes(node):
    """The box of a board text or text box (its layer, its box) or None."""
    layer = child(node, "layer")
    if not layer or unquote(layer[1]) not in MARK_LAYERS or hidden(node):
        return None
    name = unquote(layer[1])
    if node[0] == "gr_text_box":
        pts = child(node, "pts")
        points = [(float(xy[1]), float(xy[2])) for xy in (pts or [])[1:] if isinstance(xy, list) and xy[0] == "xy"]
        points += [tuple(numbers(node, key)[:2]) for key in ("start", "end") if len(numbers(node, key)) >= 2]
        return (name, box_of(points)) if points else None
    content = next((unquote(atom) for atom in node[1:] if isinstance(atom, str) and atom.startswith('"')), "")
    at = numbers(node, "at")
    if len(at) < 2:
        return None
    effects = child(node, "effects") or []
    font = child(effects, "font") if effects else None
    size = numbers(font, "size") if font else []
    height, width = (size + [1.0, 1.0])[:2] if len(size) < 2 else size[:2]
    thickness = (numbers(font, "thickness") or [0.15])[0] if font else 0.15
    lines = content.split("\\n")
    w = max(len(line) for line in lines) * GLYPH_ADVANCE * width + thickness
    h = height * (1 + LINE_PITCH * (len(lines) - 1)) + thickness
    justify = (child(effects, "justify") or [])[1:] if effects else []
    left = {"left": 0.0, "right": -w}.get(next((j for j in justify if j in ("left", "right")), ""), -w / 2)
    if "mirror" in justify:
        left = -w - left
    top = {"top": 0.0, "bottom": -h}.get(next((j for j in justify if j in ("top", "bottom")), ""), -h / 2)
    angle = at[2] if len(at) > 2 else 0.0
    return name, box_of([placed(corner, (at[0], at[1]), angle) for corner in corners((left, top, left + w, top + h))])


def graphic_boxes(node, layers=SILK_LAYERS):
    """A graphic's layer (one of `layers`) and the boxes it blocks with (a
    rectangle's four sides unless filled), or None."""
    layer = child(node, "layer")
    if not layer or unquote(layer[1]) not in layers:
        return None
    half = stroke_width(node) / 2
    head = node[0]
    if head in ("gr_poly", "gr_curve"):
        pts = child(node, "pts")
        points = [(float(xy[1]), float(xy[2])) for xy in (pts or [])[1:] if isinstance(xy, list) and xy[0] == "xy"]
        return (unquote(layer[1]), [grown(box_of(points), half)]) if points else None
    if head == "gr_circle":
        center, end = numbers(node, "center"), numbers(node, "end")
        if len(center) < 2 or len(end) < 2:
            return None
        radius = math.hypot(end[0] - center[0], end[1] - center[1]) + half
        return unquote(layer[1]), [(center[0] - radius, center[1] - radius, center[0] + radius, center[1] + radius)]
    start, end = numbers(node, "start"), numbers(node, "end")
    if len(start) < 2 or len(end) < 2:
        return None
    if head == "gr_rect":
        x0, y0, x1, y1 = box_of([start[:2], end[:2]])
        fill = child(node, "fill")
        if fill and len(fill) > 1 and fill[1] in ("solid", "yes"):
            return unquote(layer[1]), [grown((x0, y0, x1, y1), half)]
        return unquote(layer[1]), [grown(side, half) for side in
                                   ((x0, y0, x1, y0), (x0, y1, x1, y1), (x0, y0, x0, y1), (x1, y0, x1, y1))]
    points = [tuple(start[:2]), tuple(end[:2])]
    mid = numbers(node, "mid")
    if head == "gr_arc" and len(mid) >= 2:
        points.append(tuple(mid[:2]))
        (ax, ay), (bx, by), (cx, cy) = points[0], points[2], points[1]
        d = 2 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by))
        if abs(d) > 1e-9:
            ux = ((ax * ax + ay * ay) * (by - cy) + (bx * bx + by * by) * (cy - ay) + (cx * cx + cy * cy) * (ay - by)) / d
            uy = ((ax * ax + ay * ay) * (cx - bx) + (bx * bx + by * by) * (ax - cx) + (cx * cx + cy * cy) * (bx - ax)) / d
            radius = math.hypot(ax - ux, ay - uy)
            a0, am, a1 = (math.atan2(p[1] - uy, p[0] - ux) for p in ((ax, ay), (bx, by), (cx, cy)))
            sweep = (a1 - a0) % (2 * math.pi)
            if (am - a0) % (2 * math.pi) > sweep:
                sweep -= 2 * math.pi
            points += [(ux + radius * math.cos(a0 + sweep * k / 32), uy + radius * math.sin(a0 + sweep * k / 32))
                       for k in range(33)]
    return unquote(layer[1]), [grown(box_of(points), half)]


def clusters(graphics):
    """Groups (index, layer, boxes) whose boxes lie within CLUSTER_GAP of
    each other on one layer (union-find over a grid)."""
    parent = list(range(len(graphics)))

    def find(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i
    cell = 5.0
    buckets = {}
    for index, (_, layer, boxes) in enumerate(graphics):
        for box in boxes:
            g = grown(box, CLUSTER_GAP / 2)
            for gx in range(math.floor(g[0] / cell), math.floor(g[2] / cell) + 1):
                for gy in range(math.floor(g[1] / cell), math.floor(g[3] / cell) + 1):
                    for other, other_box in buckets.get((layer, gx, gy), []):
                        if find(other) != find(index) and within(box, other_box, CLUSTER_GAP):
                            parent[find(other)] = find(index)
                    buckets.setdefault((layer, gx, gy), []).append((index, box))
    groups = {}
    for index in range(len(graphics)):
        groups.setdefault(find(index), []).append(index)
    return list(groups.values())


def within(a, b, gap):
    """board_placer::marks' `overlaps`: the boxes lie within `gap`."""
    return a[0] < b[2] + gap and b[0] < a[2] + gap and a[1] < b[3] + gap and b[1] < a[3] + gap


def labels_of_movable(text, movable_spans):
    """The spans (start, end) of the board's marks that label a movable
    footprint at its designer position, as board_placer's attach_marks
    would at the input, and how many marks they make (a cluster of
    graphics is one). `movable_spans` are the movable footprints' spans."""
    parts = []
    for start, end in movable_spans:
        geometry = footprint_geometry(sexp(text[start:end]))
        if geometry:
            parts.append(geometry)
    # Parts sharing an origin claim nothing (attach_marks).
    parts = [part for part in parts if not any(
        other is not part and abs(other[1][0] - part[1][0]) < 0.01 and abs(other[1][1] - part[1][1]) < 0.01
        for other in parts)]
    if not parts:
        return [], 0
    marks, graphics, outline = [], [], []
    for start, end in top_level(text):
        head = re.match(r"\(([a-z_]+)", text[start:end])
        head = head.group(1) if head else ""
        if head in MARK_TEXTS:
            found = text_boxes(sexp(text[start:end]))
            if found:
                marks.append(([(start, end)], found[0], [found[1]]))
        elif head in MARK_GRAPHICS:
            node = sexp(text[start:end])
            edge = graphic_boxes(node, ("Edge.Cuts",))
            if edge:
                outline += edge[1]
                continue
            found = graphic_boxes(node)
            if found:
                graphics.append(((start, end), found[0], found[1]))
    frame = box_of([(b[0], b[1]) for b in outline] + [(b[2], b[3]) for b in outline]) if outline else None
    for group in clusters(graphics):
        boxes = [box for index in group for box in graphics[index][2]]
        bounds = box_of([(b[0], b[1]) for b in boxes] + [(b[2], b[3]) for b in boxes])
        if frame and (bounds[2] - bounds[0] > FRAME_SHARE * (frame[2] - frame[0])
                      or bounds[3] - bounds[1] > FRAME_SHARE * (frame[3] - frame[1])):
            continue
        marks.append(([graphics[index][0] for index in group], graphics[group[0]][1], boxes))
    dropped, count = [], 0
    for spans, layer, boxes in marks:
        back = layer.startswith("B.")
        for part_back, _, body, far in parts:
            mine = [body] if part_back == back else far
            if any(overlap_area(a, b) > 0 for a in mine for b in boxes):
                dropped += spans
                count += 1
                break
    return dropped, count


def unplace(board, point, remove_outline, keep=()):
    """Stacks every footprint with a net that is not locked (or in `keep`) at
    `point`; drops the Edge.Cuts graphics if asked, and the board's texts
    and silkscreen graphics that label a movable footprint at the
    designer's position (labels_of_movable). Returns the references of the
    footprints without nets, which stay where the designer put them, and
    how many labels were dropped (a cluster of graphics counts once)."""
    text = board.read_text()
    pieces, last, netless = [], 0, []
    pattern = re.compile(r"\((footprint|gr_line|gr_rect|gr_arc|gr_circle|gr_poly|gr_curve|gr_text_box|gr_text)[\s\"]")
    connected = r'\(pad [^\n]*[\s\S]*?\(net (?:\d+ )?"(?!unconnected-)[^"]+"\)'
    reference_pattern = r'\((?:property "Reference"|fp_text reference) "([^"]*)"'
    # The netless footprints stay, fixed by reference: a footprint with a
    # net that shares its reference stays too (Quanta75's mounting holes
    # are all "M2.5", some on GND: stacked, they were held at the stack by
    # the netless ones' "M2.5" and overlapped there).
    staying = set()
    for match in pattern.finditer(text):
        if match.group(1) == "footprint":
            block = text[match.start():block_end(text, match.start())]
            reference = re.search(reference_pattern, block)
            if reference and reference.group(1) and not re.search(connected, block):
                staying.add(reference.group(1))

    def movable(block):
        reference = re.search(reference_pattern, block)
        # A pad's net is `(net "X")` in KiCad 10 files and `(net 5 "X")`
        # before; only the first form was read, so every footprint of an
        # older file counted as netless and stayed fixed (89 of the 109
        # harvested tasks never placed anything until 2026-10-09).
        return re.search(connected, block) and not re.search(
            r"^\(footprint \"[^\"]*\"\s+(?:\(locked (?:yes)?\)|locked)", block) and not (
            reference and (reference.group(1) in keep or reference.group(1) in staying))
    spans = [(match.start(), block_end(text, match.start())) for match in pattern.finditer(text)
             if match.group(1) == "footprint"]
    dropped, labels = labels_of_movable(text, [(s, e) for s, e in spans if movable(text[s:e])])
    dropped = {start for start, _ in dropped}
    for match in pattern.finditer(text):
        start = match.start()
        if start < last:
            continue
        end = block_end(text, start)
        block = text[start:end]
        pieces.append(text[last:start])
        if start in dropped:
            pass
        elif match.group(1) == "footprint":
            reference = re.search(reference_pattern, block)
            if reference and reference.group(1) and not re.search(connected, block):
                netless.append(reference.group(1))
            if movable(block):
                # The footprint's own (at ...) is its first direct child.
                depth = 0
                for index, character in enumerate(block):
                    if character == "(":
                        depth += 1
                        if depth == 2 and block.startswith("(at ", index):
                            close = block.index(")", index)
                            parts = block[index + 4:close].split()
                            angle = f" {parts[2]}" if len(parts) > 2 else ""
                            block = block[:index] + f"(at {point[0]} {point[1]}{angle})" + block[close + 1:]
                            block = move_zones(block, point[0] - float(parts[0]), point[1] - float(parts[1]))
                            break
                    elif character == ")":
                        depth -= 1
            pieces.append(block)
        elif remove_outline and match.group(1) in OUTLINE_HEADS and '"Edge.Cuts"' in block:
            pass
        else:
            pieces.append(block)
        last = end
    pieces.append(text[last:])
    board.write_text("".join(pieces))
    return netless, labels


# KiCad's DRC reports at most this many findings of a type (verdict.rs,
# KICAD_FINDING_CAP): a designer count at or above it is a floor, so the
# strict rule subtracts only the findings it has at the same place.
KICAD_FINDING_CAP = 199
# How far (mm) an item may lie from the designer's for the finding to be at
# the same place (verdict.rs, SAME_PLACE_MM).
SAME_PLACE_MM = 0.05


# The strict rule's version, in every judged row (`strict_rule`) and in
# summary.json; compare.py warns when two runs were judged under different
# ones. 1: the designer's findings at the same place (2026-10-19). 2: also
# solder mask bridges of a designer's opening that bridges on the
# designer's board already (2026-10-21, `strict_mask_openings`). 3: a
# finding with one item is at the same place where its item is, within
# SAME_PLACE_MM, or where it is the same item (not a zone) with the same
# finding word for word; the same uuid alone no longer does, and a zone
# item KiCad places at (0, 0) has no place (2026-10-22). 4: a finding between
# items of one footprint only is the reference's (`footprint_own`); a finding
# at the same place is the reference's also of a type the reference has at
# KiCad's cap; a copper_edge_clearance is at the same place by its copper
# item, whichever piece of the outline KiCad names beside it (2026-10-23,
# Batch_1's mounting holes and GND ring). 5: a finding between a
# footprint's copper graphic of no net and a track or via of net N is the
# reference's when the reference pairs that graphic (its uuid) with a pad of
# net N of the same footprint, or pairs it with another pad of it and the
# run's verdict lists a pad of net N wired through it (`graphic_walls`,
# `forced_by_footprint`, 2026-11-11: a pad its own footprint's copper walls
# in cannot be connected without it).
STRICT_RULE = 5
# The designer's own board's solder mask bridges, kept in a task's work
# directory by designer_findings for the strict rule.
DESIGNER_BRIDGES = "designer-mask-bridges.json"
# KiCad's item descriptions: a graphic or a pad on a mask layer names the
# layer ("Rectangle of J_LCD1 on F.Mask", "PCB text 'RX' on B.Mask"); a
# pad's aperture is the pad's ("Pad 3 [GND] of J2 on F.Cu", "PTH pad 1
# [VCC] of SW4", "NPTH pad of SW4").
MASK_LAYER = re.compile(r"\b[FB]\.Mask\b")
PAD_ITEM = re.compile(r"^(?:N?PTH )?[Pp]ad\b")


def counting_findings(drc):
    """The findings of a DRC report that count (errors, not excluded, not
    cosmetic): (type, [(uuid, (x, y), description, the finding's
    description)]) each."""
    findings = []
    for violation in drc.get("violations", []):
        if not counts_as_error(violation):
            continue
        items = []
        for item in violation.get("items", []):
            position = item.get("pos")
            at = (position["x"], position["y"]) if position else None
            description = item.get("description") or ""
            # KiCad places a zone item at (0, 0) whatever the problem's
            # place: the finding's own position stands in where a report
            # has one (KiCad 10's has none).
            if zone_origin((None, at, description)) and violation.get("pos"):
                at = (violation["pos"]["x"], violation["pos"]["y"])
            items.append((item.get("uuid"), at, description, violation.get("description") or ""))
        findings.append((violation["type"], items))
    return findings


def all_findings(drc):
    """Every finding of a DRC report, excluded and of any severity, in
    counting_findings' form: the evidence of what the designer's board
    holds, not what counts (`graphic_walls`: a pad-graphic pairing the
    designer excluded is one they accepted)."""
    return counting_findings({"violations": [dict(violation, severity="error", excluded=False)
                                             for violation in drc.get("violations", [])]})


def zone_item(item):
    """Whether a finding's item is a zone (KiCad's description)."""
    return (item[2] if len(item) > 2 else "").startswith("Zone")


def zone_origin(item):
    """Whether a finding's item is a zone KiCad places at (0, 0): a place
    that says nothing about where the problem is."""
    return zone_item(item) and item[1] is not None and tuple(item[1]) == (0.0, 0.0)


def finding_text(item):
    """The description of the finding an item is of (counting_findings)."""
    return item[3] if len(item) > 3 else ""


def located(item):
    """Where a finding's item is, None where KiCad does not say (no
    position, or a zone at (0, 0): zone_origin)."""
    return None if zone_origin(item) else item[1]


def mask_opening(item):
    """Whether a finding's item is a mask opening: a graphic (or a pad
    without copper there) on F.Mask or B.Mask, or a pad (its aperture)."""
    description = item[2] if len(item) > 2 else ""
    if description.startswith(("Track", "Via", "Zone")):
        return False
    return bool(PAD_ITEM.match(description) or MASK_LAYER.search(description))


def bridged_openings(findings):
    """The mask openings of the solder_mask_bridge findings among
    `findings` (counting_findings of a designer's board): [(uuid, at)]."""
    return [(item[0], item[1]) for kind, items in findings or [] if kind == "solder_mask_bridge"
            for item in items if mask_opening(item)]


def prebridged(finding, openings):
    """Whether `finding` is a solder mask bridge between a mask opening
    that bridges on the designer's board already (`openings`, matched by
    uuid or by position within SAME_PLACE_MM) and a track or a zone: the
    bridge is the opening's (the designer's tracks along it stripped, the
    pour shows through; an aperture over pads of several nets bridges
    whatever leaves a pad inside). A via under an opening, a pad of
    another part and two items of ours are not."""
    kind, items = finding
    if kind != "solder_mask_bridge" or len(items) != 2:
        return False
    for index, item in enumerate(items):
        other = items[1 - index]
        other_description = other[2] if len(other) > 2 else ""
        if not mask_opening(item) or not other_description.startswith(("Track", "Zone")):
            continue
        uuid, at = item[0], item[1]
        for theirs, there in openings:
            if uuid is not None and uuid == theirs:
                return True
            if at is not None and there is not None and _distance(at, there) <= SAME_PLACE_MM:
                return True
    return False


# A finding's item that belongs to a footprint names it ("PTH pad 1 [GND]
# of M15", "Segment [<no net>] of AE1 on F.Cu"); a track, a via, a zone
# or a board graphic does not.
FOOTPRINT_ITEM = re.compile(r"\bof (\S+)(?: on [^ ]+)?$")


def footprint_own(finding):
    """Whether a finding is between items of one footprint only (its pads
    and its graphics: a mounting hole's ring of overlapping pads, an
    antenna's copper at its feed pad): the footprint's geometry and its
    pads' nets, which neither a placement nor a route changes (verdict.rs,
    footprint_own). A finding about the board as a whole (an invalid
    outline; verdict.rs, BOARD_KINDS) is never a footprint's own."""
    if finding[0] == "invalid_outline":
        return False
    owners = set()
    for item in finding[1]:
        match = FOOTPRINT_ITEM.search(item[2] if len(item) > 2 else "")
        if match is None:
            return False
        owners.add(match.group(1))
    return len(finding[1]) > 1 and len(owners) == 1


# A footprint's copper graphic of no net, as KiCad names it ("Polygon
# [<no net>] of AE1 on F.Cu", "Segment [<no net>] of AE1 on F.Cu").
OWN_GRAPHIC = re.compile(r"^(?:Polygon|Segment|Arc|Circle|Rectangle|Bezier|Line) \[<no net>\] "
                         r"of (\S+)(?: on [^ ]+)?$")
# A pad of a footprint and its net ("Pad 2 [GND] of AE1 on F.Cu", "PTH pad
# 1 [/ANT] of J1").
PAD_OF = re.compile(r"^(?:N?PTH )?[Pp]ad \S* ?\[(.*)\] of (\S+)(?: on [^ ]+)?$")
# A track or a via and its net ("Track [GND] on F.Cu, length 0.1 mm",
# "Via [GND] on F.Cu - B.Cu").
ROUTED_ITEM = re.compile(r"^(?:Track|Via|Arc track) \[(.*)\] on ")


def graphic_walls(reference, walled=None):
    """The (graphic uuid, net) pairs the reference has a finding between:
    a footprint's copper graphic of no net and a pad of that net of the
    same footprint (the pad walled in by its own footprint's copper). KiCad
    names one pair per item at most, so where the reference pairs the
    graphic with another pad of that footprint only (osprey's polygon with
    its ground pad, not its feed), the run's own record of the pads it
    wired through that graphic (`walled`: verdict.json's `walled_pads`)
    adds the pad's net: the designer's board shows the graphic over its own
    pads, the run shows which pad of which net it walls."""
    pairs = set()
    paired = set()
    for _, items in reference or []:
        graphics = [(item[0], OWN_GRAPHIC.match(item[2] if len(item) > 2 else "")) for item in items]
        pads = [PAD_OF.match(item[2] if len(item) > 2 else "") for item in items]
        for uuid, graphic in graphics:
            if graphic is None or uuid is None:
                continue
            for pad in pads:
                if pad is not None and pad.group(2) == graphic.group(1):
                    pairs.add((uuid, pad.group(1)))
                    paired.add((uuid, graphic.group(1)))
    for pad in walled or []:
        for graphic in pad.get("graphics", []):
            if (graphic.get("uuid"), pad.get("part")) in paired:
                pairs.add((graphic["uuid"], pad.get("net")))
    return pairs


def forced_by_footprint(finding, walls):
    """Whether a finding is a track or via of net N against a footprint's
    copper graphic of no net that the reference pairs with a pad of net N of
    that footprint (`graphic_walls`): the connection of a pad its own
    footprint's copper walls in, which KiCad reports whatever the route
    (docs/router.md, "A pad walled by its own footprint's copper"). Another
    net's track on the graphic, or a contact the reference does not pair,
    stays counted."""
    if len(finding[1]) != 2:
        return False
    graphic = [item for item in finding[1] if OWN_GRAPHIC.match(item[2] if len(item) > 2 else "")]
    routed = [ROUTED_ITEM.match(item[2] if len(item) > 2 else "") for item in finding[1]]
    routed = [match for match in routed if match is not None]
    if len(graphic) != 1 or len(routed) != 1 or graphic[0][0] is None:
        return False
    return (graphic[0][0], routed[0].group(1)) in walls


def tied_pad_crossing(finding, walled):
    """Whether a finding is between a pad that walls another net's pad of
    its own footprint (a Kelvin resistor's solder pad around its sense pad,
    a net tie's pads: verdict.json's `walled_pads` with a graphic of kind
    `pad <number>`, by uuid) and a track or via the run laid in that pad's
    corridors (`crossings`, by uuid). The footprint joins the two nets
    there; kicad-cli 10.0.8 reports such a crossing of a declared net tie
    at random (lower/own_copper.rs), and the designer's routed board
    carries the same findings. Any other contact with the pad stays
    counted."""
    if len(finding[1]) != 2:
        return False
    first, second = finding[1][0][0], finding[1][1][0]
    for pad in walled or []:
        walls = {graphic.get("uuid") for graphic in pad.get("graphics", [])
                 if str(graphic.get("kind", "")).startswith("pad ")}
        walls.discard(None)
        crossings = set(pad.get("crossings", []))
        if (first in walls and second in crossings) or (second in walls and first in crossings):
            return True
    return False


def outline_item(item):
    """Whether a finding's item is a piece of the board outline (KiCad's
    description: "Segment on Edge.Cuts", "Arc of REF** on Edge.Cuts")."""
    return (item[2] if len(item) > 2 else "").endswith("on Edge.Cuts")


def same_place(ours, theirs):
    """Whether finding `ours` is `theirs` at the same place: the same type
    and either the same items (uuids) moved together (the distances between
    them kept: a part's own finding goes with the part), or items at the
    same positions (verdict.rs, same_place). A finding of one item has no
    distances to keep: it is at the same place where its item is within
    SAME_PLACE_MM of theirs (`located`: never a zone KiCad places at
    (0, 0), as for a connection_width on a pour: the designer's 45 on
    USB_Keypad's GND pour answered for any of ours there until rule 3), or
    where it is the same item, not a zone, with the same finding word for
    word, KiCad's measured values included (a pad's annular ring, a
    footprint's courtyard: a property of the item, which moved with its
    part)."""
    if ours[0] != theirs[0] or not ours[1]:
        return False
    if ours[0] == "copper_edge_clearance":
        # The copper item decides: which piece of the outline KiCad names
        # beside it varies (the nearest of several within the clearance).
        mine = [item for item in ours[1] if not outline_item(item)]
        reference = [item for item in theirs[1] if not outline_item(item)]
        if mine and reference and (len(mine), len(reference)) != (len(ours[1]), len(theirs[1])):
            return same_place((ours[0], mine), (theirs[0], reference))
    if len(ours[1]) != len(theirs[1]):
        return False
    if len(ours[1]) == 1:
        mine, reference = ours[1][0], theirs[1][0]
        here, there = located(mine), located(reference)
        if here is not None and there is not None and _distance(here, there) <= SAME_PLACE_MM:
            return True
        text = finding_text(mine)
        return (mine[0] is not None and mine[0] == reference[0] and not zone_item(mine) and bool(text)
                and text == finding_text(reference))
    mine = [item[0] for item in ours[1]]
    reference = [item[0] for item in theirs[1]]
    if None not in mine and None not in reference and sorted(mine) == sorted(reference):
        at_ours = {item[0]: item[1] for item in ours[1]}
        at_theirs = {item[0]: item[1] for item in theirs[1]}
        rigid = True
        for index, first in enumerate(mine):
            for second in mine[index + 1:]:
                points = (at_ours[first], at_ours[second], at_theirs[first], at_theirs[second])
                if None in points:
                    continue
                if abs(_distance(points[0], points[1]) - _distance(points[2], points[3])) > SAME_PLACE_MM:
                    rigid = False
        if rigid:
            return True
    used = [False] * len(theirs[1])
    for item in ours[1]:
        at = item[1]
        if at is None:
            return False
        for index, their_item in enumerate(theirs[1]):
            other = their_item[1]
            if not used[index] and other is not None and _distance(at, other) <= SAME_PLACE_MM:
                used[index] = True
                break
        else:
            return False
    return True


def _distance(a, b):
    return ((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2) ** 0.5


def strict_findings(ours, reference, designer=None, walled=None, pairings=None):
    """Splits our findings (counting_findings) into the reference's at the
    same place and our own: {"new": {type: n}, "preexisting": {type: n},
    "unknown": [types the reference has at KiCad's cap], "mask_openings":
    n}. A finding of one footprint's own items (`footprint_own`) is the
    reference's: the footprint is there too, whether KiCad's capped report
    names it or not; so is a track or via against a footprint's own copper
    graphic that walls a pad of its net (`forced_by_footprint`), and one
    crossing a pad that walls another net's pad of its footprint
    (`tied_pad_crossing`). A finding
    the reference has at the same place is the
    reference's even of a type at KiCad's cap; every other finding of such
    a type is new (its type in "unknown"). `reference` None: no
    baseline, all are new. A solder mask bridge that is not the
    reference's is still not ours when a mask opening of it bridges on the
    reference (the stripped designer board) or on `designer` (the
    designer's own board, tracks and all: shipped bridged) and the other
    item is a track or a zone (`prebridged`); those are counted in
    "mask_openings", in neither "new" nor "preexisting". `pairings`: the
    baseline report's every finding, excluded ones too (`all_findings`),
    which `graphic_walls` reads beside `reference`."""
    if reference is None:
        reference, designer, pairings, walled = [], None, None, None
    counts = {}
    for kind, _ in reference:
        counts[kind] = counts.get(kind, 0) + 1
    openings = bridged_openings(reference) + bridged_openings(designer)
    walls = graphic_walls(list(reference) + list(pairings or []), walled)
    new, preexisting, unknown, mask_openings = {}, {}, [], 0
    used = [False] * len(reference)
    for finding in ours:
        kind = finding[0]
        if footprint_own(finding) or forced_by_footprint(finding, walls) or tied_pad_crossing(finding, walled):
            preexisting[kind] = preexisting.get(kind, 0) + 1
            continue
        for index, theirs in enumerate(reference):
            if not used[index] and same_place(finding, theirs):
                used[index] = True
                preexisting[kind] = preexisting.get(kind, 0) + 1
                break
        else:
            if counts.get(kind, 0) >= KICAD_FINDING_CAP:
                if kind not in unknown:
                    unknown.append(kind)
                new[kind] = new.get(kind, 0) + 1
            elif prebridged(finding, openings):
                mask_openings += 1
            else:
                new[kind] = new.get(kind, 0) + 1
    return {"new": new, "preexisting": preexisting, "unknown": unknown, "mask_openings": mask_openings}


class StrictBaseline:
    """The strict rule's baseline for one task: KiCad's DRC of the
    designer's board stripped as run.py strips it (`strip-kicad-tracks`:
    tracks, vias and small zones go; pours and the placement stay), through
    drc-kicad-board's cache. Taken only when a result has errors that count;
    `findings()` is None without a baseline (the task has no designer
    budget, or the check failed: then every error counts)."""

    def __init__(self, directory, board_id, work, binary, enabled=True):
        self.directory, self.board_id, self.work, self.binary = Path(directory), board_id, work, binary
        self.enabled = enabled and binary is not None
        self.taken = False
        self.result = None
        self.error = None

    def findings(self):
        if not self.enabled or self.taken:
            return self.result
        self.taken = True
        project = self.work / "baseline"
        try:
            if not has_drc_command(self.binary):
                self.error = "the binary has no drc-kicad-board"
                return None
            project.mkdir(parents=True, exist_ok=True)
            original = self.directory / f"{self.board_id}.kicad_pcb"
            for extension in (".kicad_pro", ".kicad_dru"):
                sidecar = original.with_suffix(extension)
                if sidecar.is_file():
                    shutil.copyfile(sidecar, project / sidecar.name)
            board = project / original.name
            harness_common.run_group(strip_command(self.binary, original, board),
                                     capture_output=True, check=True, timeout=600)
            report = self.work / "baseline-drc.json"
            harness_common.run_group([str(self.binary), "drc-kicad-board", str(project), self.board_id,
                                      str(report)], capture_output=True, timeout=900)
            self.result = counting_findings(json.loads(report.read_text()))
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            self.error = str(error)[:200]
            self.result = None
        finally:
            shutil.rmtree(project, ignore_errors=True)
        return self.result

    def pairings(self):
        """Every finding of the stored baseline report, excluded ones too
        (`all_findings`), for `graphic_walls`; None without the report."""
        try:
            return all_findings(json.loads((self.work / "baseline-drc.json").read_text()))
        except (OSError, ValueError):
            return None

    def designer(self):
        """The designer's own board's solder mask bridges (designer_findings
        keeps them as `designer-mask-bridges.json`): counting_findings, or
        None where there is no such file."""
        report = self.work / DESIGNER_BRIDGES
        try:
            return counting_findings(json.loads(report.read_text()))
        except (OSError, ValueError):
            return None


def strict_native(result_directory, baseline):
    """The strict rule on the result's drc.json: strict_findings against the
    baseline (taken only when the result has errors that count), and
    whether it is clean without any subtraction; None without a report."""
    report = result_directory / "drc.json"
    if not report.exists():
        return None
    drc = json.loads(report.read_text())
    ours = counting_findings(drc)
    reference = baseline.findings() if (ours and baseline is not None) else None
    designer = baseline.designer() if (reference is not None and any(
        kind == "solder_mask_bridge" for kind, _ in ours)) else None
    walled = None
    try:
        walled = json.loads((result_directory / "verdict.json").read_text()).get("walled_pads")
    except (OSError, ValueError):
        pass
    pairings = baseline.pairings() if reference is not None else None
    split = strict_findings(ours, reference, designer, walled, pairings)
    split["clean"] = not ours and not drc.get("unconnected_items")
    if ours and baseline is not None and baseline.enabled and reference is None:
        split["baseline_error"] = baseline.error or "no baseline"
    return split


def strict_row(row, strict, unexpected=()):
    """The strict rule's fields of a row (after `native` was set)."""
    if strict is None:
        row["pass_strict"] = False
        return
    row["strict_rule"] = STRICT_RULE
    row["new_findings_strict"] = strict["new"]
    if strict["preexisting"]:
        row["preexisting_strict"] = strict["preexisting"]
    if strict.get("mask_openings"):
        # Solder mask bridges of a designer's opening that bridges on the
        # designer's board already (prebridged): not counted, not hidden.
        row["strict_mask_openings"] = strict["mask_openings"]
    if strict["unknown"]:
        row["strict_unknown"] = strict["unknown"]
    if strict.get("baseline_error"):
        row["strict_baseline_error"] = strict["baseline_error"]
    row["clean_without_subtraction"] = strict["clean"]
    # The pass rule's own function (compare.py's), on the fields just set.
    row["pass_strict"] = bool(not unexpected and compare.passes_strict(row))


def verified_schematic_parity(work, board_id, verdict):
    """The saved layout's native parity count, or None without proof."""
    if not isinstance(board_id, str) or not board_id or Path(board_id).name != board_id:
        return None
    layout = work / "layout"
    result = layout / "result"
    pcb = f"{board_id}.kicad_pcb"
    schematic = f"{board_id}.kicad_sch"
    if not (result / pcb).is_file() or not (result / schematic).is_file():
        return None
    verification = harness_common.read_json(result / "verification.json")
    drc = harness_common.read_json(result / "drc.json")
    erc = harness_common.read_json(result / "erc.json")
    if not all(isinstance(report, dict) for report in (verdict, verification, drc, erc)):
        return None
    if verdict.get("kicad_checked") is not True or verification.get("board_id") != board_id:
        return None
    # The layout's paired ERC and DRC distinguish schematic verification
    # from its board-only path, which writes a synthetic empty ERC report.
    # The separate copper DRC under work/drc/ can also contain an empty
    # schematic_parity array without having run schematic parity.
    version = drc.get("kicad_version")
    sheets = erc.get("sheets")
    if (not isinstance(version, str) or not version or erc.get("kicad_version") != version
        or not isinstance(sheets, list) or not sheets
        or not isinstance(drc.get("source"), str) or Path(drc["source"]).name != pcb
        or not isinstance(erc.get("source"), str) or Path(erc["source"]).name != schematic):
        return None
    severities = drc.get("included_severities")
    parity = drc.get("schematic_parity")
    if (not isinstance(severities, list)
        or not all(level in severities for level in ("error", "warning", "exclusion"))
        or not isinstance(parity, list)):
        return None
    count = len(parity)
    recorded = [report.get("schematic_parity_issues") for report in (verification, verdict)]
    if any(type(value) is not int or value != count for value in recorded):
        return None
    return count


def completed_schematic_layout(row, verdict):
    """Whether both the runner and the binary confirm complete layout."""
    statuses = [row.get("verdict"), verdict.get("status")]
    exits = [row.get("exit"), verdict.get("exit_code")]
    misses = [row.get("missed"), verdict.get("constraints_missed")]
    if (any(isinstance(status, str) and status != "complete" for status in statuses)
        or any(type(code) is int and code != 0 for code in exits)
        or any(isinstance(found, list) and found for found in misses)):
        return False
    if (all(status == "complete" for status in statuses)
        and all(type(code) is int and code == 0 for code in exits)
        and all(isinstance(found, list) and not found for found in misses)):
        return True
    return None


def stored_copper_evidence(work, board_id, verdict, check_stored):
    """Use the exact PCB's stored-fill proof or check it afresh."""
    result = work / "layout/result"
    board = result / f"{board_id}.kicad_pcb"
    refilled = harness_common.read_json(result / "drc.json")
    if not isinstance(refilled, dict):
        return None
    version = refilled.get("kicad_version")
    proof = stored_copper.verified_fill(board, verdict.get("fill_publication"), version)
    if proof is not None or not check_stored:
        return proof
    started = time.monotonic()
    proof, report = stored_copper.check(board, version)
    if proof is None:
        return None
    try:
        # The historical strict score already judges refilled error findings.
        new = strict_findings(counting_findings(report), counting_findings(refilled))["new"]
    except (KeyError, TypeError, ValueError):
        return None
    return {**proof, "new_findings_strict": new, "seconds": round(time.monotonic() - started, 3)}


def record_schematic_acceptance(row, work, board_id, check_stored=False):
    """Add schematic acceptance without changing the legacy pass scores."""
    if row.get("mode") != "schematic":
        return row
    verdict = harness_common.read_json(work / "layout/verdict.json")
    verdict = verdict if isinstance(verdict, dict) else {}
    verified = verified_schematic_parity(work, board_id, verdict)
    parity = row.get("parity")
    checked = verified is not None and (parity is None or (type(parity) is int and parity == verified))
    row["parity_checked"] = checked
    strict = False if row.get("pass_strict") is False else compare.passes_strict(row)
    required = (strict, completed_schematic_layout(row, verdict),
                verified == 0 if checked else None)
    stored = (stored_copper_evidence(work, board_id, verdict, check_stored and all(required))
              if checked else None)
    row["stored_copper"] = stored
    stored_ok = ((stored["unconnected"] == stored["parity"] == 0
                  and not stored.get("new_findings_strict")) if stored is not None else None)
    required += (stored_ok,)
    if any(gate is False for gate in required):
        row["pass_schematic"] = False
    elif all(gate is True for gate in required):
        row["pass_schematic"] = True
    else:
        row["pass_schematic"] = None
    return row


def schematic_acceptance_summary(rows):
    return {
        "rows": len(rows),
        "passed": sum(row.get("pass_schematic") is True for row in rows),
        "failed": sum(row.get("pass_schematic") is False for row in rows),
        "unknown": sum(row.get("pass_schematic") is None for row in rows),
        "parity_unverified": sum(row.get("parity_checked") is not True for row in rows),
        "stored_copper_unverified": sum(row.get("stored_copper") is None for row in rows),
    }


def pin_work_rate(given, environ):
    """The work rates every board runs at, and PCB_WORK_RATE in `environ`
    (which every board's binary inherits) set accordingly: `given`
    (--work-rate) is pinned there; else what `environ` holds stays; else
    nothing is set and the binary applies the reference's by itself
    (REFERENCE_WORK_RATE is returned: the rates, not a pin). `measured` is
    refused: no binary since 2026-12-04 applies what it measures."""
    if given == "measured":
        raise ValueError("--work-rate measured is gone: since 2026-12-04 a binary applies the reference's rates "
                         "whatever it measures (the measurement only predicts the wall clock and stretches the "
                         "guards); leave --work-rate out, or give '<expansions/s>[,<placer units/s>]'")
    if given:
        environ["PCB_WORK_RATE"] = given
    return environ.get("PCB_WORK_RATE") or REFERENCE_WORK_RATE


def work_rate_sources(rows):
    """{source: rows} over the rows whose binary said where its rates came
    from (summary.json): `reference` (the default), `PCB_WORK_RATE` (pinned
    by --work-rate or the environment), `config` (the router settings), and
    `measured` from a binary before 2026-12-04 that nothing pinned."""
    counts = {}
    for row in rows:
        source = row.get("work_rate_source")
        if source is not None:
            counts[source] = counts.get(source, 0) + 1
    return dict(sorted(counts.items()))


def measured_rates_warning(rows):
    """What to say when rows ran at rates their binary measured (a binary
    from before 2026-12-04 without a pin): they do not compare with rows
    at the reference's rates. None when there is none."""
    count = work_rate_sources(rows).get("measured", 0)
    if not count:
        return None
    return (f"{count} row(s) ran at the rates their binary measured at its start (a binary from before "
            f"2026-12-04): they depend on the machine's load; rerun with --work-rate {REFERENCE_WORK_RATE}")


def measured_rates(rows):
    """The median of the work rates the rows' binaries measured, and their
    work over wall clock (summary.json)."""
    def median(key):
        values = sorted(row[key] for row in rows if row.get(key) is not None)
        return values[len(values) // 2] if values else None
    return {"work_rate_measured_median": median("work_rate_measured"),
            "placer_work_rate_measured_median": median("placer_work_rate_measured"),
            "work_wall_ratio_median": median("work_wall_ratio")}


def verdict_extras(row, verdict):
    """The binary's repairs and the result-changing environment it echoed
    (verdict.json; binaries since the verdict-integrity change)."""
    if not verdict:
        return
    if verdict.get("repairs") is not None:
        row["repairs"] = verdict["repairs"]
    if verdict.get("environment"):
        row["environment"] = verdict["environment"]
    # The work rates the binary ran at and what it measured, and its work
    # over its wall clock (binaries since the runtime calibration).
    for key in ("work_rate", "placer_work_rate", "work_rate_source", "work_rate_measured",
                "placer_work_rate_measured", "work_wall_ratio", "wall_stretch"):
        if verdict.get(key) is not None:
            row[key] = round(verdict[key], 3) if key == "work_wall_ratio" else verdict[key]


def killed(code):
    """Whether a binary's exit code is none of its verdict's (0 to 4,
    docs/agents/verdict.md): a signal (negative: the OOM killer's -9,
    a crash's -11), a shell's 128 + n, a panic past the verdict. Such a
    run wrote whatever it had at that moment (route mode's best attempt
    before x1500): its files are not a result."""
    return isinstance(code, int) and not isinstance(code, bool) and not 0 <= code <= 4


def killed_text(code, output):
    """The `error` of a killed run."""
    if code < 0:
        try:
            name = signal.Signals(-code).name
        except ValueError:
            name = "?"
        return f"killed by signal {-code} ({name})"
    last = output.strip().splitlines()[-1][:200] if output.strip() else "no output"
    if code > 128:
        return f"exit {code} (a signal {code - 128} through a shell?): {last}"
    return f"exit {code}, none of the verdict's: {last}"


def killed_row(row, code, output):
    """The row of a run that was killed (`killed`): `error` and `killed`
    set, `cut: ["killed"]` (the machine, not the binary, ended it), no
    judging of whatever it left (compare.py counts it as a failure)."""
    row.update(exit=code, killed=True, error=killed_text(code, output), cut=["killed"], **{"pass": False})
    return row


def native(result_directory, allowed=None):
    """KiCad's copper errors and unconnected items on the result; `allowed`
    errors per type (the designer's own board's) are not counted."""
    report = result_directory / "drc.json"
    if not report.exists():
        return None
    drc = json.loads(report.read_text())
    errors = error_counts(drc)
    for kind, count in (allowed or {}).items():
        if kind in errors:
            errors[kind] -= count
            if errors[kind] <= 0:
                del errors[kind]
    return {"errors": errors, "unconnected": len(drc.get("unconnected_items", []))}


_DRC_COMMAND = {}


def has_drc_command(binary):
    """Whether `binary` has `drc-kicad-board` (KiCad's DRC through its DRC
    cache, x802 and later); asked once per binary, so that runs of older
    snapshots keep calling kicad-cli."""
    key = str(binary)
    if key not in _DRC_COMMAND:
        try:
            listed = harness_common.run_group([key, "--help"], capture_output=True, text=True, timeout=60).stdout
        except (OSError, subprocess.TimeoutExpired):
            listed = ""
        _DRC_COMMAND[key] = "drc-kicad-board" in listed
    return _DRC_COMMAND[key]


# The designer's vias in pads (docs/router.md, "Vias in BGA pads"): the
# stripped board the binary gets has none, so the harness says what the
# designer's board shows, as the task's constraints say where the designer
# put the parts. score-kicad-board's `vias_in_pads_at` (filled or not) on
# the designer's board, one `via_in_pad` entry per part with its footprint
# and its vias' most common size; a binary without the list (before
# 2026-10-28) gives none, and the task's own `via_in_pad` wins. A binary
# of 2026-11-06 or later adds the vias in large SMD pads
# (`vias_in_large_pads_at`: Sisu_SSE-9's dome switches, a 4 mm pad inside
# another net's ring): evidence for the rule, which puts vias only in
# enclosed pads. The sites are kept per board file (its SHA-256) in
# VIA_SITES_CACHE, the large pads' under `large:<SHA-256>`: a panel's
# score takes minutes.
DESIGNER_VIAS_IN_PADS = {}
# Why the designer's score is missing, by the same key: score-kicad-board
# ran past SCORE_TIMEOUT_SECONDS.
DESIGNER_SCORE_MISSING = {}
VIA_SITES_CACHE = ROOT / "build" / "designer-vias-in-pads.json"
VIA_SITES_LOCK = threading.Lock()


VIA_IN_PAD_BINARIES = {}

# How long score-kicad-board may take on one board before the harness gives
# up on it (the score recorded as missing, `score_missing`): ten times the
# slowest board measured (2026-11-10: about 47 CPU s on the 109 designer
# boards, the nightly's 159 routed ones, the 46 expansion and the 56
# held-out boards; 45 s Keel, 24 s ZeyBack). Until then there was no limit,
# and one designer's board (ZeyBack, 5353 pours) ran 54 minutes and stalled
# a run.
SCORE_TIMEOUT_SECONDS = 500


def bounded_score(binary, directory, board_id, row, side):
    """quality.score within SCORE_TIMEOUT_SECONDS: past it None, and the
    row's `score_missing` names the side ("designer", "ours") and why."""
    try:
        return quality.score(binary, directory, board_id, timeout=SCORE_TIMEOUT_SECONDS)
    except quality.ScoreTimeout as error:
        row.setdefault("score_missing", {})[side] = str(error)
        return None


def lists_vias_in_pads(binary):
    """Whether `binary` reads a `via_in_pad` list (2026-10-28 and later):
    its score-kicad-board reports `filled_vias_in_pads`, asked of an empty
    board once per binary. The cache below holds what newer binaries
    found; an older binary gets no entries from it."""
    return "filled_vias_in_pads" in via_in_pad_probe(binary)


def lists_vias_in_large_pads(binary):
    """Whether `binary`'s score-kicad-board lists the vias in large SMD
    pads (`vias_in_large_pads`, 2026-11-06 and later)."""
    return "vias_in_large_pads" in via_in_pad_probe(binary)


def via_in_pad_probe(binary):
    """score-kicad-board's manufacturing keys on an empty board, once per
    binary."""
    key = str(binary)
    if key not in VIA_IN_PAD_BINARIES:
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "probe.kicad_pcb").write_text(
                '(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user)))\n')
            report = bounded_score(binary, directory, "probe", {}, "probe") or {}
        VIA_IN_PAD_BINARIES[key] = set((report.get("manufacturing") or {}).keys())
    return VIA_IN_PAD_BINARIES[key]


def designer_via_sites(binary, directory, board_id):
    """score-kicad-board's `vias_in_pads_at` on the designer's board, from
    VIA_SITES_CACHE where it holds the board; None when the binary gives
    no list (`lists_vias_in_pads`). quality.ScoreTimeout past
    SCORE_TIMEOUT_SECONDS."""
    if not lists_vias_in_pads(binary):
        return None
    board = Path(directory) / f"{board_id}.kicad_pcb"
    digest = file_sha256(board)
    large = lists_vias_in_large_pads(binary)
    with VIA_SITES_LOCK:
        try:
            cached = json.loads(VIA_SITES_CACHE.read_text())
        except (OSError, ValueError):
            cached = {}
    if digest in cached and not large:
        return cached[digest]
    if digest in cached and f"large:{digest}" in cached:
        return cached[digest] + cached[f"large:{digest}"]
    report = quality.score(binary, directory, board_id, timeout=SCORE_TIMEOUT_SECONDS, stored=True) or {}
    manufacturing = report.get("manufacturing") or {}
    if "filled_vias_in_pads" not in manufacturing:
        return None
    sites = manufacturing.get("vias_in_pads_at") or []
    large_sites = manufacturing.get("vias_in_large_pads_at") or []
    with VIA_SITES_LOCK:
        try:
            cached = json.loads(VIA_SITES_CACHE.read_text())
        except (OSError, ValueError):
            cached = {}
        cached[digest] = sites
        if large:
            cached[f"large:{digest}"] = large_sites
        try:
            VIA_SITES_CACHE.parent.mkdir(parents=True, exist_ok=True)
            temporary = VIA_SITES_CACHE.with_name(f"{VIA_SITES_CACHE.name}.{os.getpid()}.tmp")
            temporary.write_text(json.dumps(cached, sort_keys=True))
            temporary.replace(VIA_SITES_CACHE)
        except OSError:
            pass
    return sites + (large_sites if large else [])


def designer_vias_in_pads(binary, directory, board_id):
    key = (str(binary), str(directory), board_id)
    if key not in DESIGNER_VIAS_IN_PADS:
        try:
            sites = designer_via_sites(binary, directory, board_id) or []
        except quality.ScoreTimeout as error:
            # No vias in pads from the designer's board, and the rows say
            # why (`with_designer_vias`).
            DESIGNER_SCORE_MISSING[key] = str(error)
            sites = []
        parts = {}
        for site in sites:
            parts.setdefault((site["part"], site["footprint"]), []).append(site)
        entries = []
        for (part, footprint), members in sorted(parts.items()):
            sizes = {}
            for site in members:
                size = (round(site["diameter_mm"], 6), round(site["drill_mm"], 6))
                sizes[size] = sizes.get(size, 0) + 1
            # The most common size, the smaller first on a tie.
            size = max(sorted(sizes), key=lambda candidate: (sizes[candidate], tuple(-v for v in candidate)))
            pads = sorted({site["pad"] for site in members})
            entry = {"part": part, "footprint": footprint,
                     "source": f"the designer's board has {len(members)} via{'s' if len(members) != 1 else ''} "
                               f"in {part}'s pads {', '.join(pads)}"}
            if size[1] > 0 and size[0] > size[1]:
                entry["via_mm"] = list(size)
            entries.append(entry)
        DESIGNER_VIAS_IN_PADS[key] = entries
    return DESIGNER_VIAS_IN_PADS[key]


def with_designer_vias(router, row, arguments, directory, board_id):
    """`router` with the designer's vias in pads as its `via_in_pad`
    entries (`designer_vias_in_pads`), unless the task sets the key or
    `--designer-via-in-pad off`; the row names the parts."""
    if arguments.designer_via_in_pad == "off" or "via_in_pad" in router:
        return router
    entries = designer_vias_in_pads(arguments.binary, directory, board_id)
    missing = DESIGNER_SCORE_MISSING.get((str(arguments.binary), str(directory), board_id))
    if missing:
        row.setdefault("score_missing", {})["designer"] = missing
    if not entries:
        return router
    row["via_in_pad"] = [entry["part"] for entry in entries]
    return {**router, "via_in_pad": entries}


def designer_findings(directory, board_id, work, binary=None):
    """Copper errors per type on the designer's own routed board, which a
    task from a real board need not do better than (harvested boards come
    with their makers' DRC findings: fiducials near holes, rules tightened
    later). With a binary that has `drc-kicad-board` the check goes through
    its DRC cache (every severity in the report; errors are counted alike)."""
    reference = work / "reference"
    report = reference / "drc.json"
    if binary is not None and has_drc_command(binary):
        reference.mkdir(parents=True, exist_ok=True)
        command, cwd = [str(binary), "drc-kicad-board", str(directory), board_id, str(report)], None
    else:
        shutil.copytree(directory, reference, ignore=COPY_IGNORE)
        command = ["kicad-cli", "pcb", "drc", "--refill-zones", "--severity-error", "--format", "json",
                   "-o", "drc.json", f"{board_id}.kicad_pcb"]
        cwd = reference
    try:
        # A process group of its own: a timeout kills kicad-cli with it.
        harness_common.run_group(command, cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                 timeout=600)
    except (OSError, subprocess.TimeoutExpired):
        return {}
    if not report.exists():
        return {}
    violations = json.loads(report.read_text()).get("violations", [])
    counts = error_counts({"violations": violations})
    # The strict rule's openings that the designer shipped bridged
    # (StrictBaseline.designer): the solder mask bridges alone, small.
    bridges = [violation for violation in violations if violation.get("type") == "solder_mask_bridge"]
    if bridges:
        (work / DESIGNER_BRIDGES).write_text(json.dumps({"violations": bridges}))
    shutil.rmtree(reference, ignore_errors=True)
    return counts



def own_peak_mb(pid):
    """The process's own peak resident set so far (VmHWM), in MB."""
    try:
        with open(f"/proc/{pid}/status") as status:
            for line in status:
                if line.startswith("VmHWM:"):
                    return int(line.split()[1]) / 1024
    except OSError:
        pass
    return 0.0


# One tier at a time on the machine (README.md, "How to measure"): run.py
# takes this lock itself (flock) for a tier run or a whole task list, so the
# discipline no longer depends on each agent writing `flock ... run.py`.
LOCK_FILE = ROOT / "build/quick-tier.lock"


def lock_holders(path):
    """The pids that hold a flock on `path` (from /proc/locks; blocked
    waiters are not listed as holders). Empty when unknown."""
    try:
        status = os.stat(path)
        with open("/proc/locks") as locks:
            lines = locks.readlines()
    except OSError:
        return []
    device = f"{os.major(status.st_dev):02x}:{os.minor(status.st_dev):02x}:{status.st_ino}"
    holders = []
    for line in lines:
        fields = line.split()
        if "->" in fields or len(fields) < 6 or fields[1] != "FLOCK":
            continue
        if fields[5] == device:
            holders.append(int(fields[4]))
    return holders


def ancestors(pid=None):
    """The pids above `pid` (default: this process) up to init."""
    found, pid = [], pid or os.getpid()
    while pid > 1:
        try:
            with open(f"/proc/{pid}/stat") as stat:
                # The command may hold spaces and parentheses: the fields
                # after the last ")" are fixed.
                pid = int(stat.read().rsplit(")", 1)[1].split()[1])
        except (OSError, IndexError, ValueError):
            break
        found.append(pid)
    return found


def describe_process(pid):
    """`pid` and its command line, for the waiting message."""
    try:
        command = Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace").strip()
    except OSError:
        command = "?"
    return f"pid {pid}: {command[:300]}"


def lock_holder_text(path, holders):
    """Who holds the lock: the holders' command lines, else what the
    holder wrote into the lock file (run.py writes its pid and command)."""
    if holders:
        return "; ".join(describe_process(pid) for pid in holders)
    try:
        written = Path(path).read_text().strip()
    except OSError:
        written = ""
    return written[:300] or "unknown (no holder in /proc/locks)"


def take_lock(path=LOCK_FILE, poll_seconds=30, log=None):
    """Takes the machine's tier lock (an exclusive flock on `path`), waiting
    as long as it takes and saying who holds it (again whenever the holder
    changes). Returns the open file descriptor (kept open for the run's
    life; never inherited by the boards' processes), or None when a process
    above this one holds it already (the older `flock
    build/quick-tier.lock run.py ...`). The wait is a blocking flock, as
    flock(1)'s, so that a run waits its turn beside those: a waiter that
    polled would lose every release to them."""
    log = log or (lambda text: print(text, file=sys.stderr, flush=True))
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    descriptor = os.open(path, os.O_RDWR | os.O_CREAT, 0o644)
    started = time.monotonic()
    try:
        fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        holders = lock_holders(path)
        if set(holders) & set(ancestors()):
            os.close(descriptor)
            log(f"lock {path}: held by this run's caller (pid {', '.join(map(str, holders))})")
            return None
        said = lock_holder_text(path, holders)
        log(f"lock {path}: waiting for {said}")
        done = threading.Event()

        def watch():
            nonlocal said
            while not done.wait(poll_seconds):
                text = lock_holder_text(path, lock_holders(path))
                if text != said:
                    log(f"lock {path}: waiting for {text} (waited {time.monotonic() - started:.0f} s)")
                    said = text

        watcher = threading.Thread(target=watch, daemon=True)
        watcher.start()
        try:
            fcntl.flock(descriptor, fcntl.LOCK_EX)
        finally:
            done.set()
            watcher.join()
    waited = time.monotonic() - started
    os.ftruncate(descriptor, 0)
    os.write(descriptor, f"pid {os.getpid()}: {' '.join(sys.argv)[:1000]}\n".encode())
    log(f"lock {path}: taken" + (f" after {waited:.0f} s" if waited >= 1 else ""))
    return descriptor


def run_measured(command, timeout=None, env=None, on_start=None, watch=None):
    """Runs `command` with its output captured, in a process group of its
    own. Returns (exit code, or "timeout" after killing its group, or "reused" after killing it when
    `watch`, given each line of the output as it comes, returned true for one (--reuse: the placement
    has been routed before); output; peak resident set in MB; the
    command's own peak in MB; CPU seconds of the process tree). The first peak is wait4's ru_maxrss: the
    largest of the process and the children it waited for (kicad-cli's DRC
    alone takes 2.2 GB, on any board), for this process alone, so that jobs
    side by side do not see each other's peaks. The second is the
    process's own VmHWM, sampled twice a second: the router's memory.
    `on_start` gets the pid."""
    # A process group of its own: a timeout kills the binary and its
    # kicad-cli together, and whatever the binary leaves behind is killed
    # when it ends (end_group).
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env,
                               start_new_session=True)
    if on_start:
        on_start(process.pid)
    chunks = []
    stop = threading.Event()

    def read():
        if watch is None:
            chunks.append(process.stdout.read())
            return
        for line in iter(process.stdout.readline, b""):
            chunks.append(line)
            if not stop.is_set() and watch(line.decode(errors="replace")):
                stop.set()

    reader = threading.Thread(target=read, daemon=True)
    reader.start()
    deadline = None if timeout is None else time.monotonic() + timeout
    own = 0.0
    while True:
        own = max(own, own_peak_mb(process.pid))
        pid, status, usage = os.wait4(process.pid, os.WNOHANG)
        if pid:
            code = os.waitstatus_to_exitcode(status)
            break
        if deadline is not None and time.monotonic() > deadline:
            harness_common.kill_group(process.pid)
            _, status, usage = os.wait4(process.pid, 0)
            code = "timeout"
            break
        if stop.is_set():
            harness_common.kill_group(process.pid)
            _, status, usage = os.wait4(process.pid, 0)
            code = "reused"
            break
        time.sleep(0.5)
    # Reaped here: Popen must not wait for it again.
    process.returncode = code if isinstance(code, int) else -9
    # The rest of its group (a timed-out board's kicad-cli, a child the
    # binary left running): killed, and waited for until it is gone, so
    # that the memory gate admits the next board only once this board's
    # whole tree has ended.
    harness_common.end_group(process.pid)
    reader.join(60)
    output = b"".join(chunks).decode(errors="replace")
    return code, output, round(usage.ru_maxrss / 1024), round(own), round(usage.ru_utime + usage.ru_stime, 1)


class MemoryGate:
    """Admits a board against the machine's memory ledger
    (harness_common.admit: the live reservations of every run on the
    machine and this board's expected peak within the machine's memory
    less the ledger's margin, and MemAvailable less what the reserving
    runs are still expected to grow by leaving `minimum_gb`), and reserves
    the expected peak for it there at once, under the ledger's lock. The
    reservation is handed to the board's binary when it starts (`started`:
    it then lives as long as that process; a binary since x1590 replaces
    it with its own, which grows with the router's maps and KiCad's
    check, and since 2026-10-27 is at least the handed one, `granted_mb`)
    and released when the board is done. Until 2026-10-22 the
    reservations were this process's alone (other runs on the machine did
    not see them) and only MemAvailable counted. A board that has waited
    `drain_after` seconds has the ledger drain for it (harness_common.
    drain_allows; --ledger-drain-after), while the ledger could start it,
    past `drain_max` seconds of its wait strictly (harness_common.
    drain_state; --ledger-drain-max; since 2026-10-28, before it ended
    there); a board larger than the ledger's capacity ends after
    `drain_max` (harness_common.TooLarge); `priority` "nightly" (--ledger-
    priority nightly) puts its boards first among the waiters and has the
    ledger drain for them at once. A board's reservation carries its
    expected end (the tier's seconds), which the drain reads.

    The floor (fixed since 2026-12-10): `minimum_gb` (--min-free-gb) when
    given; None, per board (harness_common.start_floor_mb: 2 GB to keep and
    the overshoot of the board's kind from `sidecar`, estimates.json). From
    2026-10-27 until then it also held the outside memory's growth from the
    ledger's headroom samples, 16-17 GB on this machine, and boards of
    1.2 GB waited up to an hour with 26 GB available. `sample`: the gate
    samples the machine beside the ledger every 10 s while the run goes
    (harness_common.HeadroomSampler; a record, no start reads it).

    Every binary of a board runs inside the board's reservation (since
    2026-10-27): the board's own binary takes it over (`started`), the
    others (the designer's DRC and the strict baseline's, the route's
    check of its result, strip-kicad-tracks) get PCB_MAKER_LEDGER_INSIDE
    naming it (`inside_environment`, through harness_common.run_group on
    the board's thread), so that they reserve only what they need beyond
    it. Once the board's binary has ended, each binary after it runs
    inside a reservation of one short request, the board's expected peak
    again (at most AFTER_RUN_MB: a binary's own 2 GB beside one KiCad
    check), that the gate admits for it, short, when it starts and
    releases when it ends (`child_done`). The expected peak is measured
    over the board's whole run, these binaries included; one that needs
    more reserves the rest itself. Until 2026-12-10 one reservation of
    AFTER_RUN_MB was held from the first of those binaries to the board's
    end: 4.2 GB that an expansion board's check (81-174 MB for the whole
    process tree) did not use, that every other start counted whole, and
    that needed 6.2 GB free where the board itself had needed 3. Before
    2026-10-27 they
    ran outside any reservation: the nightly's binaries 1.3-2.1 GB outside
    any holder in the headroom samples of 2026-10-26/27."""

    # What the binaries after a board's run take at most (a strict
    # baseline's or the route's check: harness_common.SHORT_OWN_MB of the
    # binary beside one KiCad check).
    AFTER_RUN_MB = harness_common.SHORT_OWN_MB + harness_common.KICAD_CHECK_MB

    def __init__(self, minimum_gb, ledger=None, poll_seconds=15.0, drain_after=None, priority=None, drain_max=None,
                 sidecar=None, sample=False):
        self.minimum_gb = None if minimum_gb is None else max(0.0, minimum_gb)
        self.sidecar = sidecar
        self.ledger = ledger if ledger is not None else harness_common.Ledger.from_env()
        self.sampler = harness_common.HeadroomSampler(self.ledger).start() if sample else None
        self.poll_seconds = poll_seconds
        self.drain_after = harness_common.DEFAULT_DRAIN_AFTER_SECONDS if drain_after is None else drain_after
        self.drain_max = harness_common.DEFAULT_DRAIN_MAX_SECONDS if drain_max is None else drain_max
        self.priority = priority
        self.lock = threading.Lock()
        # token -> the reservation's key in the ledger
        self.keys = {}
        # token -> the key of the board's binary that took it over; the
        # board's name
        self.moved = {}
        self.names = {}
        # the tokens whose board's binary has ended: their key is one
        # binary's reservation after the run (inside_environment)
        self.after = set()
        # token -> what the board was admitted with (MB)
        self.sizes = {}
        self.next_token = 0

    def floor_mb(self, kind=None):
        """The floor for a board of `kind` (estimate_kind; None: no
        overshoot): (megabytes, what it is made of)."""
        if self.minimum_gb is not None:
            return self.minimum_gb * 1024, "--min-free-gb"
        overshoot = 0 if kind is None else tier_estimates.overshoot_mb(self.sidecar, kind)
        return harness_common.start_floor_mb(overshoot)

    def admit(self, what, expected_mb, expected_seconds=None, kind=None):
        key = harness_common.admit(self.ledger, expected_mb, f"run.py: {what} (expected peak)",
                                   lambda: self.floor_mb(kind)[0], poll_seconds=self.poll_seconds,
                                   log=lambda text: print(text, file=sys.stderr, flush=True),
                                   expected_seconds=expected_seconds, drain_after=self.drain_after,
                                   priority=self.priority, drain_max=self.drain_max)
        with self.lock:
            token = self.next_token
            self.next_token += 1
            self.keys[token] = key
            self.names[token] = what
            self.sizes[token] = expected_mb
        # The binaries this thread starts for the board run inside its
        # reservation (harness_common.run_group).
        harness_common.set_board_ledger(lambda: self.inside_environment(token), lambda: self.child_done(token))
        return token

    def started(self, token, pid):
        if token is not None:
            with self.lock:
                key = self.keys.get(token)
            if key is not None:
                moved = self.ledger.move(key, pid)
                with self.lock:
                    self.keys[token] = moved
                    self.moved[token] = pid

    def inside_environment(self, token):
        """PCB_MAKER_LEDGER_INSIDE for a binary of the board `token` (a dict;
        {} when the gate holds nothing for it): its reservation while this
        process holds it; once the board's binary that took it over has
        ended, a reservation of AFTER_RUN_MB for this binary, admitted
        (short, with FLOOR_KEEP_MB to keep) now and released when the
        binary ends (child_done)."""
        with self.lock:
            key = self.keys.get(token)
            moved = self.moved.get(token)
            what = self.names.get(token, "?")
            after = token in self.after
            size = min(self.AFTER_RUN_MB, self.sizes.get(token) or self.AFTER_RUN_MB)
        if not after:
            if moved is None:
                return {} if key is None else {"PCB_MAKER_LEDGER_INSIDE": harness_common.inside_value(key)}
            if harness_common.reservation_alive({"pid": moved}):
                # (Its binary runs: nothing else of the board runs beside it.)
                return {}
            # The board's binary has ended and its reservation with it.
            key = None
            with self.lock:
                self.keys[token] = None
                self.moved.pop(token, None)
                self.after.add(token)
        if key is None:
            key = harness_common.admit(self.ledger, size, f"run.py: {what} (after the run)",
                                       harness_common.FLOOR_KEEP_MB, poll_seconds=self.poll_seconds,
                                       log=lambda text: print(text, file=sys.stderr, flush=True),
                                       priority=self.priority, short=True)
            with self.lock:
                self.keys[token] = key
        return {} if key is None else {"PCB_MAKER_LEDGER_INSIDE": harness_common.inside_value(key)}

    def child_done(self, token):
        """A binary started with inside_environment has ended: after the
        board's run its reservation was that binary's alone and goes."""
        with self.lock:
            key = self.keys.get(token) if token in self.after else None
            if key is not None:
                self.keys[token] = None
        self.ledger.release(key)

    def done(self, token):
        if token is not None:
            with self.lock:
                key = self.keys.pop(token, None)
                self.moved.pop(token, None)
                self.names.pop(token, None)
                self.sizes.pop(token, None)
                self.after.discard(token)
            self.ledger.release(key)
        harness_common.set_board_ledger(None)


def order_tasks(tasks, order, tier, expected_mb):
    """The tasks in the order their boards start: `order` seconds-desc
    (only for a tier: a task list keeps its order) the longest expected
    first, so that the last job is not a slow one; peak-desc the largest
    expected peak first (a task without one: `expected_mb`), then the
    longest. Python's sort is stable: ties keep the list's order."""
    if order == "peak-desc":
        return sorted(tasks, key=lambda task: (-task.get("peak_rss_mb", expected_mb),
                                               -(task.get("expected_seconds") or 0)))
    if tier:
        return sorted(tasks, key=lambda task: -(task.get("expected_seconds") or 0))
    return tasks


# The expected peak of a board that nothing estimates (run.py's
# --expected-gb default until 2026-10-26 for every board outside a tier).
DEFAULT_EXPECTED_GB = 3.0


def estimate_kind(task, arguments):
    """Which of the sidecar's estimates a board's run takes
    (tier_estimates.KINDS): the designer, schematic and short tiers their
    own, route-mode tasks (the expansion tier and the other route lists)
    the expansion tier's, and the rest (the sweep, the quick tier,
    --route-from) the layout's."""
    if arguments.designer:
        return "designer"
    if arguments.schematic:
        return "schematic"
    if arguments.tier == "short":
        return "short"
    if task.get("mode") == "route" and arguments.route_from is None:
        return "expansion"
    return "layout"


def with_estimate(task, kind, sidecar, entry=None, override_mb=None):
    """The task with its expected peak (`peak_rss_mb`, the memory gate's
    reservation) and seconds (`expected_seconds`, the order and the
    ledger's expected end) and (MB, where from): `override_mb`
    (--expected-gb) when given, else tier_estimates.declared from the
    sidecar, the tier's `entry` and the board's size (read from its file
    only for a board the sidecar does not size). Neither field counts for
    the task's digest (compare.task_digest)."""
    size = None
    board = ((sidecar or {}).get("boards") or {}).get(task["name"]) or {}
    if board.get("pads") is None:
        size = tier_estimates.board_size(task_directory(task) / f"{task['board_id']}.kicad_pcb")
    megabytes, seconds, where = tier_estimates.declared(sidecar, task["name"], kind, entry, size)
    if override_mb is not None:
        megabytes, where = round(override_mb), "--expected-gb"
    task = {key: value for key, value in task.items() if key not in ("peak_rss_mb", "expected_seconds")}
    if megabytes is not None:
        task["peak_rss_mb"] = megabytes
    if seconds is not None:
        task["expected_seconds"] = seconds
    return task, (megabytes, where if megabytes is not None else None)


def declarations_line(tasks, arguments):
    """Where the boards' expected peaks come from, counted."""
    counts = {}
    for task in tasks:
        where = arguments.declared[task["name"]][1] or f"the default {arguments.expected_mb / 1024:g} GB"
        counts[where] = counts.get(where, 0) + 1
    largest = max((task.get("peak_rss_mb", arguments.expected_mb) for task in tasks), default=0)
    source = tier_estimates.source_label(arguments.estimates) if arguments.sidecar else "no estimates file"
    return (f"expected peaks ({source}): "
            + ", ".join(f"{count} from {where}" for where, count in sorted(counts.items(), key=lambda c: -c[1]))
            + f"; the largest {largest / 1024:.1f} GB")


def floor_line(tasks, arguments):
    """The floor of available memory the boards start against, per kind
    (MemoryGate.floor_mb)."""
    kinds = sorted({estimate_kind(task, arguments) for task in tasks})
    floors = [(kind, *arguments.gate.floor_mb(kind)) for kind in kinds]
    capacity = harness_common.ledger_capacity_described()
    return ("memory floor: " + "; ".join(f"{kind} {floor / 1024:.1f} GB ({text})" for kind, floor, text in floors)
            + ("" if capacity is None else f"; ledger capacity {capacity[0] / 1024:.1f} GB ({capacity[1]})"))


def task_directory(task):
    """The task's board directory: relative to the checkout, or absolute.
    The committed lists (tasks/v6, tasks/v7) name the main checkout's
    absolute paths, kept so that their SHA-256 stays the reference logs';
    where such a path is not there (another machine, CI), the same
    benchmarks/real/external path under this checkout is used."""
    directory = Path(task["directory"])
    if not directory.is_absolute():
        return ROOT / directory
    if not directory.exists():
        parts = directory.parts
        for index in range(len(parts) - 2):
            if parts[index:index + 3] == ("benchmarks", "real", "external"):
                candidate = ROOT.joinpath(*parts[index:])
                if candidate.exists():
                    return candidate
    return directory


# What a binary the memory ledger ended says (ledger.rs, `exceeded`, exit
# 4): it grew past its reservation and the ledger had no room for more.
LEDGER_ENDED = re.compile(r"past its reservation of \d+ MB in the memory ledger")


def ledger_ended(row):
    """Whether the memory ledger, not the binary, ended the row's run
    (exit 4 with `LEDGER_ENDED` in its error): the machine was full."""
    return row.get("exit") in (4, None) and bool(LEDGER_ENDED.search(row.get("error") or ""))


def retry_mb(row, expected_mb):
    """What a board the ledger ended is admitted with again: its expected
    peak, or 1.25 times the most it reached (the process tree's peak or
    its own) when that is more."""
    reached = max(row.get("peak_rss_mb") or 0, row.get("layout_rss_mb") or 0)
    return max(expected_mb, round(reached * 1.25))


def run_once(task, arguments, expected_mb):
    """The board's run, admitted by the memory gate with `expected_mb`."""
    # Admitted before the designer's DRC: kicad-cli takes 2.2 GB on any
    # board, and twelve jobs start with it at once.
    token = arguments.gate.admit(task["name"], expected_mb, task.get("expected_seconds"),
                                 estimate_kind(task, arguments))
    try:
        return run_admitted(task, arguments, token)
    finally:
        arguments.gate.done(token)


# The layout's line at the end of its placement phase (board_layout.rs,
# `placement_digest`).
PLACEMENT_DIGEST = re.compile(r"^layout: placement digest ([0-9a-f]{64})\s*$")
# Environment variables that do not change what a layout does: the memory
# ledger's own (the board's reservation is handed to it by name).
REUSE_IGNORED_ENVIRONMENT = ("PCB_MAKER_LEDGER",)


class LayoutReuse:
    """--reuse DIR: a layout whose placement equals one routed before skips
    its routing (docs/benchmarks.md, "The ladder of placer measurements"). Everything a layout does after its placement phase is a
    function of the binary, the task (its prepared source directory and its
    entry), the layout settings beside the placer's, the rates, the threads,
    the PCB_* environment and what the placement phase handed on: the
    placed board, the lowered placement problem with the placer settings it
    carries, the race's other placements and the work booked, which the
    binary prints as `layout: placement digest <sha256>` before it routes.
    The key is the sha256 of all of these. On a hit run.py ends the layout
    there (its placement's work is spent; the routing, the ladder and
    KiCad's checks are not), copies the earlier run's `layout/` and returns
    its row with `reused_from` (the earlier directory and its seconds and
    CPU; `seconds` and `cpu_seconds` are this run's own). A row that ended
    by itself, without an error, a cut or a kill, is stored under its key
    (DIR/<key>.json: the row and its directory, which must stay)."""

    def __init__(self, directory):
        self.directory = Path(directory)
        self.directory.mkdir(parents=True, exist_ok=True)

    @staticmethod
    def source_digest(source):
        """sha256 over the prepared source directory's files (relative path
        and bytes, in order)."""
        digest = hashlib.sha256()
        for path in sorted(p for p in Path(source).rglob("*") if p.is_file()):
            relative = path.relative_to(source).as_posix().encode()
            data = path.read_bytes()
            digest.update(len(relative).to_bytes(8, "little") + relative)
            digest.update(len(data).to_bytes(8, "little") + data)
        return digest.hexdigest()

    @staticmethod
    def base(binary_sha256, task, source, layout, threads, work_rate, reference_designer=False, environ=None):
        """What the key holds beside the placement digest."""
        environ = os.environ if environ is None else environ
        return {
            "binary_sha256": binary_sha256,
            "task": task,
            "source_sha256": LayoutReuse.source_digest(source),
            # The placer's settings act through the placement (the digest).
            "layout": {key: value for key, value in layout.items() if key != "placer"},
            "threads": threads,
            "work_rate": work_rate,
            "reference_designer": bool(reference_designer),
            "environment": {key: value for key, value in sorted(environ.items())
                            if key.startswith("PCB_") and not key.startswith(REUSE_IGNORED_ENVIRONMENT)},
        }

    @staticmethod
    def key(base, digest):
        text = json.dumps({"base": base, "placement_digest": digest}, sort_keys=True, default=str)
        return hashlib.sha256(text.encode()).hexdigest()

    def lookup(self, key):
        """The stored entry of `key` whose directory still holds its layout,
        else None."""
        path = self.directory / f"{key}.json"
        try:
            entry = json.loads(path.read_text())
        except (OSError, ValueError):
            return None
        if not (Path(entry.get("directory", "")) / "layout" / "board-layout.json").is_file():
            return None
        return entry

    def store(self, key, row, directory):
        """Stores a row that ended by itself (no error, cut or kill)."""
        if row.get("error") or row.get("cut") or row.get("killed") or row.get("reused_from"):
            return False
        path = self.directory / f"{key}.json"
        temporary = path.with_suffix(f".{os.getpid()}.{threading.get_ident()}.tmp")
        temporary.write_text(json.dumps({"key": key, "directory": str(Path(directory).resolve()), "row": row}))
        os.replace(temporary, path)
        return True

    def watcher(self, base):
        """(watch, state) for run_measured: watch stops the layout at its
        digest line when the key has an entry; state holds the key and the
        entry."""
        state = {}

        def watch(line):
            match = PLACEMENT_DIGEST.match(line.strip())
            if not match or "key" in state:
                return False
            state["key"] = self.key(base, match.group(1))
            entry = self.lookup(state["key"])
            if entry is None:
                return False
            state["entry"] = entry
            return True
        return watch, state

    @staticmethod
    def reused_row(entry, key, row, work):
        """The earlier run's row for this one (`row`: this run's measured
        fields), its `layout/` copied into `work`."""
        earlier = Path(entry["directory"])
        layout = Path(work) / "layout"
        if layout.exists():
            shutil.rmtree(layout)
        shutil.copytree(earlier / "layout", layout, symlinks=True)
        if (earlier / "layout.log").is_file():
            shutil.copyfile(earlier / "layout.log", Path(work) / "layout-reused.log")
        reused = dict(entry["row"])
        reused.update({name: row[name] for name in ("seconds", "cpu_seconds", "load", "peak_rss_mb",
                                                   "layout_rss_mb") if name in row})
        reused["reused_from"] = {"directory": str(earlier), "key": key,
                                 "seconds": entry["row"].get("seconds"),
                                 "cpu_seconds": entry["row"].get("cpu_seconds")}
        return reused


def run_task(task, arguments):
    expected = task.get("peak_rss_mb", arguments.expected_mb)
    row = run_once(task, arguments, expected)
    if ledger_ended(row):
        # The memory ledger ended it (since 2026-10-27): the machine was
        # full, the board is not at fault. It runs once more, admitted
        # again (the gate waits until the ledger has room for it) with room
        # for what it reached. The row says so (`ledger_retry`, the first
        # run's error, seconds and peak); the summary counts the retries.
        first = row
        again = retry_mb(first, expected)
        print(f"run.py: {task['name']}: the memory ledger ended it (exit 4); retrying once with "
              f"{again / 1024:.1f} GB once the ledger has room", file=sys.stderr, flush=True)
        row = run_once(task, arguments, again)
        row["ledger_retry"] = {key: first.get(key) for key in ("error", "seconds", "cpu_seconds", "peak_rss_mb")}
        row["ledger_retry"]["expected_mb"] = again
    if ledger_ended(row):
        # Ended by the ledger twice: no result, the machine's doing
        # (compare.killed; nightly-report.py lists it as killed).
        row.update(killed=True, cut=["killed"], **{"pass": False})
    if arguments.quality:
        add_quality(row, task, arguments)
    return row


def add_quality(row, task, arguments):
    """--quality: quality.py's designer-vs-ours measures (score-kicad-board
    on the designer's board and on the result, about 0.1 s each) into the
    row's `quality` ({"designer": ..., "ours": ...}); quality.py and
    compare.py's normalised line read them."""
    if row.get("native") is None:
        return
    result = result_directory(row, arguments.output)
    designer = bounded_score(arguments.binary, task_directory(task), task["board_id"], row, "designer")
    ours = bounded_score(arguments.binary, result, task["board_id"], row, "ours")
    row["quality"] = {"designer": quality.measures(designer) if designer else None,
                      "ours": quality.measures(ours) if ours else None}


# The layout's budgets (KiCadBoardLayoutConfig's defaults; the moves' in its
# tuning group), scaled by --budget-scale; the router's ladder budget in
# route mode.
LAYOUT_BUDGETS = {"total_seconds": 1500.0, "tuning.move_seconds": 600.0, "polish_seconds": 60.0}


def merge_settings(*parts):
    """Settings objects merged left to right, a later key replacing an
    earlier one; the keys of the `tuning` group each on its own, as if the
    group's keys stood at the top level (a new dict: no part is changed)."""
    merged = {}
    for part in parts:
        for key, value in part.items():
            if key == "tuning" and isinstance(value, dict):
                merged["tuning"] = {**merged.get("tuning", {}), **value}
            else:
                merged[key] = value
    return merged


def scale_layout_budgets(layout, scale):
    """The layout's budgets (LAYOUT_BUDGETS, a dotted key inside its group)
    times `scale`, each the layout's own where it gives one; the groups are
    copied, not changed in place (they may be --layout's)."""
    for key, default in LAYOUT_BUDGETS.items():
        *groups, name = key.split(".")
        target = layout
        for group in groups:
            target[group] = dict(target.get(group, {}))
            target = target[group]
        target[name] = round(target.get(name, default) * scale)
ROUTE_BUDGET = ("ladder_budget_seconds", 1200.0)


def wall_stretch_max(environ=None):
    """The binary's cap on its stretch, as it reads it (work_rate.rs,
    wall_stretch_cap): PCB_WALL_STRETCH_MAX when it is a finite number of
    at least 1, else WALL_STRETCH_MAX. The boards inherit run.py's
    environment."""
    text = (os.environ if environ is None else environ).get(WALL_STRETCH_VARIABLE)
    try:
        cap = float(text.strip()) if text is not None else None
    except ValueError:
        cap = None
    return cap if cap is not None and cap >= 1.0 and cap != float("inf") else WALL_STRETCH_MAX


def wall_stretch_allowance(arguments=None):
    """How far a binary may stretch its wall-clock guards: wall_stretch_max,
    whatever rates it applies (the reference's or pinned ones: it stretches
    by the applied rate over the one it measured)."""
    return wall_stretch_max()


def scaled_timeout(arguments, budget=None, guard=None):
    """The harness's timeout for a board: --timeout as given (beyond its
    fixed 300 s scaled with the budget), else the binary's own wall-clock
    guard at its longest: the board's budget in work (`budget`: the
    layout's total_seconds, route mode's ladder budget; default the
    layout's, scaled) times the guard (`guard`: the layout's wall_guard
    where its settings give one, default WALL_GUARD, the binary's 8),
    stretched as far as the binary may stretch it
    (`wall_stretch_allowance`), plus the fixed 300 s, at least 1800 s. The
    harness waits for the binary's guard: the binary cuts the row, the
    harness only ends one that hangs past it."""
    if arguments.timeout_given:
        if arguments.budget_scale == 1:
            return arguments.timeout
        fixed = min(FIXED_TIMEOUT_SECONDS, arguments.timeout)
        return round(fixed + (arguments.timeout - fixed) * arguments.budget_scale)
    if budget is None:
        budget = LAYOUT_BUDGETS["total_seconds"] * arguments.budget_scale
    stretched = budget * (guard or WALL_GUARD) * wall_stretch_allowance(arguments)
    return round(max(DEFAULT_TIMEOUT_SECONDS, stretched + FIXED_TIMEOUT_SECONDS))


def sides_kept(constraints):
    """The reference patterns of the parts that keep their side when a
    task's sides are freed (--free-sides): the parts the constraints hold,
    keep at an edge, place or give a side."""
    named = [entry["part"] for key in ("edge", "place") for entry in constraints.get(key, []) if entry.get("part")]
    return (constraints.get("fixed", []) + constraints.get("back", []) + constraints.get("front", [])
            + [re.sub(r"([*?\\])", r"\\\1", reference) for reference in named])


def run_admitted(task, arguments, token):
    if arguments.schematic:
        return schematic_admitted(task, arguments, token)
    if arguments.designer:
        return designer_admitted(task, arguments, token)
    if arguments.endgame:
        return endgame_admitted(task, arguments, token)
    if arguments.route_from:
        return route_admitted(task, arguments, token)
    if task.get("mode") == "route":
        return route_task_admitted(task, arguments, token)
    name = task["name"]
    directory = task_directory(task)
    work = arguments.output / name
    if work.exists():
        shutil.rmtree(work)
    source = work / "source"
    shutil.copytree(directory, source, ignore=COPY_IGNORE)
    board = source / f"{task['board_id']}.kicad_pcb"
    designer_started = time.monotonic()
    allowed = designer_findings(directory, task["board_id"], work, arguments.binary) if task.get("designer_budget") else {}
    designer_seconds = round(time.monotonic() - designer_started, 1)
    baseline = StrictBaseline(directory, task["board_id"], work, arguments.binary, bool(task.get("designer_budget")))
    harness_common.run_group(strip_command(arguments.binary, board, board), capture_output=True, check=True)
    # Constraints are optional: without them the layout gets an empty set.
    constraints = json.loads((arguments.tasks.parent / task["constraints"]).read_text()) \
        if task.get("constraints") else {}
    labels_dropped = None
    if task.get("unplace"):
        outline = constraints.get("outline", {})
        point = task.get("stack_at") or [outline.get("x", 0) + outline.get("width", 40) / 2,
                                          outline.get("y", 0) + outline.get("height", 40) / 2]
        netless, labels_dropped = unplace(board, point, task.get("remove_outline", False),
                                          set(constraints.get("fixed", [])))
        # move_all would move them too.
        # Fixed parts are glob patterns: references like KiCad's REF** are
        # escaped to match only themselves.
        escaped = [re.sub(r"([*?\\])", r"\\\1", r) for r in netless]
        constraints["fixed"] = constraints.get("fixed", []) + [r for r in escaped if r not in constraints.get("fixed", [])]
    sides_freed = None
    if arguments.free_sides:
        # Sides left to the tool, as after a schematic import: every free
        # surface-mount part on the back goes to the front (sides_kept).
        keep = sides_kept(constraints)
        binary = arguments.binary if arguments.free_sides is True else arguments.free_sides
        fronted = harness_common.run_group(
            [str(binary), "front-kicad-footprints", str(board), str(board)] + (["--keep", ",".join(keep)] if keep else []),
            capture_output=True, text=True, check=True)
        sides_freed = len(json.loads(fronted.stdout)["flipped"])
    (source / "constraints.json").write_text(json.dumps(constraints))
    # What the layout got: compare.py marks a board whose prepared
    # constraints differ between two runs (another task list, or run.py's
    # rules) instead of comparing it.
    constraints_sha256 = constraints_digest(constraints)
    layout = merge_settings({"placer": merge_settings({"constraints": "constraints.json"}, task.get("placer", {}),
                                                      arguments.placer)},
                            task.get("layout", {}), arguments.layout)
    if arguments.budget_scale != 1:
        # The layout's budgets in work (docs/router.md, "Determinism and the
        # wall clock"); the defaults are KiCadBoardLayoutConfig's.
        scale_layout_budgets(layout, arguments.budget_scale)
    (work / "layout.json").write_text(json.dumps(layout))
    via_in_pad = {}
    router = with_designer_vias(task.get("router") or {}, via_in_pad, arguments, directory, task["board_id"])
    router_argument = "auto"
    if router:
        (work / "router.json").write_text(json.dumps(router))
        router_argument = str(work / "router.json")
    env = None
    if arguments.threads:
        # Search threads of the router (rayon): each holds a search scratch
        # of the board's size, so jobs side by side want few each.
        env = dict(os.environ, RAYON_NUM_THREADS=str(arguments.threads))
    started = time.monotonic()
    command = [str(arguments.binary), "layout-kicad-board", str(source), task["board_id"],
               str(work / "layout"), router_argument, str(work / "layout.json")]
    if arguments.reference_designer:
        # The designer's project as the layout's reference: its errors
        # count as pre-existing, and on a panel of different boards its
        # places say which board each part belongs to (sub_boards).
        command += ["--reference", str(task_directory(task))]
    load_before = os.getloadavg()[0]
    timeout = scaled_timeout(arguments, layout.get("total_seconds", LAYOUT_BUDGETS["total_seconds"]),
                             layout.get("wall_guard"))
    reuse = getattr(arguments, "reuse", None)
    watch, reuse_state = None, {}
    if reuse is not None:
        watch, reuse_state = reuse.watcher(LayoutReuse.base(
            arguments.binary_sha256, task, source, layout, arguments.threads, arguments.work_rate,
            arguments.reference_designer))
    code, output, peak_mb, own_mb, cpu_seconds = run_measured(command, timeout, env,
                                                              lambda pid: arguments.gate.started(token, pid),
                                                              watch=watch)
    (work / "layout.log").write_text(output)
    # CPU seconds are the speed measure: other work on the machine (sweeps,
    # Florian's other projects) stretches the wall clock, not the CPU time.
    # The load averages say how loaded the machine was for this row.
    row = {"name": name, "seconds": round(time.monotonic() - started, 1), "cpu_seconds": cpu_seconds,
           "load": [round(load_before, 1), round(os.getloadavg()[0], 1)],
           "peak_rss_mb": peak_mb, "layout_rss_mb": own_mb, "mode": "layout",
           "constraints_sha256": constraints_sha256, **via_in_pad}
    if labels_dropped is not None:
        # The labels of movable parts unplace took off the board (LABELS).
        row.update(labels=LABELS, labels_dropped=labels_dropped)
    if sides_freed is not None:
        row["sides_freed"] = sides_freed
    if arguments.budget_scale != 1:
        row["budget_scale"] = arguments.budget_scale
    if code == "reused":
        return LayoutReuse.reused_row(reuse_state["entry"], reuse_state["key"], row, work)
    if code == "timeout":
        # The harness's limit cut the run: what it would have done depends
        # on the machine's load.
        row.update(error=f"timed out after {timeout} s", cut=["timeout"], **{"pass": False})
        return row
    if killed(code):
        return killed_row(row, code, output)
    row = layout_result(row, task, work, code, output, allowed, designer_seconds, baseline=baseline,
                        total_seconds=layout.get("total_seconds", LAYOUT_BUDGETS["total_seconds"]))
    if reuse is not None and "key" in reuse_state:
        reuse.store(reuse_state["key"], row, work)
    return row


# A line of the layout's log after "layout: routed (" that only its final
# ladder prints: an attempt, the ladder's own lines, the narrow-signal
# attempt that stands in for it.
FINAL_LADDER_LINE = re.compile(r"^(attempt |ladder:|layout: \d+ s of work left: the narrow)", re.M)
POOL_EXCESS = re.compile(r"layout: placed \(.*?; (\d+(?:\.\d+)?) s more of it in the pool of seeds")


def final_ladder_budget(result, output, total):
    """The work the layout's final ladder had (board_layout.rs: the layout's
    `total_seconds` less its work so far and the pool of seeds' excess),
    None where no final ladder ran, and where the number is from: the
    report's `final_ladder_budget_seconds` (x1500 and later), else the
    layout's log (`output`: the report's work at "layout: routed" and the
    "placed" line's pool excess)."""
    if "final_ladder_budget_seconds" in result:
        return result["final_ladder_budget_seconds"], "report"
    parts = output.split("layout: routed (", 1)
    if len(parts) < 2 or not FINAL_LADDER_LINE.search(parts[1]) or result.get("work_seconds") is None:
        return None, "log"
    excess = POOL_EXCESS.findall(output)
    return max(0.0, total - result["work_seconds"] - (float(excess[-1]) if excess else 0.0)), "log"


def layout_result(row, task, work, code, output, allowed, designer_seconds, drc_directory=None, baseline=None,
                  total_seconds=None):
    """The row of a layout that ended (not by the harness's timeout): the
    binary's verdict, the report's numbers and the pass rule. KiCad's
    findings come from `drc_directory`/drc.json (default: the result's).
    `total_seconds` is the layout's budget (for the final ladder's share)."""
    report = work / "layout/board-layout.json"
    # The binary's own verdict (docs/agents/verdict.md): its status
    # and exit code go into the row; the pass rule below stays the
    # runner's (it knows the task's expected misses and the designer's
    # findings).
    row["exit"] = code
    verdict_file = work / "layout/verdict.json"
    verdict = json.loads(verdict_file.read_text()) if verdict_file.exists() else None
    if verdict:
        row["verdict"] = verdict.get("status")
    verdict_extras(row, verdict)
    if not report.exists():
        if verdict:
            # Parts without a legal place, or an error: the verdict says which.
            row["error"] = verdict.get("reason", "")[:300]
            if verdict.get("cut"):
                row["cut"] = verdict["cut"]
        else:
            row["error"] = output.strip().splitlines()[-1][:300] if output.strip() else "no output"
        row["pass"] = False
        return row
    result = json.loads(report.read_text())
    routed = result["routed"]
    expected = {tuple(miss) for miss in task.get("expected_misses", [])}
    missed = [(c["kind"], c["part"], c.get("other")) for c in result["constraints"]
              if not harness_common.constraint_satisfied(c)]
    unexpected = [miss for miss in missed if miss not in expected]
    copper = native(drc_directory or work / "layout/result", allowed)
    if allowed:
        row["designer_findings"] = allowed
    if task.get("designer_budget"):
        row["designer_drc_seconds"] = designer_seconds
    # What the wall clock cut short rather than the work (the layout's
    # deadline under load, the route-mode guard): such a row depends on the
    # machine's load and is no evidence for an A/B; without it the same
    # binary and thread count give the same board.
    if result.get("cut"):
        row["cut"] = result["cut"]
    row.update(
        routed=f"{routed['routed_connections']}/{routed['routable_connections']}",
        vias=routed["vias"], length_mm=round(routed["length_mm"], 1),
        constraints=len(result["constraints"]), missed=missed, unexpected_misses=unexpected,
        native=copper,
    )
    # The layout's work (its budget's measure: the verdict's, the final
    # ladder's included; the report's own stops before that ladder) and
    # the router's count of unconnected terminals after the first route
    # (before the moves and the final ladder; the router's count, not
    # KiCad's).
    work_seconds = (verdict or {}).get("work_seconds")
    if work_seconds is None:
        work_seconds = result.get("work_seconds")
    if work_seconds is not None:
        row["work_seconds"] = round(work_seconds, 1)
    # The part of it that is KiCad's checks inside the layout (a modelled
    # cost per check, the same cached or not; binaries since x1080).
    check_work = (verdict or {}).get("kicad_check_work_seconds")
    if check_work is not None:
        row["kicad_check_work_seconds"] = round(check_work, 1)
    if result.get("first_unconnected_terminals") is not None:
        row["first_unconnected_terminals"] = result["first_unconnected_terminals"]
    # The final ladder's work and its share of the layout's budget (review
    # 2026-10-21, H3): a route on the designer's placement at this share
    # (run.py --tier designer --budget-scale) gets the routing work this
    # layout's last router got. None where no final ladder ran.
    total = total_seconds or LAYOUT_BUDGETS["total_seconds"]
    ladder, source = final_ladder_budget(result, output, total)
    row["ladder_budget_seconds"] = None if ladder is None else round(ladder, 1)
    row["ladder_budget_share"] = None if ladder is None else round(ladder / total, 3)
    row["ladder_budget_source"] = source
    # A board passes on KiCad's connectivity, not on the router's own count
    # (Florian, 2026-10-07): KiCad joins a pad through a pour's fill that
    # the router, routing pours as tracks, does not credit (MokyaLora's
    # one open pad, 261/262 with KiCad at 0 unconnected).
    row["pass"] = compare.passes(row)
    strict_row(row, strict_native(drc_directory or work / "layout/result", baseline), unexpected)
    return row


def schematic_admitted(task, arguments, token):
    """The schematic tier (`--tier schematic`, schematic.py): the board
    imported from its schematic with `import-kicad-netlist`, the task's
    constraints moved onto it, laid out and checked with `drc-kicad-board`.
    The pass rule is the layout's, and every footprint must have been
    found; the row says where the flow stopped and why."""
    name = task["name"]
    directory = task_directory(task)
    board_id = task["board_id"]
    work = arguments.output / name
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    row = {"name": name, "mode": "schematic"}
    if arguments.budget_scale != 1:
        row["budget_scale"] = arguments.budget_scale

    def stop(stage, why):
        row.update(stopped=stage, why=why, **{"pass": False})
        return row

    record_file = schematic.STORE / name / "schematic.json"
    if not record_file.exists():
        return stop("import", "no schematic fetched (benchmarks/github/harvest_schematics.py)")
    record = json.loads(record_file.read_text())
    designer_file = directory / f"{board_id}.kicad_pcb"
    code, stdout, stderr = schematic.run([arguments.binary, "describe-kicad-board", directory, board_id])
    if code != 0:
        return stop("constraints", f"describe-kicad-board on the designer's board: {stderr.strip()[-200:]}")
    description = json.loads(stdout)
    designer_started = time.monotonic()
    allowed = designer_findings(directory, board_id, work, arguments.binary) if task.get("designer_budget") else {}
    designer_seconds = round(time.monotonic() - designer_started, 1)
    baseline = StrictBaseline(directory, board_id, work, arguments.binary, bool(task.get("designer_budget")))
    started = time.monotonic()
    load_before = os.getloadavg()[0]
    # The designer's board gives the footprints no library has, and its
    # versions of the others (import-kicad-netlist --footprints-from).
    report, steps, error = schematic.import_schematic(arguments.binary, record, work, board_id,
                                                      len(description["copper_layers"]), designer_file,
                                                      near_decoupling=arguments.import_near)
    row["import"] = {key: value for key, value in steps.items() if key != "command"}
    if error:
        return stop("import", f"import-kicad-netlist: {error}")
    project = work / "project"
    board = project / f"{board_id}.kicad_pcb"
    # The import's own constraints.json (its `near` entries with
    # --import-near), before the `add` step writes another.
    imported_constraints = json.loads((project / "constraints.json").read_text()) \
        if (project / "constraints.json").exists() else {}
    try:
        task_constraints = json.loads((arguments.tasks.parent / task["constraints"]).read_text())
        designer_text = designer_file.read_text()
        constraints, facts, copies = schematic.constraints_for_import(task_constraints, description, designer_text,
                                                                      board.read_text())
        # The designer's parts with nets that the schematic does not have
        # (alternative switch footprints, plated mounting holes): `add`
        # entries, which the import puts on the board.
        added, add_dropped = schematic.additions(designer_text, board.read_text(), facts["board_only"])
        if added:
            (project / "constraints.json").write_text(json.dumps({"version": 1, "add": added}, indent=1))
            report, error = schematic.import_again(work, steps)
            row["import"]["exit"] = steps["exit"]
            if error:
                return stop("import", f"import-kicad-netlist with add: {error}")
            constraints, facts, copies = schematic.constraints_for_import(task_constraints, description,
                                                                          designer_text, board.read_text())
            constraints["add"] = added
        facts["dropped"] += add_dropped
        if arguments.import_near:
            row["import_near"] = schematic.merge_near(constraints, imported_constraints)
        shapes = schematic.edge_cuts(designer_text)
        if not shapes:
            raise ValueError("the designer's board draws no outline of its own on Edge.Cuts")
        # The designer's pours and rule areas, as the layout tier keeps
        # them (strip-kicad-tracks: the large pours and every rule area,
        # unfilled).
        stripped = work / "designer-stripped.kicad_pcb"
        strip_code, _, strip_err = schematic.run([arguments.binary, "strip-kicad-tracks", designer_file, stripped])
        if strip_code != 0:
            raise ValueError(f"strip-kicad-tracks on the designer's board: {strip_err.strip()[-200:]}")
        pours = schematic.zones(stripped.read_text(), designer_text, board.read_text())
        schematic.append_items(board, shapes + pours + copies)
    except Exception as error:  # noqa: BLE001
        return stop("constraints", f"{type(error).__name__}: {error}")
    row.update(missing=report.get("missing_parts", len(report["missing"])), substituted=len(report["substituted"]),
               unmatched_pins=len(report["unmatched_pins"]),
               from_board=len(report.get("footprints_from_board") or []),
               board_versions=report.get("board_versions") or 0,
               drifted=len(report.get("drifted_footprints") or []))
    if report["missing"]:
        row["missing_parts"] = report["missing"][:12]
    if report.get("drifted_footprints"):
        row["drifted_footprints"] = report["drifted_footprints"][:12]
    row["zones"] = len(pours)
    row["parts"] = {"designer": facts["designer_parts"], "imported": facts["imported_parts"],
                    "matched": facts["matched"], "copied": facts["copied"], "renamed": len(facts["renamed"]),
                    "added": len(report.get("added") or [])}
    for key in ("board_only", "schematic_only", "dropped"):
        if facts[key]:
            row["parts"][key] = facts[key][:12] + ([f"... {len(facts[key])} in all"] if len(facts[key]) > 12 else [])
    (project / "constraints.json").write_text(json.dumps(constraints, indent=1))
    row["constraints_sha256"] = constraints_digest(constraints)
    layout = merge_settings({"placer": merge_settings({"constraints": "constraints.json"}, task.get("placer", {}),
                                                      arguments.placer)},
                            task.get("layout", {}), arguments.layout)
    if arguments.budget_scale != 1:
        scale_layout_budgets(layout, arguments.budget_scale)
    (project / "layout.json").write_text(json.dumps(layout))
    router = task.get("router") or {}
    router_argument = "auto"
    if router:
        (work / "router.json").write_text(json.dumps(router))
        router_argument = str(work / "router.json")
    env = dict(os.environ, RAYON_NUM_THREADS=str(arguments.threads)) if arguments.threads else None
    command = [str(arguments.binary), "layout-kicad-board", str(project), board_id, str(work / "layout"),
               router_argument, str(project / "layout.json")]
    timeout = scaled_timeout(arguments, layout.get("total_seconds", LAYOUT_BUDGETS["total_seconds"]),
                             layout.get("wall_guard"))
    code, output, peak_mb, own_mb, cpu_seconds = run_measured(command, timeout, env,
                                                              lambda pid: arguments.gate.started(token, pid))
    (work / "layout.log").write_text(output)
    row.update(seconds=round(time.monotonic() - started, 1), cpu_seconds=cpu_seconds,
               load=[round(load_before, 1), round(os.getloadavg()[0], 1)], peak_rss_mb=peak_mb,
               layout_rss_mb=own_mb)
    if code == "timeout":
        row.update(error=f"timed out after {timeout} s", cut=["timeout"])
        placed = (work / "layout/placed" / f"{board_id}.kicad_pcb").exists()
        return stop("routing" if placed else "placement", f"the harness's timeout ({timeout} s)")
    if killed(code):
        killed_row(row, code, output)
        placed = (work / "layout/placed" / f"{board_id}.kicad_pcb").exists()
        return stop("routing" if placed else "placement", row["error"])
    # The documented check of the result: drc-kicad-board (KiCad's DRC
    # through its cache; the layout's own DRC ran on the same board).
    result = work / "layout/result"
    if (result / f"{board_id}.kicad_pcb").exists():
        (work / "drc").mkdir()
        drc_code, drc_out, drc_err = schematic.run([arguments.binary, "drc-kicad-board", result, board_id,
                                                    work / "drc/drc.json"])
        row["drc_line"] = (drc_out.strip().splitlines() or [""])[-1][:200]
    layout_result(row, task, work, code, output, allowed, designer_seconds, drc_directory=work / "drc",
                  baseline=baseline, total_seconds=layout.get("total_seconds", LAYOUT_BUDGETS["total_seconds"]))
    verdict_file = work / "layout/verdict.json"
    verdict = json.loads(verdict_file.read_text()) if verdict_file.exists() else {}
    if verdict.get("schematic_parity_issues") is not None:
        row["parity"] = verdict["schematic_parity_issues"]
        row["parity_by_type"] = verdict.get("schematic_parity_by_type")
    # Every footprint found: the pass rules' own condition (compare.passes,
    # compare.passes_strict: the row's `missing`, set above), not again here.
    # Where the flow stopped: the first stage that fell short.
    if report["missing"]:
        row.update(stopped="import", why=f"{report.get('missing_parts', len(report['missing']))} footprints missing: "
                   + "; ".join(report["missing"][:3])[:300])
    elif code == 2:
        row.update(stopped="constraints", why=verdict.get("reason", row.get("error", ""))[:300])
    elif "routed" not in row:
        row.update(stopped="placement", why=row.get("error", "no layout report")[:300])
    elif row.get("unexpected_misses"):
        row.update(stopped="placement", why="constraints missed: " + ", ".join(
            " ".join(str(part) for part in miss if part) for miss in row["unexpected_misses"][:5]))
    elif row.get("native") is None:
        row.update(stopped="drc", why="drc-kicad-board wrote no report: " + row.get("drc_line", ""))
    elif row["native"]["unconnected"]:
        # KiCad's connectivity, as the pass rule: a pad the router leaves
        # open that a pour joins is connected (MokyaLora's motor shield,
        # 261/262 with KiCad at 0, passed but said stopped at routing).
        row.update(stopped="routing", why=f"routed {row['routed']}, KiCad {row['native']['unconnected']} unconnected")
    elif row["native"]["errors"]:
        row.update(stopped="drc", why="new errors: " + ", ".join(f"{k} {v}" for k, v in row["native"]["errors"].items()))
    else:
        row["stopped"] = None
    return record_schematic_acceptance(row, work, board_id, check_stored=True)


def route_admitted(task, arguments, token):
    """Route mode (`--route-from`): routes the task's placement from an
    earlier sweep (`<sweep>/<task>/layout/placed`) with `route-kicad-board`,
    for router experiments without the placement race and the legaliser.
    The row and the pass rule are the layout's; constraints are not checked
    (the placement is given)."""
    name = task["name"]
    directory = task_directory(task)
    work = arguments.output / name
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    placed = arguments.route_from / name / "layout" / "placed"
    row = {"name": name, "mode": "route"}
    if not (placed / f"{task['board_id']}.kicad_pcb").exists():
        row.update(error=f"no placement in {placed}", **{"pass": False})
        return row
    shutil.copytree(placed, work / "placed")
    designer_started = time.monotonic()
    allowed = designer_findings(directory, task["board_id"], work, arguments.binary) if task.get("designer_budget") else {}
    designer_seconds = round(time.monotonic() - designer_started, 1)
    baseline = StrictBaseline(directory, task["board_id"], work, arguments.binary, bool(task.get("designer_budget")))
    router = with_designer_vias(dict(task.get("router") or {}), row, arguments, directory, task["board_id"])
    if arguments.budget_scale != 1:
        key, default = ROUTE_BUDGET
        router[key] = round(router.get(key, default) * arguments.budget_scale)
    router_argument = "auto"
    if router:
        (work / "router.json").write_text(json.dumps(router))
        router_argument = str(work / "router.json")
    env = None
    if arguments.threads:
        env = dict(os.environ, RAYON_NUM_THREADS=str(arguments.threads))
    # The binary's verdict counts every error (like a layout's); the row's
    # pass rule subtracts the designer's findings, as for a layout.
    command = [str(arguments.binary), "route-kicad-board", str(work / "placed"), task["board_id"],
               str(work / "route"), router_argument, "--reference", "none"]
    started = time.monotonic()
    load_before = os.getloadavg()[0]
    timeout = scaled_timeout(arguments, router.get(ROUTE_BUDGET[0], ROUTE_BUDGET[1]))
    code, output, peak_mb, own_mb, cpu_seconds = run_measured(command, timeout, env,
                                                              lambda pid: arguments.gate.started(token, pid))
    (work / "route.log").write_text(output)
    row.update({"seconds": round(time.monotonic() - started, 1), "cpu_seconds": cpu_seconds,
                "load": [round(load_before, 1), round(os.getloadavg()[0], 1)],
                "peak_rss_mb": peak_mb, "layout_rss_mb": own_mb, "route_from": str(placed)})
    if arguments.budget_scale != 1:
        row["budget_scale"] = arguments.budget_scale
    if code == "timeout":
        row.update(error=f"timed out after {timeout} s", cut=["timeout"], **{"pass": False})
        return row
    if killed(code):
        return killed_row(row, code, output)
    return route_result(row, task, work, code, output, allowed, designer_seconds, baseline)


def router_report(work):
    """`work`/route/board-router.json, None where there is none."""
    report = work / "route/board-router.json"
    return json.loads(report.read_text()) if report.exists() else None


def route_result(row, task, work, code, output, allowed, designer_seconds, baseline=None, result=None):
    """The row of a route that ended (not by the harness's timeout):
    `work`/route's report (`result`, router_report's, read here when not
    given), KiCad's findings in `work`/route/drc.json less the designer's
    (`allowed`), and the pass rule (a layout's)."""
    row["exit"] = code
    if result is None:
        result = router_report(work)
    if result is None:
        verdict_file = work / "route/verdict.json"
        verdict = json.loads(verdict_file.read_text()) if verdict_file.exists() else None
        verdict_extras(row, verdict)
        if verdict:
            row["verdict"] = verdict.get("status")
            row["error"] = verdict.get("reason", "")[:300]
        else:
            row["error"] = output.strip().splitlines()[-1][:300] if output.strip() else "no output"
        row["pass"] = False
        return row
    if result.get("verdict"):
        row["verdict"] = result["verdict"].get("status")
    verdict_extras(row, result.get("verdict"))
    copper = native(work / "route", allowed)
    if allowed:
        row["designer_findings"] = allowed
    if task.get("designer_budget"):
        row["designer_drc_seconds"] = designer_seconds
    if result.get("cut"):
        row["cut"] = result["cut"]
    row.update(
        routed=f"{result['routed_connections']}/{result['routable_connections']}",
        vias=result["vias"], length_mm=round(result["length_mm"], 1),
        constraints=0, missed=[], unexpected_misses=[], native=copper,
    )
    if result.get("work_seconds") is not None:
        row["work_seconds"] = round(result["work_seconds"], 1)
    row["pass"] = compare.passes(row)
    strict_row(row, strict_native(work / "route", baseline))
    return row


# The designer tier's ladder budget, in work seconds: the layout tier's
# total_seconds, so that the two runs of a board get the same work.
DESIGNER_ROUTE_BUDGET = LAYOUT_BUDGETS["total_seconds"]


def designer_admitted(task, arguments, token):
    """The designer tier (`--tier designer`): the task's board on the
    designer's placement, its tracks and vias stripped as the layout tier
    strips them (strip-kicad-tracks: the pours that cover a good part of
    the board and every rule area stay, unfilled; small filled zones are
    hand routing and go, as in the layout tier), the project's own files and
    rules with it, routed with `route-kicad-board`, the task's router
    settings and the tier's ladder budget (the layout tier's 1500 s of
    work, times the budget scale). The row is a route row (route_result:
    KiCad's findings less the designer's) with `placement: "designer"`;
    compare.py --gap joins it with a layout row of the same board."""
    name = task["name"]
    directory = task_directory(task)
    board_id = task["board_id"]
    work = arguments.output / name
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    row = {"name": name, "mode": "route", "placement": "designer"}
    if arguments.budget_scale != 1:
        row["budget_scale"] = arguments.budget_scale
    prepared = work / "placed"
    # The designer's project as the layout tier copies it.
    shutil.copytree(directory, prepared, ignore=COPY_IGNORE)
    board = prepared / f"{board_id}.kicad_pcb"
    strip = harness_common.run_group(strip_command(arguments.binary, board, board), capture_output=True, text=True)
    if strip.returncode != 0:
        row.update(error=f"strip-kicad-tracks: {(strip.stderr or strip.stdout).strip()[-200:]}", **{"pass": False})
        return row
    row["stripped_sha256"] = file_sha256(board)
    designer_started = time.monotonic()
    allowed = designer_findings(directory, board_id, work, arguments.binary) if task.get("designer_budget") else {}
    designer_seconds = round(time.monotonic() - designer_started, 1)
    # The strict rule's baseline, as for the other modes.
    baseline = StrictBaseline(directory, board_id, work, arguments.binary, bool(task.get("designer_budget")))
    router = with_designer_vias(dict(task.get("router") or {}), row, arguments, directory, board_id)
    key, _ = ROUTE_BUDGET
    router[key] = round(arguments.designer_budget * arguments.budget_scale, 3)
    (work / "router.json").write_text(json.dumps(router))
    row["budget_seconds"] = router[key]
    env = dict(os.environ, RAYON_NUM_THREADS=str(arguments.threads)) if arguments.threads else None
    command = [str(arguments.binary), "route-kicad-board", str(prepared), board_id, str(work / "route"),
               str(work / "router.json"), "--reference", "none"]
    started = time.monotonic()
    load_before = os.getloadavg()[0]
    timeout = scaled_timeout(arguments, router.get(ROUTE_BUDGET[0], ROUTE_BUDGET[1]))
    code, output, peak_mb, own_mb, cpu_seconds = run_measured(command, timeout, env,
                                                              lambda pid: arguments.gate.started(token, pid))
    (work / "route.log").write_text(output)
    row.update(seconds=round(time.monotonic() - started, 1), cpu_seconds=cpu_seconds,
               load=[round(load_before, 1), round(os.getloadavg()[0], 1)], peak_rss_mb=peak_mb,
               layout_rss_mb=own_mb)
    if code == "timeout":
        row.update(error=f"timed out after {timeout} s", cut=["timeout"], **{"pass": False})
        return row
    if killed(code):
        return killed_row(row, code, output)
    result = router_report(work)
    route_result(row, task, work, code, output, allowed, designer_seconds, baseline, result)
    if result is not None:
        row["open"] = result["routable_connections"] - result["routed_connections"]
    return row


# The endgame tier's ladder budget in work seconds when its file names none
# (endgame.json's endgame_budget_seconds).
ENDGAME_BUDGET = 30.0
# The local open repair's timeout beyond the route (its native checks).
ENDGAME_LOCAL_TIMEOUT = 900


def segment_distance(a, b, c, d):
    """The distance between the segments a-b and c-d (points as (x, y))."""
    def point(p, q, r):
        dx, dy = r[0] - q[0], r[1] - q[1]
        length = dx * dx + dy * dy
        t = 0.0 if length == 0 else max(0.0, min(1.0, ((p[0] - q[0]) * dx + (p[1] - q[1]) * dy) / length))
        return math.hypot(p[0] - q[0] - t * dx, p[1] - q[1] - t * dy)

    def side(p, q, r):
        return (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    if side(a, b, c) * side(a, b, d) < 0 and side(c, d, a) * side(c, d, b) < 0:
        return 0.0
    return min(point(a, c, d), point(b, c, d), point(c, a, b), point(d, a, b))


def text_balance(text):
    """Opening less closing parentheses of S-expression text, outside its
    quoted strings."""
    balance, quoted, escaped = 0, False, False
    for character in text:
        if quoted:
            if escaped:
                escaped = False
            elif character == "\\":
                escaped = True
            elif character == '"':
                quoted = False
        elif character == '"':
            quoted = True
        elif character == "(":
            balance += 1
        elif character == ")":
            balance -= 1
    return balance


def release_window(board, drc, radius):
    """Removes from `board` (a .kicad_pcb with one top-level item a block
    of lines at two spaces) the track segments, arcs and vias within
    `radius` mm of any KiCad-unconnected item of `drc` (the segment between
    the item's two ends): the window the endgame renegotiates. The pieces
    of kept copper this leaves on no pad become terminals of their net
    (route mode's kept copper), so the router joins them again. Returns
    {segments, vias, nets} removed."""
    report = json.loads(Path(drc).read_text())
    axes = []
    for item in report.get("unconnected_items", []):
        ends = [(part["pos"]["x"], part["pos"]["y"]) for part in item.get("items", []) if part.get("pos")]
        if ends:
            axes.append((ends[0], ends[-1]))
    lines = Path(board).read_text().splitlines(keepends=True)
    kept, block, removed, nets = [], [], {"segment": 0, "arc": 0, "via": 0}, set()

    def coordinates(text, key):
        match = re.search(r"\(" + key + r" ([-\d.]+) ([-\d.]+)\)", text)
        return (float(match.group(1)), float(match.group(2))) if match else None

    def flush():
        if not block:
            return
        text = "".join(block)
        head = text.lstrip()[1:].split(None, 1)[0].rstrip(")")
        drop = False
        if head in removed and axes:
            if head == "via":
                at = coordinates(text, "at")
                ends = (at, at) if at else None
            else:
                start, end = coordinates(text, "start"), coordinates(text, "end")
                ends = (start, end) if start and end else None
            if ends and any(segment_distance(ends[0], ends[1], a, b) <= radius for a, b in axes):
                drop = True
                removed[head] += 1
                net = re.search(r'\(net "((?:[^"\\]|\\.)*)"\)', text) or re.search(r"\(net (\d+)\)", text)
                if net:
                    nets.add(net.group(1))
        if not drop:
            kept.extend(block)
        else:
            # The board's own closing parenthesis can end the last item's
            # line: what the item does not open stays.
            balance = text_balance(text)
            if balance < 0:
                kept.append(")" * -balance + "\n")
        block.clear()

    for line in lines:
        if line.startswith("  (") or not line.startswith("   "):
            flush()
        if line.startswith("  ("):
            block.append(line)
        elif block:
            block.append(line)
        else:
            kept.append(line)
    flush()
    Path(board).write_text("".join(kept))
    return {"segments": removed["segment"] + removed["arc"], "vias": removed["via"], "nets": sorted(nets)}


def endgame_tasks(tier, tasks, only=None):
    """The endgame tier's tasks: one per entry of its `boards`
    (`<task>@<source>`), the task list's entry of its `task` renamed to the
    entry's key and carrying the entry (`endgame`). Reserve entries only
    when `only` names them."""
    by_task = {task["name"]: task for task in tasks}
    expanded = []
    for key, entry in tier["boards"].items():
        if entry.get("reserve") and not (only and key in only):
            continue
        base = by_task.get(entry["task"])
        if base is None:
            continue
        expanded.append(dict(base, name=key, endgame=entry))
    return expanded


def endgame_admitted(task, arguments, token):
    """The endgame tier (`--tier endgame`): a routed board a nightly left
    a few connections short (frozen by endgame_freeze.py: the entry's
    `project`) resumed with its copper kept: `route-kicad-board` with the
    run's own router settings, its pour mode and the tier's ladder budget
    (existing_tracks keep: the board's tracks and vias stay, their
    connections count as made, the router routes only what is open around
    them and never rips one up), then, where KiCad still reports opens,
    `repair-kicad-opens --local` on the result (the layout's additive
    repair as a command). The row is a route row of the final stage (KiCad's
    findings less the designer's, the strict rule) with `endgame`: the
    entry's counts before, each stage's counts, seconds, CPU and work."""
    entry = task["endgame"]
    name = task["name"]
    directory = task_directory(task)
    board_id = entry.get("board_id") or task["board_id"]
    work = arguments.output / name
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    row = {"name": name, "mode": "route", "task": entry["task"],
           "placement": entry.get("placement"),
           "unconnected_before": entry.get("unconnected_before")}
    project = ROOT / entry["project"]
    board = project / f"{board_id}.kicad_pcb"
    if not board.exists():
        row.update(error=f"no frozen board at {board}", **{"pass": False})
        return row
    if entry.get("board_sha256") and file_sha256(board) != entry["board_sha256"]:
        row.update(error=f"the frozen board {board} differs from the tier's SHA-256", **{"pass": False})
        return row
    shutil.copytree(project, work / "placed")
    released = None
    if arguments.endgame_release:
        # The window: the copper near the opens goes, the router
        # renegotiates it with the opens (release_window).
        released = release_window(work / "placed" / f"{board_id}.kicad_pcb", project / "drc.json",
                                  arguments.endgame_release)
        released["radius_mm"] = arguments.endgame_release
    designer_started = time.monotonic()
    allowed = designer_findings(directory, task["board_id"], work, arguments.binary) if task.get("designer_budget") else {}
    designer_seconds = round(time.monotonic() - designer_started, 1)
    baseline = StrictBaseline(directory, task["board_id"], work, arguments.binary, bool(task.get("designer_budget")))
    settings = project.parent / "router.json"
    router = json.loads(settings.read_text()) if settings.exists() else dict(task.get("router") or {})
    key, _ = ROUTE_BUDGET
    router[key] = round(arguments.endgame_budget * arguments.budget_scale, 3)
    router["existing_tracks"] = "keep"
    if entry.get("pour_mode"):
        router["pours"] = entry["pour_mode"]
    (work / "router.json").write_text(json.dumps(router))
    row["budget_seconds"] = router[key]
    env = dict(os.environ, RAYON_NUM_THREADS=str(arguments.threads)) if arguments.threads else dict(os.environ)
    command = [str(arguments.binary), "route-kicad-board", str(work / "placed"), board_id, str(work / "route"),
               str(work / "router.json"), "--reference", "none"]
    started = time.monotonic()
    load_before = os.getloadavg()[0]
    timeout = scaled_timeout(arguments, router[key])
    code, output, peak_mb, own_mb, cpu_seconds = run_measured(command, timeout, env,
                                                              lambda pid: arguments.gate.started(token, pid))
    (work / "route.log").write_text(output)
    route_seconds = round(time.monotonic() - started, 1)
    row.update(seconds=route_seconds, cpu_seconds=cpu_seconds,
               load=[round(load_before, 1), round(os.getloadavg()[0], 1)], peak_rss_mb=peak_mb,
               layout_rss_mb=own_mb)
    if arguments.budget_scale != 1:
        row["budget_scale"] = arguments.budget_scale
    if code == "timeout":
        row.update(error=f"timed out after {timeout} s", cut=["timeout"], **{"pass": False})
        return row
    if killed(code):
        return killed_row(row, code, output)
    result = router_report(work)
    route_result(row, task, work, code, output, allowed, designer_seconds, baseline, result)
    stages = {"route": {"unconnected": (row.get("native") or {}).get("unconnected"),
                        "pass_strict": row.get("pass_strict"), "seconds": route_seconds,
                        "cpu_seconds": cpu_seconds, "work_seconds": row.get("work_seconds"),
                        "kept_copper": ((result or {}).get("kept_copper") or {}).get("connections_made")}}
    if released is not None:
        stages["released"] = released
    row["endgame"] = stages
    if not (row.get("native") or {}).get("unconnected"):
        return row
    # The local open repair on the resumed board: added copper only, the
    # placement and every existing track kept (docs/agents/repairs.md, "Verify an
    # additive repair for open connections").
    local = work / "local"
    command = [str(arguments.binary), "repair-kicad-opens", str(work / "route"), board_id, "--local", str(local)]
    started = time.monotonic()
    env = dict(env, **harness_common.board_ledger_environment())
    try:
        code, output, local_peak, _, local_cpu = run_measured(command, ENDGAME_LOCAL_TIMEOUT, env)
    finally:
        harness_common.board_ledger_done()
    (work / "local.log").write_text(output)
    local_seconds = round(time.monotonic() - started, 1)
    stage = {"exit": code, "seconds": local_seconds, "cpu_seconds": local_cpu}
    try:
        report = json.loads(output[output.index("{"):output.rindex("}") + 1])
    except ValueError:
        report = {}
    stage.update({field: report.get(field) for field in ("status", "opens_before", "opens_after", "added_copper")})
    stage["search_work_seconds"] = round(sum(((trial.get("local_search") or {}).get("work_seconds") or 0)
                                             for trial in report.get("trials") or []), 1)
    stages["local"] = stage
    row.update(seconds=round(route_seconds + local_seconds, 1),
               cpu_seconds=round((cpu_seconds or 0) + (local_cpu or 0), 1),
               peak_rss_mb=max(peak_mb or 0, local_peak or 0))
    if code == 0 and (report.get("added_copper") or 0) > 0 and (local / "drc.json").exists():
        # The repaired board is the result: KiCad's findings and the strict
        # rule on it.
        row["native"] = native(local, allowed)
        row["pass"] = compare.passes(row)
        strict_row(row, strict_native(local, baseline))
        row["endgame_result"] = "local"
    return row


# Route-mode tasks (`"mode": "route"`, the expansion tier): the designer's
# placement, fetched at a pinned commit, stripped and routed as the
# 2026-10-18 intake did (benchmarks/expansion/triage.py and run.py).

# The largest file fetched (the harvest's --max-bytes).
FETCH_MAX_BYTES = 40_000_000
# Licence fields that name no licence: such a board is not fetched.
NO_LICENCE = (None, "", "NOASSERTION", "NONE")
# The intake's classes of a quick route's outcome (triage.py's classify):
# a complete route at most this many routing seconds is clean_fast.
INTAKE_SIMPLE_SECONDS = 3


class FetchRefused(Exception):
    """A task's files may not be fetched (no licence)."""


def intake_deadline(budget):
    """The router's wall guard for a ladder of `budget` work seconds: a
    safety net, ten times the budget and at least 600 s. The intake's
    three times (90 s at 30 s) fell inside the open repair on boards whose
    KiCad checks take 10 s each, and where it fell decided the board
    (docs/handover.md, Gotchas; since 2026-12-10 such a stop is a reported
    cut)."""
    return max(600.0, 10 * budget)


def intake_timeout(budget, stretch=1.0):
    """The whole-process guard for that ladder: its wall guard stretched
    `stretch` times (the binary's stretch on a slower or loaded machine:
    `wall_stretch_allowance`) and five minutes for what follows it."""
    return intake_deadline(budget) * stretch + 300


def strip_command(binary, original, stripped):
    """The intake's strip, with its exact arguments (triage.py): the
    designer's board in, a new board out; `strip-kicad-tracks` drops
    segments, arcs, vias, cached fills and copper zones under 10% of the
    board's area, and keeps the large pours and the rule areas."""
    return [str(binary), "strip-kicad-tracks", str(original), str(stripped)]


def expansion_module(name):
    """benchmarks/expansion/<name>.py, loaded once (harvest.py's GitHub
    fetch, triage.py's outcome classes): that directory is not a package."""
    with _EXPANSION_LOCK:
        if name not in _EXPANSION:
            import importlib.util
            spec = importlib.util.spec_from_file_location(f"expansion_{name}", ROOT / f"benchmarks/expansion/{name}.py")
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
            _EXPANSION[name] = module
    return _EXPANSION[name]


_EXPANSION = {}
_EXPANSION_LOCK = threading.Lock()


def github_raw(repository, commit, path, maximum):
    """A file of `repository` at `commit` (None when it is not there), with
    the harvest's own fetch (benchmarks/expansion/harvest.py, GitHub.raw)."""
    return expansion_module("harvest").GitHub().raw(repository, commit, path, maximum)


def ensure_source(task, directory, harvest_boards=None, raw=github_raw):
    """Puts the task's files (`source.files`: file name -> SHA-256) into
    `directory` unless it holds them already. Returns None when it did,
    else where they came from: "harvest" (the harvest's copy,
    `harvest_boards`/`source.harvest_name`, when it matches) or "github"
    (`raw` at `source.commit`, next to `source.path`). Every file is
    verified against its SHA-256 before it is used; a task without a
    licence is not fetched (FetchRefused). The files arrive in a staging
    directory that replaces `directory` when all are there."""
    source = task["source"]
    files = source["files"]

    def verified(folder):
        return all((folder / name).is_file() and file_sha256(folder / name) == digest
                   for name, digest in files.items())

    if directory.is_dir() and verified(directory):
        return None
    if source.get("license") in NO_LICENCE:
        raise FetchRefused(f"no licence for {source.get('repository')}: not fetched")
    staging = directory.parent / (directory.name + ".partial")
    shutil.rmtree(staging, ignore_errors=True)
    staging.mkdir(parents=True)
    try:
        harvested = Path(harvest_boards) / source["harvest_name"] \
            if harvest_boards is not None and source.get("harvest_name") else None
        if harvested is not None and verified(harvested):
            for name in files:
                shutil.copyfile(harvested / name, staging / name)
            origin = "harvest"
        else:
            folder = PurePosixPath(source["path"]).parent
            for name, digest in files.items():
                path = name if str(folder) == "." else str(folder / name)
                data = raw(source["repository"], source["commit"], path, FETCH_MAX_BYTES)
                if data is None:
                    raise ValueError(f"{path} is not in {source['repository']} at {source['commit'][:12]}")
                actual = hashlib.sha256(data).hexdigest()
                if actual != digest:
                    raise ValueError(f"{path}: SHA-256 {actual[:12]} is not the task's {digest[:12]}")
                (staging / name).write_bytes(data)
            origin = "github"
        if directory.exists():
            shutil.rmtree(directory)
        staging.replace(directory)
    finally:
        shutil.rmtree(staging, ignore_errors=True)
    return origin


def intake_outcome(result, kicad, budget, simple_seconds=INTAKE_SIMPLE_SECONDS):
    """The intake's outcome class of a route: triage.py's classify itself,
    on its report `result`, KiCad's findings on the result (`kicad`,
    run.py's native() without the designer's findings, None when KiCad did
    not check it) and the ladder's budget."""
    row = {"route_process": {}, "route": result,
           "native_result": {} if kicad is None else
           {"summary": {"clean": not kicad["errors"] and not kicad["unconnected"]}}}
    return expansion_module("triage").classify(row, simple_seconds, budget)


def route_task_config(task, budget_scale):
    """The router's settings for a route-mode task: its `router`, the
    ladder's budget (`budget_seconds`, else the router's own or 1200 s,
    times `budget_scale`) and, with `budget_seconds`, the intake's wall
    guard for that budget unless the task sets one."""
    router = dict(task.get("router") or {})
    key, default = ROUTE_BUDGET
    budget = round(task.get("budget_seconds", router.get(key, default)) * budget_scale, 3)
    router[key] = budget
    if task.get("budget_seconds") is not None:
        router.setdefault("deadline_seconds", intake_deadline(budget))
    return router


def route_task_admitted(task, arguments, token):
    """A route-mode task (`"mode": "route"`): fetches the board if needed
    (ensure_source), copies it with its .kicad_pro and .kicad_dru, strips
    it (strip_command), routes it with `route-kicad-board` and the task's
    router settings, `budget_seconds` of work times the budget scale and
    the intake's wall guard, and checks the result with `drc-kicad-board`
    when the router did not. The row is a route row (route_result) with
    the licence, `fetched`, `source_sha256` and the intake's outcome class
    (`outcome`)."""
    name = task["name"]
    directory = task_directory(task)
    board_id = task["board_id"]
    work = arguments.output / name
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    source = task.get("source") or {}
    row = {"name": name, "mode": "route", "license": source.get("license")}
    if arguments.budget_scale != 1:
        row["budget_scale"] = arguments.budget_scale
    if source:
        try:
            fetched = ensure_source(task, directory, arguments.harvest_boards)
        except (FetchRefused, ValueError, OSError) as error:
            row.update(fetched=False, error=f"fetch: {error}"[:300], outcome="fetch_error", **{"pass": False})
            return row
        row["fetched"] = fetched is not None
        if fetched:
            row["fetched_from"] = fetched
    original = directory / f"{board_id}.kicad_pcb"
    if not original.is_file():
        row.update(error=f"no board {original}", outcome="source_issue", **{"pass": False})
        return row
    row["source_sha256"] = file_sha256(original)
    prepared = work / "source"
    prepared.mkdir()
    # The project's rules come along; nothing else of the repository does.
    for extension in (".kicad_pro", ".kicad_dru"):
        sidecar = original.with_suffix(extension)
        if sidecar.is_file():
            shutil.copyfile(sidecar, prepared / sidecar.name)
    board = prepared / original.name
    strip = harness_common.run_group(strip_command(arguments.binary, original, board), capture_output=True,
                                     text=True)
    if strip.returncode != 0:
        row.update(error=f"strip-kicad-tracks: {(strip.stderr or strip.stdout).strip()[-200:]}",
                   outcome="source_issue", **{"pass": False})
        return row
    row["stripped_sha256"] = file_sha256(board)
    designer_started = time.monotonic()
    allowed = designer_findings(directory, board_id, work, arguments.binary) if task.get("designer_budget") else {}
    designer_seconds = round(time.monotonic() - designer_started, 1)
    baseline = StrictBaseline(directory, board_id, work, arguments.binary, bool(task.get("designer_budget")))
    router = with_designer_vias(route_task_config(task, arguments.budget_scale), row, arguments, directory, board_id)
    budget = router[ROUTE_BUDGET[0]]
    (work / "router.json").write_text(json.dumps(router))
    row["budget_seconds"] = budget
    env = dict(os.environ, RAYON_NUM_THREADS=str(arguments.threads)) if arguments.threads else None
    command = [str(arguments.binary), "route-kicad-board", str(prepared), board_id, str(work / "route"),
               str(work / "router.json"), "--reference", "none"]
    timeout = (scaled_timeout(arguments) if arguments.timeout_given
               else intake_timeout(budget, wall_stretch_allowance(arguments)))
    started = time.monotonic()
    load_before = os.getloadavg()[0]
    code, output, peak_mb, own_mb, cpu_seconds = run_measured(command, timeout, env,
                                                              lambda pid: arguments.gate.started(token, pid))
    (work / "route.log").write_text(output)
    row.update(seconds=round(time.monotonic() - started, 1), cpu_seconds=cpu_seconds, peak_rss_mb=peak_mb,
               layout_rss_mb=own_mb)
    if code == "timeout":
        row.update(load=[round(load_before, 1), round(os.getloadavg()[0], 1)], error=f"timed out after {timeout} s",
                   cut=["timeout"], outcome="unresolved_timeout", **{"pass": False})
        return row
    if killed(code):
        # Nothing it left is judged, and no DRC runs on a partial board
        # (the intake's class of a signal: triage.py's process_signal).
        row["load"] = [round(load_before, 1), round(os.getloadavg()[0], 1)]
        killed_row(row, code, output)
        row["outcome"] = "process_signal"
        return row
    # KiCad's check of the result where the router skipped its own (the
    # intake's skip_native_verification): drc-kicad-board, refilled.
    routed_board = work / "route" / f"{board_id}.kicad_pcb"
    if routed_board.exists() and not (work / "route/drc.json").exists():
        drc_started = time.monotonic()
        try:
            drc_code, drc_output, drc_peak, _, drc_cpu = run_measured(
                [str(arguments.binary), "drc-kicad-board", str(work / "route"), board_id,
                 str(work / "route/drc.json")],
                FIXED_TIMEOUT_SECONDS, dict(os.environ, **harness_common.board_ledger_environment()))
        finally:
            harness_common.board_ledger_done()
        (work / "drc.log").write_text(drc_output)
        row.update(drc_seconds=round(time.monotonic() - drc_started, 1), peak_rss_mb=max(peak_mb, drc_peak),
                   cpu_seconds=round(cpu_seconds + drc_cpu, 1))
    row["load"] = [round(load_before, 1), round(os.getloadavg()[0], 1)]
    result = router_report(work)
    route_result(row, task, work, code, output, allowed, designer_seconds, baseline, result)
    if result is not None:
        row["routing_seconds"] = round(result.get("routing_seconds", 0), 1)
        row["open"] = result["routable_connections"] - result["routed_connections"]
        row["outcome"] = intake_outcome(result, native(work / "route"), budget)
    else:
        row["outcome"] = "import_error" if code == 2 else "model_error"
    return row


def run_mode(tasks):
    """The run's mode from its tasks: "route" when every task is a
    route-mode task, else "layout"."""
    return "route" if tasks and all(task.get("mode") == "route" for task in tasks) else "layout"


def physical_cores():
    """The machine's physical cores (logical CPUs that share a core count
    once), from /sys, else lscpu, else the logical count."""
    cores = set()
    for topology in Path("/sys/devices/system/cpu").glob("cpu[0-9]*/topology"):
        try:
            package = (topology / "physical_package_id").read_text().strip()
            core = (topology / "core_id").read_text().strip()
        except OSError:
            continue
        cores.add((package, core))
    if cores:
        return len(cores)
    try:
        listing = subprocess.run(["lscpu", "-p=core,socket"], capture_output=True, text=True, check=True).stdout
        cores = {line for line in listing.splitlines() if line and not line.startswith("#")}
        if cores:
            return len(cores)
    except (OSError, subprocess.CalledProcessError):
        pass
    return os.cpu_count() or 1


def default_threads(jobs, cores):
    """Search threads per board when --threads is not given: the physical
    cores shared among the jobs (jobs x threads <= cores), at most 4, at
    least 1; None with one job (all CPUs)."""
    if jobs <= 1:
        return None
    return max(1, min(4, cores // jobs))


def parallelism(tiered, jobs, threads, cores):
    """Jobs, threads (None: as default_threads decides) and where they came
    from: a tier given neither runs TIER_THREADS a board and cores /
    TIER_THREADS boards at once ("tier default"); otherwise what was given,
    jobs 1 if not ("command line")."""
    if tiered and jobs is None and threads is None:
        return max(1, cores // TIER_THREADS), TIER_THREADS, "tier default"
    return jobs or 1, threads, "command line"


def spliced_rows(path, names):
    """The rows of `names` in an earlier log (compare.rows_of: a log or an
    output directory), the last of each board, marked spliced and with
    the log they came from (`spliced_from`: the row's own where it was
    spliced there already and says from where, else `path`)."""
    rows = by_name(rows_of(path))
    return {name: {**rows[name], "spliced": True, "spliced_from": rows[name].get("spliced_from") or str(path)}
            for name in names if name in rows}


def run_parts(ordered, ran, arguments, wall):
    """The parts a spliced run's rows came from (summary.json's `parts`):
    this run's (its rows, jobs, threads, wall and binary) and, per log the
    spliced rows name (`spliced_from`), their count with that run's jobs,
    threads and wall from its summary.json where it has one (its own part
    of it when it was spliced too) and the binaries its rows name."""
    parts = [{"log": "this run", "output": str(arguments.output), "rows": len(ran), "jobs": arguments.jobs,
              "threads": arguments.threads, "wall_seconds": round(wall), "binary": str(arguments.binary),
              "binary_sha256": arguments.binary_sha256}]
    sources = {}
    for row in ordered:
        if row.get("spliced"):
            sources.setdefault(row.get("spliced_from") or "unknown", []).append(row)
    for log, rows in sources.items():
        part = {"log": log, "rows": len(rows)}
        recorded = harness_common.read_json(compare.output_directory(log) / "summary.json") if log != "unknown" \
            else None
        if isinstance(recorded, dict):
            own = next((entry for entry in recorded.get("parts") or [] if entry.get("log") == "this run"), recorded)
            for key in ("jobs", "threads", "wall_seconds"):
                if own.get(key) is not None:
                    part[key] = own[key]
        binaries = sorted({row.get("binary") for row in rows if row.get("binary")})
        if binaries:
            part["binaries"] = binaries
        parts.append(part)
    return parts


def rules_of(rows):
    """{strict rule: rows judged under it} (compare.strict_rule; rows
    without a strict judgement are left out)."""
    rules = {}
    for row in rows:
        rule = compare.strict_rule(row)
        if rule is not None:
            rules[rule] = rules.get(rule, 0) + 1
    return rules


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--only", nargs="*")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/pcb-maker")
    parser.add_argument("--timeout", type=int, default=None,
                        help="the harness's timeout per board in seconds (default 1800; route-mode tasks: the "
                             "intake's, 3 x the budget + 60 s, at least 180 s)")
    parser.add_argument("--harvest-data", type=Path, default=ROOT / "benchmarks/expansion/data",
                        help="route-mode tasks: the expansion harvest's data directory, whose boards/<name> "
                             "copies are used before GitHub when their SHA-256 matches")
    parser.add_argument("--tasks", type=Path, default=None,
                        help="task list; constraint files are relative to it (default: tasks.json here, "
                             "or the tier's own list)")
    parser.add_argument("--tier", choices=sorted(TIERS),
                        help="only the boards of a tier (quick: quick.json, many small boards side by side)")
    parser.add_argument("--placer", type=json.loads, default={},
                        help="placer settings for every board, as JSON (e.g. '{\"tuning\": {\"halo_scale\": 0.75}}'; "
                             "the keys of its tuning group merge one by one with the task's)")
    parser.add_argument("--designer-via-in-pad", choices=["on", "off"], default="on",
                        help="on (default): the designer's vias in small SMD pads (score-kicad-board's "
                             "vias_in_pads_at on the designer's board) become the router config's via_in_pad "
                             "entries, as the task's constraints carry the designer's placement wishes; off: none")
    parser.add_argument("--reference-designer", action="store_true",
                        help="layout mode: pass the designer's project as --reference (its errors "
                             "count as pre-existing; a panel's sub-boards from its places)")
    parser.add_argument("--layout", type=json.loads, default={},
                        help="layout settings for every board, as JSON, over the task's "
                             "(e.g. '{\"stop_after_first_route\": true, \"tuning\": {\"race_count\": \"unfinished\"}}'; "
                             "the keys of its tuning group merge one by one with the task's)")
    parser.add_argument("--jobs", type=int, default=None,
                        help="boards at once (default: with --tier and no --threads the physical cores / "
                             "TIER_THREADS, else 1)")
    parser.add_argument("--threads", type=int, default=None,
                        help="search threads per board (RAYON_NUM_THREADS; default with --tier and no --jobs: "
                             "TIER_THREADS; else with several jobs the physical cores shared among them, "
                             "at most 4; with one job: all)")
    parser.add_argument("--min-free-gb", type=float, default=None,
                        help="a floor beside the memory ledger: start a board only when this much memory "
                             "stays available after its expected peak and what the runs in the ledger have "
                             "reserved and not yet used (0: the ledger alone; default: 2 GB plus the "
                             "board's tier's overshoot; a run left alone for hours beside other large "
                             "jobs may ask for more: scripts/nightly.sh)")
    parser.add_argument("--ledger-drain-after", type=float, default=harness_common.DEFAULT_DRAIN_AFTER_SECONDS,
                        help="seconds a board waits for memory before the ledger drains for it: newer requests "
                             "then go only if they leave it its room or end before every running board "
                             "(default %(default).0f; docs/benchmarks.md, \"Memory ledger\")")
    parser.add_argument("--ledger-drain-max", type=float, default=harness_common.DEFAULT_DRAIN_MAX_SECONDS,
                        help="seconds of a board's wait after which the ledger drains for it strictly (no request "
                             "passes it on an earlier end), and after which a board larger than the ledger's "
                             "capacity ends with an error (default %(default).0f; docs/benchmarks.md, "
                             "\"Memory ledger\")")
    parser.add_argument("--ledger-priority", choices=("normal", harness_common.PRIORITY_NIGHTLY), default="normal",
                        help="nightly: this run's boards go first among the waiters and are never passed once "
                             "waiting (the ledger drains for them at once); scripts/nightly.sh sets it")
    parser.add_argument("--order", choices=("seconds-desc", "peak-desc"), default="seconds-desc",
                        help="the order the boards start in: seconds-desc (a tier's default) the longest "
                             "expected first, so that the last job is not a slow one; peak-desc the largest "
                             "expected peak first (scripts/nightly.sh's designer stage: the large boards while "
                             "the machine is quiet), then the longest")
    parser.add_argument("--expected-gb", type=float, default=None,
                        help="the expected peak of every board, over its estimate (default: each board's "
                             "estimate from --estimates, else the tier's entry, else the size model, else "
                             f"{DEFAULT_EXPECTED_GB:g})")
    parser.add_argument("--estimates", type=Path, default=tier_estimates.DEFAULT_ESTIMATES,
                        help="the per-board estimates (default %(default)s; tier_estimates.py --refresh "
                             "writes it; scripts/nightly.sh passes its own, build/nightly/estimates.json)")
    parser.add_argument("--free-sides", nargs="?", const=True, default=False, metavar="BINARY",
                        help="layout tasks: flip every free back-side surface-mount part to the front before the "
                             "layout, so that the tool chooses the sides (the row's sides_freed counts them); "
                             "BINARY is the pcb-maker with front-kicad-footprints when --binary lacks it")
    parser.add_argument("--import-near", action="store_true",
                        help="schematic tier: import with --near-decoupling and add the import's near entries "
                             "(the decoupling capacitors at their pins) to the task's constraints (row field "
                             "import_near: how many)")
    parser.add_argument("--dry-run", action="store_true",
                        help="print the boards in the order they would start with each one's declared peak "
                             "and seconds and where they come from, and run nothing")
    parser.add_argument("--budget-scale", type=float, default=None,
                        help="scale the work budget (layout: total_seconds, move_seconds, polish_seconds; "
                             "route mode: ladder_budget_seconds) and the timeout beyond its fixed 300 s "
                             "(default: the tier's budget_scale, else 1)")
    parser.add_argument("--route-from", type=Path, default=None,
                        help="route mode: route each board's placement from this earlier output directory "
                             "(<dir>/<task>/layout/placed) with route-kicad-board instead of laying it out")
    parser.add_argument("--endgame-release", type=float, default=0.0, metavar="MM",
                        help="endgame tier: before the resumed route, remove the tracks and vias within this many "
                             "mm of each KiCad-unconnected item (the segment between its ends), so that the router "
                             "renegotiates that window with the opens (default 0: every track kept)")
    parser.add_argument("--splice-from", type=Path, default=None,
                        help="an earlier log (or output directory): the rows of the boards not run "
                             "(outside --only) are copied from it, marked spliced, into this run's log "
                             "and results.json")
    parser.add_argument("--reuse", type=Path, default=None,
                        help="layout mode: a cache directory of layouts by their placement (e.g. build/layout-reuse): "
                             "a layout whose placement digest, binary, task, layout settings beside the placer's, "
                             "rates and threads equal an earlier run's stops after its placement and takes that "
                             "run's row and layout (marked reused_from); finished rows are stored there "
                             "(docs/benchmarks.md, \"The ladder of placer measurements\")")
    parser.add_argument("--quality", action="store_true",
                        help="score the designer's board and the result with score-kicad-board (quality.py's "
                             "measures, about 0.1 s a board) into each row's quality")
    parser.add_argument("--work-rate", default=None, metavar="RATES",
                        help="pin the work rates of every board (PCB_WORK_RATE: '<expansions/s>[,<placer "
                             "units/s>]'), for an experiment or for a binary from before 2026-12-04 (which "
                             "needs " + REFERENCE_WORK_RATE + "); default: PCB_WORK_RATE if set, else nothing "
                             "is pinned and the binary applies the reference's, " + REFERENCE_WORK_RATE)
    parser.add_argument("--lock", action="store_true",
                        help="take build/quick-tier.lock and wait for it (one tier at a time on the machine); "
                             "by default runs go side by side and the memory ledger keeps them apart "
                             "(README.md, \"How to measure\")")
    parser.add_argument("--no-lock", action="store_true",
                        help="the default since 2026-10-22 (no lock); kept for older command lines")
    arguments = parser.parse_args()
    arguments.timeout_given = arguments.timeout is not None
    if arguments.timeout is None:
        arguments.timeout = DEFAULT_TIMEOUT_SECONDS
    try:
        arguments.work_rate = pin_work_rate(arguments.work_rate, os.environ)
    except ValueError as error:
        parser.error(str(error))
    print(f"work rate {arguments.work_rate}"
          + (" (pinned: PCB_WORK_RATE)" if os.environ.get("PCB_WORK_RATE")
             else " (the reference's, applied by the binary; nothing pinned)"), file=sys.stderr)
    arguments.harvest_boards = arguments.harvest_data / "boards"
    if arguments.reuse is not None:
        arguments.reuse = LayoutReuse(arguments.reuse)
    arguments.output.mkdir(parents=True, exist_ok=True)
    tier = None
    if arguments.tier:
        tier = json.loads(TIERS[arguments.tier].read_text())
        if arguments.tasks is None:
            arguments.tasks = ROOT / tier["tasks"]
    if arguments.tasks is None:
        arguments.tasks = HERE / "tasks.json"
    if arguments.budget_scale is None:
        arguments.budget_scale = (tier or {}).get("budget_scale", 1.0)
    if arguments.budget_scale <= 0:
        parser.error("--budget-scale must be positive")
    arguments.schematic = arguments.tier == "schematic"
    if arguments.schematic and arguments.route_from is not None:
        parser.error("--route-from does not go with --tier schematic (it lays out from the schematic)")
    arguments.designer = arguments.tier == "designer"
    arguments.designer_budget = (tier or {}).get("route_budget_seconds", DESIGNER_ROUTE_BUDGET)
    arguments.endgame = (tier or {}).get("kind") == "endgame"
    arguments.endgame_budget = (tier or {}).get("endgame_budget_seconds", ENDGAME_BUDGET)
    if arguments.endgame and arguments.route_from is not None:
        parser.error("--route-from does not go with --tier endgame (it resumes the tier's frozen boards)")
    if arguments.designer and arguments.route_from is not None:
        parser.error("--route-from does not go with --tier designer (it routes the designer's placement)")
    if arguments.route_from is not None and not arguments.route_from.is_dir():
        parser.error(f"--route-from: {arguments.route_from} is not a directory")
    if arguments.splice_from is not None and not arguments.splice_from.exists():
        parser.error(f"--splice-from: {arguments.splice_from} not found")
    # One tier at a time: a tier run, or a whole task list, waits for the
    # machine's lock (a few boards given with --only and no tier do not).
    # The machine's lock, when asked for (--lock): the memory ledger lets
    # runs go side by side without it.
    if arguments.lock and not arguments.no_lock:
        arguments.lock = take_lock()
    # Physical cores, not logical CPUs: the work budgets are calibrated on
    # one search thread a core, and v16's five jobs of four threads on the
    # 16 cores of a 5950X (beside other agents) ran the search 1.3-1.6 times
    # slower than its work counted, so that 8 of its 17 cut rows were load.
    arguments.physical_cores = physical_cores()
    # A tier given neither --jobs nor --threads runs at its default
    # parallelism; either one given keeps the older defaults for the other.
    arguments.jobs, arguments.threads, arguments.parallelism = parallelism(
        tier is not None, arguments.jobs, arguments.threads, arguments.physical_cores)
    if arguments.threads is None:
        # Beyond a few threads a board routes hardly faster (k30-SBC: 34.2,
        # 32.4 and 31.3 s of search on 1, 2 and 4) but every thread holds a
        # search scratch of the board's size.
        arguments.threads = default_threads(arguments.jobs, arguments.physical_cores)
    elif arguments.jobs * arguments.threads > arguments.physical_cores:
        print(f"warning: {arguments.jobs} jobs x {arguments.threads} threads exceed the "
              f"{arguments.physical_cores} physical cores: the search runs slower than its work counts "
              f"and the wall clock may cut rows (cut)", file=sys.stderr)
    if arguments.threads is None and arguments.jobs > arguments.physical_cores:
        print(f"warning: {arguments.jobs} jobs exceed the {arguments.physical_cores} physical cores",
              file=sys.stderr)
    print(f"{arguments.jobs} jobs, {arguments.threads or 'all'} search threads each, "
          f"{arguments.physical_cores} physical cores ({arguments.parallelism})", file=sys.stderr)
    # Every row and the summary name the task list (compare.py checks that
    # two runs used the same: quick30-x768 on v5 against x776 on v6 looked
    # like a routing change).
    tasks_path = arguments.tasks.resolve()
    try:
        arguments.tasks_label = str(tasks_path.relative_to(ROOT))
    except ValueError:
        arguments.tasks_label = str(tasks_path)
    arguments.tasks_sha256 = hashlib.sha256(tasks_path.read_bytes()).hexdigest()
    print(f"tasks {arguments.tasks_label} (sha256 {arguments.tasks_sha256[:12]})", file=sys.stderr)
    # Every row names the binary it ran: a
    # snapshot's path alone does not say which build it is.
    arguments.binary_sha256 = file_sha256(arguments.binary) if arguments.binary.is_file() else None
    print(f"binary {arguments.binary} (sha256 {(arguments.binary_sha256 or '?')[:12]})", file=sys.stderr)
    # A board's expected peak: --expected-gb when given, else its estimate
    # (estimates.json; tier_estimates.declared), else DEFAULT_EXPECTED_GB.
    arguments.override_mb = None if arguments.expected_gb is None else arguments.expected_gb * 1024
    arguments.expected_mb = (DEFAULT_EXPECTED_GB if arguments.expected_gb is None else arguments.expected_gb) * 1024
    try:
        arguments.sidecar = tier_estimates.load(arguments.estimates)
    except ValueError as error:
        parser.error(f"--estimates: {arguments.estimates}: {error}")
    if not 0 <= arguments.ledger_drain_after < float("inf"):
        parser.error("--ledger-drain-after must be a finite number of seconds, at least 0")
    if not 0 <= arguments.ledger_drain_max < float("inf"):
        parser.error("--ledger-drain-max must be a finite number of seconds, at least 0")
    arguments.gate = MemoryGate(arguments.min_free_gb, drain_after=arguments.ledger_drain_after,
                                priority=None if arguments.ledger_priority == "normal" else arguments.ledger_priority,
                                drain_max=arguments.ledger_drain_max, sidecar=arguments.sidecar,
                                sample=not arguments.dry_run)
    tasks = []
    arguments.declared = {}
    # The boards of the tier (or task list) that --only leaves out: with
    # --splice-from their rows come from the earlier log.
    left_out = {}
    task_list = json.loads(arguments.tasks.read_text())["tasks"]
    if arguments.endgame:
        task_list = endgame_tasks(tier, task_list, arguments.only)
    for task in task_list:
        if tier is not None and task["name"] not in tier["boards"]:
            continue
        if arguments.only and task["name"] not in arguments.only:
            left_out[task["name"]] = task.get("board_id")
            continue
        entry = None
        if tier is not None:
            entry = tier["boards"].get(task["name"])
            if entry is None:
                continue
        task, arguments.declared[task["name"]] = with_estimate(task, estimate_kind(task, arguments),
                                                               arguments.sidecar, entry, arguments.override_mb)
        directory = task_directory(task)
        # A route-mode task with a source is fetched when its job runs.
        if not directory.exists() and not (task.get("mode") == "route" and task.get("source")):
            print(f"skipping {task['name']}: {directory} not found")
            continue
        tasks.append(task)
    if tier is not None:
        missing = sorted({name for name, entry in tier["boards"].items() if not entry.get("reserve")}
                         - {task["name"] for task in tasks})
        if missing and not arguments.only:
            print(f"tier {arguments.tier}: {len(missing)} boards not in {arguments.tasks}: {missing}", file=sys.stderr)
    tasks = order_tasks(tasks, arguments.order, tier is not None, arguments.expected_mb)
    print(declarations_line(tasks, arguments), file=sys.stderr)
    print(floor_line(tasks, arguments), file=sys.stderr)
    if arguments.dry_run:
        for task in tasks:
            megabytes, where = arguments.declared[task["name"]]
            seconds = task.get("expected_seconds")
            print(f"{task['name']}: {megabytes if megabytes is not None else round(arguments.expected_mb)} MB"
                  + (f", {seconds:g} s" if seconds else "") + f" ({where or 'the default'})")
        return
    # Each row names its input beyond the constraints compare.py checks:
    # the task's entry, the designer's board and its project files, the
    # .kicad_pro and .kicad_dru (compare.py marks a board whose task,
    # board or project differ INPUT).
    identities = {}
    for task in tasks:
        constraints = None
        if task.get("constraints"):
            try:
                constraints = json.loads((arguments.tasks.parent / task["constraints"]).read_text())
            except (OSError, ValueError):
                pass
        identity = {"task_sha256": task_digest(task, constraints)}
        board = task_directory(task) / f"{task['board_id']}.kicad_pcb"
        if board.is_file():
            identity["board_sha256"] = file_sha256(board)
            identity["project_sha256"] = compare.project_files_digest(
                [path for path in (board.with_suffix(extension) for extension in compare.PROJECT_EXTENSIONS)
                 if path.is_file()])
        identities[task["name"]] = identity
    rows = {}
    if arguments.splice_from is not None:
        spliced = spliced_rows(arguments.splice_from, left_out)
        missing = [name for name in left_out if name not in spliced]
        if missing:
            print(f"--splice-from: {len(missing)} boards not run have no row in {arguments.splice_from}: "
                  f"{missing}", file=sys.stderr)
        for name in left_out:
            if name in spliced:
                row = spliced[name]
                if arguments.schematic:
                    archived = compare.output_directory(row["spliced_from"]) / name
                    record_schematic_acceptance(row, archived, left_out[name])
                rows[name] = row
                print(json.dumps(row), flush=True)
    if run_mode(tasks) == "route" and not arguments.route_from:
        budgets = sorted({task.get("budget_seconds") for task in tasks if task.get("budget_seconds") is not None})
        print(f"mode route (the designer's placement), budget scale {arguments.budget_scale:g}"
              + (f", {', '.join(f'{b * arguments.budget_scale:g}' for b in budgets)} s of work" if budgets else "")
              + (f", timeout {scaled_timeout(arguments)} s" if arguments.timeout_given
                 else ", the intake's timeouts"), file=sys.stderr)
    elif arguments.endgame:
        print(f"mode endgame (frozen routed boards resumed with their copper kept), "
              f"{arguments.endgame_budget * arguments.budget_scale:g} s of ladder work, then the local open repair",
              file=sys.stderr)
    elif arguments.designer:
        print(f"mode route on the designer's placement, {arguments.designer_budget * arguments.budget_scale:g} s "
              f"of work, timeout {scaled_timeout(arguments, arguments.designer_budget * arguments.budget_scale)} s",
              file=sys.stderr)
    elif arguments.route_from is not None or arguments.budget_scale != 1:
        mode = "schematic" if arguments.schematic else "route from " + str(arguments.route_from) if arguments.route_from \
            else "layout"
        print(f"mode {mode}, "
              f"budget scale {arguments.budget_scale:g}, timeout {scaled_timeout(arguments)} s", file=sys.stderr)
    started = time.monotonic()
    from concurrent.futures import ThreadPoolExecutor, as_completed
    with ThreadPoolExecutor(arguments.jobs) as pool:
        def guarded(task):
            # A runner failure on one task fails that task, not the run.
            try:
                row = run_task(task, arguments)
            except Exception as error:
                row = {"name": task["name"], "pass": False, "error": f"runner: {type(error).__name__}: {error}",
                       "mode": "schematic" if arguments.schematic else "route" if arguments.route_from
                       or arguments.designer or arguments.endgame else task.get("mode", "layout")}
            if arguments.schematic and "pass_schematic" not in row:
                record_schematic_acceptance(row, arguments.output / task["name"], task["board_id"])
            return row

        for future in as_completed([pool.submit(guarded, task) for task in tasks]):
            row = future.result()
            row.update(tasks=arguments.tasks_label, tasks_sha256=arguments.tasks_sha256,
                       binary=str(arguments.binary), binary_sha256=arguments.binary_sha256,
                       **identities.get(row["name"], {}))
            # The strict rule this run judges by, also on rows it could
            # not judge (no result).
            row.setdefault("strict_rule", STRICT_RULE)
            rows[row["name"]] = row
            print(json.dumps(row), flush=True)
    wall = time.monotonic() - started
    ran = [rows[task["name"]] for task in tasks if task["name"] in rows]
    ordered = ran + [rows[name] for name in left_out if name in rows]
    (arguments.output / "results.json").write_text(json.dumps(ordered, indent=1))
    passed = sum(1 for row in ordered if row["pass"])
    peak = max((row.get("peak_rss_mb") or 0 for row in ran), default=0)
    spliced_count = len(ordered) - len(ran)
    # The strict rule beside it: rows of older runs spliced in were judged
    # under the rule of their run (compare.strict_rule; rows without
    # `strict_rule` are rule 1), and a sum over several rules says so.
    strict = sum(1 for row in ordered if row.get("pass_strict"))
    rules = rules_of(ordered)
    if len(rules) > 1:
        strict_text = ("strict rules " + ", ".join(f"{rule} ({count} rows)" for rule, count in sorted(rules.items()))
                       + f": {strict} pass, A MIX OF RULES (rejudge.py judges the spliced rows again)")
    else:
        strict_text = f"strict rule {next(iter(rules), STRICT_RULE)}: {strict} pass"
    print(f"{passed}/{len(ordered)} tasks pass ({wall:.0f} s wall, "
          f"largest peak {peak / 1024:.1f} GB"
          + (f"; {spliced_count} rows spliced from {arguments.splice_from}" if spliced_count else "") + ")"
          + f"; {strict_text}")
    # Continuous measures, usable from one run (README.md, "How to measure").
    summary = objectives(ordered)
    summary.update(wall_seconds=round(wall), budget_scale=arguments.budget_scale,
                   strict_rule=next(iter(rules)) if len(rules) == 1 else STRICT_RULE,
                   mode="schematic" if arguments.schematic else "endgame" if arguments.endgame
                   else "route" if arguments.route_from or arguments.designer else run_mode(tasks),
                   spliced=spliced_count,
                   tasks=arguments.tasks_label, tasks_sha256=arguments.tasks_sha256,
                   # Search threads per board (None: all CPUs, one job) and
                   # the cores they share.
                   jobs=arguments.jobs, threads=arguments.threads, physical_cores=arguments.physical_cores,
                   # Whether jobs and threads were the tier's default
                   # (TIER_THREADS) or given.
                   parallelism=arguments.parallelism,
                   # The work rates every board ran at (the reference's
                   # unless --work-rate or PCB_WORK_RATE pinned others),
                   # where the rows' binaries say theirs came from, and the
                   # median of what the binaries measured.
                   work_rate=arguments.work_rate, work_rate_sources=work_rate_sources(ordered),
                   binary=str(arguments.binary),
                   binary_sha256=arguments.binary_sha256,
                   # Over every row, the spliced ones too (each its own
                   # binary's measurement); this run's own rows' beside.
                   **measured_rates(ordered))
    if len(rules) > 1:
        summary["strict_rules"] = {str(rule): count for rule, count in sorted(rules.items())}
    if spliced_count:
        # The parts the rows came from, with each part's jobs and wall:
        # `wall_seconds`, `jobs` and `threads` above are this run's own.
        summary["parts"] = run_parts(ordered, ran, arguments, wall)
        summary["this_run_rates"] = measured_rates(ran)
    # Rows whose routing an earlier run's stood for (--reuse).
    summary["reused"] = sum(1 for row in ran if row.get("reused_from"))
    warning = measured_rates_warning(ran)
    if warning:
        print("work rate: " + warning, file=sys.stderr)
    retried = [row["name"] for row in ran if row.get("ledger_retry")]
    # Rows the memory ledger ended and run.py ran once more (run_task), and
    # those it ended again.
    summary["ledger_retries"] = len(retried)
    summary["ledger_killed"] = sum(1 for row in ran if ledger_ended(row))
    if retried:
        print(f"memory ledger: {len(retried)} rows ended by the ledger and retried once ("
              + ", ".join(retried[:10]) + (", ..." if len(retried) > 10 else "")
              + f"); {summary['ledger_killed']} ended by it again (killed)", file=sys.stderr)
    if any("labels_dropped" in row for row in ordered):
        summary.update(labels=LABELS, labels_dropped=sum(row.get("labels_dropped", 0) for row in ordered))
    if arguments.designer:
        summary["placement"] = "designer"
    outcomes = {}
    for row in ordered:
        if row.get("outcome"):
            outcomes[row["outcome"]] = outcomes.get(row["outcome"], 0) + 1
    if outcomes:
        # The intake's outcome classes (route-mode tasks, intake_outcome).
        summary["outcomes"] = outcomes
        print("outcomes: " + ", ".join(f"{outcome} {count}" for outcome, count in sorted(outcomes.items())))
    if arguments.schematic:
        # Where the flow stopped, by stage (schematic tier).
        stages = {}
        for row in ordered:
            stage = row.get("stopped", "runner" if row.get("error", "").startswith("runner") else None) or "passed"
            stages[stage] = stages.get(stage, 0) + 1
        summary["stopped"] = stages
        summary["missing_footprints"] = sum(row.get("missing", 0) for row in ordered)
        summary["parity"] = sum(row.get("parity") or 0 for row in ordered)
        acceptance = schematic_acceptance_summary(ordered)
        summary["schematic_acceptance"] = acceptance
        print("stopped at: " + ", ".join(f"{stage} {count}" for stage, count in sorted(stages.items()))
              + f"; missing footprints {summary['missing_footprints']}, parity issues {summary['parity']}")
        print(f"schematic acceptance: {acceptance['passed']}/{acceptance['rows']} pass, "
              f"{acceptance['failed']} fail, {acceptance['unknown']} unknown, "
              f"parity unverified on {acceptance['parity_unverified']}, "
              f"stored copper unverified on {acceptance['stored_copper_unverified']}")
    print(objectives_line(summary) + f"; tasks {arguments.tasks_label} (sha256 {arguments.tasks_sha256[:12]})")
    # The same against the designer's boards, per board (compare.py).
    summary["normalised"] = normalised(ordered)
    print(normalised_line(summary["normalised"]))
    (arguments.output / "summary.json").write_text(json.dumps(summary, indent=1))


if __name__ == "__main__":
    main()
