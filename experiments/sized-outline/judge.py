#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The judge of the sized-outline package.

    judge.py            run everything that has no result yet, then the tables
    judge.py --tables   only rewrite tables.md from what exists

Phases, each resumable (a job with an `exit` file is not run again):
  0 place   place checks (20 s of work) of the new binary at seeds 1/101/201
  1 short   the short tier with the new binary (alone on the machine's share)
  2 layout  layouts at the default budget, arms main and new, seeds 1/101/201
  3 grown   the new binary with "outline": {"area_factor": 1.25 x default}

At most JOBS x THREADS = 12 threads. Nothing is launched from 00:45 (a layout
takes up to 45 min) and whatever runs at 01:40 is killed and queued again;
work resumes when the nightly's summary.md of the day exists and no
scripts/nightly.sh runs. Before a launch: MemAvailable >= 16 GB, load <= 20
(or the number in the file max-load beside this script).
"""
import datetime
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path("/home/flo/programming/pcb-maker")
S = ROOT / "build/scratch/sized-outline"
WORKTREE = Path("/home/flo/programming/pcb-maker-sized-outline")
BINARIES = {
    "main": ROOT / "build/bin/pcb-maker-main-a66acf9a",
    "new": S / "bin/pcb-maker-sized",
    "grown": S / "bin/pcb-maker-sized",
}
SEEDS = [1, 101, 201]
JOBS, THREADS = 6, 2
RATE = "3.15e6,150e6"
NIGHTLY_SHORT = ROOT / "build/nightly/2026-12-02/short"
# The designer's board, mm (from-schematic: results.json of 2026-09-29).
DESIGNER = {"eis": [80, 40], "hdmi": [68, 45], "pico-ice": [22.86, 60.96], "fructus2": [85, 56]}
for row in json.load(open(ROOT / "build/from-schematic/results.json")):
    if "designer" in row:
        DESIGNER[row["name"].replace(" ", "_")] = row["designer"]["size_mm"]

BOARDS = [line.rstrip("\n").split(" ", 1) for line in open(S / "boards.txt")]


def log(text):
    with open(S / "judge.log", "a") as out:
        out.write(f"{datetime.datetime.now():%m-%d %H:%M:%S} {text}\n")


def nightly_runs():
    return subprocess.run(["pgrep", "-f", r"scripts/nightly\.sh"], capture_output=True).returncode == 0


def window():
    """'run', 'hold' (launch nothing) or 'clear' (nothing may run)."""
    now = datetime.datetime.now()
    minutes = now.hour * 60 + now.minute
    if nightly_runs():
        return "clear"
    if 45 <= minutes < 100:
        return "hold"
    if 100 <= minutes < 120:
        return "clear"
    if 120 <= minutes < 420:
        summary = ROOT / f"build/nightly/{now:%Y-%m-%d}/summary.md"
        return "run" if summary.exists() else "clear"
    return "run"


def machine_ok():
    available = int(re.search(r"MemAvailable:\s+(\d+)", open("/proc/meminfo").read()).group(1)) / 1e6
    load = float(open("/proc/loadavg").read().split()[0])
    # The package rule is 20; a number in the file `max-load` here replaces it
    # (read at every launch) when other projects keep the machine above it.
    try:
        limit = float((S / "max-load").read_text())
    except (OSError, ValueError):
        limit = 20.0
    return available >= 16 and load <= limit


def run_pool(jobs, slots):
    """jobs: (name, out_dir, argv, env, cwd, log_path); out_dir/../<name>.exit marks a result."""
    queue = [job for job in jobs if not exit_file(job).exists()]
    running = []
    while queue or running:
        state = window()
        if state == "clear" and running:
            for job, process in running:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()
                shutil.rmtree(job[1], ignore_errors=True)
                queue.insert(0, job)
                log(f"killed for the nightly window: {job[0]}")
            running = []
        for job, process in list(running):
            status = process.poll()
            if status is not None:
                running.remove((job, process))
                exit_file(job).write_text(f"{status}\n")
                log(f"done {job[0]}: exit {status}")
                try:
                    tables()
                except Exception as error:  # the table never stops the runs
                    log(f"tables: {error}")
        if queue and len(running) < slots and state == "run" and machine_ok():
            job = queue.pop(0)
            name, out, argv, env, cwd, log_path = job
            shutil.rmtree(out, ignore_errors=True)
            Path(log_path).parent.mkdir(parents=True, exist_ok=True)
            process = subprocess.Popen(
                [str(part) for part in argv], cwd=cwd, env={**os.environ, **env},
                stdout=open(log_path, "w"), stderr=subprocess.STDOUT, start_new_session=True)
            running.append((job, process))
            log(f"start {name}")
            time.sleep(2)
            continue
        time.sleep(20 if state == "run" and (running or not queue) else 60)


def exit_file(job):
    return Path(str(job[1]) + ".exit")


def seeded_layout(directory, seed):
    path = directory / f"layout-s{seed}.json"
    base = json.load(open(directory / "layout.json"))
    base.setdefault("placer", {}).setdefault("tuning", {})["seed"] = seed
    path.write_text(json.dumps(base))
    return path


def grown_project(directory, board_id):
    """A copy of the project whose outline is a quarter larger than the default."""
    target = S / "proj-grown" / directory.name
    if not target.exists():
        shutil.copytree(directory, target)
        text = open(target / f"{board_id}.kicad_pcb").read()
        layers = len(set(re.findall(r'\(\d+ "?([A-Za-z0-9]+\.Cu)"? ', text)))
        constraints = json.load(open(target / "constraints.json"))
        constraints["outline"] = {"area_factor": round(1.25 * (1.5 if layers > 2 else 2.0), 3)}
        (target / "constraints.json").write_text(json.dumps(constraints, indent=1))
    return target


def place_jobs():
    jobs = []
    for directory, board_id in BOARDS:
        project = S / "proj" / directory
        for seed in SEEDS:
            out = S / "runs/place" / directory / f"s{seed}"
            jobs.append((f"place {directory} s{seed}", out,
                         [BINARIES["new"], "place-kicad-board", project, board_id, out, seeded_layout(project, seed)],
                         {"RAYON_NUM_THREADS": str(THREADS), "PCB_PLACER_WORK_SECONDS": "20", "PCB_WORK_RATE": RATE},
                         ROOT, str(out) + ".log"))
    return jobs


def layout_jobs(arms):
    jobs = []
    for seed in SEEDS:
        for directory, board_id in BOARDS:
            for arm in arms:
                project = S / "proj" / directory
                if arm == "grown":
                    project = grown_project(project, board_id)
                out = S / "runs" / arm / directory / f"s{seed}"
                jobs.append((f"{arm} {directory} s{seed}", out,
                             [BINARIES[arm], "layout-kicad-board", project, board_id, out, "auto",
                              project / "layout.json", "--placement-seed", seed],
                             {"RAYON_NUM_THREADS": str(THREADS), "PCB_WORK_RATE": RATE},
                             ROOT, str(out) + ".log"))
    return jobs


def short_job():
    out = S / "runs/short-new"
    return [("short tier, new binary", out,
             ["python3", "benchmarks/agent-tasks/run.py", out, "--tier", "short", "--jobs", "3", "--threads", "2",
              "--binary", BINARIES["new"]], {}, WORKTREE, str(out) + ".log")]


def load(path):
    try:
        return json.load(open(path))
    except Exception:
        return None


def layout_row(arm, directory, seed):
    out = S / "runs" / arm / directory / f"s{seed}"
    status = exit_file((None, out))
    if not status.exists():
        return None
    row = {"exit": status.read_text().strip()}
    verdict = load(out / "verdict.json") or {}
    placed = load(out / "placed/board-placer.json") or load(out / "result/board-placer.json") or {}
    row["size"] = placed.get("outline_mm")
    row["status"] = verdict.get("status")
    row["unconnected"] = verdict.get("kicad_unconnected_items")
    strict = verdict.get("new_findings_strict")
    row["strict_findings"] = len(strict) if isinstance(strict, (list, dict)) else strict
    row["work"] = verdict.get("work_seconds")
    race = verdict.get("skeleton_race")
    row["race"] = None if race is None else not race.startswith("not run")
    row["cut"] = bool(verdict.get("cut"))
    sizing = None
    try:
        match = re.search(r"layout: placing \(\d+ s, work (\d+) s\)", open(str(out) + ".log").read())
        sizing = int(match.group(1)) if match else None
    except OSError:
        pass
    row["sizing_work"] = sizing
    sized = placed.get("sized_outline") or {}
    row["grown_from"] = sized.get("grown_from")
    row["utilization"] = (placed.get("room") or {}).get("utilization")
    return row


def fmt_size(size):
    return "-" if not size else f"{size[0]:g} x {size[1]:g}"


def tables():
    lines = ["# sized-outline judge", "", f"written {datetime.datetime.now():%Y-%m-%d %H:%M}", ""]
    # Sizes: place checks against layouts of the new binary.
    lines += ["## Size: place check and layout, new binary", "",
              "One size per board is the merge rule (a board grown after unplaced parts says so in `grown`).", "",
              "| board | place s1 | place s101 | place s201 | layout s1 | layout s101 | layout s201 | one size | main's layouts | designer | new area / designer |",
              "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"]
    for directory, _ in BOARDS:
        place = [(load(S / "runs/place" / directory / f"s{seed}" / "board-placer.json") or {}).get("outline_mm")
                 for seed in SEEDS]
        rows = [layout_row("new", directory, seed) for seed in SEEDS]
        layout = [row and row["size"] for row in rows]
        seen = {fmt_size(size) for size in place + layout if size}
        mains = [layout_row("main", directory, seed) for seed in SEEDS]
        designer = DESIGNER.get(directory)
        first = next((size for size in place + layout if size), None)
        ratio = f"{first[0] * first[1] / (designer[0] * designer[1]):.2f}" if designer and first else "-"
        lines.append("| " + " | ".join(
            [directory] + [fmt_size(size) for size in place + layout]
            + ["yes" if len(seen) == 1 else ("-" if not seen else "NO"),
               ", ".join(fmt_size(row and row["size"]) for row in mains), fmt_size(designer), ratio]) + " |")
    for arm in ("main", "new", "grown"):
        lines += ["", f"## Layouts, arm {arm}", "",
                  "sizing: the work before the placement started (s); race: the skeleton race ran; "
                  "open: KiCad's unconnected items; strict: new strict findings; work in seconds of work.", "",
                  "| board | seed | exit | status | size | sizing | race | open | strict | work | cut | grown from |",
                  "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |"]
        done = complete = strict_pass = opens = 0
        for directory, _ in BOARDS:
            for seed in SEEDS:
                row = layout_row(arm, directory, seed)
                if row is None:
                    continue
                done += 1
                complete += row["status"] == "complete"
                strict_pass += row["status"] == "complete" and not row["strict_findings"]
                opens += row["unconnected"] or 0
                lines.append(f"| {directory} | {seed} | {row['exit']} | {row['status']} | {fmt_size(row['size'])} "
                             f"| {row['sizing_work']} | {row['race']} | {row['unconnected']} | {row['strict_findings']} "
                             f"| {row['work'] and round(row['work'])} | {'cut' if row['cut'] else ''} "
                             f"| {row['grown_from'] or ''} |")
        lines += ["", f"pooled {arm}: {done} of {len(BOARDS) * len(SEEDS)} run, {complete} complete, "
                      f"{strict_pass} complete without strict findings, {opens} unconnected items"]
    # Paired: the cells both main and new have.
    pairs = [(layout_row("main", d, s), layout_row("new", d, s)) for d, _ in BOARDS for s in SEEDS]
    pairs = [(a, b) for a, b in pairs if a and b]
    lines += ["", "## Paired (cells both arms have)", "",
              f"{len(pairs)} cells: main {sum(a['status'] == 'complete' for a, _ in pairs)} complete, "
              f"{sum(a['unconnected'] or 0 for a, _ in pairs)} open, race ran in {sum(bool(a['race']) for a, _ in pairs)}; "
              f"new {sum(b['status'] == 'complete' for _, b in pairs)} complete, "
              f"{sum(b['unconnected'] or 0 for _, b in pairs)} open, race ran in {sum(bool(b['race']) for _, b in pairs)}"]
    # The short tier: placement digests against the nightly's.
    lines += ["", "## Short tier: placement of boards with a given outline", "",
              f"placement_digest of the new binary's short tier against the nightly's ({NIGHTLY_SHORT.relative_to(ROOT)}, main a66acf9a).", "",
              "| board | identical | new | nightly |", "| --- | --- | --- | --- |"]
    same = total = 0
    if NIGHTLY_SHORT.exists():
        for board in sorted(path.name for path in NIGHTLY_SHORT.iterdir() if path.is_dir()):
            old = (load(NIGHTLY_SHORT / board / "layout/board-layout.json") or {}).get("placement_digest")
            new = (load(S / "runs/short-new" / board / "layout/board-layout.json") or {}).get("placement_digest")
            if new is None:
                continue
            total += 1
            same += old == new
            lines.append(f"| {board} | {'yes' if old == new else 'NO'} | {str(new)[:12]} | {str(old)[:12]} |")
    lines += ["", f"short tier: {same} of {total} placements identical"]
    (S / "tables.md").write_text("\n".join(lines) + "\n")


def main():
    if "--tables" in sys.argv:
        tables()
        return
    log("judge starts")
    run_pool(place_jobs(), JOBS)
    run_pool(short_job(), 1)
    run_pool(layout_jobs(["main", "new"]), JOBS)
    run_pool(layout_jobs(["grown"]), JOBS)
    tables()
    (S / "judge.done").touch()
    log("judge done")


if __name__ == "__main__":
    main()
