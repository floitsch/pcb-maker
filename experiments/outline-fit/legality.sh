#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
# The designers' own placements judged by the placer's model
# (legality-kicad-board --poses): legality.sh <binary> <tag>, the 22
# imports on their designers' outlines, into legality/<tag>/<name>.json
# (a board whose report exists is skipped; [name ...] picks boards).
B=$1; tag=$2; shift 2; only=" $* "
S=/home/flo/programming/pcb-maker/build/scratch/outline-fit
mkdir -p $S/legality/$tag
python3 - "$S" <<'PY' | while IFS=$'\t' read -r name project id designer; do
import json, sys
for name, b in json.load(open(sys.argv[1] + "/in/boards.json")).items():
    print("\t".join([name, b["project"], b["board_id"], b["designer"]]))
PY
  [ "$only" != "  " ] && [[ "$only" != *" $name "* ]] && continue
  [ -f $S/legality/$tag/$name.out ] && continue
  echo "{\"constraints\": \"$project/constraints.json\"}" > $S/legality/$tag/$name.placer.json
  RAYON_NUM_THREADS=1 "$B" legality-kicad-board "$project" "$id" $S/legality/$tag/$name.json --poses "$designer" --placer $S/legality/$tag/$name.placer.json > $S/legality/$tag/$name.out 2> $S/legality/$tag/$name.err
  echo "$name exit $? $(tail -1 $S/legality/$tag/$name.out | cut -c1-150)"
done
