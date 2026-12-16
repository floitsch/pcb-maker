#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# Runs the command lines of a queue file, at most $2 (default 4) at once
# (each at 2 threads): q.sh <queue-file> [jobs]. A line "END" ends it; a
# number in <queue-file>.jobs replaces [jobs] while it runs.
Q=$1; J=${2:-4}; n=0
while true; do
  total=$(wc -l < "$Q")
  if [ $n -ge "$total" ]; then sleep 5; continue; fi
  line=$(sed -n "$((n+1))p" "$Q")
  [ "$line" = "END" ] && break
  while [ -f "$Q.jobs" ] && J=$(cat "$Q.jobs"); [ "$(jobs -rp | wc -l)" -ge "$J" ]; do sleep 3; done
  while [ "$(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo)" -lt 16 ]; do sleep 60; done
  echo "$(date +%T) start: $line" >> "$Q.log"
  ( bash -c "$line"; echo "$(date +%T) end: $line" >> "$Q.log" ) &
  n=$((n+1)); sleep 1
done
wait
echo "$(date +%T) queue done" >> "$Q.log"
