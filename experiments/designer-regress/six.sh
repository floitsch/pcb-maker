#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
#
# six.sh <name> <binary>: the six lost designer boards in route mode.
cd /home/flo/programming/pcb-maker
S=build/scratch/designer-regress
B="ISSUIUC__ISS-PCB__BAGEL-MK1.1-Avocado ohdsp__DSP-ADAU1452__DSP-ADAU1452 tengigabytes__MokyaLora__MokyaLora hackclub__OnBoard__koeg-board-pcb thpoll83__PolyKybd__poly_kybd_split72_left thpoll83__PolyKybd__poly_kybd_split72_right"
rm -rf $S/$1
python3 benchmarks/agent-tasks/run.py $S/$1 --tier designer --quality --jobs 6 --threads 1 --budget-scale 0.542 --binary $2 --only $B > $S/$1.log 2>&1
