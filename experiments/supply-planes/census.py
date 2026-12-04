#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The supply-plane census (docs/experiments/supply-planes.md): which nets
a board pours on its inner layers and how its supply pads reach them.

    census.py OUT.jsonl LABEL=BOARD.kicad_pcb ...   one JSON line per board
    census.py --corpus OUT.jsonl [NIGHT-DIR]        the 109 designer boards, the
                                                    trial boards and the night's
                                                    sweep and designer tiers

A supply is told as the tool tells one (`supply_widths::supply`): a ground
(`quality::ground`), a rail by its name (`quality::rail_name`) or a net with
a power-input pin, with three pads or more. Run with python3 -I.
"""
import json
import math
import multiprocessing
import re
import sys
from pathlib import Path

TOKEN = re.compile(r'\(|\)|"(?:[^"\\]|\\.)*"|[^\s()"]+')
ROOT = Path(__file__).resolve().parents[2]
MAIN = Path("/home/flo/programming/pcb-maker")
TRIALS = {
    "trial:pico-ice": "build/scratch/trial-1128/baseline/kc/pico-ice.kicad_pcb",
    "trial:hdmi-mipi-bridge": "build/scratch/trial-1129/upstream/antmicro-hdmi-mipi-bridge-hw.kicad_pcb",
    "trial:eis": "build/scratch/trial-1130/upstream/pcb/eis_v0/eis.kicad_pcb",
    "trial:cynthion": "build/scratch/trial-1203/upstream/cynthion-hardware/cynthion.kicad_pcb",
}


def parse(text):
    """The s-expression as nested lists; filled polygons are dropped."""
    stack, current = [], []
    for match in TOKEN.finditer(text):
        token = match.group()
        if token == "(":
            stack.append(current)
            current = []
        elif token == ")":
            done, current = current, stack.pop()
            if done and done[0] in ("filled_polygon", "fill_segments", "fp_text", "property", "model"):
                continue
            current.append(done)
        elif token[0] == '"':
            current.append(token[1:-1].replace('\\"', '"'))
        else:
            current.append(token)
    return current[0]


def child(node, head):
    return next((c for c in node if isinstance(c, list) and c and c[0] == head), None)


def children(node, head):
    return [c for c in node if isinstance(c, list) and c and c[0] == head]


def own_name(net):
    return net.rsplit("/", 1)[-1].upper()


def ground(net):
    name = own_name(net)
    return "GND" in name or name == "0V" or name.startswith("VSS")


def rail_name(net):
    name = own_name(net)
    rest = name.lstrip("+")
    number = rest.lstrip("0123456789.")
    voltage = len(number) < len(rest) and number.startswith("V")
    prefixes = ("VCC", "VDD", "VBUS", "VIN", "VBAT", "VSYS", "VIO", "VREF", "VDDA", "AVCC", "AVDD", "DVDD", "V+")
    return name.startswith("+") or voltage or name.startswith(prefixes)


def kind(net, power_pins):
    if ground(net):
        return "ground"
    name = rail_name(net)
    if name and power_pins:
        return "name+pin"
    if name:
        return "name"
    if power_pins:
        return "pin"
    return None


def area(points):
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(points, points[1:] + points[:1]))) / 2


def census(label, path):
    board = parse(Path(path).read_text(errors="replace"))
    codes = {n[1]: n[2] for n in children(board, "net") if len(n) > 2}

    def net_of(node):
        net = child(node, "net")
        if net is None:
            return None
        if len(net) > 2:
            return net[2]
        return codes.get(net[1], net[1])

    copper = [l[1] for l in child(board, "layers")[1:] if isinstance(l, list) and l[1].endswith(".Cu")]
    inner = [name for name in copper if name.startswith("In")]
    # The board's box from its edge cuts.
    xs, ys = [], []
    for item in board:
        if isinstance(item, list) and item and item[0].startswith("gr_"):
            layer = child(item, "layer")
            if layer and layer[1] == "Edge.Cuts":
                for key in ("start", "end", "center", "mid"):
                    point = child(item, key)
                    if point:
                        xs.append(float(point[1]))
                        ys.append(float(point[2]))
                pts = child(item, "pts")
                for xy in children(pts, "xy") if pts else []:
                    xs.append(float(xy[1]))
                    ys.append(float(xy[2]))
    board_area = (max(xs) - min(xs)) * (max(ys) - min(ys)) if xs else 0.0
    nets = {}
    pads = []
    for footprint in children(board, "footprint"):
        at = child(footprint, "at")
        fx, fy = float(at[1]), float(at[2])
        angle = math.radians(float(at[3])) if len(at) > 3 else 0.0
        fp_pads = children(footprint, "pad")
        dense = len(fp_pads) >= 40
        for pad in fp_pads:
            net = net_of(pad)
            if not net:
                continue
            entry = nets.setdefault(net, {"pads": 0, "power": 0, "dense": 0, "smd": 0})
            entry["pads"] += 1
            pintype = child(pad, "pintype")
            entry["power"] += bool(pintype and pintype[1] == "power_in")
            entry["dense"] += dense
            if pad[2] != "smd":
                continue
            entry["smd"] += 1
            pat, size = child(pad, "at"), child(pad, "size")
            px, py = float(pat[1]), float(pat[2])
            pad_angle = math.radians(float(pat[3])) if len(pat) > 3 else 0.0
            x = fx + px * math.cos(angle) + py * math.sin(angle)
            y = fy - px * math.sin(angle) + py * math.cos(angle)
            pads.append((net, x, y, pad_angle, float(size[1]) / 2, float(size[2]) / 2, dense))
    supplies = {
        net: kind(net, entry["power"])
        for net, entry in nets.items()
        if entry["pads"] >= 3 and kind(net, entry["power"])
    }
    vias = {}
    for via in children(board, "via"):
        net = net_of(via)
        if net in supplies:
            at = child(via, "at")
            vias.setdefault(net, []).append((float(at[1]), float(at[2])))
    track = {}
    for segment in children(board, "segment") + children(board, "arc"):
        net = net_of(segment)
        if net in supplies:
            start, end, layer = child(segment, "start"), child(segment, "end"), child(segment, "layer")[1]
            length = math.hypot(float(end[1]) - float(start[1]), float(end[2]) - float(start[2]))
            where = "inner" if layer.startswith("In") else "surface"
            entry = track.setdefault(net, {"surface": 0.0, "inner": 0.0})
            entry[where] += length
    zones = []
    for zone in children(board, "zone"):
        if child(zone, "keepout") is not None:
            continue
        net = net_of(zone)
        if child(zone, "net_name") is not None:
            net = child(zone, "net_name")[1]
        if not net:
            continue
        layers = child(zone, "layers")
        layers = layers[1:] if layers else [child(zone, "layer")[1]]
        polygon = child(zone, "polygon")
        points = [(float(xy[1]), float(xy[2])) for xy in children(child(polygon, "pts"), "xy")] if polygon else []
        priority = child(zone, "priority")
        for layer in layers:
            if layer == "F&B.Cu":
                layer = "F.Cu"
            if layer.endswith(".Cu"):
                zones.append({
                    "net": net,
                    "layer": layer,
                    "kind": kind(net, nets.get(net, {}).get("power", 0)) or "signal",
                    "pads": nets.get(net, {}).get("pads", 0),
                    "share": round(area(points) / board_area, 3) if board_area else 0.0,
                    "priority": int(priority[1]) if priority else 0,
                })
    reach = {}
    for net, x, y, pad_angle, half_w, half_h, dense in pads:
        if net not in supplies:
            continue
        best = math.inf
        for vx, vy in vias.get(net, []):
            dx, dy = vx - x, vy - y
            # Into the pad's frame: the distance to its rectangle.
            lx = dx * math.cos(pad_angle) - dy * math.sin(pad_angle)
            ly = dx * math.sin(pad_angle) + dy * math.cos(pad_angle)
            best = min(best, math.hypot(max(abs(lx) - half_w, 0.0), max(abs(ly) - half_h, 0.0)))
        entry = reach.setdefault(net, {"smd": 0, "via0": 0, "via1": 0, "via2": 0, "dense_smd": 0, "dense_via1": 0})
        entry["smd"] += 1
        entry["via0"] += best <= 0.0
        entry["via1"] += best <= 1.0
        entry["via2"] += best <= 2.0
        entry["dense_smd"] += dense
        entry["dense_via1"] += dense and best <= 1.0
    return {
        "board": label,
        "path": str(path),
        "copper": len(copper),
        "inner": inner,
        "area_mm2": round(board_area, 1),
        "zones": zones,
        "supplies": {
            net: {
                "kind": supplies[net],
                **nets[net],
                "vias": len(vias.get(net, [])),
                "track_surface_mm": round(track.get(net, {}).get("surface", 0.0), 1),
                "track_inner_mm": round(track.get(net, {}).get("inner", 0.0), 1),
                **reach.get(net, {}),
            }
            for net in sorted(supplies)
        },
    }


def job(item):
    label, path = item
    try:
        return census(label, path)
    except Exception as error:  # A board that does not parse is named, not dropped.
        return {"board": label, "path": str(path), "error": repr(error)}


def corpus(night):
    items = []
    for directory in sorted((MAIN / "benchmarks/real/external/github").iterdir()):
        boards = sorted(directory.glob("*.kicad_pcb"))
        if len(boards) == 1:
            items.append((f"designer:{directory.name}", boards[0]))
    items += [(label, MAIN / path) for label, path in TRIALS.items()]
    for tier, sub in (("sweep", "layout/result"), ("designer", "route")):
        for work in sorted((night / tier).iterdir()):
            boards = sorted((work / sub).glob("*.kicad_pcb")) if (work / sub).is_dir() else []
            if len(boards) == 1:
                items.append((f"{tier}:{work.name}", boards[0]))
    return items


def main():
    arguments = sys.argv[1:]
    if arguments[0] == "--corpus":
        target = arguments[1]
        night = Path(arguments[2]) if len(arguments) > 2 else MAIN / "build/nightly/2026-12-04"
        items = corpus(night)
    else:
        target = arguments[0]
        items = [tuple(argument.split("=", 1)) for argument in arguments[1:]]
    with multiprocessing.Pool(6) as pool, open(target, "w") as output:
        for row in pool.imap(job, items, chunksize=1):
            output.write(json.dumps(row) + "\n")
            output.flush()
    Path(target + ".done").touch()


if __name__ == "__main__":
    main()
