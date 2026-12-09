#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
# The pooled judge of the supply-planes change (docs/experiments/supply-planes.md,
# "The third round"): a strict pass of one run is not stable (0.1 % of the
# bend cost loses main six of ten passes on the boards the second judge
# lost), so main and the change are each run under the same two null
# perturbations (tuning.bend_cost 0.1001 and 0.0999, written into copies of
# the tiers' task files) and pooled with the unperturbed runs of the second
# judge. Expansion tier (4 x 1 a side) and the designer tier's boards of
# <designer tasks> (4 x 1 a side, --quality, <scale>), two sides at once: 8
# threads. <out>/judge.md is rewritten after every stage, <out>/judge.done at
# the end. Nothing starts from 01:30 (the designer tier: from 22:15) until
# the night's summary exists, nor while the nightly runs or under 16 GB free.
#
#   queue_pooled.sh <out> <scale> <designer tasks> <second judge's directory> <main binary> <changed binary>
set -u
ROOT=/home/flo/programming/pcb-maker
TREE=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$1
SCALE=$2
DESIGNER=$3
BASE=$4
declare -A BINARY=([main]=$5 [mine]=$6)
RUN=$TREE/benchmarks/agent-tasks/run.py
COMPARE=$TREE/benchmarks/agent-tasks/compare.py
cd "$TREE" || exit 1
mkdir -p "$OUT"
rm -f "$OUT"/judge.done

for spec in "up 0.1001" "down 0.0999"; do
  set -- $spec
  for tier in designer expansion; do
    source=$TREE/benchmarks/agent-tasks/tasks/v7/tasks.json
    [ $tier = expansion ] && source=$TREE/benchmarks/agent-tasks/expansion-tasks.json
    python3 -I - "$source" "$OUT/$tier-tasks-$1.json" "$2" <<'PY'
import json, sys
tasks = json.load(open(sys.argv[1]))
for task in tasks["tasks"] if isinstance(tasks, dict) else tasks:
    task.setdefault("router", {}).setdefault("tuning", {})["bend_cost"] = float(sys.argv[3])
json.dump(tasks, open(sys.argv[2], "w"))
PY
  done
done

wait_quiet() {
  local from=${1:-0130}
  while :; do
    now=$(date +%H%M)
    mem=$(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo)
    if [ "$from" != 0130 ] && [ "$now" -ge "$from" ]; then sleep 60; continue; fi
    if [ "$now" -ge 0130 ] && [ "$now" -lt 0900 ] && [ ! -e "$ROOT/build/nightly/$(date +%F)/summary.md" ]; then sleep 60; continue; fi
    if pgrep -f 'scripts/nightly\.sh' > /dev/null; then sleep 60; continue; fi
    if [ "$mem" -ge 16 ]; then return; fi
    sleep 60
  done
}

tier() { # <tier> <tag> <side>
  local name=$1-$2-$3
  [ -e "$OUT/$name.log" ] && return
  if [ "$1" = designer ]; then
    wait_quiet 2215
    mapfile -t touched < "$DESIGNER"
    "$RUN" "$OUT/$name" --binary "${BINARY[$3]}" --tier designer --tasks "$OUT/designer-tasks-$2.json" --budget-scale "$SCALE" \
      --quality --jobs 4 --threads 1 --order peak-desc --only "${touched[@]}" > "$OUT/$name.log.partial" 2> "$OUT/$name.err"
  else
    wait_quiet
    "$RUN" "$OUT/$name" --binary "${BINARY[$3]}" --tier expansion --tasks "$OUT/expansion-tasks-$2.json" --jobs 4 --threads 1 \
      > "$OUT/$name.log.partial" 2> "$OUT/$name.err"
  fi
  mv "$OUT/$name.log.partial" "$OUT/$name.log"
}

report() {
  {
    echo "# supply-planes, the pooled judge ($(date '+%F %H:%M'))"
    echo
    echo "main: ${BINARY[main]}; mine: ${BINARY[mine]}. Per tier: main (before) against mine (after) under each perturbation (0: the second judge's runs, unperturbed; up, down: tuning.bend_cost 0.1001, 0.0999 on both sides), compare.py's totals over the boards in both; then the three pooled. Stages still running are missing."
    for name in expansion designer; do
      echo
      echo "## $name"
      echo
      echo '```'
      for tag in 0 up down; do
        before=$OUT/$name-$tag-main.log
        after=$OUT/$name-$tag-mine.log
        [ $tag = 0 ] && before=$BASE/$name-main.log && after=$BASE/$name-mine.log
        [ -e "$before" ] && [ -e "$after" ] || continue
        "$COMPARE" "$before" "$after" > "$OUT/diff-$name-$tag.txt" 2>&1
        echo "$tag: $(grep -E 'boards in both' "$OUT/diff-$name-$tag.txt")"
        grep -E '^(before|after) *: unconnected' "$OUT/diff-$name-$tag.txt" | cut -c1-80 | sed "s/^/$tag: /"
      done
      python3 -I - "$OUT"/diff-$name-*.txt <<'PY'
import re, sys
total = [0] * 6
runs = 0
for path in sys.argv[1:]:
    for line in open(path):
        found = re.search(r"unconnected (\d+) -> (\d+); passes (\d+) -> (\d+) \(strict (\d+) -> (\d+)\)", line)
        if found and "boards in both" in line:
            total = [a + int(b) for a, b in zip(total, found.groups())]
            runs += 1
print(f"pooled over {runs} runs a side: unconnected {total[0]} -> {total[1]}; passes {total[2]} -> {total[3]} (strict {total[4]} -> {total[5]})")
PY
      echo '```'
    done
  } > "$OUT"/judge.md 2>&1
}

for name in expansion designer; do
  for tag in up down; do
    tier $name $tag main &
    tier $name $tag mine &
    wait
    report
  done
done
touch "$OUT"/judge.done
