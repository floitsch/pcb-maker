#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# A queue of arm.sh runs, four side by side:
#   q.sh <queue name> <binary> <modes, quoted> <boards, quoted>
# Writes <scratch>/<queue name>.jobs and, at the end, <queue name>.done.
S=/home/flo/programming/pcb-maker/build/scratch/sides
here=$(cd "$(dirname "$0")" && pwd)
q=$1; B=$2
: > "$S/$q.jobs"
for mode in $3; do for name in $4; do echo "$mode $name" >> "$S/$q.jobs"; done; done
xargs -P4 -L1 sh -c "bash $here/arm.sh \$0 $B \$1 \$0" < "$S/$q.jobs"
echo done > "$S/$q.done"
