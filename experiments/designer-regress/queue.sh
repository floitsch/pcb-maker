#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
#
# Beside `six.sh six-r bin/r-revert` (the six boards at the old price): the revert's expansion
# tier (2 jobs), then hdmi-mipi-bridge in route mode with the revert and with the tried rule
# (6 threads each, as experiments/supply-planes/queue_judge2.sh ran it). table.py prints the
# tables. The binaries: bin/r-revert (the product again), bin/x-exclusive
# (exclusive-plane-via.patch on main 61fd0071).
S=/home/flo/programming/pcb-maker/build/scratch/designer-regress
SRC=/home/flo/programming/pcb-maker/build/scratch/supply-planes-2/judge/route
cd /home/flo/programming/pcb-maker
mkdir -p $S/route
rows() { grep -c '^{"name"' "$1" 2> /dev/null || true; }
python3 benchmarks/agent-tasks/run.py $S/exp-r --tier expansion --jobs 2 --threads 1 --binary $S/bin/r-revert > $S/exp-r.log 2>&1
while [ "$(rows $S/six-r.log)" -lt 6 ]; do sleep 20; done
hdmi() { # <side> <binary>
  name=hdmi-$1
  rm -rf $S/route/$name $S/route/$name-src
  cp -r $SRC/hdmi-main-src $S/route/$name-src
  start=$(date +%s)
  (cd $S/route && RAYON_NUM_THREADS=6 $2 route-kicad-board $name-src bridge $name auto --reference none > $name.out 2> $name.err)
  echo "exit $? wall $(( $(date +%s) - start ))" > $S/route/$name.rc
}
hdmi r $S/bin/r-revert
hdmi x $S/bin/x-exclusive
touch $S/queue.done
