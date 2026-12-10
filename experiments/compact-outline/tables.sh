#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# Writes the tables of every tag of runs to <scratch>/tables.md, again
# every minute while the queue runs: tables.sh [once]
S=/home/flo/programming/pcb-maker/build/scratch/compact-outline
E=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
while true; do
  { for tag in $(ls "$S/runs"); do echo "## $tag"; echo; python3 "$E/table.py" "$S" "$tag"; echo; done
    echo "written $(date +%T); queue: $(grep -c start "$S/third.q.log" 2>/dev/null) of $(wc -l < "$S/third.q") started"; } > "$S/tables.md.tmp" 2>&1
  mv "$S/tables.md.tmp" "$S/tables.md"
  [ "${1:-}" = once ] && break
  sleep 60
done
