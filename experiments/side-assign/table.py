#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The judge's tables (judge.sh), from whatever has finished.

    table.py JUDGE-DIR > table.md
"""
import glob
import json
import os
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure  # noqa: E402

ROOT = Path("/home/flo/programming/pcb-maker")
NIGHT = ROOT / "build/nightly/2026-12-09/sweep"
SEEDS = (1, 101, 201)


def load(path):
    try:
        return json.loads(Path(path).read_text())
    except (OSError, ValueError):
        return None


def result_board(directory):
    boards = glob.glob(f"{directory}/layout/result/*.kicad_pcb")
    return boards[0] if boards else None


def row_of(directory):
    """One layout's numbers, or None while it has not finished."""
    results = load(f"{directory}/results.json")
    if not results:
        return None
    row = results[0]
    numbers = {"unconnected": (row.get("native") or {}).get("unconnected"), "strict": row.get("pass_strict"),
               "vias": row.get("vias"), "length": row.get("length_mm"), "work": row.get("work_seconds"),
               "error": row.get("error"), "freed": row.get("sides_freed")}
    board = result_board(f"{directory}/{row['name']}")
    if board:
        sides = measure.measure(board)
        numbers.update(both=sides["nets_both_sides"], back=sides["smd_back"], smd=sides["smd"])
    return numbers


def cell(numbers):
    if numbers is None:
        return "-"
    if numbers["unconnected"] is None:
        return "no result"
    return f'{numbers["unconnected"]}{" strict" if numbers["strict"] else ""}'


def mean(values):
    values = [value for value in values if value is not None]
    return f"{sum(values) / len(values):.0f}" if values else "-"


def identity(out):
    lines = ["## Identity: tasks with the designer's sides, place checks", "",
             "| Task | Placed boards | Sides line (branch) |", "| --- | --- | --- |"]
    counts = {}
    for done in sorted(glob.glob(f"{out}/identity/*/done")):
        name = Path(done).parent.name
        verdict = Path(done).read_text().strip()
        counts[verdict] = counts.get(verdict, 0) + 1
        log = Path(done).parent / "mine.log"
        said = re.search(r"^next: (the (?:tool put|front side is|back side is)[^.(]*)", log.read_text(), re.M) if log.exists() else None
        lines.append(f"| {name} | {verdict} | {said.group(1).strip() if said else ''} |")
    lines += ["", ", ".join(f"{count} {verdict}" for verdict, count in sorted(counts.items())) or "none finished", ""]
    return lines


def schematic(out):
    lines = ["## Cynthion from the schematic on defaults (outline sized by the tool)", "",
             "| Binary | Exit | Verdict | Outline mm | SMD on the back | Nets on both sides | Unconnected | Work s |",
             "| --- | --- | --- | --- | --- | --- | --- | --- |"]
    for name in ("main", "mine"):
        directory = f"{out}/schematic/{name}"
        done = Path(f"{directory}.done")
        if not done.exists():
            lines.append(f"| {name} | - | not finished | | | | | |")
            continue
        verdict = load(f"{directory}/verdict.json") or {}
        outline = (verdict.get("room") or {}).get("outline_mm")
        board = glob.glob(f"{directory}/result/*.kicad_pcb") or glob.glob(f"{directory}/placed/*.kicad_pcb")
        sides = measure.measure(board[0]) if board else {}
        log = Path(f"{directory}.log").read_text()
        said = re.search(r"^verdict: (.*)$", log, re.M)
        unconnected = re.search(r"(\d+) unconnected items", said.group(1)) if said else None
        lines.append(f'| {name} | {done.read_text().strip()} | {said.group(1)[:80] if said else "?"} | '
                     f'{" x ".join(str(side) for side in outline) if outline else "?"} | '
                     f'{sides.get("smd_back", "?")} of {sides.get("smd", "?")} | {sides.get("nets_both_sides", "?")} | '
                     f'{unconnected.group(1) if unconnected else ("0" if said and said.group(1).startswith("complete") else "?")} | '
                     f'{verdict.get("work_seconds", "?")} |')
    lines += ["", "The designer's board is 56 x 56 mm. The first judge (main a66acf9a and the branch before the merge "
              "with sized-outline): 92.5 x 61.5 mm, 0 parts on the back, 276 unconnected for both.", ""]
    return lines


def free(out):
    tasks = [task["name"] for task in load(Path(__file__).resolve().parent / "free-sides.json")["tasks"]]
    night = {row["name"]: row for row in load(NIGHT / "results.json") or []}
    lines = ["## Free sides: KiCad's unconnected items (and strict passes) per task and placer seed", "",
             "| Task | Fixed sides (nightly 2026-12-09) | " + " | ".join(f"main s{seed}" for seed in SEEDS) + " | "
             + " | ".join(f"branch s{seed}" for seed in SEEDS) + " |",
             "| --- | --- | " + " | ".join("---" for _ in range(2 * len(SEEDS))) + " |"]
    rows = {}
    pooled = {"fixed": 0, "main": 0, "mine": 0, "cells": 0, "strict_fixed": 0, "strict_main": 0, "strict_mine": 0}
    missing = {"main": 0, "mine": 0}
    for task in tasks:
        if task in night:
            fixed = {"unconnected": (night[task].get("native") or {}).get("unconnected"), "strict": night[task].get("pass_strict")}
        else:
            fixed = row_of(f"{out}/fixed/{task}")
        cells = []
        for name in ("main", "mine"):
            for seed in SEEDS:
                numbers = row_of(f"{out}/free/{name}-s{seed}/{task}")
                rows[(task, name, seed)] = numbers
                cells.append(cell(numbers))
        lines.append(f"| {task} | {cell(fixed)} | " + " | ".join(cells) + " |")
        for seed in SEEDS:
            main, mine = rows[(task, "main", seed)], rows[(task, "mine", seed)]
            for name, numbers in (("main", main), ("mine", mine)):
                if numbers is not None and numbers["unconnected"] is None:
                    missing[name] += 1
            if main and mine and main["unconnected"] is not None and mine["unconnected"] is not None:
                pooled["cells"] += 1
                pooled["main"] += main["unconnected"]
                pooled["mine"] += mine["unconnected"]
                pooled["strict_main"] += bool(main["strict"])
                pooled["strict_mine"] += bool(mine["strict"])
                if fixed and fixed["unconnected"] is not None:
                    pooled["fixed"] += fixed["unconnected"]
                    pooled["strict_fixed"] += bool(fixed["strict"])
    lines += ["", f'Pooled over the {pooled["cells"]} task-seed cells both binaries finished with a result '
              f'(of {len(tasks) * len(SEEDS)}): unconnected main {pooled["main"]}, branch {pooled["mine"]}, '
              f'fixed sides {pooled["fixed"]} (each task\'s fixed-side result counted once per cell; cynthion has none); '
              f'strict passes main {pooled["strict_main"]}, branch {pooled["strict_mine"]}, fixed sides {pooled["strict_fixed"]}.',
              f'Layouts without a result (no placement or a cut run): main {missing["main"]}, branch {missing["mine"]}.', "",
              "## Free sides: per task, mean over the seeds that finished", "",
              "| Task | Parts freed | SMD on the back main / branch | Nets on both sides main / branch | Track mm main / branch | Vias main / branch | Work s main / branch |",
              "| --- | --- | --- | --- | --- | --- | --- |"]
    for task in tasks:
        def over(name, key):
            return mean([(rows[(task, name, seed)] or {}).get(key) for seed in SEEDS])
        freed = next((rows[(task, name, seed)]["freed"] for name in ("main", "mine") for seed in SEEDS
                      if rows[(task, name, seed)]), "-")
        lines.append(f"| {task} | {freed} | " + " | ".join(f'{over("main", key)} / {over("mine", key)}'
                                                          for key in ("back", "both", "length", "vias", "work")) + " |")
    lines.append("")
    return lines


def alt(out):
    """The third binary (the branch with least-move.patch) beside the branch, where it ran."""
    if not glob.glob(f"{out}/free/alt-s*"):
        return []
    tasks = [task["name"] for task in load(Path(__file__).resolve().parent / "free-sides.json")["tasks"]]
    lines = ["## Free sides: the branch against the least-move variant (least-move.patch)", "",
             "| Task | " + " | ".join(f"branch s{seed}" for seed in SEEDS) + " | " + " | ".join(f"least-move s{seed}" for seed in SEEDS)
             + " | Nets on both sides branch / least-move | Work s branch / least-move |",
             "| --- | " + " | ".join("---" for _ in range(2 * len(SEEDS) + 2)) + " |"]
    pooled = {"cells": 0, "mine": 0, "alt": 0, "main": 0, "strict_mine": 0, "strict_alt": 0, "strict_main": 0}
    for task in tasks:
        rows = {(name, seed): row_of(f"{out}/free/{name}-s{seed}/{task}") for name in ("main", "mine", "alt") for seed in SEEDS}
        if not any(rows[("alt", seed)] for seed in SEEDS):
            continue
        def over(name, key):
            return mean([(rows[(name, seed)] or {}).get(key) for seed in SEEDS])
        lines.append(f"| {task} | " + " | ".join(cell(rows[(name, seed)]) for name in ("mine", "alt") for seed in SEEDS)
                     + f' | {over("mine", "both")} / {over("alt", "both")} | {over("mine", "work")} / {over("alt", "work")} |')
        for seed in SEEDS:
            three = [rows[(name, seed)] for name in ("main", "mine", "alt")]
            if all(numbers and numbers["unconnected"] is not None for numbers in three):
                pooled["cells"] += 1
                for name, numbers in zip(("main", "mine", "alt"), three):
                    pooled[name] += numbers["unconnected"]
                    pooled[f"strict_{name}"] += bool(numbers["strict"])
    lines += ["", f'Pooled over the {pooled["cells"]} task-seed cells all three binaries finished with a result: unconnected main '
              f'{pooled["main"]}, branch {pooled["mine"]}, least-move {pooled["alt"]}; strict passes main {pooled["strict_main"]}, '
              f'branch {pooled["strict_mine"]}, least-move {pooled["strict_alt"]}.', ""]
    return lines


def placer_report(directory):
    for stage in ("result", "placed", "initial-placement"):
        report = load(f"{directory}/{stage}/board-placer.json")
        if report:
            return report
    return load(f"{directory}/board-placer.json") or {}


def choice(out):
    """What the branch's choice of sides did, per board (the placer's `sides` and `room`, seed 1)."""
    tasks = [task["name"] for task in load(Path(__file__).resolve().parent / "free-sides.json")["tasks"]]
    boards = [line.split(" ", 1)[0] for line in (ROOT / "build/scratch/sized-outline/boards.txt").read_text().splitlines() if line]
    lines = ["## The branch's choice of sides per board (seed 1)", "",
             "| Set | Board | Front before | Parts put on the back | Front / back after | Pins of the front's parts on the back | Nets on both sides |",
             "| --- | --- | --- | --- | --- | --- | --- |"]
    entries = [("free", task, f"{out}/free/mine-s1/{task}/{task}/layout") for task in tasks]
    entries += [("from schematic", board, f"{out}/sized/mine-s1/{board}") for board in boards]
    entries.append(("from schematic", "cynthion (trial project)", f"{out}/schematic/mine"))
    for kind, name, directory in entries:
        report = placer_report(directory)
        if not report:
            continue
        sides, room = report.get("sides") or {}, report.get("room") or {}
        before = (sides.get("given") or room.get("utilization") or [None])[0]
        after = room.get("utilization") or [None, None]
        share = lambda value: "-" if value is None else f"{value * 100:.0f} %"
        lines.append(f'| {kind} | {name} | {share(before)} | {sides.get("moved_to_back", 0)} | {share(after[0])} / {share(after[1])} | '
                     f'{share((sides.get("pin_fields") or [0, 0])[1])} | {sides.get("nets_on_both_sides", "-")} |')
    lines.append("")
    return lines


def sized(out):
    """The from-schematic projects (experiments/sized-outline/boards.txt): outlines the tool sizes."""
    boards = [line.split(" ", 1)[0] for line in (ROOT / "build/scratch/sized-outline/boards.txt").read_text().splitlines() if line]
    lines = ["## From-schematic projects, outline sized by the tool: outline, SMD on the back, unconnected per seed", "",
             "| Project | main outline | branch outline | Sizes per arm (place check and layouts) | SMD on the back main / branch | "
             + " | ".join(f"main s{seed}" for seed in SEEDS) + " | " + " | ".join(f"branch s{seed}" for seed in SEEDS) + " |",
             "| --- | --- | --- | --- | --- | " + " | ".join("---" for _ in range(2 * len(SEEDS))) + " |"]
    pooled = {name: {"complete": 0, "unconnected": 0, "none": 0, "finished": 0} for name in ("main", "mine")}
    both = {"cells": 0, "main": 0, "mine": 0, "complete_main": 0, "complete_mine": 0}
    for board in boards:
        cells, sizes, backs = {}, {"main": set(), "mine": set()}, {}
        for name in ("main", "mine"):
            placed = load(f"{out}/sized/place-{name}/{board}/board-placer.json") or {}
            if placed.get("outline_mm"):
                sizes[name].add(tuple(placed["outline_mm"]))
            for seed in SEEDS:
                directory = f"{out}/sized/{name}-s{seed}/{board}"
                if not os.path.exists(f"{directory}.done"):
                    cells[(name, seed)] = None
                    continue
                verdict = load(f"{directory}/verdict.json") or {}
                placer = load(f"{directory}/result/board-placer.json") or load(f"{directory}/placed/board-placer.json") or {}
                if placer.get("outline_mm"):
                    sizes[name].add(tuple(placer["outline_mm"]))
                files = glob.glob(f"{directory}/result/*.kicad_pcb") or glob.glob(f"{directory}/placed/*.kicad_pcb")
                if files:
                    sides = measure.measure(files[0])
                    backs[name] = f'{sides["smd_back"]} of {sides["smd"]}'
                cells[(name, seed)] = {"status": verdict.get("status"), "unconnected": verdict.get("kicad_unconnected_items")}
                pooled[name]["finished"] += 1
                pooled[name]["complete"] += verdict.get("status") == "complete"
                if verdict.get("kicad_unconnected_items") is None:
                    pooled[name]["none"] += 1
                else:
                    pooled[name]["unconnected"] += verdict["kicad_unconnected_items"]
        for seed in SEEDS:
            main, mine = cells[("main", seed)], cells[("mine", seed)]
            if main and mine and main["unconnected"] is not None and mine["unconnected"] is not None:
                both["cells"] += 1
                both["main"] += main["unconnected"]
                both["mine"] += mine["unconnected"]
                both["complete_main"] += main["status"] == "complete"
                both["complete_mine"] += mine["status"] == "complete"

        def shown(numbers):
            if numbers is None:
                return "-"
            if numbers["unconnected"] is None:
                return f'no result ({numbers["status"]})'
            return f'{numbers["unconnected"]}{" complete" if numbers["status"] == "complete" else ""}'

        def size(name):
            return ", ".join(f"{width:g} x {height:g}" for width, height in sorted(sizes[name])) or "-"
        one = "one each" if all(len(sizes[name]) <= 1 for name in sizes) else "DIFFERENT SIZES"
        lines.append(f'| {board} | {size("main")} | {size("mine")} | {one} | {backs.get("main", "-")} / {backs.get("mine", "-")} | '
                     + " | ".join(shown(cells[(name, seed)]) for name in ("main", "mine") for seed in SEEDS) + " |")
    lines += ["", "Per arm, over its finished layouts: " + "; ".join(
        f'{label} {pooled[name]["complete"]} complete of {pooled[name]["finished"]}, {pooled[name]["unconnected"]} unconnected, '
        f'{pooled[name]["none"]} without a result' for label, name in (("main", "main"), ("branch", "mine"))) + ".",
        f'Over the {both["cells"]} project-seed cells both finished with a result (of {len(boards) * len(SEEDS)}): '
        f'unconnected main {both["main"]}, branch {both["mine"]}; complete main {both["complete_main"]}, branch {both["complete_mine"]}.', ""]
    return lines


def main():
    out = sys.argv[1]
    lines = [f"# side-assign judge ({'finished' if os.path.exists(f'{out}/.done') else 'running'})", "",
             f"main: {os.environ.get('SIDE_ASSIGN_MAIN', 'build/bin/pcb-maker-main-9e43def3')}; "
             f"branch: {os.environ.get('SIDE_ASSIGN_BINARY', 'build/scratch/side-assign-3/bin/pcb-maker-side-assign')}; "
             "the binaries' own work rates.", ""]
    lines += identity(out) + schematic(out) + free(out) + alt(out) + sized(out) + choice(out)
    print("\n".join(lines))


if __name__ == "__main__":
    main()
