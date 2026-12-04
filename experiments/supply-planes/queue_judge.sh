#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
# The judge of the supply-planes change (docs/experiments/supply-planes.md),
# one stage after another, at most 6 threads:
#   1. route mode, main against the change, 6 threads a run: cynthion on the
#      designer's placement (copper stripped), eis and hdmi-mipi-bridge from
#      their stored placements with the copper zones removed (so that each
#      binary plans its own planes); <out>/route/table.md with the supplies'
#      copper from census.py
#   2. the fingerprints tier (the nightly's settings)
#   3. the expansion tier (6 x 1)
#   4. the designer tier on the tasks of <out>/designer-tasks.txt (one a
#      line), 6 x 1, --quality, the night's budget scale
# <out>/judge.md is rewritten after every stage; <out>/judge.done at the end.
#
#   queue_judge.sh <main binary> <changed binary> <budget scale>
set -u
ROOT=/home/flo/programming/pcb-maker
TREE=$(cd "$(dirname "$0")/../.." && pwd)
HERE=$TREE/experiments/supply-planes
OUT=$ROOT/build/scratch/supply-planes
MAIN=$1
MINE=$2
SCALE=$3
RUN=$TREE/benchmarks/agent-tasks/run.py
COMPARE=$TREE/benchmarks/agent-tasks/compare.py
TASKS=$TREE/benchmarks/agent-tasks/tasks/v7/tasks.json
cd "$TREE" || exit 1
rm -f "$OUT"/judge.done
mkdir -p "$OUT"/route

wait_quiet() { # 16 GB free; not from 01:30 until the night's summary exists
  while :; do
    now=$(date +%H%M)
    mem=$(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo)
    if [ "$now" -ge 0130 ] && [ "$now" -lt 0900 ] && [ ! -e "$ROOT/build/nightly/$(date +%F)/summary.md" ]; then sleep 60; continue; fi
    if pgrep -f 'scripts/nightly\.sh' > /dev/null; then sleep 60; continue; fi
    if [ "$mem" -ge 16 ]; then return; fi
    sleep 60
  done
}

route() { # <name> <binary> <project directory> <board>
  local name=$1 binary=$2 source=$3 board=$4
  [ -e "$OUT/route/$name.rc" ] && return
  rm -rf "$OUT/route/$name" "$OUT/route/$name-src"
  cp -r "$source" "$OUT/route/$name-src"
  wait_quiet
  local start
  start=$(date +%s)
  (cd "$OUT"/route && RAYON_NUM_THREADS=6 "$binary" route-kicad-board "$name-src" "$board" "$name" auto --reference none > "$name.out" 2> "$name.err")
  echo "exit $? wall $(( $(date +%s) - start ))" > "$OUT/route/$name.rc"
}
route_table() {
  local specs=()
  for name in cynthion-main cynthion-mine eis-main eis-mine hdmi-main hdmi-mine; do
    board=$(ls "$OUT/route/$name"/*.kicad_pcb 2> /dev/null | head -1)
    [ -n "$board" ] && specs+=("$name=$board")
  done
  [ ${#specs[@]} -gt 0 ] && python3 -I "$HERE"/census.py "$OUT"/route/census.jsonl "${specs[@]}"
  python3 -I - "$OUT"/route > "$OUT"/route/table.md <<'PY'
import json, pathlib, sys
out = pathlib.Path(sys.argv[1])
supplies = {}
if (out / "census.jsonl").exists():
    for line in open(out / "census.jsonl"):
        row = json.loads(line)
        if "error" not in row:
            supplies[row["board"]] = row
print("| Run | Exit / wall | Planes | Kept attempt | Routed | Router's open terminals | KiCad unconnected | New findings | Vias | Track mm | Supply track on F and B mm | Supply track inside mm | Supply vias | Supply SMD pads with a via within 1 mm | Work s |")
print("| --- | --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
for name in ("cynthion-main", "cynthion-mine", "eis-main", "eis-mine", "hdmi-main", "hdmi-mine"):
    rc = (out / f"{name}.rc").read_text().strip() if (out / f"{name}.rc").exists() else "not run"
    planes = "-"
    if (out / f"{name}.err").exists():
        for line in open(out / f"{name}.err", errors="replace"):
            if line.startswith("automatic planes:"):
                planes = line.strip()[len("automatic planes: "):]
                break
    try:
        r = json.loads((out / name / "board-router.json").read_text())
        v = json.loads((out / name / "verdict.json").read_text())
        found = v.get("new_findings") or {}
        found = sum(len(n) if isinstance(n, list) else int(n) for n in found.values()) if isinstance(found, dict) else len(found)
        kept = next((a["name"] for a in r.get("attempts", []) if a.get("selected")), "-")
        s = list(supplies.get(name, {}).get("supplies", {}).values())
        smd = sum(x.get("smd", 0) for x in s)
        near = "%.0f %%" % (100 * sum(x.get("via1", 0) for x in s) / smd) if smd else "-"
        print(f"| {name} | {rc} | {planes} | {kept} | {r['routed_connections']}/{r['routable_connections']} | {r['unconnected_terminals']} | "
              f"{v.get('kicad_unconnected_items')} | {found} | {r['vias']} | {r['length_mm']:.0f} | "
              f"{sum(x['track_surface_mm'] for x in s):.0f} | {sum(x['track_inner_mm'] for x in s):.0f} | {sum(x['vias'] for x in s)} | {near} | "
              f"{r.get('work_seconds', 0):.0f} |")
    except Exception as error:
        print(f"| {name} | {rc} | {planes} | no report: {error} | | | | | | | | | | | |")
PY
}

tier() { # <name> <binary> <env...> -- <run.py arguments>
  local name=$1 binary=$2
  shift 2
  local environment=()
  while [ "$1" != "--" ]; do environment+=("$1"); shift; done
  shift
  [ -e "$OUT/$name.log" ] && return
  wait_quiet
  env "${environment[@]}" "$RUN" "$OUT/$name" --binary "$binary" "$@" > "$OUT/$name.log.partial" 2> "$OUT/$name.err"
  mv "$OUT/$name.log.partial" "$OUT/$name.log"
}

report() {
  route_table
  {
    echo "# supply-planes judge ($(date '+%F %H:%M'))"
    echo
    echo "main: $MAIN; the change: $MINE. Stages still running are missing below."
    echo
    echo "## Route mode: cynthion (the designer's placement, copper stripped), eis and hdmi-mipi-bridge (stored placements, copper zones removed)"
    echo
    cat "$OUT"/route/table.md
    for name in fingerprints expansion designer; do
      [ -e "$OUT/$name-main.log" ] && [ -e "$OUT/$name-mine.log" ] || continue
      echo
      echo "## $name: main (before) against the change (after)"
      echo
      echo '```'
      grep -E "tasks pass|^objectives" "$OUT/$name-main.log" | sed 's/^/main: /' | cut -c1-400
      grep -E "tasks pass|^objectives" "$OUT/$name-mine.log" | sed 's/^/mine: /' | cut -c1-400
      echo
      "$COMPARE" "$OUT/$name-main.log" "$OUT/$name-mine.log" > "$OUT/diff-$name.txt" 2>&1
      # The rows whose two sides differ, and the totals.
      python3 - "$OUT/diff-$name.txt" <<'PY'
import re, sys
for line in open(sys.argv[1]):
    cells = re.split(r"\s{2,}", line.strip())
    if len(cells) >= 5 and re.match(r"\d+/\d+", cells[1]):
        half = (len(cells) - 2) // 2
        if cells[1:1 + half] != cells[1 + half:1 + 2 * half]:
            print(line.rstrip()[:300])
    elif not re.match(r"\S+__", line):
        print(line.rstrip()[:300])
PY
      echo '```'
    done
  } > "$OUT"/judge.md 2>&1
}

CYNTHION=$OUT/src/cynthion
if [ ! -d "$CYNTHION" ]; then
  mkdir -p "$CYNTHION"
  cp "$ROOT"/build/scratch/two-sided/route/designer-src/cynthion.kicad_pro "$ROOT"/build/scratch/two-sided/route/designer-src/cynthion.kicad_dru "$CYNTHION"/
  cp "$ROOT"/build/scratch/two-sided/route/designer-stripped.kicad_pcb "$CYNTHION"/cynthion.kicad_pcb
fi
for spec in "cynthion cynthion" "eis eis" "hdmi bridge"; do
  set -- $spec
  route "$1-main" "$MAIN" "$OUT/src/$1" "$2"
  route "$1-mine" "$MINE" "$OUT/src/$1" "$2"
  report
done
for side in main mine; do
  binary=$MAIN
  [ "$side" = mine ] && binary=$MINE
  tier "fingerprints-$side" "$binary" PCB_ROUTER_FINGERPRINT=1 PCB_ROUTER_NO_WALL_GUARD=1 -- \
    --tasks "$TASKS" --route-from "$ROOT/build/github-layout-v16" --budget-scale 0.25 --jobs 1 --threads 4 \
    --only wntrblm__Castor_and_Pollux__mainboard transistorfet__computie__k30-SBC \
    antmicro__jetson-nano-baseboard__jetson-nano-baseboard briskspirit__Sisu_SSE-9__Sisu_SSE-9
done
report
for side in main mine; do
  binary=$MAIN
  [ "$side" = mine ] && binary=$MINE
  tier "expansion-$side" "$binary" -- --tier expansion --jobs 6 --threads 1
done
report
if [ -s "$OUT/designer-tasks.txt" ]; then
  mapfile -t touched < "$OUT/designer-tasks.txt"
  for side in main mine; do
    binary=$MAIN
    [ "$side" = mine ] && binary=$MINE
    tier "designer-$side" "$binary" -- --tier designer --budget-scale "$SCALE" --quality --jobs 6 --threads 1 \
      --order peak-desc --only "${touched[@]}"
  done
fi
report
touch "$OUT"/judge.done
