# Copyright (C) 2026 Florian Loitsch.
"""stress_table.py <rows.jsonl>: the table of stress.sh. One line per board,
mode and thread count: the runs, the different boards written by the runs
the wall clock did not cut, quiet and loaded; then the names whose thread
counts wrote different boards. Exits 1 when uncut runs of one line differ."""
import collections
import json
import sys

rows = [json.loads(line) for line in open(sys.argv[1]) if line.strip()]
groups = collections.defaultdict(list)
for row in rows:
    groups[(row["name"], row["mode"], row["threads"])].append(row)


def boards(rows):
    return sorted({str(row["sha"]) for row in rows})


def short(values):
    values = sorted(set(values), key=str)
    return ", ".join(str(value) for value in values)


differ = False
print("| board | mode | threads | runs (loaded) | cut | boards written | exit | unconnected | work s |")
print("|---|---|---|---|---|---|---|---|---|")
for (name, mode, threads), all_rows in sorted(groups.items()):
    whole = [row for row in all_rows if not row["cut"] and row["exit"] not in (3, 4)]
    written = boards(whole)
    differ |= len(written) > 1
    loaded = sum(row["loaded"] for row in all_rows)
    print(f"| {name} | {mode} | {threads} | {len(all_rows)} ({loaded}) | {len(all_rows) - len(whole)} "
          f"| {len(written)}: {' '.join(written)} | {short(row['exit'] for row in all_rows)} "
          f"| {short(row.get('unconnected') for row in whole)} | {short(row.get('work') for row in whole)} |")
by_name = collections.defaultdict(dict)
for (name, mode, threads), all_rows in groups.items():
    whole = [row for row in all_rows if not row["cut"] and row["exit"] not in (3, 4)]
    by_name[(name, mode)][threads] = (boards(whole), sorted({str(row.get("placed")) for row in whole}))
print()
for (name, mode), per in sorted(by_name.items()):
    if len(per) < 2:
        continue
    same = len({tuple(written) for written, _ in per.values()}) == 1
    placed = len({tuple(placed) for _, placed in per.values()}) == 1
    print(f"{name} ({mode}), threads {short(per)}: " + ("the same board" if same else "different boards")
          + ("" if mode != "layout" else ", the same placement" if placed else ", different placements"))
print()
print("DIFFERENT boards from one line's uncut runs" if differ else "every line's uncut runs wrote one board")
sys.exit(1 if differ else 0)
