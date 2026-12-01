#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Differential pairs and their series parts on placed boards
(docs/experiments/pair-placement.md).

    census.py NAME=BOARD.kicad_pcb[,OTHER.kicad_pcb] ... [--json OUT]

Per board: the pairs KiCad's name rule finds (both nets present), the
*chains* (a pair continued through two-pad parts of one footprint on its
two lines, to the nets behind them), per chain the distance between the
two series parts of each stage, the chain's length (pad to pad, the
shortest way along its stages, the mean of the two lines) and, as a
yardstick, the board's other two-pad-part-free two-pin nets between two
multi-pad parts. With a second board (ours beside the designer's) the same
chains are measured on it.
"""

import json
import math
import re
import sys

TOKEN = re.compile(r'"(?:\\.|[^"\\])*"|[()]|[^\s()]+')


def parse(text):
    stack = [[]]
    for match in TOKEN.finditer(text):
        token = match.group(0)
        if token == "(":
            stack.append([])
        elif token == ")":
            done = stack.pop()
            stack[-1].append(done)
        elif token[0] == '"':
            stack[-1].append(token[1:-1].replace('\\"', '"').replace("\\\\", "\\"))
        else:
            stack[-1].append(token)
    return stack[0][0]


def child(node, name):
    for item in node:
        if isinstance(item, list) and item and item[0] == name:
            return item
    return None


def children(node, name):
    return [item for item in node if isinstance(item, list) and item and item[0] == name]


def board(path):
    """Footprints: reference -> (library name, [(pad number, net, x, y)])."""
    with open(path, encoding="utf-8", errors="replace") as handle:
        root = parse(handle.read())
    nets = {}
    for net in children(root, "net"):
        if len(net) >= 3:
            nets[net[1]] = net[2]
    parts = {}
    for footprint in children(root, "footprint"):
        at = child(footprint, "at") or ["at", "0", "0"]
        x, y = float(at[1]), float(at[2])
        angle = math.radians(float(at[3])) if len(at) > 3 else 0.0
        reference = None
        for prop in children(footprint, "property"):
            if prop[1] == "Reference":
                reference = prop[2]
        for text in children(footprint, "fp_text"):
            if text[1] == "reference":
                reference = text[2]
        pads = []
        for pad in children(footprint, "pad"):
            net = child(pad, "net")
            if net is None:
                continue
            name = net[2] if len(net) > 2 else nets.get(net[1], net[1])
            pat = child(pad, "at") or ["at", "0", "0"]
            px, py = float(pat[1]), float(pat[2])
            wx = x + px * math.cos(angle) + py * math.sin(angle)
            wy = y - px * math.sin(angle) + py * math.cos(angle)
            pads.append((pad[1], name, wx, wy))
        if reference is None or reference in parts:
            # A panel's copies share references: not measured.
            parts[reference] = None
            continue
        parts[reference] = (footprint[1], pads, (x, y))
    return {ref: part for ref, part in parts.items() if part}


def pair_of(name):
    """KiCad's MatchDpSuffix: (complement, positive)."""
    chars = list(name)
    for from_end, char in enumerate(reversed(chars)):
        if char.isdigit() or char == "_":
            continue
        swap = {"+": ("-", True), "-": ("+", False), "P": ("N", True), "N": ("P", False)}.get(char)
        if swap is None:
            return None
        at = len(chars) - 1 - from_end
        return "".join(chars[:at]) + swap[0] + "".join(chars[at + 1:]), swap[1]
    return None


def chains(parts):
    """The pairs by name and their chains: a list of chains, each a list of
    stages [(p net, n net)], with the series parts between consecutive
    stages [(p part, n part)]."""
    pins = {}
    for ref, (_, pads, _) in parts.items():
        for number, net, _, _ in pads:
            pins.setdefault(net, []).append((ref, number))
    two_pad = {}
    for ref, (footprint, pads, _) in parts.items():
        named = [pad for pad in pads if pad[1]]
        if len(pads) == 2 and len(named) == 2 and pads[0][1] != pads[1][1] and pads[0][0] != pads[1][0]:
            two_pad[ref] = (footprint, {pads[0][1]: pads[1][1], pads[1][1]: pads[0][1]},
                            {pads[0][1]: pads[0][0], pads[1][1]: pads[1][0]})

    def series(p, n, used):
        """The one pair of series parts leaving (p, n): same footprint, the
        same pad number on the two nets, their far nets different and not
        the pair's own."""
        found = []
        for a in sorted(ref for ref, _ in pins.get(p, []) if ref in two_pad and ref not in used):
            for b in sorted(ref for ref, _ in pins.get(n, []) if ref in two_pad and ref not in used):
                fa, far_a, num_a = two_pad[a]
                fb, far_b, num_b = two_pad[b]
                if a == b or fa != fb or num_a[p] != num_b[n]:
                    continue
                qa, qb = far_a[p], far_b[n]
                if qa == qb or qa in (p, n) or qb in (p, n):
                    continue
                found.append((a, b, qa, qb))
        firsts = {a for a, *_ in found}
        seconds = {b for _, b, *_ in found}
        if len(found) == 1 or (found and len(firsts) == len(found) == len(seconds)):
            return found
        return []

    named = set()
    out = []
    seen = set()
    for net in sorted(pins):
        pair = pair_of(net)
        if not pair or not pair[1] or pair[0] not in pins:
            continue
        named.add((net, pair[0]))
    for p, n in sorted(named):
        if (p, n) in seen:
            continue
        # Walk both ways from (p, n) through series parts.
        stages = [(p, n)]
        links = []
        used = set()
        seen.add((p, n))
        grew = True
        while grew:
            grew = False
            for end in (0, -1):
                sp, sn = stages[end]
                found = series(sp, sn, used)
                if len(found) != 1:
                    continue
                a, b, qa, qb = found[0]
                if len(pins.get(qa, [])) > 6 or len(pins.get(qb, [])) > 6:
                    continue
                used.update((a, b))
                seen.add((qa, qb))
                seen.add((qb, qa))
                if end == 0 and len(stages) > 1 or end == 0 and not links:
                    stages.insert(0, (qa, qb)) if end == 0 and links else stages.append((qa, qb))
                    links.insert(0, (a, b)) if end == 0 and links else links.append((a, b))
                else:
                    stages.append((qa, qb))
                    links.append((a, b))
                grew = True
                break
        # The chain's ends: parts with pads on both lines of one stage
        # (not its series parts).
        ends = set()
        for sp, sn in stages:
            on_p = {ref for ref, _ in pins.get(sp, [])}
            ends |= {ref for ref, _ in pins.get(sn, []) if ref in on_p and ref not in used}
        out.append({"stages": stages, "series": links, "ends": sorted(ends)})
    return out, pins


def distance(a, b):
    return math.hypot(a[0] - b[0], a[1] - b[1])


def pad_at(parts, ref, net):
    return [(x, y) for _, name, x, y in parts[ref][1] if name == net]


def net_span(parts, pins, net):
    """Half-perimeter of a net's pads."""
    points = [point for ref, _ in pins.get(net, []) if ref in parts for point in pad_at(parts, ref, net)]
    if len(points) < 2:
        return 0.0
    xs = [x for x, _ in points]
    ys = [y for _, y in points]
    return max(xs) - min(xs) + max(ys) - min(ys)


def measure(parts, pins, chain):
    """A chain on a board: its length (the half-perimeters of its nets,
    the mean of the two lines) and each stage's series parts' distance."""
    length = sum(net_span(parts, pins, p) + net_span(parts, pins, n) for p, n in chain["stages"]) / 2.0
    apart = []
    reach = []
    for a, b in chain["series"]:
        if a in parts and b in parts:
            apart.append(distance(parts[a][2], parts[b][2]))
            # Per pad of the positive line's part: the nearest other pad of
            # its net (how far the part sits from each of its two sides).
            sides = []
            for _, net, x, y in parts[a][1]:
                others = [distance((x, y), point) for ref, _ in pins.get(net, []) if ref != a and ref in parts
                          for point in pad_at(parts, ref, net)]
                if others:
                    sides.append(min(others))
            if len(sides) == 2:
                reach.append(sorted(sides))
    return length, apart, reach


def yardstick(parts, pins, pair_nets):
    """Half-perimeters of the board's other signal nets with two or three
    pads: the sum."""
    total = 0.0
    count = 0
    for net, on in pins.items():
        if net in pair_nets or not net or not 2 <= len(on) <= 3:
            continue
        total += net_span(parts, pins, net)
        count += 1
    return total, count


def main():
    arguments = sys.argv[1:]
    out_path = None
    if "--json" in arguments:
        at = arguments.index("--json")
        out_path = arguments[at + 1]
        del arguments[at:at + 2]
    rows = []
    for argument in arguments:
        name, paths = argument.split("=", 1)
        paths = paths.split(",")
        try:
            boards = [board(path) for path in paths]
        except (OSError, IndexError, ValueError) as error:
            print(f"{name}: {error}", file=sys.stderr)
            continue
        found, pins = chains(boards[0])
        pair_nets = {net for chain in found for stage in chain["stages"] for net in stage}
        row = {"name": name, "pairs": len(found), "chains": []}
        row["yardstick"] = [yardstick(parts, pins, pair_nets) for parts in boards]
        for chain in found:
            entry = {"stages": chain["stages"], "series": chain["series"], "ends": chain["ends"],
                     "measures": [measure(parts, pins, chain) for parts in boards]}
            row["chains"].append(entry)
        rows.append(row)
    if out_path:
        with open(out_path, "w") as handle:
            json.dump(rows, handle, indent=1)
    for row in rows:
        with_series = [chain for chain in row["chains"] if chain["series"]]
        print(f"{row['name']}: {row['pairs']} pairs, {len(with_series)} with series parts")


if __name__ == "__main__":
    main()
