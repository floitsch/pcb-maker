#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# One layout of a project whose outline the tool sizes:
#   lay.sh <tag> <binary> <name> <project> <board id> <factor|default> [threads] [command]
# <factor> sets PCB_PLACER_AREA_FACTOR (the sizing rule's factor, with the
# room's raise as for the default); "default" leaves the binary's own rule.
# LAYOUT names another layout config than the project's (third.json: the
# project's at a third of the budgets, as the schematic tier runs).
# Direct runs: PCB_MAKER_LEDGER_SHORT=1 and a cold cache each.
tag=$1; B=$2; name=$3; proj=$4; id=$5; f=$6; t=${7:-2}; cmd=${8:-layout-kicad-board}
R=/home/flo/programming/pcb-maker/build/scratch/compact-outline/runs/$tag
mkdir -p "$R"; out=$R/$name-$f; rm -rf "$out" "$R/cache-$name-$f"
[ "$f" != default ] && export PCB_PLACER_AREA_FACTOR=$f
s=$(date +%s)
PCB_MAKER_LEDGER_SHORT=1 PCB_MAKER_CACHE_DIR=$R/cache-$name-$f RAYON_NUM_THREADS=$t "$B" "$cmd" "$proj" "$id" "$out" auto "${LAYOUT:-$proj/layout.json}" > "$out.out" 2> "$out.err"
rc=$?
echo "exit: $rc wall_s: $(( $(date +%s) - s ))" > "$out.rc"
rm -rf "$R/cache-$name-$f"
