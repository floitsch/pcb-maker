#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
#
# cmp.py <direct tier a> <direct tier b>: the router's open terminals and vias, boards both have.
import json,os,sys,glob
S="/home/flo/programming/pcb-maker/build/scratch/pin-field-vias/direct/"
def load(t):
    out={}
    for d in sorted(glob.glob(S+t+"/*/")):
        try:
            v=json.load(open(d+"route/verdict.json")); r=json.load(open(d+"route/board-router.json"))
        except Exception: continue
        u=v.get("kicad_unconnected_items")
        out[os.path.basename(d[:-1])]=(r["unconnected_terminals"] if u is None else u, r["vias"], r.get("length_mm") or 0)
    return out
a,b=load(sys.argv[1]),load(sys.argv[2])
both=[n for n in a if n in b]
print(f"boards {len(both)}: unconnected {sum(a[n][0] for n in both)} -> {sum(b[n][0] for n in both)}, complete {sum(a[n][0]==0 for n in both)} -> {sum(b[n][0]==0 for n in both)}, vias {sum(a[n][1] for n in both)} -> {sum(b[n][1] for n in both)}, length {sum(a[n][2] for n in both):.0f} -> {sum(b[n][2] for n in both):.0f}")
for n in both:
    if a[n][0]!=b[n][0]: print(f"  {n.split('__')[-1]}: {a[n][0]} -> {b[n][0]} (vias {a[n][1]} -> {b[n][1]})")
