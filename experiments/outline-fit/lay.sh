#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# One layout at the default budget: lay.sh <tag> <binary> <name> <project> <board id> [threads]
# into build/scratch/outline-fit/layouts/<tag>/<name> (a cold cache).
tag=$1; B=$2; name=$3; proj=$4; id=$5; t=${6:-2}
R=/home/flo/programming/pcb-maker/build/scratch/outline-fit/layouts/$tag
mkdir -p "$R"; out=$R/$name; rm -rf "$out" "$R/cache-$name"
s=$(date +%s)
PCB_MAKER_CACHE_DIR=$R/cache-$name RAYON_NUM_THREADS=$t "$B" layout-kicad-board "$proj" "$id" "$out" auto "$proj/layout.json" > "$out.out" 2> "$out.err"
echo "exit: $? wall_s: $(( $(date +%s) - s ))" > "$out.rc"
rm -rf "$R/cache-$name"
