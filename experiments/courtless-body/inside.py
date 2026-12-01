#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Parts inside the pads' box of footprints without a courtyard, per board.

  inside.py <census.jsonl> [--host REFERENCE] [--rows]

Reads `lower::courtless::tests::census`'s lines (of layouts, or of the
designer's boards) and prints per board how many parts have their box's
centre inside the pads' box of a courtless footprint with at least four
pads, on its side (through-hole parts count on both) and on the other;
`--host` keeps one footprint, `--rows` only those the placer gives a
body (pads in pin rows).
"""
import collections
import json
import sys

from census import area, inside, same_side


def main():
    arguments = sys.argv[1:]
    host = None
    if "--host" in arguments:
        at = arguments.index("--host")
        host = arguments[at + 1]
        del arguments[at:at + 2]
    rows = "--rows" in arguments
    arguments = [a for a in arguments if a != "--rows"]
    boards = collections.OrderedDict()
    for line in open(arguments[0]):
        part = json.loads(line)
        own, far = boards.setdefault(part["board"], ([], []))
        if part["pads"] < 4 or (host and part["reference"] != host) or (rows and not part["pin_rows"]):
            continue
        box = part["pad_box"]
        for guest in part["guests"]:
            if inside(box, guest) and area(guest["box"]) < area(box):
                (own if same_side(part, guest) else far).append(f"{guest['reference']} in {part['reference']}")
    for board, (own, far) in boards.items():
        print(f"{board}: own side {len(own)} ({', '.join(sorted(own)[:14])}); other side {len(far)}")


if __name__ == "__main__":
    main()
