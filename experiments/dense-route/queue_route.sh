#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
# Route runs on cynthion with the designer's placement, all copper stripped
# (docs/experiments/dense-route.md), one after another, 6 threads, rates not
# pinned (budgets are reference work).
#
#   queue_route.sh <out-dir> <name>=<binary>[=<router config file>] ...
#
# Each run goes to <out-dir>/<name>; a run whose directory exists is kept.
# Writes <out-dir>/table.md, the diagnosis <out-dir>/<name>.diagnose.txt per
# run, and touches <out-dir>/.done at the end.
set -u
ROOT=/home/flo/programming/pcb-maker
HERE=$(cd "$(dirname "$0")" && pwd)
SRC=$ROOT/build/scratch/two-sided/route
DESIGNER=$ROOT/build/scratch/trial-1203/designer/cynthion.kicad_pcb
OUT=$1
shift
export RAYON_NUM_THREADS=6
mkdir -p "$OUT"
cd "$OUT" || exit 1
rm -f .done

wait_quiet() { # 16 GB free; not from 01:30 until the night's summary exists
  while :; do
    now=$(date +%H%M)
    mem=$(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo)
    if [ "$now" -ge 0130 ] && [ "$now" -lt 0900 ] && [ ! -e "$ROOT/build/nightly/$(date +%F)/summary.md" ]; then sleep 60; continue; fi
    if pgrep -f 'scripts/nightly\.sh' > /dev/null; then sleep 60; continue; fi
    if [ "$mem" -ge 16 ]; then return; fi
    sleep 60
  done
}
names=()
for spec in "$@"; do
  IFS== read -r name bin config <<< "$spec"
  names+=("$name")
  [ -e "$name" ] && continue
  mkdir -p "$name-src"
  cp "$SRC"/designer-src/cynthion.kicad_pro "$SRC"/designer-src/cynthion.kicad_dru "$name-src"/
  cp "$SRC"/designer-stripped.kicad_pcb "$name-src"/cynthion.kicad_pcb
  wait_quiet
  start=$(date +%s)
  PCB_ROUTER_BGA_FANOUT_WHY=1 "$bin" route-kicad-board "$name-src" cynthion "$name" "${config:-auto}" --reference none > "$name.out" 2> "$name.err"
  echo "exit $? wall $(( $(date +%s) - start )) load $(cut -d' ' -f1-3 /proc/loadavg)" > "$name.rc"
  python3 "$HERE"/diagnose.py "$DESIGNER" "$name"/cynthion.kicad_pcb "$name"/board-router.json IC1 > "$name.diagnose.txt" 2>&1
done
python3 - "${names[@]}" > table.md <<'PY'
import json, pathlib, sys
print("| Run | Exit / wall | Routed | Router's open terminals | KiCad unconnected | New findings | Vias | Track mm | Work s | Stop |")
print("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |")
for name in sys.argv[1:]:
    rc = pathlib.Path(f"{name}.rc").read_text().strip() if pathlib.Path(f"{name}.rc").exists() else "not run"
    try:
        r = json.loads(pathlib.Path(f"{name}/board-router.json").read_text())
        v = json.loads(pathlib.Path(f"{name}/verdict.json").read_text())
        found = v.get("new_findings") or {}
        found = sum(len(n) if isinstance(n, list) else int(n) for n in found.values()) if isinstance(found, dict) else len(found)
        print(f"| {name} | {rc} | {r['routed_connections']}/{r['routable_connections']} | {r['unconnected_terminals']} | "
              f"{v.get('kicad_unconnected_items')} | {found} | {r['vias']} | {r['length_mm']:.0f} | "
              f"{r.get('work_seconds', 0):.0f} | {r.get('negotiation_stop')} |")
    except Exception as error:
        print(f"| {name} | {rc} | no report: {error} | | | | | | | |")
PY
touch .done
