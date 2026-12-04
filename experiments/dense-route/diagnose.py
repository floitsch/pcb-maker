#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The dense-route diagnosis: a designer's routed board against the router's
result on the same placement (docs/experiments/dense-route.md).

    diagnose.py DESIGNER.kicad_pcb OURS.kicad_pcb BOARD-ROUTER.json [BGA-REF]

Prints, for each board: track length and via counts per layer and size, the
copper zones per layer, the copper in the grid array's field (tracks per
layer, vias by size and whether they sit in a ball), and for the router's
open pads where they are and which layers the designer used for the net.
"""
import collections
import json
import math
import re
import sys
from pathlib import Path

TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[()]|[^\s()]+')


def parse(text):
    stack, node = [], []
    for token in TOKEN.findall(text):
        if token == "(":
            stack.append(node)
            node = []
        elif token == ")":
            done, node = node, stack.pop()
            node.append(done)
        else:
            node.append(token[1:-1] if token.startswith('"') else token)
    return node[0]


def child(node, name):
    return next((item for item in node if isinstance(item, list) and item and item[0] == name), None)


def children(node, name):
    return [item for item in node if isinstance(item, list) and item and item[0] == name]


def net_name(node, names):
    net = child(node, "net")
    if net is None:
        return ""
    name = net[2] if len(net) > 2 else names.get(net[1], net[1])
    return name.lstrip("/")


def load(path):
    root = parse(Path(path).read_text(errors="replace"))
    names = {item[1]: item[2] for item in children(root, "net") if len(item) > 2}
    board = {"tracks": [], "vias": [], "zones": [], "pads": {}, "parts": {}}
    for item in children(root, "segment") + children(root, "arc"):
        start, end = child(item, "start"), child(item, "end")
        a, b = (float(start[1]), float(start[2])), (float(end[1]), float(end[2]))
        board["tracks"].append({"a": a, "b": b, "layer": child(item, "layer")[1], "net": net_name(item, names),
                                "width": float(child(item, "width")[1]), "mm": math.dist(a, b)})
    for item in children(root, "via"):
        at = child(item, "at")
        board["vias"].append({"at": (float(at[1]), float(at[2])), "size": float(child(item, "size")[1]),
                              "drill": float(child(item, "drill")[1]), "net": net_name(item, names),
                              "layers": child(item, "layers")[1:]})
    for item in children(root, "zone"):
        if child(item, "keepout") is not None:
            continue
        layers = child(item, "layers") or child(item, "layer")
        board["zones"].append({"net": item and (child(item, "net_name") or ["", ""])[1].lstrip("/"), "layers": layers[1:]})
    for part in children(root, "footprint"):
        at = child(part, "at")
        x, y, rot = float(at[1]), float(at[2]), math.radians(float(at[3]) if len(at) > 3 else 0.0)
        ref = next((prop[2] for prop in children(part, "property") if prop[1] == "Reference"), None)
        if ref is None:
            ref = next((text[2] for text in children(part, "fp_text") if text[1] == "reference"), "?")
        layer = child(part, "layer")[1]
        pads = []
        for pad in children(part, "pad"):
            pat = child(pad, "at")
            px, py = float(pat[1]), float(pat[2])
            wx = x + px * math.cos(rot) + py * math.sin(rot)
            wy = y - px * math.sin(rot) + py * math.cos(rot)
            size = child(pad, "size")
            entry = {"ref": ref, "pad": pad[1], "at": (wx, wy), "net": net_name(pad, names), "kind": pad[2],
                     "size": (float(size[1]), float(size[2])), "back": layer == "B.Cu"}
            pads.append(entry)
            board["pads"][f"{ref}.{pad[1]}"] = entry
        board["parts"][ref] = {"ref": ref, "at": (x, y), "back": layer == "B.Cu", "pads": pads,
                               "name": part[1]}
    return board


def rings(part):
    """Each ball's ring: 1 on the array's rim, counted by the grid's rows and
    columns inward to the nearest empty place or the outside."""
    pads = [pad for pad in part["pads"] if pad["kind"] == "smd"]
    xs = sorted({round(pad["at"][0], 2) for pad in pads})
    ys = sorted({round(pad["at"][1], 2) for pad in pads})
    pitch = min(b - a for a, b in zip(xs, xs[1:]))
    cell = {(round((pad["at"][0] - xs[0]) / pitch), round((pad["at"][1] - ys[0]) / pitch)): pad for pad in pads}
    columns = max(key[0] for key in cell) + 1
    rows = max(key[1] for key in cell) + 1
    result = {}
    for (cx, cy), pad in cell.items():
        best = min(cx, cy, columns - 1 - cx, rows - 1 - cy) + 1
        for reach in range(1, best):
            if any((cx + dx, cy + dy) not in cell for dx in (-reach, 0, reach) for dy in (-reach, 0, reach)):
                best = reach
                break
        result[pad["pad"]] = best
    box = (xs[0] - pitch / 2, ys[0] - pitch / 2, xs[-1] + pitch / 2, ys[-1] + pitch / 2)
    return result, box, pitch


def inside(box, point):
    return box[0] <= point[0] <= box[2] and box[1] <= point[1] <= box[3]


def clipped(track, box):
    """The track's length inside the box, by sampling."""
    steps = max(1, int(track["mm"] / 0.05))
    hits = sum(inside(box, (track["a"][0] + (track["b"][0] - track["a"][0]) * (i + 0.5) / steps,
                            track["a"][1] + (track["b"][1] - track["a"][1]) * (i + 0.5) / steps))
               for i in range(steps))
    return track["mm"] * hits / steps


def overall(name, board):
    print(f"\n## {name}: copper overall")
    length = collections.Counter()
    for track in board["tracks"]:
        length[track["layer"]] += track["mm"]
    print("tracks mm per layer:", {layer: round(mm) for layer, mm in sorted(length.items())}, "total", round(sum(length.values())))
    widths = collections.Counter()
    for track in board["tracks"]:
        widths[track["width"]] += track["mm"]
    print("tracks mm per width:", {width: round(mm) for width, mm in sorted(widths.items())})
    sizes = collections.Counter((via["size"], via["drill"], "-".join(via["layers"])) for via in board["vias"])
    print("vias (size, drill, span):", dict(sizes.most_common()), "total", len(board["vias"]))
    zones = collections.Counter((layer, zone["net"]) for zone in board["zones"] for layer in zone["layers"])
    print("zones (layer, net):", dict(sorted(zones.items())))


def supply(net):
    return bool(re.search(r"^(\+|GND|VCC|VDD|VBUS|VIN|VREF)|GND$", net.split("/")[-1], re.I))


def field(name, board, part, ring_of, box):
    print(f"\n## {name}: copper in the field of {part['ref']} ({len(part['pads'])} pads)")
    length = collections.Counter()
    for track in board["tracks"]:
        mm = clipped(track, box)
        if mm:
            length[(track["layer"], "supply" if supply(track["net"]) else "signal")] += mm
    print("tracks mm per layer inside the box:", {key: round(mm) for key, mm in sorted(length.items())})
    balls = {pad["pad"]: pad for pad in part["pads"]}
    vias = [via for via in board["vias"] if inside(box, via["at"])]
    in_pad = collections.Counter()
    by_ring = collections.Counter()
    for via in vias:
        ball = min(balls.values(), key=lambda pad: math.dist(pad["at"], via["at"]))
        gap = math.dist(ball["at"], via["at"])
        where = "in a ball" if gap < ball["size"][0] / 2 else "between balls"
        in_pad[(where, via["size"], via["drill"], "supply" if supply(via["net"]) else "signal")] += 1
        same = [pad for pad in balls.values() if pad["net"] == via["net"]]
        if same:
            nearest = min(same, key=lambda pad: math.dist(pad["at"], via["at"]))
            by_ring[(ring_of[nearest["pad"]], "supply" if supply(via["net"]) else "signal")] += 1
    print("vias inside the box:", len(vias), dict(sorted(in_pad.items())))
    print("vias by the ring of the net's nearest ball:", dict(sorted(by_ring.items())))
    # Per ring: how the net of each signal ball leaves (the layers of its copper within 1.2 pitches of the ball).
    leave = collections.defaultdict(collections.Counter)
    count = collections.Counter()
    for pad in part["pads"]:
        if not pad["net"] or pad["net"].startswith("unconnected"):
            count[(ring_of[pad["pad"]], "unconnected")] += 1
            continue
        kind = "supply" if supply(pad["net"]) else "signal"
        count[(ring_of[pad["pad"]], kind)] += 1
        near_via = any(via["net"] == pad["net"] and math.dist(via["at"], pad["at"]) < 0.9 for via in vias)
        surface = any(track["net"] == pad["net"] and track["layer"] == ("B.Cu" if pad["back"] else "F.Cu")
                      and min(math.dist(track["a"], pad["at"]), math.dist(track["b"], pad["at"])) < 0.05
                      for track in board["tracks"])
        how = "via by the ball" if near_via else ("surface track" if surface else "no copper at the ball")
        leave[(ring_of[pad["pad"]], kind)][how] += 1
    print("balls per ring:", dict(sorted(count.items())))
    for key in sorted(leave):
        print(f"  ring {key[0]} {key[1]}: {dict(leave[key])}")


def opens(report, designer, ours, bga, ring_of, box):
    print("\n## The router's open pads")
    length = collections.defaultdict(collections.Counter)
    via_count = collections.Counter()
    for track in designer["tracks"]:
        length[track["net"]][track["layer"]] += track["mm"]
    for via in designer["vias"]:
        via_count[via["net"]] += 1
    our_vias = collections.Counter(via["net"] for via in ours["vias"])
    zoned = {zone["net"] for zone in designer["zones"]}
    print("| Net | Reason | Pad | Side | Where | The net's balls (ring) | Designer: layers mm, vias, poured | Ours: vias |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- |")
    balls = collections.defaultdict(list)
    for pad in bga["pads"]:
        balls[pad["net"]].append(f"{pad['pad']} ({ring_of[pad['pad']]})")
    ball_rings = collections.Counter()
    reasons, wheres = collections.Counter(), collections.Counter()
    for net in report["nets"]:
        for entry in net.get("open") or []:
            for name in entry["pads"]:
                pad = ours["pads"].get(name)
                if pad is None:
                    continue
                if pad["ref"] == bga["ref"]:
                    where = f"{bga['ref']} ring {ring_of[pad['pad']]}"
                elif inside((box[0] - 3, box[1] - 3, box[2] + 3, box[3] + 3), pad["at"]):
                    where = f"{pad['ref']} within 3 mm of {bga['ref']}"
                else:
                    where = f"{pad['ref']} ({ours['parts'][pad['ref']]['name'].split(':')[-1][:28]})"
                layers = {layer: round(mm, 1) for layer, mm in sorted(length[net["connection"]].items())}
                reasons[entry["reason"]] += 1
                wheres[(re.sub(r"\d+$", "", pad["ref"]), "back" if pad["back"] else "front")] += 1
                own = balls[net["connection"]]
                ball_rings[min((int(ball.split("(")[1][:-1]) for ball in own), default=0)] += 1
                print(f"| {net['connection']} | {entry['reason']} | {name} | {'back' if pad['back'] else 'front'} | {where} | "
                      f"{', '.join(own[:3])}{' ...' if len(own) > 3 else ''} | "
                      f"{layers}, {via_count[net['connection']]} vias{', poured' if net['connection'] in zoned else ''} | "
                      f"{our_vias[net['connection']]} |")
    print("\nby reason:", dict(reasons.most_common()))
    print("by the outermost ring of the net's balls (0: none):", dict(sorted(ball_rings.items())))
    print("by part kind and side:", dict(wheres.most_common()))


def main():
    designer, ours = load(sys.argv[1]), load(sys.argv[2])
    report = json.loads(Path(sys.argv[3]).read_text())
    if len(sys.argv) > 4:
        bga = ours["parts"][sys.argv[4]]
    else:
        bga = max(ours["parts"].values(), key=lambda part: len(part["pads"]))
    ring_of, box, pitch = rings(bga)
    print(f"grid array {bga['ref']} {bga['name']}, pitch {pitch:.2f} mm, box {tuple(round(v, 2) for v in box)}, "
          f"{'back' if bga['back'] else 'front'}")
    for name, board in (("designer", designer), ("ours", ours)):
        overall(name, board)
        field(name, board, designer["parts"][bga["ref"]] if board is designer else bga, ring_of, box)
    opens(report, designer, ours, bga, ring_of, box)


if __name__ == "__main__":
    main()
