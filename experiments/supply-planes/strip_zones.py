#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Removes the copper zones (zones with a net; rule areas stay) from a
board, so that a stored placement plans its planes again
(docs/experiments/supply-planes.md).

    strip_zones.py BOARD.kicad_pcb    rewrites the file, prints the count
"""
import sys
from pathlib import Path


def end_of(text, start):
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
    raise ValueError("unbalanced")


def main():
    path = Path(sys.argv[1])
    text = path.read_text()
    out, index, removed = [], 0, 0
    while True:
        start = text.find("(zone", index)
        if start < 0:
            break
        end = end_of(text, start)
        block = text[start:end]
        if text[start + 5] in " \t\r\n" and "(keepout" not in block and "(net" in block:
            out.append(text[index:start])
            removed += 1
        else:
            out.append(text[index:end])
        index = end
    out.append(text[index:])
    path.write_text("".join(out))
    print(f"{path.name}: {removed} copper zones removed")


if __name__ == "__main__":
    main()
