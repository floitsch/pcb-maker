#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# The area census of the 14 boards: census.sh <binary> <out-dir>
B=$1; O=$2; mkdir -p $O
W=/home/flo/programming/pcb-maker/build/scratch/trial-1210/work
G=/home/flo/programming/pcb-maker/benchmarks/real/external/github
for b in nrfmicro irtoy otterpill diybms upduino xesc bp6 duel; do
  f=$(ls $W/$b/designer/*.kicad_pcb | head -1); id=$(basename "$f" .kicad_pcb)
  $B area-kicad-board "$W/$b/designer" "$id" $O/$b.json >/dev/null 2>$O/$b.err
done
run() { $B area-kicad-board "$G/$2" "$3" $O/$1.json >/dev/null 2>$O/$1.err; }
run 1337 0xCB-dev__0xCB-1337__1337-v4.0 1337-v4.0
run cabletester CDFER__Business-Cards__USB_Cable_Tester__PCB "USB Cable Tester"
run spelltome bitshiftcrazy__spell_tome__spell_tome_bottom spell_tome_bottom
run urchin duckyb__urchin__main main
run eternal duckyb__eternal-keypad__eternal-keypad eternal-keypad
run openfc OpenDrone-hw__OpenFC-Lite__OpenFC OpenFC
