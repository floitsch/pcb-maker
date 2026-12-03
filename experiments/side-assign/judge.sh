#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
#
# The judge of the side-assign package (docs/experiments/side-assign.md):
# main's binary against the branch's, at pinned work rates.
#
#   1. identity: place checks of tasks with the designer's sides (the short
#      tier, the 12 two-sided boards, byrantech power): the placed boards
#      compared byte by byte;
#   2. schematic: cynthion from the schematic on defaults (the outline sized
#      by the tool);
#   3. free: the 14 free-sides tasks (free-sides.json, run.py --free-sides)
#      at the placer seeds 1, 101 and 201.
#
# Writes table.md after every unit (table.py) and touches .done at the end.
# Nothing starts from 00:45 until the night's summary.md exists, nor while
# the nightly runs. At most 6 threads.
#
#   judge.sh                     the whole queue
#   judge.sh one <kind> <args>   one unit (the queue calls itself)
set -u
ROOT=/home/flo/programming/pcb-maker
S=$ROOT/build/scratch/side-assign
OUT=${SIDE_ASSIGN_OUT:-$S/judge}
MAIN=$ROOT/build/bin/pcb-maker-main-a66acf9a
MINE=${SIDE_ASSIGN_BINARY:-$S/bin/pcb-maker-side-assign}
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
TASKS=$REPO/benchmarks/agent-tasks/tasks/v7/tasks.json
export PCB_WORK_RATE=3.15e6,150e6

quiet() {
  while :; do
    now=$((10#$(date +%H%M)))
    if pgrep -f 'scripts/nightly\.sh' > /dev/null; then sleep 120; continue; fi
    if [ "$now" -ge 45 ] && [ "$now" -lt 1000 ] && [ ! -e "$ROOT/build/nightly/$(date +%F)/summary.md" ]; then
      sleep 120; continue
    fi
    # The package rules' memory floor.
    if [ "$(awk '/MemAvailable/ {print int($2 / 1048576)}' /proc/meminfo)" -lt 16 ]; then sleep 60; continue; fi
    break
  done
}

binary() { if [ "$1" = main ]; then echo "$MAIN"; else echo "$MINE"; fi; }

one() {
  kind=$1; shift
  case $kind in
    identity) # <task>
      dir=$OUT/identity/$1
      [ -e "$dir/done" ] && return
      quiet
      mkdir -p "$OUT/identity"
      board=$(python3 "$HERE/prepare_task.py" "$TASKS" "$1" "$dir/project" --binary "$MAIN" \
        | python3 -c 'import json,sys; print(json.load(sys.stdin)["board_id"])') || return
      for name in main mine; do
        RAYON_NUM_THREADS=1 "$(binary $name)" place-kicad-board "$dir/project" "$board" "$dir/$name" "$dir/project/layout.json" \
          > "$dir/$name.log" 2> "$dir/$name.err"
        echo "exit $?" >> "$dir/$name.log"
      done
      if cmp -s "$dir/main/$board.kicad_pcb" "$dir/mine/$board.kicad_pcb"; then echo identical; else echo different; fi > "$dir/done"
      ;;
    schematic) # <main|mine>
      dir=$OUT/schematic/$1
      [ -e "$dir.done" ] && return
      quiet
      rm -rf "$dir" "$dir-project"; mkdir -p "$OUT/schematic"
      cp -r "$ROOT/build/scratch/trial-1203/t1/work" "$dir-project"
      RAYON_NUM_THREADS=6 "$(binary "$1")" layout-kicad-board "$dir-project" cynthion "$dir" auto "$dir-project/layout.json" \
        > "$dir.log" 2> "$dir.err"
      echo "exit $?" > "$dir.done"
      ;;
    free) # <main|mine> <seed> <task>
      dir=$OUT/free/$1-s$2/$3
      [ -e "$dir/results.json" ] && return
      quiet
      mkdir -p "$OUT/free/$1-s$2"
      python3 "$REPO/benchmarks/agent-tasks/run.py" "$dir" --tasks "$HERE/free-sides.json" --only "$3" \
        --binary "$(binary "$1")" --free-sides "$MINE" --placer "{\"tuning\": {\"seed\": $2}}" \
        --work-rate 3.15e6,150e6 --jobs 1 --threads 2 > "$dir.log" 2>&1
      ;;
    fixed) # <task>: main on a task of free-sides.json with its sides as they are (pico-ice's reference)
      dir=$OUT/fixed/$1
      [ -e "$dir/results.json" ] && return
      quiet
      mkdir -p "$OUT/fixed"
      python3 "$REPO/benchmarks/agent-tasks/run.py" "$dir" --tasks "$HERE/free-sides.json" --only "$1" \
        --binary "$MAIN" --work-rate 3.15e6,150e6 --jobs 1 --threads 2 > "$dir.log" 2>&1
      ;;
  esac
  python3 "$HERE/table.py" "$OUT" > "$OUT/table.md.$$" 2> "$OUT/table.err" && mv "$OUT/table.md.$$" "$OUT/table.md"
}

if [ "${1:-}" = one ]; then shift; one "$@"; exit; fi

mkdir -p "$OUT"
names() { python3 -c "
import json, sys
print('\n'.join(task['name'] for task in json.load(open(sys.argv[1]))['tasks']))" "$1"; }
{
  python3 -c "
import json
print('\n'.join(json.load(open('$REPO/benchmarks/agent-tasks/short.json'))['boards']))"
  names "$HERE/free-sides.json" | grep -v -e '^cynthion$' -e '^pico-ice$'
  echo byrantech__laptop__power
} | sort -u | sed 's/^/identity /' | xargs -P 6 -L 1 "$0" one
"$0" one schematic mine
"$0" one schematic main
{
  echo "fixed pico-ice"
  for seed in 1 101 201; do
    for task in $(names "$HERE/free-sides.json"); do
      echo "free mine $seed $task"
      echo "free main $seed $task"
    done
  done
} | xargs -P 3 -L 1 "$0" one
python3 "$HERE/table.py" "$OUT" > "$OUT/table.md"
touch "$OUT/.done"
