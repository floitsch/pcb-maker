#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
# The short check of the via-in-pad package (docs/experiments/via-in-pad.md):
# main against the change in route mode on fixed placements (it repeats
# exactly and does not depend on the load): the expansion tier (46 boards)
# and the designer tier's boards named after the binaries (--quality,
# --order peak-desc, <scale>), 4 x 1 a side. <out>/table.md (table.py)
# holds compare.py's totals and the vias at two-pad parts' pads on each
# side. A stage whose log exists is not run again.
#
#   short_check.sh <out> <scale> <main binary> <changed binary> [designer tier board ...]
set -u
TREE=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$1
SCALE=$2
declare -A BINARY=([main]=$3 [mine]=$4)
shift 4
RUN=$TREE/benchmarks/agent-tasks/run.py
cd "$TREE" || exit 1
mkdir -p "$OUT"
rm -f "$OUT"/.done

stage() { # <name> <side> <run.py arguments>
  local name=$1-0-$2 side=$2
  shift 2
  [ -e "$OUT/$name.log" ] && return
  "$RUN" "$OUT/$name" --binary "${BINARY[$side]}" --jobs 4 --threads 1 "$@" > "$OUT/$name.log.partial" 2> "$OUT/$name.err"
  mv "$OUT/$name.log.partial" "$OUT/$name.log"
}

for side in main mine; do stage expansion $side --tier expansion & done
wait
if [ $# -gt 0 ]; then
  for side in main mine; do
    stage short $side --tier designer --budget-scale "$SCALE" --quality --order peak-desc --only "$@" &
  done
  wait
fi
python3 "$TREE/experiments/via-in-pad/table.py" "$OUT" > "$OUT/table.err" 2>&1
touch "$OUT"/.done
