#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
#
# The judge of the side-assign package (docs/experiments/side-assign.md):
# main's binary against the branch's, at the binaries' own work rates
# (results do not depend on the load since 2026-12-04).
#
#   1. identity: place checks of tasks with the designer's sides (the short
#      tier, the 12 two-sided boards, byrantech power): the placed boards
#      compared byte by byte;
#   2. schematic: cynthion from the schematic on defaults (the outline sized
#      by the tool);
#   3. free: the 14 free-sides tasks (free-sides.json, run.py --free-sides)
#      at the placer seeds 1, 101 and 201;
#   4. alt (with SIDE_ASSIGN_ALT, a third binary: the branch with
#      least-move.patch): the free-sides tasks on which the tool moves
#      parts, at the same seeds;
#   5. sized: the from-schematic projects whose outline the tool sizes
#      (build/scratch/sized-outline/boards.txt and proj/): a place check
#      and layouts at the placer seeds 1, 101 and 201 per binary.
#
# Writes table.md after every unit (table.py) and touches .done at the end.
# Nothing starts from 22:15 until the night's summary.md exists, nor while
# the nightly runs; whatever still runs at 01:30 is killed and its unit
# runs again afterwards (the watch at the end). At most 10 threads.
#
#   judge.sh                     the whole queue
#   judge.sh one <kind> <args>   one unit (the queue calls itself)
set -u
ROOT=/home/flo/programming/pcb-maker
S=${SIDE_ASSIGN_SCRATCH:-$ROOT/build/scratch/side-assign-3}
OUT=${SIDE_ASSIGN_OUT:-$S/judge}
MAIN=${SIDE_ASSIGN_MAIN:-$ROOT/build/bin/pcb-maker-main-9e43def3}
MINE=${SIDE_ASSIGN_BINARY:-$S/bin/pcb-maker-side-assign}
SIZED=$ROOT/build/scratch/sized-outline
ALT=${SIDE_ASSIGN_ALT:-}
export SIDE_ASSIGN_MAIN=$MAIN SIDE_ASSIGN_BINARY=$MINE SIDE_ASSIGN_ALT=$ALT
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
TASKS=$REPO/benchmarks/agent-tasks/tasks/v7/tasks.json
unset PCB_WORK_RATE

quiet() {
  while :; do
    now=$((10#$(date +%H%M)))
    if pgrep -f 'scripts/nightly\.sh' > /dev/null; then sleep 120; continue; fi
    if [ "$now" -ge 2215 ]; then sleep 120; continue; fi
    if [ "$now" -lt 1000 ] && [ ! -e "$ROOT/build/nightly/$(date +%F)/summary.md" ]; then
      sleep 120; continue
    fi
    # The package rules' memory floor and load ceiling (this judge's own
    # 10 threads are below it).
    if [ "$(awk '/MemAvailable/ {print int($2 / 1048576)}' /proc/meminfo)" -lt 16 ]; then sleep 60; continue; fi
    if [ "$(awk '{print int($1)}' /proc/loadavg)" -gt "${SIDE_ASSIGN_MAX_LOAD:-24}" ]; then sleep 60; continue; fi
    break
  done
}

binary() { case $1 in main) echo "$MAIN" ;; alt) echo "$ALT" ;; *) echo "$MINE" ;; esac; }

one() {
  kind=$1; shift
  case $kind in
    identity) # <task>
      dir=$OUT/identity/$1
      [ -e "$dir/done" ] && return
      quiet
      rm -rf "$dir"; mkdir -p "$OUT/identity"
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
      RAYON_NUM_THREADS=5 "$(binary "$1")" layout-kicad-board "$dir-project" cynthion "$dir" auto "$dir-project/layout.json" \
        > "$dir.log" 2> "$dir.err"
      echo "exit $?" > "$dir.done"
      ;;
    free) # <main|mine|alt> <seed> <task>
      dir=$OUT/free/$1-s$2/$3
      [ -e "$dir/results.json" ] && return
      quiet
      rm -rf "$dir"; mkdir -p "$OUT/free/$1-s$2"
      python3 "$REPO/benchmarks/agent-tasks/run.py" "$dir" --tasks "$HERE/free-sides.json" --only "$3" \
        --binary "$(binary "$1")" --free-sides "$MINE" --placer "{\"tuning\": {\"seed\": $2}}" \
        --jobs 1 --threads 2 > "$dir.log" 2>&1
      ;;
    sized-place) # <main|mine> <directory> <board id, may hold a space>
      dir=$OUT/sized/place-$1/$2
      [ -e "$dir.done" ] && return
      quiet
      rm -rf "$dir"; mkdir -p "$OUT/sized/place-$1"
      RAYON_NUM_THREADS=2 PCB_PLACER_WORK_SECONDS=20 "$(binary "$1")" place-kicad-board "$SIZED/proj/$2" "${*:3}" "$dir" \
        "$SIZED/proj/$2/layout.json" > "$dir.log" 2> "$dir.err"
      echo "exit $?" > "$dir.done"
      ;;
    sized) # <main|mine> <seed> <directory> <board id>
      dir=$OUT/sized/$1-s$2/$3
      [ -e "$dir.done" ] && return
      quiet
      rm -rf "$dir"; mkdir -p "$OUT/sized/$1-s$2"
      RAYON_NUM_THREADS=2 "$(binary "$1")" layout-kicad-board "$SIZED/proj/$3" "${*:4}" "$dir" auto \
        "$SIZED/proj/$3/layout.json" --placement-seed "$2" > "$dir.log" 2> "$dir.err"
      echo "exit $?" > "$dir.done"
      ;;
    fixed) # <task>: main on a task of free-sides.json with its sides as they are (pico-ice's reference)
      dir=$OUT/fixed/$1
      [ -e "$dir/results.json" ] && return
      quiet
      rm -rf "$dir"; mkdir -p "$OUT/fixed"
      python3 "$REPO/benchmarks/agent-tasks/run.py" "$dir" --tasks "$HERE/free-sides.json" --only "$1" \
        --binary "$MAIN" --jobs 1 --threads 2 > "$dir.log" 2>&1
      ;;
  esac
  python3 "$HERE/table.py" "$OUT" > "$OUT/table.md.$$" 2> "$OUT/table.err" && mv "$OUT/table.md.$$" "$OUT/table.md"
}

if [ "${1:-}" = one ]; then shift; one "$@"; exit; fi

mkdir -p "$OUT"
names() { python3 -c "
import json, sys
print('\n'.join(task['name'] for task in json.load(open(sys.argv[1]))['tasks']))" "$1"; }
queue() {
  {
    python3 -c "
import json
print('\n'.join(json.load(open('$REPO/benchmarks/agent-tasks/short.json'))['boards']))"
    names "$HERE/free-sides.json" | grep -v -e '^cynthion$' -e '^pico-ice$'
    echo byrantech__laptop__power
  } | sort -u | sed 's/^/identity /' | xargs -P 6 -L 1 "$0" one
  {
    while read -r directory board; do
      echo "sized-place mine $directory $board"
      echo "sized-place main $directory $board"
    done < "$SIZED/boards.txt"
  } | xargs -P 5 -d '\n' -n 1 sh -c 'exec "$0" one $1' "$0"
  "$0" one schematic mine &
  "$0" one schematic main &
  wait
  {
    echo "fixed pico-ice"
    for seed in 1 101 201; do
      for task in $(names "$HERE/free-sides.json"); do
        echo "free mine $seed $task"
        echo "free main $seed $task"
      done
    done
    if [ -n "$ALT" ]; then
      for seed in 1 101 201; do
        for task in $(names "$HERE/free-sides.json" | grep -v -e jetson-nano -e Sisu_SSE -e poly_kb_molecule); do
          echo "free alt $seed $task"
        done
      done
    fi
    for seed in 1 101 201; do
      while read -r directory board; do
        echo "sized mine $seed $directory $board"
        echo "sized main $seed $directory $board"
      done < "$SIZED/boards.txt"
    done
  } | xargs -P 5 -d '\n' -n 1 sh -c 'exec "$0" one $1' "$0"
}
if [ "${1:-}" = queue ]; then queue; exit; fi
# The watch: the queue runs as a process group of its own; at 01:30 the
# group is killed (a unit without its marker runs again) and the queue
# starts over once the night's summary.md exists.
while :; do
  setsid "$0" queue &
  pass=$!
  stopped=
  while kill -0 $pass 2> /dev/null; do
    now=$((10#$(date +%H%M)))
    if [ "$now" -ge 130 ] && [ "$now" -lt 1000 ] && [ ! -e "$ROOT/build/nightly/$(date +%F)/summary.md" ]; then
      stopped=1
      kill -TERM -- -$pass 2> /dev/null
      sleep 5
      kill -KILL -- -$pass 2> /dev/null
      break
    fi
    sleep 30
  done
  wait $pass 2> /dev/null
  [ -z "$stopped" ] && break
  while [ ! -e "$ROOT/build/nightly/$(date +%F)/summary.md" ] && [ $((10#$(date +%H%M))) -lt 1000 ]; do sleep 120; done
  while pgrep -f 'scripts/nightly\.sh' > /dev/null; do sleep 120; done
done
python3 "$HERE/table.py" "$OUT" > "$OUT/table.md"
touch "$OUT/.done"
