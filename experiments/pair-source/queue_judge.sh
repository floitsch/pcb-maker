#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
# The judge of the pair-source package (docs/experiments/pair-source.md):
# main against the branch with the links behind series parts
# (pair-source-links), at most 6 threads (3 runs of 2).
#   1. layouts of the tester's board with main, pairs requested, placer
#      seeds 1, 101, 201, on three variants of the import: `swap` (the
#      FPGA's pair pins exchanged), `keep` (a keepout in front of the
#      socket's pair pins), `keepswap` (both). The import as it is was
#      laid out before (<scratch>/base/dp-s<seed>).
#   2. route mode on fixed placements, both sides: the placements of the
#      layouts of the import as it is, of `swap` and of `keepswap`.
#   3. route mode, both sides: Sisu_SSE-9 (the designer tier's route),
#      eis and hdmi-mipi-bridge on stored placements, pairs requested.
#   4. the short tier, both sides, and whether the result boards are the
#      same files (no board of it requests pairs).
# A run whose <name>.exit exists is not run again. <out>/table.md is
# rewritten after every stage; <out>/.done at the end.
# Nothing starts from 01:30 until the night's summary exists (the short
# tier: nor from 22:15), nor while the nightly runs or less than 16 GB
# are free.
#
#   queue_judge.sh <out> <links binary>
set -u
ROOT=/home/flo/programming/pcb-maker
TREE=$(cd "$(dirname "$0")/../.." && pwd)
HERE=$TREE/experiments/pair-source
S=$ROOT/build/scratch/pair-source
P=$ROOT/build/scratch/pair-placement
L=$ROOT/build/scratch/pair-links
T30=$ROOT/build/scratch/trial-1130
OUT=$1
declare -A BINARY=([main]=$ROOT/build/bin/pcb-maker-main-aa16a857 [links]=$2)
SEEDS="1 101 201"
rm -f "$OUT"/.done
mkdir -p "$OUT"/layout "$OUT"/route "$OUT"/tier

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

one() { # <out directory> <working directory> <binary> <arguments...>: one run of 2 threads
  local out=$1 cwd=$2 binary=$3
  shift 3
  [ -e "$out.exit" ] && return
  wait_quiet
  rm -rf "$out"
  (cd "$cwd" && RAYON_NUM_THREADS=2 "$binary" "$@" > "$out.log" 2>&1)
  echo $? > "$out.exit"
}

RUNNING=0
spawn() { # as `one`, three at a time
  one "$@" &
  RUNNING=$((RUNNING + 1))
  if [ $RUNNING -ge 3 ]; then wait; RUNNING=0; fi
}
drain() { wait; RUNNING=0; python3 -I "$HERE"/collect.py "$OUT" > "$OUT"/table.md.new 2> "$OUT"/collect.err && mv "$OUT"/table.md.new "$OUT"/table.md; }

# The package's own layouts of the import as it is have to be through.
for seed in $SEEDS; do while [ ! -e "$S/base/dp-s$seed.exit" ]; do sleep 30; done; done

# 1. Layouts of the variants, main.
for variant in swap keepswap keep; do
  for seed in $SEEDS; do
    spawn "$OUT/layout/$variant-main-s$seed" "$S" "${BINARY[main]}" layout-kicad-board "$S/$variant/import" fructus \
      "$OUT/layout/$variant-main-s$seed" "$S/router-dp.json" "$S/$variant/import/layout.json" --placement-seed "$seed"
  done
  drain
done

# 2. Route mode on the layouts' placements, both sides.
for variant in base swap keepswap; do
  for seed in $SEEDS; do
    placed=$OUT/layout/$variant-main-s$seed/placed
    [ $variant = base ] && placed=$S/base/dp-s$seed/placed
    [ -d "$placed" ] || continue
    for side in main links; do
      spawn "$OUT/route/$variant-s$seed-$side" "$S" "${BINARY[$side]}" route-kicad-board "$placed" fructus \
        "$OUT/route/$variant-s$seed-$side" "$S/router-dp.json" --reference none
    done
  done
  drain
done

# 3. The other boards with pairs, route mode, both sides.
for side in main links; do
  spawn "$OUT/route/sisu-$side" "$P/sisu" "${BINARY[$side]}" route-kicad-board placed Sisu_SSE-9 "$OUT/route/sisu-$side" router.json --reference none
  spawn "$OUT/route/eis-$side" "$S" "${BINARY[$side]}" route-kicad-board "$L/trials/eis-br-s1/placed" eis "$OUT/route/eis-$side" "$T30/cfg/router-diffpairs.json" --reference none
  spawn "$OUT/route/hdmi-$side" "$S" "${BINARY[$side]}" route-kicad-board "$L/trials/hdmi-br-s1/placed" bridge "$OUT/route/hdmi-$side" "$P/trials/router-dp.json" --reference none
done
drain

# 4. The short tier, both sides one after the other (3 x 2), and the identity of its boards.
for side in main links; do
  [ -e "$OUT/tier/short-$side.log" ] && continue
  wait_quiet 2215
  (cd "$TREE" && python3 benchmarks/agent-tasks/run.py "$OUT/tier/short-$side" --tier short --jobs 3 --threads 2 --binary "${BINARY[$side]}" \
    > "$OUT/tier/short-$side.log.partial" 2> "$OUT/tier/short-$side.err")
  mv "$OUT/tier/short-$side.log.partial" "$OUT/tier/short-$side.log"
done
drain
touch "$OUT"/.done
