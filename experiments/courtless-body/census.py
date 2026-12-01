#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Tables of the courtless census (docs/experiments/courtless-body.md).

  census.py <census.jsonl>... [--hosts KIND] [--min-pads N] [--rules]

The lines are `lower::courtless::tests::census`'s: one per footprint
without a courtyard, with its pads' box, its graphics' boxes by layer and
the parts whose box meets any of them. Per kind of footprint (by library
name, for the tables only) and per shape (pads' box, fabrication
outline, silkscreen, drawing layers): how many footprints have the shape
and how many hold another part's centre inside it, on their own side
and on the other. `--hosts KIND` lists the footprints of one kind.
`--rules` prints instead, per candidate rule on the pads' pattern, how
many footprints it gives their pads' box as a body and how many of those
hold a part of the designer's inside it on their side.
"""
import collections
import json
import re
import sys

KINDS = [
    ("panel", r"mouse|panel|breakaway|v-?cut|fiducial|logo"),
    ("key switch", r"kailh|mx|pg13|choc|cherry|stab|hotswap|socket_1|capy_pad|ecs_pad|key|sw[-_]"),
    ("hole", r"hole|mount|standoff|screw"),
    ("card or shielded socket", r"sd|card|sim\b|simm|hdmi|usb|type-c|rj45|jack|sma|u\.fl|ufl|isa"),
    ("module", r"promicro|xiao|oled|esp|module|pico|nrf|rp2040zero|display|lcd"),
    ("connector", r"conn|hdr|header|1x\d|2x\d|dil|pin|jst|molex|sm\d\db|term|fpc|ffc|axk|atomconnect|polyjog|pmod"),
    ("package", r"qfn|son\b|sop|soic|sot|dfn|wson|bga|tssop|lga|qfp|powerdi|sky13|package"),
    ("led or diode", r"led|diode|d_|ws28|sk68|xl-"),
]
USER = ("Dwgs.User", "Cmts.User", "Eco1.User", "Eco2.User")


def kind(library):
    name = library.split(":")[-1].lower() if ":" in library else library.lower()
    whole = library.lower()
    for label, pattern in KINDS:
        if re.search(pattern, name) or (label in ("panel", "key switch") and re.search(pattern, whole)):
            return label
    return "other"


def union(boxes):
    boxes = [b for b in boxes if b]
    if not boxes:
        return None
    return [min(b[0] for b in boxes), min(b[1] for b in boxes), max(b[2] for b in boxes), max(b[3] for b in boxes)]


def around(layer):
    """Whether a layer's graphics go around their box (3/4 of its line)."""
    box = layer["box"]
    line = 2 * ((box[2] - box[0]) + (box[3] - box[1]))
    return line > 0 and layer["length"] >= 0.75 * line


def shapes(host):
    side = "B." if host["back"] else "F."
    other = "F." if host["back"] else "B."
    layers = host["layers"]

    def box(name, closed=False):
        layer = layers.get(name)
        if layer and (not closed or around(layer)):
            return layer["box"]
        return None

    return {
        "pads": host["pad_box"],
        "fab": box(side + "Fab"),
        "fab around": box(side + "Fab", True),
        "silk": box(side + "SilkS"),
        "silk around": box(side + "SilkS", True),
        "far fab/silk": union([box(other + "Fab"), box(other + "SilkS")]),
        "drawing": union([box(name) for name in USER]),
    }


def inside(shape, guest):
    box = guest["box"]
    centre = [(box[0] + box[2]) / 2, (box[1] + box[3]) / 2]
    return shape[0] < centre[0] < shape[2] and shape[1] < centre[1] < shape[3]


def area(box):
    return (box[2] - box[0]) * (box[3] - box[1])


def same_side(host, guest):
    return guest["back"] == host["back"] or guest["through"]


def rows_of_pins(centers):
    """`pads_in_pin_rows`'s count: the distinct pads, how many stand in a
    row of three or more at most 2.6 mm apart, and the longest row."""
    pads = []
    for pad in centers:
        if not any(abs(other[0] - pad[0]) < 1e-3 and abs(other[1] - pad[1]) < 1e-3 for other in pads):
            pads.append(pad)
    member = [False] * len(pads)
    longest = 0
    for axis in (0, 1):
        lines = []
        for index, pad in enumerate(pads):
            for across, line in lines:
                if abs(across - pad[1 - axis]) <= 0.05:
                    line.append(index)
                    break
            else:
                lines.append((pad[1 - axis], [index]))
        for _, line in lines:
            line.sort(key=lambda index: pads[index][axis])
            start = 0
            for end in range(1, len(line) + 1):
                if end == len(line) or not 1e-6 < pads[line[end]][axis] - pads[line[end - 1]][axis] <= 2.6:
                    if end - start >= 3:
                        longest = max(longest, end - start)
                        for index in line[start:end]:
                            member[index] = True
                    start = end
    return len(pads), sum(member), longest


def main_rule(pads, rows, longest, drawn):
    return pads >= 4 and rows >= 0.75 * pads


RULES = [
    ("three quarters in rows (main)", main_rule),
    ("half in rows", lambda pads, rows, longest, drawn: pads >= 4 and rows >= 0.5 * pads),
    ("main, or a row of 3", lambda pads, rows, longest, drawn: longest >= 3),
    ("main, or a row of 4", lambda pads, rows, longest, drawn: longest >= 4 or main_rule(pads, rows, longest, drawn)),
    ("main, or a row of 4 where a part is drawn",
     lambda pads, rows, longest, drawn: (drawn and longest >= 4) or main_rule(pads, rows, longest, drawn)),
    ("main, or a row of 4 where a part is drawn, by its fabrication outline no smaller than its pads (the rule)",
     lambda pads, rows, longest, drawn: (drawn == 2 and longest >= 4) or main_rule(pads, rows, longest, drawn)),
    ("main, or a row of 5", lambda pads, rows, longest, drawn: longest >= 5 or main_rule(pads, rows, longest, drawn)),
    ("every footprint of 4 pads or more", lambda pads, rows, longest, drawn: pads >= 4),
]


def drawn(host):
    """0: the footprint draws no part (`draws_part`: no graphic on a
    fabrication, silkscreen, drawing or user layer); 1: it does, and a
    fabrication outline that goes around covers less than half of its
    pads' box (`outline_smaller_than_pads`); 2: it does (`contact_row_body`)."""
    if not any(layer.endswith((".Fab", ".SilkS", ".User")) or layer.startswith("User.") for layer in host["layers"]):
        return 0
    pads = host["pad_box"]
    for side in ("F.Fab", "B.Fab"):
        layer = host["layers"].get(side)
        if layer and around(layer):
            box = layer["box"]
            covered = max(0, min(box[2], pads[2]) - max(box[0], pads[0])) * max(0, min(box[3], pads[3]) - max(box[1], pads[1]))
            if covered < 0.5 * area(pads):
                return 1
    return 2


def rules(hosts):
    print("rule | footprints with a body | of them key switches | holding a part inside (parts) | key switches holding one")
    print("---|---|---|---|---")
    for name, rule in RULES:
        solid = switches = holding = parts = switch_holding = 0
        for host in hosts:
            if not rule(*rows_of_pins(host["pad_centers"]), drawn(host)):
                continue
            box = host["pad_box"]
            guests = [g for g in host["guests"] if inside(box, g) and area(g["box"]) < area(box) and same_side(host, g)]
            switch = kind(host["library"]) == "key switch"
            solid += 1
            switches += switch
            holding += bool(guests)
            parts += len(guests)
            switch_holding += switch and bool(guests)
        print(f"{name} | {solid} | {switches} | {holding} ({parts}) | {switch_holding}")


def main():
    arguments = sys.argv[1:]
    listed = None
    min_pads = 3
    if "--hosts" in arguments:
        at = arguments.index("--hosts")
        listed = arguments[at + 1]
        del arguments[at:at + 2]
    if "--min-pads" in arguments:
        at = arguments.index("--min-pads")
        min_pads = int(arguments[at + 1])
        del arguments[at:at + 2]
    by_rules = "--rules" in arguments
    arguments = [argument for argument in arguments if argument != "--rules"]
    hosts = [json.loads(line) for path in arguments for line in open(path)]
    if by_rules:
        rules(hosts)
        return
    print(f"{len(hosts)} footprints without a courtyard on {len({h['board'] for h in hosts})} boards; "
          f"{sum(h['pads'] >= min_pads for h in hosts)} with at least {min_pads} pads")
    hosts = [h for h in hosts if h["pads"] >= min_pads]
    table = collections.defaultdict(lambda: collections.defaultdict(lambda: [0, 0, 0, 0, 0, 0]))
    names = collections.defaultdict(collections.Counter)
    for host in hosts:
        label = kind(host["library"])
        label += ", pin rows" if host["pin_rows"] else ""
        names[label][host["library"]] += 1
        found = shapes(host)
        for shape, box in found.items():
            if not box:
                continue
            # A part that is no smaller than the shape is not inside it
            # (a frame, a module the footprint sits on).
            guests = [g for g in host["guests"] if inside(box, g) and area(g["box"]) < area(box)]
            own = [g for g in guests if same_side(host, g)]
            far = [g for g in guests if not same_side(host, g)]
            cell = table[label][shape]
            cell[0] += 1
            cell[1] += bool(own)
            cell[2] += len(own)
            cell[3] += bool(far)
            cell[4] += len(far)
            cell[5] += area(box) > 1.2 * area(host["pad_box"])
        if listed and label.startswith(listed):
            row = {shape: (None if not box else
                           [round(box[2] - box[0], 1), round(box[3] - box[1], 1),
                            sorted(g["reference"] for g in host["guests"]
                                   if inside(box, g) and area(g["box"]) < area(box) and same_side(host, g))])
                   for shape, box in found.items()}
            print(host["board"], host["reference"], host["library"], host["pads"], json.dumps(row))
    order = ["pads", "fab", "fab around", "silk", "silk around", "far fab/silk", "drawing"]
    print("\nkind | footprints | shape | have it | larger than pads | with a part inside, own side (parts) | other side (parts)")
    print("---|---|---|---|---|---|---")
    for label in sorted(table):
        for shape in order:
            cell = table[label].get(shape)
            if not cell:
                continue
            print(f"{label} | {sum(names[label].values())} | {shape} | {cell[0]} | {cell[5]} | {cell[1]} ({cell[2]}) | {cell[3]} ({cell[4]})")
    print()
    for label in sorted(names):
        top = ", ".join(f"{name} x{count}" for name, count in names[label].most_common(6))
        print(f"{label}: {len(names[label])} footprints' names; {top}")


if __name__ == "__main__":
    main()
