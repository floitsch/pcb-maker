#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Sides of a board, from the file: surface-mount parts on the back, nets
with surface-mount pads on both sides, half-perimeter wirelength of the
nets with at least two pads (ground left out), by pad positions.

    measure.py NAME=FILE.kicad_pcb ...      one JSON line per board
"""
import collections
import json
import math
import re
import sys

GROUND = re.compile(r"(^|/)(GND|AGND|DGND|PGND|VSS|GNDA|GNDD|0V)\w*$", re.I)


def block_end(text, start):
    depth, index, quoted = 0, start, False
    while index < len(text):
        char = text[index]
        if quoted:
            if char == "\\":
                index += 1
            elif char == '"':
                quoted = False
        elif char == '"':
            quoted = True
        elif char == "(":
            depth += 1
        elif char == ")":
            depth -= 1
            if depth == 0:
                return index + 1
        index += 1
    return len(text)


AT = re.compile(r"\(at (-?[\d.]+) (-?[\d.]+)(?: (-?[\d.]+))?\)")
PAD = re.compile(r'\(pad "[^"]*" (\w+) ')
NET = re.compile(r'\(net (?:\d+ )?"([^"]*)"\)')


def measure(path):
    text = open(path, errors="replace").read()
    nets = collections.defaultdict(list)
    parts = back = 0
    for match in re.finditer(r"\(footprint[\s\"]", text):
        block = text[match.start():block_end(text, match.start())]
        at = AT.search(block)
        layer = re.search(r'\(layer "([^"]+)"\)', block)
        if not at or not layer:
            continue
        x, y, angle = float(at.group(1)), float(at.group(2)), math.radians(float(at.group(3) or 0))
        through, pads = False, []
        for pad in re.finditer(r"\(pad[\s\"]", block):
            body = block[pad.start():block_end(block, pad.start())]
            kind = PAD.match(body)
            net = NET.search(body)
            if kind and kind.group(1) in ("thru_hole", "np_thru_hole"):
                through = True
            place = AT.search(body)
            if not net or not net.group(1) or not place:
                continue
            px, py = float(place.group(1)), float(place.group(2))
            # KiCad turns clockwise on screen (y down).
            pads.append((net.group(1), (x + px * math.cos(angle) + py * math.sin(angle),
                                        y - px * math.sin(angle) + py * math.cos(angle))))
        if not pads:
            continue
        side = "T" if through else "B" if layer.group(1) == "B.Cu" else "F"
        parts += side != "T"
        back += side == "B"
        for net, point in pads:
            nets[net].append((point, side))
    total, both, counted = 0.0, 0, 0
    for name, pads in nets.items():
        if len(pads) < 2 or name.startswith("unconnected-"):
            continue
        sides = {side for _, side in pads}
        both += "F" in sides and "B" in sides
        if GROUND.search(name):
            continue
        counted += 1
        xs, ys = [p[0][0] for p in pads], [p[0][1] for p in pads]
        total += max(xs) - min(xs) + max(ys) - min(ys)
    return {"smd": parts, "smd_back": back, "nets_both_sides": both, "nets": counted, "half_perimeter_mm": round(total)}


if __name__ == "__main__":
    for argument in sys.argv[1:]:
        name, path = argument.split("=", 1)
        print(json.dumps({"name": name, **measure(path)}))
