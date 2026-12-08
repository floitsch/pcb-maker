#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
# The judge of the dense-route change (docs/experiments/dense-route.md), one
# stage after another, at most 6 threads:
#   1. cynthion on the designer's placement: main, the change, main at 3x budget
#      (queue_route.sh; <out>/route/table.md)
#   2. the fingerprints tier, main against the change (the nightly's settings)
#   3. the expansion tier, main against the change (6 x 1)
#   4. the designer tier on the boards whose fan-out plan the change alters
#      (<out>/touched.txt, one task a line; from plan_census.py), 6 x 1,
#      --quality, the night's budget scale
# Writes <out>/judge.md and touches <out>/judge.done at the end.
#
#   queue_judge.sh <main binary> <changed binary> <budget scale>
set -u
ROOT=/home/flo/programming/pcb-maker
TREE=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$ROOT/build/scratch/dense-route
MAIN=$1
MINE=$2
SCALE=$3
RUN=$TREE/benchmarks/agent-tasks/run.py
COMPARE=$TREE/benchmarks/agent-tasks/compare.py
TASKS=$TREE/benchmarks/agent-tasks/tasks/v7/tasks.json
cd "$TREE" || exit 1
rm -f "$OUT"/judge.done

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
# An earlier queue_route.sh still running: wait for its marker.
while pgrep -f 'dense-route/queue_route\.sh' > /dev/null; do sleep 30; done
bash "$TREE"/experiments/dense-route/queue_route.sh "$OUT"/route "main=$MAIN" "fix=$MINE" "main3x=$MAIN=$OUT/router3x.json"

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
for side in main fix; do
  binary=$MAIN
  [ "$side" = fix ] && binary=$MINE
  tier "fingerprints-$side" "$binary" PCB_ROUTER_FINGERPRINT=1 PCB_ROUTER_NO_WALL_GUARD=1 -- \
    --tasks "$TASKS" --route-from "$ROOT/build/github-layout-v16" --budget-scale 0.25 --jobs 1 --threads 4 \
    --only wntrblm__Castor_and_Pollux__mainboard transistorfet__computie__k30-SBC \
    antmicro__jetson-nano-baseboard__jetson-nano-baseboard briskspirit__Sisu_SSE-9__Sisu_SSE-9
done
for side in main fix; do
  binary=$MAIN
  [ "$side" = fix ] && binary=$MINE
  tier "expansion-$side" "$binary" -- --tier expansion --jobs 6 --threads 1
done
if [ -s "$OUT/touched.txt" ]; then
  mapfile -t touched < "$OUT/touched.txt"
  for side in main fix; do
    binary=$MAIN
    [ "$side" = fix ] && binary=$MINE
    tier "designer-$side" "$binary" -- --tier designer --budget-scale "$SCALE" --quality --jobs 6 --threads 1 \
      --order peak-desc --only "${touched[@]}"
  done
fi
{
  echo "# dense-route judge ($(date '+%F %H:%M'))"
  echo
  echo "main: $MAIN; the change: $MINE"
  echo
  echo "## cynthion, the designer's placement, copper stripped"
  echo
  cat "$OUT"/route/table.md
  for name in fingerprints expansion designer; do
    [ -e "$OUT/$name-main.log" ] && [ -e "$OUT/$name-fix.log" ] || continue
    echo
    echo "## $name: main (before) against the change (after)"
    echo
    echo '```'
    grep -E "tasks pass|^objectives" "$OUT/$name-main.log" | sed 's/^/main: /' | cut -c1-400
    grep -E "tasks pass|^objectives" "$OUT/$name-fix.log" | sed 's/^/fix:  /' | cut -c1-400
    echo
    "$COMPARE" "$OUT/$name-main.log" "$OUT/$name-fix.log" > "$OUT/diff-$name.txt" 2>&1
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
    if [ "$name" = fingerprints ]; then
      echo
      echo "fingerprint lines that differ (none: identical):"
      echo '```'
      diff <(cd "$OUT"/fingerprints-main && grep -H "fingerprint" */route.log 2>/dev/null) \
           <(cd "$OUT"/fingerprints-fix && grep -H "fingerprint" */route.log 2>/dev/null) | head -20
      echo '```'
    fi
  done
} > "$OUT"/judge.md 2>&1
touch "$OUT"/judge.done
