#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# One layout on the pinned compact size at the compact attempt's budget
# (500 s of work), a cold cache, 2 threads:
#   arm.sh <tag> <binary> <name> [mode]
# <mode> sets PCB_SIDES_MODE of the measurement binary (front: the tool
# moves no part; least: only the area over the room's target moves).
tag=$1; B=$2; name=$3; mode=${4:-}
S=/home/flo/programming/pcb-maker/build/scratch/sides
R=$S/runs/$tag; mkdir -p "$R"; out=$R/$name; rm -rf "$out" "$R/cache-$name"
proj=$(python3 -c "import json,sys; print(json.load(open('$S/pinned.json'))['$name']['project'])")
id=$(python3 -c "import json,sys; print(json.load(open('$S/pinned.json'))['$name']['board_id'])")
[ -n "$mode" ] && export PCB_SIDES_MODE=$mode
s=$(date +%s)
PCB_MAKER_CACHE_DIR=$R/cache-$name RAYON_NUM_THREADS=2 "$B" layout-kicad-board "$proj" "$id" "$out" auto "$S/third.json" > "$out.out" 2> "$out.err"
echo "exit: $? wall_s: $(( $(date +%s) - s ))" > "$out.rc"
rm -rf "$R/cache-$name"
