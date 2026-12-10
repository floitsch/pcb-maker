#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
#
# tier.sh <name> <binary> <sweep dir of run.py (prepared boards)> <parallel>: every board of the sweep routed directly
# (direct.sh: no ledger queue, one thread each, cold cache), then sum.py prints the counts.
S=/home/flo/programming/pcb-maker/build/scratch/pin-field-vias
one() { # <name> <binary> <board dir>
  src=$3/source; [ -d $src ] || src=$3/placed
  w=$S/direct/$1/$(basename $3); rm -rf $w; mkdir -p $w
  board=$(basename "$(ls $src/*.kicad_pcb | head -1)" .kicad_pcb)
  start=$(date +%s)
  RAYON_NUM_THREADS=1 PCB_MAKER_LEDGER_SHORT=1 PCB_MAKER_CACHE_DIR=$w/cache $2 route-kicad-board $src "$board" $w/route $3/router.json --reference none > $w/route.log 2>&1
  echo "exit $? wall $(( $(date +%s) - start ))" > $w/rc
  rm -rf $w/cache
}
export -f one; export S
ls -d $3/*/ | sed 's|/$||' | xargs -P ${4:-4} -I{} bash -c "one $1 $2 {}"
touch $S/direct/$1.done
