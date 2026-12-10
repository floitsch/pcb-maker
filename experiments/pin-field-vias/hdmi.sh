#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
#
# hdmi.sh <name> <binary>: hdmi-mipi-bridge in route mode, 6 threads, as the fourth round's queue.sh ran it.
S=/home/flo/programming/pcb-maker/build/scratch/pin-field-vias
SRC=/home/flo/programming/pcb-maker/build/scratch/supply-planes-2/judge/route
name=hdmi-$1
rm -rf $S/route/$name $S/route/$name-src
cp -r $SRC/hdmi-main-src $S/route/$name-src
start=$(date +%s)
(cd $S/route && RAYON_NUM_THREADS=6 $2 route-kicad-board $name-src bridge $name auto --reference none > $name.out 2> $name.err)
echo "exit $? wall $(( $(date +%s) - start ))" > $S/route/$name.rc
