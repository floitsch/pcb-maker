#!/usr/bin/env bash
# Copyright (C) 2026 Florian Loitsch.
#
# The same binary on the same input writes the same board, whatever the
# machine's load, its free memory and the thread scheduling: N cold runs
# of every board of a list, half of them beside generated load (busy
# loops and a process that holds memory), compared by the hash of the
# board written.
#
#   stress.sh <binary> <out dir> <runs> <list file>
#
# A list line is
#   route  <threads> <name> <placed project dir> <router.json or auto>
#   layout <threads> <name> <source project dir> <router.json or auto> <layout.json>
# (`#` starts a comment; the project directory holds one .kicad_pcb, or
# the line ends with `board=<id>`). Two lines with one name and mode and
# different thread counts are also compared with each other.
#
# Every run has an empty DRC cache of its own (a shared cache hides
# KiCad's run-to-run choices: the second run reads the first's report)
# and the memory ledger as the machine has it. The first half of the
# runs go without generated load, the second half beside it.
#
# Environment:
#   STRESS_JOBS     runs side by side (default 2)
#   STRESS_BUSY     busy loops during the loaded half (default 4)
#   STRESS_MEM_GB   memory held during the loaded half (default 4)
#   STRESS_FREE_GB  wait while MemAvailable is under this (default 16)
# Everything else passes through to the binary (PCB_ROUTER_NO_WALL_GUARD=1
# takes the wall clock out; without it a run the wall guard cuts says so,
# exits 3 and is listed as cut, not as a difference).
#
# Writes <out>/rows.jsonl (one row a run) and <out>/table.md; exits 1
# when two uncut runs of one line wrote different boards.

set -uo pipefail

if [ $# -ne 4 ]; then
  sed -n '3,35p' "$0" >&2
  exit 2
fi
binary="$(realpath "$1")"; out="$2"; runs="$3"; list="$(realpath "$4")"
jobs="${STRESS_JOBS:-2}"; busy="${STRESS_BUSY:-4}"; hold_gb="${STRESS_MEM_GB:-4}"
free_gb="${STRESS_FREE_GB:-16}"
mkdir -p "$out"; out="$(realpath "$out")"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

wait_for_memory() {
  while [ "$(awk '/MemAvailable/ { print int($2 / 1048576) }' /proc/meminfo)" -lt "$free_gb" ]; do
    sleep 60
  done
}

lines() { grep -v '^[[:space:]]*\(#\|$\)' "$list"; }

phase() { # <loaded 0|1> <first run> <last run>
  local loaded="$1" first="$2" last="$3" pids=""
  [ "$first" -le "$last" ] || return 0
  wait_for_memory
  if [ "$loaded" = 1 ]; then
    for _ in $(seq 1 "$busy"); do ( while :; do :; done ) & pids="$pids $!"; done
    if [ "$hold_gb" -gt 0 ]; then
      python3 -c "
import sys, time
held = bytearray(int(sys.argv[1]) << 30)
for at in range(0, len(held), 4096): held[at] = 1
time.sleep(1 << 30)" "$hold_gb" & pids="$pids $!"
    fi
  fi
  for run in $(seq "$first" "$last"); do
    lines | while IFS= read -r line; do printf '%s\t%s\t%s\n' "$run" "$loaded" "$line"; done
  done | xargs -P "$jobs" -d '\n' -n 1 python3 "$here/stress_run.py" "$binary" "$out" >> "$out/rows.jsonl"
  # shellcheck disable=SC2086
  [ -n "$pids" ] && kill $pids 2>/dev/null
  wait 2>/dev/null
}

: > "$out/rows.jsonl"
quiet=$(( (runs + 1) / 2 ))
phase 0 1 "$quiet"
phase 1 $(( quiet + 1 )) "$runs"
python3 "$here/stress_table.py" "$out/rows.jsonl" | tee "$out/table.md"
exit "${PIPESTATUS[0]}"
