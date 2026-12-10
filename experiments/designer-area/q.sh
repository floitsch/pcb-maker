#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# Runs the command lines of a queue file, at most $2 (default 4) of this
# package's runs at once (each at 2 threads): q.sh <queue-file> [jobs]
# Lines may be appended while it runs; a line "END" ends it.
Q=$1; J=${2:-4}; n=0
mine() { pgrep -f "designer-area/(bin|runs)" -c -x pcb-maker 2>/dev/null || pgrep -fc "designer-area/bin/pcb-maker[^ ]* (place|layout|route)-kicad-board"; }
while true; do
  total=$(wc -l < $Q)
  if [ $n -ge $total ]; then sleep 5; continue; fi
  line=$(sed -n "$((n+1))p" $Q)
  [ "$line" = "END" ] && break
  while [ "$(pgrep -fc 'designer-area/bin/pcb-maker[^ ]* (place|layout|route)-kicad-board')" -ge $J ]; do sleep 5; done
  echo "$(date +%T) start: $line" >> $Q.log
  ( bash -c "$line"; echo "$(date +%T) end: $line" >> $Q.log ) &
  n=$((n+1)); sleep 2
done
wait
echo "$(date +%T) queue done" >> $Q.log
