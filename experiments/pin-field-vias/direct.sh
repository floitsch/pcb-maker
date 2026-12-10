#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
#
# direct.sh <name> <binary> <prepared board dir of a run.py sweep (placed/, router.json)> [threads]: routes it directly
# (no memory ledger queue), cold cache. Extra environment is passed through.
S=/home/flo/programming/pcb-maker/build/scratch/pin-field-vias
w=$S/direct/$1; rm -rf $w; mkdir -p $w
board=$(basename $(ls $3/placed/*.kicad_pcb | head -1) .kicad_pcb)
start=$(date +%s)
RAYON_NUM_THREADS=${4:-1} PCB_MAKER_LEDGER_SHORT=1 PCB_MAKER_CACHE_DIR=$w/cache $2 route-kicad-board $3/placed "$board" $w/route $3/router.json --reference none > $w/route.log 2>&1
echo "exit $? wall $(( $(date +%s) - start ))" > $w/rc
rm -rf $w/cache
