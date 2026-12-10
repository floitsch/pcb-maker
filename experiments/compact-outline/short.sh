#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# One short-tier board laid out directly from the night's prepared input
# (build/nightly/<date>/short/<task>: source, router.json, layout.json at
# a third of the budget), without run.py's memory ledger:
#   short.sh <tag> <binary> <task> [threads]
tag=$1; B=$2; task=$3; t=${4:-2}
N=${NIGHT:-/home/flo/programming/pcb-maker/build/nightly/2026-12-10/short}
R=/home/flo/programming/pcb-maker/build/scratch/compact-outline/short/$tag
mkdir -p $R; out=$R/$task; rm -rf $out $out.cache
id=$(basename "$(ls $N/$task/source/*.kicad_pcb | head -1)" .kicad_pcb)
router=auto; [ -f $N/$task/router.json ] && router=$N/$task/router.json
s=$(date +%s)
PCB_MAKER_LEDGER_SHORT=1 PCB_MAKER_CACHE_DIR=$out.cache RAYON_NUM_THREADS=$t "$B" layout-kicad-board "$N/$task/source" "$id" $out "$router" "$N/$task/layout.json" > $out.out 2> $out.err
echo "exit: $? wall_s: $(( $(date +%s) - s ))" > $out.rc
rm -rf $out.cache
