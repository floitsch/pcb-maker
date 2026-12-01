#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""A layout's pairs, one line per run (docs/experiments/pair-placement.md).

    measure.py [--only REGEX] RUN-DIR|BOARD.kicad_pcb ...

Per run (a layout's output directory, or a board alone: a designer's): the
pair chains that join parts (census.py; `--only` keeps the chains with a
net matching), their ends' distance, their placed length (pad to pad, the mean of the two lines,
summed), their track (the mean of the two lines), the series parts'
distances, and from the reports the pairs found, coupled and partly
coupled, the links coupled, the coupled share of the chains' track,
KiCad's unconnected items and the new DRC findings.
"""

import glob
import json
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import census  # noqa: E402

SEGMENT = re.compile(
    r'\(segment\s+\(start ([-\d.]+) ([-\d.]+)\)\s+\(end ([-\d.]+) ([-\d.]+)\).*?\(net (?:(\d+)\s*)?(?:"([^"]*)")?\)', re.S)


def bare(name):
    """A net's name as the router's report writes it (no leading slash)."""
    return (name or "").lstrip("/")


def main():
    arguments = sys.argv[1:]
    only = None
    if arguments and arguments[0] == "--only":
        only = re.compile(arguments[1])
        arguments = arguments[2:]
    for run in arguments:
        if run.endswith(".kicad_pcb"):
            path, directory = run, None
        else:
            directory = run + "/result" if os.path.isdir(run + "/result") else run
            boards = glob.glob(directory + "/*.kicad_pcb")
            if not boards:
                print(f"{run}: no board")
                continue
            path = boards[0]
        parts = census.board(path)
        found, pins = census.chains(parts)
        chains = [chain for chain in found if len(chain["ends"]) >= 2
                  and (only is None or any(only.search(net) for stage in chain["stages"] for net in stage))]
        nets = {net for chain in chains for stage in chain["stages"] for net in stage}
        placed = sum(census.measure(parts, pins, chain)[0] for chain in chains)
        apart = [value for chain in chains for value in census.measure(parts, pins, chain)[1]]
        # The chains' ends apart: per chain the farthest two pads of its
        # positive line that are not its series parts'.
        ends = 0.0
        for chain in chains:
            series = {part for link in chain["series"] for part in link}
            points = [point for stage in chain["stages"] for ref, _ in pins.get(stage[0], [])
                      if ref in parts and ref not in series for point in census.pad_at(parts, ref, stage[0])]
            ends += max((census.distance(a, b) for a in points for b in points), default=0.0)
        track = 0.0
        with open(path, encoding="utf-8", errors="replace") as handle:
            text = handle.read()
        names = dict(re.findall(r'\(net (\d+) "([^"]*)"\)', text))
        for match in SEGMENT.finditer(text):
            x1, y1, x2, y2, number, net = match.groups()
            if (net if net is not None else names.get(number)) in nets:
                track += math.hypot(float(x2) - float(x1), float(y2) - float(y1))
        line = (f"{run}: chains {len(chains)} ends apart {ends:.1f} mm, placed {placed:.1f} mm, track {track / 2:.1f} mm a line; series parts apart "
                f"{' '.join(f'{value:.1f}' for value in apart) or '-'}")
        if directory:
            report = {}
            verdict = {}
            for name, into in (("board-router.json", report), ("verdict.json", verdict)):
                for candidate in (os.path.join(directory, name), os.path.join(run, name)):
                    if os.path.exists(candidate):
                        into.update(json.load(open(candidate)))
                        break
            pairs = report.get("diff_pairs") or {}
            coupled = sum(pair.get("coupled_mm", 0.0) for pair in pairs.get("pairs", [])
                          if bare(pair.get("positive")) in {bare(net) for net in nets})
            findings = verdict.get("new_findings")
            if isinstance(findings, dict):
                findings = sum(findings.values())
            line += (f"; pairs found {pairs.get('found')} coupled {pairs.get('coupled')} partly {pairs.get('partly_coupled')}"
                     f" links {pairs.get('links_coupled')}/{pairs.get('links')}; coupled share of the chains' track "
                     f"{2 * coupled / track if track else 0:.2f}; unconnected {verdict.get('kicad_unconnected_items')}"
                     f" new findings {findings} status {verdict.get('status')} work {verdict.get('work_seconds')}")
        print(line)


if __name__ == "__main__":
    main()
