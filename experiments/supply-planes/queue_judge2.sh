#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
# The second judge of the supply-planes change (docs/experiments/supply-planes.md,
# "The second judge"): main against one or two changed binaries, at most 12
# threads, the stages of queue_judge.sh at the same settings:
#   1. the expansion tier (6 x 1 a side, two sides at once)
#   2. the designer tier on the tasks of <designer tasks> (one a line),
#      6 x 1 a side, --quality, the night's budget scale, two sides at once
#   3. route mode, 6 threads a run, two runs at once: cynthion on the
#      designer's placement (copper stripped), eis and hdmi-mipi-bridge
#      from their stored placements with the copper zones removed
#   4. the fingerprints tier (the nightly's settings), the sides at once.
# A tier's side whose <out>/<tier>-<side>.log exists is not run (main's can
# be the night's own log where the night's binary is main's).
# <out>/judge.md is rewritten after every stage; <out>/judge.done at the end.
# Nothing starts from 01:30 (the designer tier: from 22:15) until the
# night's summary exists, nor while the nightly runs or less than 16 GB
# are free.
#
#   queue_judge2.sh <out> <budget scale> <designer tasks> main=<binary> <side>=<binary>...
set -u
ROOT=/home/flo/programming/pcb-maker
TREE=$(cd "$(dirname "$0")/../.." && pwd)
HERE=$TREE/experiments/supply-planes
SRC=$ROOT/build/scratch/supply-planes/src
OUT=$1
SCALE=$2
DESIGNER=$3
shift 3
SIDES=()
declare -A BINARY
for spec in "$@"; do
  SIDES+=("${spec%%=*}")
  BINARY[${spec%%=*}]=${spec#*=}
done
RUN=$TREE/benchmarks/agent-tasks/run.py
COMPARE=$TREE/benchmarks/agent-tasks/compare.py
TASKS=$TREE/benchmarks/agent-tasks/tasks/v7/tasks.json
cd "$TREE" || exit 1
rm -f "$OUT"/judge.done
mkdir -p "$OUT"/route
RUNS=()
for board in cynthion eis hdmi; do for side in "${SIDES[@]}"; do RUNS+=("$board-$side"); done; done

wait_quiet() { # 16 GB free; not from 01:30 (<from>: a stage of hours) until the night's summary exists
  local from=${1:-0130}
  while :; do
    now=$(date +%H%M)
    if [ "$from" != 0130 ] && [ "$now" -ge "$from" ]; then sleep 60; continue; fi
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
  for name in "${RUNS[@]}"; do
    board=$(ls "$OUT/route/$name"/*.kicad_pcb 2> /dev/null | head -1)
    [ -n "$board" ] && specs+=("$name=$board")
  done
  [ ${#specs[@]} -gt 0 ] && python3 -I "$HERE"/census.py "$OUT"/route/census.jsonl "${specs[@]}"
  python3 -I - "$OUT"/route "${RUNS[@]}" > "$OUT"/route/table.md <<'PY'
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
for name in sys.argv[2:]:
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
  case $name in designer-*) wait_quiet 2215 ;; *) wait_quiet ;; esac
  env "${environment[@]}" "$RUN" "$OUT/$name" --binary "$binary" "$@" > "$OUT/$name.log.partial" 2> "$OUT/$name.err"
  mv "$OUT/$name.log.partial" "$OUT/$name.log"
}

report() {
  route_table
  {
    echo "# supply-planes, the second judge ($(date '+%F %H:%M'))"
    echo
    for side in "${SIDES[@]}"; do echo "- $side: ${BINARY[$side]}"; done
    echo
    echo "Stages still running are missing below. Per tier: the totals of every side (over the boards that side's log holds), then main (before) against each other side (after): the rows that differ, compare.py's totals over the boards in both, and the boards whose pass or strict pass changes."
    echo
    echo "## Route mode: cynthion (the designer's placement, copper stripped), eis and hdmi-mipi-bridge (stored placements, copper zones removed)"
    echo
    cat "$OUT"/route/table.md
    for name in fingerprints expansion designer; do
      [ -e "$OUT/$name-main.log" ] || continue
      echo
      echo "## $name"
      echo
      echo '```'
      for side in "${SIDES[@]}"; do
        [ -e "$OUT/$name-$side.log" ] && grep -E "tasks pass|^objectives" "$OUT/$name-$side.log" | sed "s/^/$side: /" | cut -c1-400
      done
      echo '```'
      for side in "${SIDES[@]}"; do
        [ "$side" = main ] && continue
        [ -e "$OUT/$name-$side.log" ] || continue
        echo
        echo "### $name: main (before) against $side (after)"
        echo
        echo '```'
        "$COMPARE" "$OUT/$name-main.log" "$OUT/$name-$side.log" > "$OUT/diff-$name-$side.txt" 2>&1
        python3 - "$OUT/diff-$name-$side.txt" <<'PY'
import re, sys
flips = []
for line in open(sys.argv[1]):
    cells = re.split(r"\s{2,}", line.strip())
    if len(cells) >= 5 and re.match(r"\d+/\d+", cells[1]):
        half = (len(cells) - 2) // 2
        before, after = cells[1:1 + half], cells[1 + half:1 + 2 * half]
        if before != after:
            print(line.rstrip()[:300])
            if ("pass" in before[0]) != ("pass" in after[0]) or before[-1] != after[-1]:
                flips.append(f"{cells[0]}: {' | '.join(before)} -> {' | '.join(after)}")
    elif not re.match(r"\S+__", line):
        print(line.rstrip()[:300])
print()
print(f"boards whose pass or strict pass changes: {len(flips)}")
for flip in flips:
    print("  " + flip)
PY
        echo '```'
      done
    done
  } > "$OUT"/judge.md 2>&1
}

pairs() { # <done file, %s the side> <command...>: runs the command with <side> for every side not done, two at once
  local running=0 marker=$1
  shift
  for side in "${SIDES[@]}"; do
    [ -e "${marker//%s/$side}" ] && continue
    "$@" "$side" &
    running=$((running + 1))
    if [ $running -ge 2 ]; then wait; running=0; fi
  done
  wait
}

# The designer tier first: it takes hours and may not start late.
expansion() { tier "expansion-$1" "${BINARY[$1]}" -- --tier expansion --jobs 6 --threads 1; }
pairs "$OUT/expansion-%s.log" expansion
report
if [ -s "$DESIGNER" ]; then
  mapfile -t touched < "$DESIGNER"
  designer() {
    tier "designer-$1" "${BINARY[$1]}" -- --tier designer --budget-scale "$SCALE" --quality --jobs 6 --threads 1 \
      --order peak-desc --only "${touched[@]}"
  }
  pairs "$OUT/designer-%s.log" designer
fi
report
for spec in "cynthion cynthion" "eis eis" "hdmi bridge"; do
  set -- $spec
  one_route() { route "$1-$3" "${BINARY[$3]}" "$SRC/$1" "$2"; }
  pairs "$OUT/route/$1-%s.rc" one_route "$1" "$2"
  report
done
for side in "${SIDES[@]}"; do
  tier "fingerprints-$side" "${BINARY[$side]}" PCB_ROUTER_FINGERPRINT=1 PCB_ROUTER_NO_WALL_GUARD=1 -- \
    --tasks "$TASKS" --route-from "$ROOT/build/github-layout-v16" --budget-scale 0.25 --jobs 1 --threads 4 \
    --only wntrblm__Castor_and_Pollux__mainboard transistorfet__computie__k30-SBC \
    antmicro__jetson-nano-baseboard__jetson-nano-baseboard briskspirit__Sisu_SSE-9__Sisu_SSE-9 &
done
wait
report
touch "$OUT"/judge.done
