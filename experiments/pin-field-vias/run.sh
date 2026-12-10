#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
#
# The runs of the pin-field-vias package (docs/experiments/supply-planes.md, "The fifth
# round"), one each: run.sh <binary>. The six designer boards (the fourth round's six.sh,
# scale 0.542, 6 x 1), the expansion tier in route mode with the binary and with main's
# (2 x 1), hdmi-mipi-bridge in route mode (6 threads, as the fourth round's queue.sh), the
# short tier in route mode on the night's placements with both (6 x 1). table.py prints the
# tables.
S=/home/flo/programming/pcb-maker/build/scratch/pin-field-vias
MAIN=/home/flo/programming/pcb-maker/build/bin/pcb-maker-main-eb8263e5
SRC=/home/flo/programming/pcb-maker/build/scratch/supply-planes-2/judge/route
NIGHT=/home/flo/programming/pcb-maker/build/nightly/2026-12-10/short
cd /home/flo/programming/pcb-maker
mkdir -p $S/route
bash experiments/designer-regress/six.sh six-pf2 $1 &
python3 benchmarks/agent-tasks/run.py $S/exp-pf2 --tier expansion --jobs 2 --threads 1 --binary $1 > $S/exp-pf2.log 2>&1
python3 benchmarks/agent-tasks/run.py $S/exp-main --tier expansion --jobs 2 --threads 1 --binary $MAIN > $S/exp-main.log 2>&1
wait
name=hdmi-pf2
rm -rf $S/route/$name $S/route/$name-src
cp -r $SRC/hdmi-main-src $S/route/$name-src
start=$(date +%s)
(cd $S/route && RAYON_NUM_THREADS=6 $1 route-kicad-board $name-src bridge $name auto --reference none > $name.out 2> $name.err)
echo "exit $? wall $(( $(date +%s) - start ))" > $S/route/$name.rc
python3 benchmarks/agent-tasks/run.py $S/short-main --tier short --route-from $NIGHT --jobs 3 --threads 1 --binary $MAIN > $S/short-main.log 2>&1 &
python3 benchmarks/agent-tasks/run.py $S/short-pf2 --tier short --route-from $NIGHT --jobs 3 --threads 1 --binary $1 > $S/short-pf2.log 2>&1
wait
