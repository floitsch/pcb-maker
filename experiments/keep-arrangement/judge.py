#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The totals of judge.sh's runs (docs/experiments/keep-arrangement.md).

    judge.py OUT-DIR [--set short|sweep] [--boards]

Per set and seed: KiCad's unconnected items, strict passes, passes, the
first routes' open terminals and the work, off against on, over the boards
with a result on both sides; then the seeds pooled, and with `--boards` each
board's unconnected and strict pass per seed. The last column counts the
unconnected items per cell: a panel whose copies were placed as one cell
and replicated (board-placer.json's `panel_copies.replicated`) counts its
items over its copies, since its count is one placement's times the copies
(SmartSpin2k's nine copies weigh as nine boards in the plain sum).
"""

import argparse
import json
import re
import sys
from pathlib import Path


def rows(directory):
    results = directory / "results.json"
    if not results.exists():
        return {}
    return {row["name"]: row for row in json.loads(results.read_text())}


def unconnected(row):
    return (row.get("native") or {}).get("unconnected")


def copies(directory, board):
    """The copies a replicated panel's one cell was placed for; 1 otherwise."""
    report = directory / board / "layout" / "result" / "board-placer.json"
    try:
        panel = json.loads(report.read_text()).get("panel_copies") or {}
    except (OSError, ValueError):
        return 1
    return max(int(panel.get("count") or 1), 1) if panel.get("replicated") else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("out")
    parser.add_argument("--set", dest="sets", action="append")
    parser.add_argument("--boards", action="store_true")
    arguments = parser.parse_args()
    out = Path(arguments.out)
    runs = {}
    for directory in sorted(out.glob("*-s*-off")):
        match = re.fullmatch(r"(.+)-s(\d+)-off", directory.name)
        if match and (not arguments.sets or match.group(1) in arguments.sets):
            runs.setdefault(match.group(1), []).append(int(match.group(2)))
    for name, seeds in runs.items():
        print(f"## {name}")
        print("| seed | boards with both | unconnected off -> on | strict off -> on | pass off -> on | first open off -> on | work s off -> on | without a result off, on | exit off, on | unconnected per cell off -> on |")
        print("| --- | ---: | --- | --- | --- | --- | --- | --- | --- | --- |")
        pooled = [0] * 10
        pooled_cells = [0.0, 0.0]
        boards = {}
        for seed in sorted(seeds):
            sides = [rows(out / f"{name}-s{seed}-{side}") for side in ("off", "on")]
            exits = [(out / f"{name}-s{seed}-{side}.exit").read_text().strip()
                     if (out / f"{name}-s{seed}-{side}.exit").exists() else "running" for side in ("off", "on")]
            both = [board for board in sides[0] if board in sides[1]
                    and unconnected(sides[0][board]) is not None and unconnected(sides[1][board]) is not None]
            missing = [sum(1 for row in side.values() if unconnected(row) is None) for side in sides]
            total = lambda side, key: sum(key(sides[side][board]) for board in both)  # noqa: E731
            numbers = []
            for key in (unconnected, lambda row: bool(row.get("pass_strict")), lambda row: bool(row.get("pass")),
                        lambda row: row.get("first_unconnected_terminals") or 0, lambda row: row.get("work_seconds") or 0):
                numbers += [total(0, key), total(1, key)]
            pooled = [a + b for a, b in zip(pooled, numbers)]
            cells = [sum(unconnected(sides[index][board]) / copies(out / f"{name}-s{seed}-{side}", board) for board in both)
                     for index, side in enumerate(("off", "on"))]
            pooled_cells = [a + b for a, b in zip(pooled_cells, cells)]
            print(f"| {seed} | {len(both)} | " + " | ".join(f"{numbers[i]:.0f} -> {numbers[i + 1]:.0f}" for i in range(0, 10, 2))
                  + f" | {missing[0]}, {missing[1]} | {exits[0]}, {exits[1]} | {cells[0]:.1f} -> {cells[1]:.1f} |")
            for board in sorted(set(sides[0]) | set(sides[1])):
                boards.setdefault(board, {})[seed] = [
                    (unconnected(side[board]), bool(side[board].get("pass_strict"))) if board in side else None
                    for side in sides]
        print("| pooled | | " + " | ".join(f"{pooled[i]:.0f} -> {pooled[i + 1]:.0f}" for i in range(0, 10, 2))
              + f" | | | {pooled_cells[0]:.1f} -> {pooled_cells[1]:.1f} |")
        print()
        # Boards by their unconnected items summed over the seeds both sides
        # have, and the seeds a board passes strictly on.
        better = same = worse = gained = lost = 0
        for by_seed in boards.values():
            pairs = [pair for pair in by_seed.values()
                     if pair[0] and pair[1] and pair[0][0] is not None and pair[1][0] is not None]
            if not pairs:
                continue
            change = sum(pair[1][0] - pair[0][0] for pair in pairs)
            better += change < 0
            same += change == 0
            worse += change > 0
            gained += sum(1 for pair in pairs if pair[1][1] and not pair[0][1])
            lost += sum(1 for pair in pairs if pair[0][1] and not pair[1][1])
        print(f"Boards by unconnected items over their seeds: {better} better, {same} same, {worse} worse; "
              f"strict passes gained on {gained} board-seeds, lost on {lost}.")
        print()
        if arguments.boards:
            print("| board | " + " | ".join(f"s{seed} off -> on" for seed in sorted(seeds)) + " | strict passes off -> on |")
            print("| --- | " + " | ".join("---" for _ in seeds) + " | --- |")
            for board, by_seed in sorted(boards.items()):
                cells = []
                strict = [0, 0]
                for seed in sorted(seeds):
                    pair = by_seed.get(seed) or [None, None]
                    cells.append(" -> ".join("-" if side is None or side[0] is None else f"{side[0]}{'' if side[1] else '!'}"
                                             for side in pair))
                    # Only the seeds both sides have.
                    if pair[0] and pair[1] and pair[0][0] is not None and pair[1][0] is not None:
                        for index, side in enumerate(pair):
                            strict[index] += bool(side[1])
                print(f"| {board.split('__', 1)[-1]} | " + " | ".join(cells) + f" | {strict[0]} -> {strict[1]} |")
            print("(`!`: not a strict pass.)")
            print()


if __name__ == "__main__":
    sys.exit(main())
