#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
#
# The placer judge of experiments/keep-arrangement/judge.sh on a list of
# boards (docs/experiments/courtless-body.md): full layouts of tasks v7
# with the sweep's settings, the two binaries side by side per seed.
#
#   judge.sh <off-binary> <on-binary> <out-dir> <boards-file> [seed...]
#
# <boards-file> has a board's name per line. The runs go to
# <out-dir>/sweep-s<seed>-off and -on, so that
# experiments/keep-arrangement/judge.py <out-dir> --set sweep reads them.
# A run that has its .exit is not run again. Before a seed starts the
# script waits while the 1-minute load is above 20, less than 16 GB are
# available, or the nightly's window is open (from 01:30, a seed takes
# longer than the half hour before it, until
# build/nightly/<today>/summary.md exists, at most until 10:00).
set -euo pipefail

off="$1"; on="$2"; out="$3"; boards="$4"; shift 4
seeds=("$@")
[ ${#seeds[@]} -gt 0 ] || seeds=(1 101 201)
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
mkdir -p "$out"
mapfile -t names < "$boards"

free() {
  local load available minutes summary
  load="$(cut -d' ' -f1 /proc/loadavg)"
  available="$(awk '/^MemAvailable:/ { print int($2 / 1e6) }' /proc/meminfo)"
  minutes=$((10#$(date +%H) * 60 + 10#$(date +%M)))
  summary="$here/build/nightly/$(date +%F)/summary.md"
  if [ "$minutes" -ge "${JUDGE_CLOSE_MINUTES:-90}" ] && [ "$minutes" -lt 600 ] && [ ! -f "$summary" ]; then return 1; fi
  awk -v busy="$load" -v room="$available" 'BEGIN { exit !(busy <= 20 && room >= 16) }'
}

side() {
  local directory="$1" binary="$2" seed="$3" status
  [ -f "$directory.exit" ] && return 0
  set +e
  (cd "$here" && python3 benchmarks/agent-tasks/run.py "$directory" \
    --tasks "$here/benchmarks/agent-tasks/tasks/v7/tasks.json" --quality --order peak-desc --only "${names[@]}" \
    --jobs 3 --threads 2 --binary "$binary" --placer "{\"tuning\": {\"seed\": $seed}}") > "$directory.log" 2> "$directory.err"
  status=$?
  set -e
  echo "$status" > "$directory.exit"
  echo "$(date +%T) $directory: exit $status; $(grep -E 'tasks pass' "$directory.log" | tail -1)"
}

for seed in "${seeds[@]}"; do
  until free; do sleep 60; done
  echo "$(date +%T) seed $seed"
  side "$out/sweep-s$seed-off" "$off" "$seed" &
  sleep 20
  side "$out/sweep-s$seed-on" "$on" "$seed" &
  wait
done
echo "$(date +%T) done"
