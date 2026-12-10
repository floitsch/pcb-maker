#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# One layout: lay.sh <tag> <binary> <board> <path> [threads]   (PROJ overrides the project directory)
tag=$1; B=$2; b=$3; p=$4; t=${5:-2}
W=/home/flo/programming/pcb-maker/build/scratch/trial-1210/work
R=/home/flo/programming/pcb-maker/build/scratch/designer-area/runs/$tag
declare -A ID=([nrfmicro]=nrfmicro [irtoy]=bp5-ir-toy-v3-rev3 [otterpill]=OtterPill [diybms]=ControllerCircuit [upduino]=UPduino_v3.01 [xesc]=xESC2 [bp6]=6-REV2b [duel]="RP2350 Duel")
proj=${PROJ:-$W/$b/$p/proj}
mkdir -p $R; out=$R/$b-$p-layout; rm -rf $out
s=$(date +%s)
PCB_MAKER_LEDGER_SHORT=1 PCB_MAKER_CACHE_DIR=$R/cache-$b-$p-layout RAYON_NUM_THREADS=$t "$B" layout-kicad-board "$proj" "${ID[$b]:-$b}" $out auto "$proj/layout.json" > $out.out 2> $out.err
rc=$?
echo "exit: $rc wall_s: $(( $(date +%s) - s ))" > $out.rc
