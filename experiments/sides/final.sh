#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# The 22 boards of the compact-outline comparison with one binary, as
# experiments/compact-outline/lay.sh runs them (the default budget, 2
# threads, a cold cache each), four side by side, the largest first:
#   final.sh <tag> <binary>
# The layouts land in build/scratch/compact-outline/runs/<tag>, the queue
# and its log in build/scratch/sides/<tag>.q; compare with
# experiments/compact-outline/compare.py and census.py here.
C=/home/flo/programming/pcb-maker/build/scratch/compact-outline
S=/home/flo/programming/pcb-maker/build/scratch/sides
here=$(cd "$(dirname "$0")" && pwd)
python3 - "$C/all.json" "$here/../compact-outline/lay.sh" "$1" "$2" > "$S/$1.q" <<'PY'
import json, shlex, sys
boards = json.load(open(sys.argv[1]))
for name, facts in sorted(boards.items(), key=lambda item: -item[1]["parts"]):
    print("bash " + " ".join(shlex.quote(word) for word in
                             [sys.argv[2], sys.argv[3], sys.argv[4], name, facts["project"], facts["board_id"], "default", "2"]))
print("END")
PY
bash "$here/../compact-outline/q.sh" "$S/$1.q" 4
