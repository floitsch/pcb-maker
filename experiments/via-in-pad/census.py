#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Census of vias in SMD pads on stored boards, by the kind of part.

For every board given (or every board of a nightly: ours of the layout
sweep, ours of the designer tier, and the designers' own source boards) it
lists each via that overlaps an SMD pad's copper on a layer the via
reaches, as one of

  drill   the drill reaches into the pad's copper (score-kicad-board's
          criterion, without its 2 mm and exposed-pad exclusions)
  near    the ring ends within NEAR_MM of the pad's copper, beyond
          BESIDE_MM (a via on a short stub; own net only)
  ring    only the annular ring overlaps the pad by more than RING_EPS
  beside  the ring ends within BESIDE_MM of the pad's copper (it touches
          the pad from outside, or leaves less than a solder-mask web
          between the pad's opening and the via); only vias of the pad's
          own net are listed here

and classifies the pad: two-pad parts by size, exposed (thermal) pads, BGA
balls, other IC pads, connector pads, the rest. Pads are taken as their
box with rounded corners (a custom pad as its anchor), which is the
score's fallback shape; it reads the board files itself so that it does
not depend on the binary's own count.

  census.py --nightly build/nightly/2026-12-09 --out DIR
  census.py board.kicad_pcb ...
"""
import argparse
import json
import math
import re
import sys
from collections import Counter, defaultdict
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

RING_EPS = 0.02
BESIDE_MM = 0.1
NEAR_MM = 0.6
RANK = {"drill": 0, "ring": 1, "beside": 2, "near": 3}
REPOSITORY = Path(__file__).resolve().parents[2]
TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[()]|[^\s()]+')


def parse(text):
    stack = [[]]
    for token in TOKEN.findall(text):
        if token == "(":
            stack.append([])
        elif token == ")":
            done = stack.pop()
            stack[-1].append(done)
        else:
            stack[-1].append(token[1:-1] if token.startswith('"') else token)
    return stack[0][0]


def child(node, head):
    for item in node:
        if isinstance(item, list) and item and item[0] == head:
            return item
    return None


def children(node, head):
    return [item for item in node if isinstance(item, list) and item and item[0] == head]


def number(value, default=0.0):
    try:
        return float(value)
    except (TypeError, ValueError):
        return default


def copper_layers(pcb):
    layers = []
    for item in child(pcb, "layers") or []:
        if isinstance(item, list) and len(item) >= 2 and item[1].endswith(".Cu"):
            layers.append(item[1])
    return layers


def pad_layers(pad, copper):
    out = set()
    for layer in (child(pad, "layers") or [])[1:]:
        if layer == "*.Cu":
            out.update(copper)
        elif layer in ("F&B.Cu",):
            out.update(("F.Cu", "B.Cu"))
        elif layer.endswith(".Cu"):
            out.add(layer)
    return out


SIZE_NAME = re.compile(r"(?<![0-9])(01005|0201|0402|0603|0805|1206|1210|1812|2010|2512)(?![0-9])")


def two_pad_size(name, span):
    match = SIZE_NAME.search(name.split(":")[-1])
    if match:
        code = match.group(1)
        if code in ("01005", "0201", "0402"):
            return "<=0402"
        if code in ("0603", "0805", "1206"):
            return code
        return ">1206"
    if span < 2.1:
        return "<=0402"
    if span < 2.95:
        return "0603"
    if span < 3.7:
        return "0805"
    if span < 5.0:
        return "1206"
    return ">1206"


def footprints(pcb, copper):
    parts = []
    for footprint in children(pcb, "footprint") + children(pcb, "module"):
        at = child(footprint, "at") or ["at", 0, 0]
        fx, fy = number(at[1]), number(at[2])
        rotation = math.radians(number(at[3]) if len(at) > 3 else 0.0)
        cos, sin = math.cos(rotation), math.sin(rotation)
        reference = ""
        for prop in children(footprint, "property"):
            if len(prop) > 2 and prop[1] == "Reference":
                reference = prop[2]
        for text in children(footprint, "fp_text"):
            if len(text) > 2 and text[1] == "reference":
                reference = text[2]
        pads = []
        through = 0
        for pad in children(footprint, "pad"):
            kind, shape = pad[2], pad[3]
            if kind in ("thru_hole", "np_thru_hole"):
                through += 1
                continue
            if kind != "smd":
                continue
            layers = pad_layers(pad, copper)
            if not layers:
                continue
            # A pad without a mask opening is copper of the footprint no
            # part is soldered to (a socket's link, a jumper's bridge).
            masked = any(layer.endswith(".Mask") for layer in (child(pad, "layers") or [])[1:])
            pat = child(pad, "at") or ["at", 0, 0]
            px, py = number(pat[1]), number(pat[2])
            angle = math.radians(number(pat[3]) if len(pat) > 3 else 0.0)
            size = child(pad, "size") or ["size", 0, 0]
            w, h = number(size[1]), number(size[2])
            if shape == "roundrect":
                ratio = child(pad, "roundrect_rratio")
                corner = number(ratio[1] if ratio else 0.25, 0.25) * min(w, h)
            elif shape in ("circle", "oval"):
                corner = min(w, h) / 2
            else:
                corner = 0.0
            net = child(pad, "net")
            pads.append({
                "name": pad[1], "shape": shape, "layers": layers,
                "center": (fx + px * cos + py * sin, fy - px * sin + py * cos),
                "angle": angle, "w": w, "h": h, "corner": corner,
                "net": (net[-1] if net and len(net) > 1 else None),
                "masked": masked,
            })
        if not pads:
            continue
        name = footprint[1] if len(footprint) > 1 and isinstance(footprint[1], str) else ""
        parts.append({"reference": reference, "footprint": name, "pads": pads, "through": through})
    for part in parts:
        classify(part)
    return parts


def classify(part):
    pads = part["pads"]
    names = {pad["name"] for pad in pads if pad["name"]}
    prefix = re.match(r"[A-Za-z_]*", part["reference"]).group(0).upper()
    areas = [pad["w"] * pad["h"] for pad in pads]
    exposed = set()
    if len(pads) >= 4:
        order = sorted(range(len(pads)), key=lambda i: -areas[i])
        big = order[0]
        # The pads of the largest pad's own number (a split thermal pad).
        same = [i for i in range(len(pads)) if pads[i]["name"] == pads[big]["name"]]
        others = [i for i in range(len(pads)) if i not in same]
        if others and areas[big] >= 2 * max(areas[i] for i in others) and len(others) >= 3:
            xs = [pads[i]["center"][0] for i in others]
            ys = [pads[i]["center"][1] for i in others]
            cx, cy = pads[big]["center"]
            if min(xs) - 1e-6 <= cx <= max(xs) + 1e-6 and min(ys) - 1e-6 <= cy <= max(ys) + 1e-6:
                exposed = set(same)
    grid = sum(1 for name in names if re.fullmatch(r"[A-Z]{1,2}[0-9]{1,2}", name))
    bga = len(names) >= 9 and grid >= 0.8 * len(names) and len({n[0] for n in names}) >= 3
    for index, pad in enumerate(pads):
        if not pad["masked"]:
            kind = "copper without mask opening"
        elif index in exposed:
            kind = "exposed/thermal pad"
        elif bga:
            kind = "BGA ball"
        elif len(names) == 2 and part["through"] == 0 and len(pads) == 2:
            a, b = pads
            span = math.hypot(a["center"][0] - b["center"][0], a["center"][1] - b["center"][1])
            along = max(min(a["w"], a["h"]), 0.0)
            size = two_pad_size(part["footprint"], span + along)
            kind = f"two-pad {size}"
        elif prefix in ("J", "P", "CN", "CON", "USB", "X", "XS", "JP", "SJ"):
            kind = "connector/jumper pad"
        elif prefix in ("TP", "FID", "H", "MH", "LOGO", "G", "REF", "MP"):
            kind = "test point/mechanical"
        elif len(names) <= 2:
            kind = "one/two-pad other"
        elif prefix in ("U", "IC", "Q", "T", "D", "LED", "Y", "VR", "RN", "L", "FB", "FL", "K", "A", "M"):
            kind = "IC/transistor pad"
        else:
            kind = "other"
        pad["kind"] = kind


def pad_distance(pad, at):
    dx, dy = at[0] - pad["center"][0], at[1] - pad["center"][1]
    cos, sin = math.cos(pad["angle"]), math.sin(pad["angle"])
    lx, ly = dx * cos - dy * sin, dx * sin + dy * cos
    corner = pad["corner"]
    ox = max(abs(lx) - (pad["w"] / 2 - corner), 0.0)
    oy = max(abs(ly) - (pad["h"] / 2 - corner), 0.0)
    if ox == 0.0 and oy == 0.0:
        return max(abs(lx) - pad["w"] / 2, abs(ly) - pad["h"] / 2)
    return math.hypot(ox, oy) - corner


def census(path):
    path = Path(path)
    try:
        pcb = parse(path.read_text(errors="replace"))
    except Exception as error:  # an unreadable board is reported, not counted
        return {"board": str(path), "error": str(error), "sites": [], "vias": 0}
    copper = copper_layers(pcb)
    parts = footprints(pcb, copper)
    # Before KiCad 10 a via names its net by number: (net 5), the pad (net 5 "name").
    numbered = {item[1]: item[2] for item in children(pcb, "net") if len(item) > 2}
    cells = defaultdict(list)
    for part in parts:
        for pad in part["pads"]:
            reach = math.hypot(pad["w"], pad["h"]) / 2 + 1.5
            cx, cy = pad["center"]
            for gx in range(int((cx - reach) // 2), int((cx + reach) // 2) + 1):
                for gy in range(int((cy - reach) // 2), int((cy + reach) // 2) + 1):
                    cells[(gx, gy)].append((part, pad))
    sites = []
    vias = children(pcb, "via")
    for via in vias:
        at = child(via, "at")
        at = (number(at[1]), number(at[2]))
        size = number((child(via, "size") or [0, 0])[1])
        drill = number((child(via, "drill") or [0, 0])[1])
        layers = (child(via, "layers") or ["layers"])[1:]
        net = child(via, "net")
        net = net[-1] if net and len(net) > 1 else None
        net = numbered.get(net, net)
        if len(layers) == 2 and layers[0] in copper and layers[1] in copper:
            lo, hi = sorted((copper.index(layers[0]), copper.index(layers[1])))
            span = set(copper[lo:hi + 1])
        else:
            span = set(copper)
        filled = any(len(item) > 1 and item[1] == "yes" for item in children(via, "filling")) or \
            any(child(item, "filling") is not None and "yes" in str(child(item, "filling")) for item in children(via, "tenting"))
        best = None
        for part, pad in cells.get((int(at[0] // 2), int(at[1] // 2)), ()):
            if not (pad["layers"] & span):
                continue
            distance = pad_distance(pad, at)
            if distance < drill / 2:
                depth = "drill"
            elif distance < size / 2 - RING_EPS:
                depth = "ring"
            elif distance < size / 2 + BESIDE_MM and pad["net"] is not None and pad["net"] == net:
                depth = "beside"
            elif distance < size / 2 + NEAR_MM and pad["net"] is not None and pad["net"] == net:
                depth = "near"
            else:
                continue
            if best is None or RANK[depth] < RANK[best["depth"]]:
                best = {"part": part["reference"], "footprint": part["footprint"], "pad": pad["name"],
                        "kind": pad["kind"], "depth": depth, "filled": filled,
                        "at": at, "size": size, "drill": drill,
                        "gap_mm": round(distance - size / 2, 4),
                        "pad_mm": [pad["w"], pad["h"]]}
        if best:
            sites.append(best)
    return {"board": str(path), "sites": sites, "vias": len(vias)}


def board_file(directory):
    files = sorted(Path(directory).glob("*.kicad_pcb"))
    return files[0] if files else None


def nightly_boards(root):
    root = Path(root)
    jobs = []
    for side, tier, sub in (("ours-sweep", "sweep", "layout/result"),
                            ("ours-designer-tier", "designer", "route"),
                            ):
        for directory in sorted((root / tier).iterdir()):
            board = board_file(directory / sub) if directory.is_dir() else None
            if board:
                jobs.append((side, directory.name, str(board)))
    # The designers' own boards: the tasks' sources (the nightly's copies
    # are stripped of their copper).
    names = {row["name"]: row["tasks"] for row in rows_of(root / "sweep.log") if row.get("tasks")}
    tasks = {}
    for path in set(names.values()):
        for task in json.loads((REPOSITORY / path).read_text())["tasks"]:
            tasks[task["name"]] = task
    for name in sorted(names):
        task = tasks.get(name)
        if task:
            jobs.append(("designer", name, str(Path(task["directory"]) / f"{task['board_id']}.kicad_pcb")))
    return jobs


def rows_of(log):
    rows = []
    for line in Path(log).read_text().splitlines():
        if line.startswith("{"):
            row = json.loads(line)
            if "name" in row:
                rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--nightly")
    parser.add_argument("--out")
    parser.add_argument("--jobs", type=int, default=6)
    parser.add_argument("boards", nargs="*")
    arguments = parser.parse_args()
    jobs = nightly_boards(arguments.nightly) if arguments.nightly else []
    jobs += [("board", Path(board).parent.name, board) for board in arguments.boards]
    with ProcessPoolExecutor(arguments.jobs) as pool:
        results = list(pool.map(census, [job[2] for job in jobs], chunksize=1))
    rows = []
    for (side, name, _), result in zip(jobs, results):
        counts = Counter((site["kind"], site["depth"], site["filled"]) for site in result["sites"])
        rows.append({"side": side, "name": name, "board": result["board"], "vias": result["vias"],
                     "error": result.get("error"),
                     "counts": [[kind, depth, filled, n] for (kind, depth, filled), n in sorted(counts.items())],
                     "sites": result["sites"]})
    if arguments.out:
        out = Path(arguments.out)
        out.mkdir(parents=True, exist_ok=True)
        (out / "census.json").write_text(json.dumps(rows))
    for side in sorted({row["side"] for row in rows}):
        mine = [row for row in rows if row["side"] == side]
        total = Counter()
        boards = Counter()
        for row in mine:
            seen = set()
            for kind, depth, filled, n in row["counts"]:
                key = (kind, depth + ("/filled" if filled else ""))
                total[key] += n
                seen.add(key)
            for key in seen:
                boards[key] += 1
        any_drill = sum(1 for row in mine if any(c[1] == "drill" for c in row["counts"]))
        print(f"\n## {side}: {len(mine)} boards, {sum(row['vias'] for row in mine)} vias, "
              f"{any_drill} boards with a drill in an SMD pad, "
              f"{sum(1 for row in mine if row['error'])} unreadable")
        print("| pad kind | where | vias | boards |\n| --- | --- | ---: | ---: |")
        for key in sorted(total):
            print(f"| {key[0]} | {key[1]} | {total[key]} | {boards[key]} |")


if __name__ == "__main__":
    sys.exit(main())
