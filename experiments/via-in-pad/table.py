#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The table of the via-in-pad package's short check (short_check.sh): per
stage, compare.py's totals of main (before) against the change (after) and
the vias at the pads of two-pad parts on each side's routed boards
(census.py: in the pad, ring over the pad, beside it without a solder-mask
web, on a stub).

  table.py <out directory>
"""
import re
import subprocess
import sys
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import census

TREE = Path(__file__).resolve().parents[2]
COMPARE = TREE / "benchmarks" / "agent-tasks" / "compare.py"
TOTALS = re.compile(r"unconnected (\d+) -> (\d+); passes (\d+) -> (\d+) \(strict (\d+) -> (\d+)\)")
ERRORS = re.compile(r"new errors (\d+) \(strict (\d+)\), vias (\d+)")


def two_pad(directory):
    """Vias at two-pad parts' pads over a run's routed boards, by where."""
    boards = sorted(str(path) for path in Path(directory).glob("*/route/*.kicad_pcb"))
    counts = Counter()
    with ProcessPoolExecutor(4) as pool:
        for result in pool.map(census.census, boards, chunksize=1):
            for site in result["sites"]:
                if site["kind"].startswith("two-pad") and not site["filled"]:
                    counts[site["depth"]] += 1
    return counts


def main():
    out = Path(sys.argv[1])
    lines = [f"# via-in-pad, the short check ({subprocess.check_output(['date', '+%F %H:%M'], text=True).strip()})", "",
             "main (before) against the change (after), route mode on fixed placements "
             "(short: the designer tier's boards the check names). Vias at two-pad parts' pads (census.py, unfilled): "
             "drill in the pad / ring over the pad / beside it within 0.1 mm / on a stub of 0.1 to 0.6 mm. "
             "Stages still running are missing."]
    for tier in ("expansion", "short"):
        sides = ("main", "mine")
        rows = []
        for tag in ("0",):
            before, after = out / f"{tier}-{tag}-main.log", out / f"{tier}-{tag}-mine.log"
            if not (before.exists() and after.exists()):
                continue
            diff = subprocess.run([str(COMPARE), str(before), str(after)], capture_output=True, text=True).stdout
            (out / f"diff-{tier}-{tag}.txt").write_text(diff)
            totals = next((TOTALS.search(line) for line in diff.splitlines() if "boards in both" in line), None)
            errors = [ERRORS.search(line) for line in diff.splitlines() if re.match(r"(before|after) *: unconnected", line)]
            if not totals or len(errors) != 2 or not all(errors):
                rows.append(f"{tag}: compare.py gave no totals (diff-{tier}-{tag}.txt)")
                continue
            values = [int(v) for v in totals.groups()] + [int(errors[0].group(1)), int(errors[1].group(1)),
                                                          int(errors[0].group(2)), int(errors[1].group(2))]
            counts = {side: two_pad(out / f"{tier}-{tag}-{side}") for side in sides}
            both = next(line.split(":")[0] for line in diff.splitlines() if "boards in both" in line)
            rows.append(f"{tag}: {both}: " + describe(values, counts))
        if not rows:
            continue
        lines += ["", f"## {tier}", "", "```"] + rows
        lines.append("```")
    (out / "table.md").write_text("\n".join(lines) + "\n")


def describe(values, counts):
    def where(side):
        c = counts[side]
        return f"{c['drill']}/{c['ring']}/{c['beside']}/{c['near']}"
    return (f"unconnected {values[0]} -> {values[1]}; passes {values[2]} -> {values[3]} "
            f"(strict {values[4]} -> {values[5]}); new errors {values[6]} -> {values[7]} "
            f"(strict {values[8]} -> {values[9]}); two-pad vias in/ring/beside/stub {where('main')} -> {where('mine')}")


if __name__ == "__main__":
    sys.exit(main())
