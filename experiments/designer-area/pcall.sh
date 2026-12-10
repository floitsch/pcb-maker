#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# The place checks of the eight boards on paths A and C, 4 at a time at 2 threads: pcall.sh <tag> <binary>
S=$(dirname $0)
printf '%s\n' "upduino c" "bp6 c" "duel a" "nrfmicro a" "upduino a" "bp6 a" "nrfmicro c" "otterpill c" "xesc a" "irtoy c" "xesc c" "otterpill a" "irtoy a" "diybms a" "diybms c" | xargs -P 4 -L 1 bash -c 'bash '$S'/pc.sh '$1' '$2' $0 $1'
echo done > /home/flo/programming/pcb-maker/build/scratch/designer-area/runs/$1/DONE
