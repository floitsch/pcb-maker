#!/bin/bash
# Copyright (C) 2026 Florian Loitsch.
# The judge of the dense-regress change (a plan at the via size that keeps
# a channel stands only where the router's lattice has a line in it): main
# against the change, at most 8 threads in all.
#   0. the short check, route mode, 4 threads a run, the two at once:
#      cynthion from our own placement (trial-1203 t1b/out/placed, ladder
#      budget 1200 s) and on the designer's placement with the copper
#      stripped (as experiments/dense-route/queue_route.sh), the change's
#      binary; main's rows are read from the runs named below where they
#      exist. The tiers start only when the change leaves fewer than 2
#      unconnected items on our placement and at most 1 on the designer's.
#   1. the expansion tier (4 x 1 a side, the sides at once)
#   2. the designer tier (4 x 1 a side, --quality, --order peak-desc, the
#      night's budget scale, the sides at once).
# <out>/table.md is rewritten after every stage; <out>/.done at the end.
# Nothing starts from 01:30 (the designer tier: from 21:00, midnight to
# 01:30 included: at 4 x 1 a side it takes twice the night's three hours
# of 8 x 1 halved, and 22:15 would reach into the nightly) until the
# night's summary exists, nor while the nightly runs or less than 16 GB
# are free.
#
#   queue_judge.sh <out> <budget scale> main=<binary> mine=<binary>
set -u
ROOT=/home/flo/programming/pcb-maker
TREE=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$1
SCALE=$2
shift 2
SIDES=()
declare -A BINARY
for spec in "$@"; do
  SIDES+=("${spec%%=*}")
  BINARY[${spec%%=*}]=${spec#*=}
done
RUN=$TREE/benchmarks/agent-tasks/run.py
COMPARE=$TREE/benchmarks/agent-tasks/compare.py
STRIPPED=$ROOT/build/scratch/two-sided/route
cd "$TREE" || exit 1
mkdir -p "$OUT"/route
rm -f "$OUT"/.done

wait_quiet() { # 16 GB free; not from 01:30 (long: a stage of hours, not from 22:15) until the night's summary exists
  local long=${1:-}
  while :; do
    now=$((10#$(date +%H%M)))
    if [ -n "$long" ] && [ "$now" -ge 2100 ]; then sleep 60; continue; fi
    mem=$(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo)
    if { [ "$now" -ge 130 ] || [ -n "$long" ]; } && [ "$now" -lt 900 ] && [ ! -e "$ROOT/build/nightly/$(date +%F)/summary.md" ]; then sleep 60; continue; fi
    if pgrep -f 'scripts/nightly\.sh' > /dev/null; then sleep 60; continue; fi
    if [ "$mem" -ge 16 ]; then return; fi
    sleep 60
  done
}

route() { # <name> <binary> t1b|designer
  local name=$1 binary=$2 kind=$3 config=auto
  [ -e "$OUT/route/$name.rc" ] && return
  rm -rf "$OUT/route/$name" "$OUT/route/$name-src"
  if [ "$kind" = t1b ]; then
    cp -r "$ROOT/build/scratch/trial-1203/t1b/out/placed" "$OUT/route/$name-src"
    echo '{"ladder_budget_seconds": 1200}' > "$OUT/route/$name.router.json"
    config=$name.router.json
  else
    mkdir "$OUT/route/$name-src"
    cp "$STRIPPED"/designer-src/cynthion.kicad_pro "$STRIPPED"/designer-src/cynthion.kicad_dru "$OUT/route/$name-src"/
    cp "$STRIPPED"/designer-stripped.kicad_pcb "$OUT/route/$name-src"/cynthion.kicad_pcb
  fi
  wait_quiet
  local start
  start=$(date +%s)
  (cd "$OUT"/route && PCB_ROUTER_BGA_FANOUT_WHY=1 RAYON_NUM_THREADS=4 "$binary" route-kicad-board "$name-src" cynthion "$name" "$config" --reference none > "$name.out" 2> "$name.err")
  echo "exit $? wall $(( $(date +%s) - start ))" > "$OUT/route/$name.rc"
}

route_table() {
  python3 -I - "$OUT"/route > "$OUT"/route/table.md <<'PY'
import json, pathlib, sys
out = pathlib.Path(sys.argv[1])
print("| Run | Exit / wall | Routed | Router's open terminals | KiCad unconnected | New findings | Vias | Track mm | Work s | Open pads (reason) |")
print("| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |")
for rc in sorted(out.glob("*.rc")):
    name = rc.name[:-3]
    try:
        r = json.loads((out / name / "board-router.json").read_text())
        v = json.loads((out / name / "verdict.json").read_text())
        found = v.get("new_findings") or {}
        found = sum(len(n) if isinstance(n, list) else int(n) for n in found.values()) if isinstance(found, dict) else len(found)
        opens = "; ".join(f"{net.get('connection')}: {', '.join(group['pads'])} ({group['reason']})"
                          for net in r["nets"] for group in net.get("open", []))
        print(f"| {name} | {rc.read_text().strip()} | {r['routed_connections']}/{r['routable_connections']} | {r['unconnected_terminals']} | "
              f"{v.get('kicad_unconnected_items')} | {found} | {r['vias']} | {r['length_mm']:.0f} | {r.get('work_seconds', 0):.0f} | {opens or '-'} |")
    except Exception as error:
        print(f"| {name} | {rc.read_text().strip()} | no report: {error} | | | | | | | |")
PY
}

unconnected() { # <run name>: KiCad's unconnected items, 999 without a verdict
  python3 -I -c 'import json, sys
try: print(json.load(open(sys.argv[1]))["kicad_unconnected_items"])
except Exception: print(999)' "$OUT/route/$1/verdict.json"
}

tier() { # <name> <binary> <run.py arguments>
  local name=$1 binary=$2
  shift 2
  [ -e "$OUT/$name.log" ] && return
  case $name in designer-*) wait_quiet long ;; *) wait_quiet ;; esac
  "$RUN" "$OUT/$name" --binary "$binary" "$@" > "$OUT/$name.log.partial" 2> "$OUT/$name.err"
  mv "$OUT/$name.log.partial" "$OUT/$name.log"
}

report() { # <note>
  route_table
  {
    echo "# dense-regress judge ($(date '+%F %H:%M'))"
    echo
    for side in "${SIDES[@]}"; do echo "- $side: ${BINARY[$side]}"; done
    echo
    echo "Stages still running are missing below. $1"
    echo
    echo "## Short check: cynthion in route mode (t1b: our own placement of trial-1203, ladder budget 1200 s; designer: the designer's placement, copper stripped)"
    echo
    cat "$OUT"/route/table.md
    for name in expansion designer; do
      [ -e "$OUT/$name-main.log" ] || continue
      echo
      echo "## $name tier"
      echo
      echo "Per side: passes, strict passes, then the objectives line (unconnected, new errors, strict new errors)."
      echo
      echo '```'
      for side in "${SIDES[@]}"; do
        [ -e "$OUT/$name-$side.log" ] && grep -E "tasks pass|^objectives" "$OUT/$name-$side.log" | sed "s/^/$side: /" | cut -c1-400
      done
      echo '```'
      [ -e "$OUT/$name-mine.log" ] || continue
      echo
      echo "### $name: main (before) against mine (after): the rows that differ"
      echo
      echo '```'
      "$COMPARE" "$OUT/$name-main.log" "$OUT/$name-mine.log" > "$OUT/diff-$name.txt" 2>&1
      python3 -I - "$OUT/diff-$name.txt" <<'PY'
import re, sys
flips = []
for line in open(sys.argv[1]):
    cells = re.split(r"\s{2,}", line.strip())
    if len(cells) >= 5 and re.match(r"\d+/\d+", cells[1]):
        half = (len(cells) - 2) // 2
        before, after = cells[1:1 + half], cells[1 + half:1 + 2 * half]
        if before != after:
            print(line.rstrip()[:300])
            if ("pass" in before[0]) != ("pass" in after[0]) or before[-1] != after[-1]:
                flips.append(f"{cells[0]}: {' | '.join(before)} -> {' | '.join(after)}")
    elif not re.match(r"\S+__", line):
        print(line.rstrip()[:300])
print()
print(f"boards whose pass or strict pass changes: {len(flips)}")
for flip in flips:
    print("  " + flip)
PY
      echo '```'
    done
  } > "$OUT"/table.md 2>&1
}

# 0. The short check.
route t1b-mine "${BINARY[mine]}" t1b &
route designer-mine "${BINARY[mine]}" designer &
wait
ours=$(unconnected t1b-mine)
designers=$(unconnected designer-mine)
if [ "$ours" -ge 2 ] || [ "$designers" -gt 1 ]; then
  report "The tiers were not run: the short check left $ours unconnected on our placement (main 2) and $designers on the designer's (main 1)."
  touch "$OUT"/.done
  exit 0
fi
report "The short check passed ($ours on our placement, $designers on the designer's); the tiers follow."

# 1. The expansion tier.
for side in "${SIDES[@]}"; do
  tier "expansion-$side" "${BINARY[$side]}" --tier expansion --jobs 4 --threads 1 &
done
wait
report "The designer tier follows."

# 2. The designer tier.
for side in "${SIDES[@]}"; do
  tier "designer-$side" "${BINARY[$side]}" --tier designer --budget-scale "$SCALE" --quality --jobs 4 --threads 1 --order peak-desc &
done
wait
report "All stages done."
touch "$OUT"/.done
