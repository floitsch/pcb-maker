#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
#
# sum.py <direct tier name> [<run.py log to compare with>]: unconnected items (KiCad's, the verdict's) and vias per board.
import json,os,sys,glob
S="/home/flo/programming/pcb-maker/build/scratch/pin-field-vias/direct/"
ref={}
if len(sys.argv)>2:
    for l in open(sys.argv[2]):
        if l.startswith('{"name"'):
            d=json.loads(l); ref[d["name"]]=d
tot=vias=n=complete=0; rt=rv=0; lines=[]
for d in sorted(glob.glob(S+sys.argv[1]+"/*/")):
    name=os.path.basename(d[:-1])
    try:
        v=json.load(open(d+"route/verdict.json")); r=json.load(open(d+"route/board-router.json"))
    except Exception as e:
        lines.append(f"{name}: no result ({open(d+'rc').read().strip() if os.path.exists(d+'rc') else 'running'})"); continue
    u=v.get("kicad_unconnected_items"); u=r["unconnected_terminals"] if u is None else u
    n+=1; tot+=u; vias+=r["vias"]; complete+=(u==0)
    if name in ref:
        m=ref[name]; mu=m["native"]["unconnected"]; rt+=mu; rv+=m.get("vias") or 0
        if mu!=u: lines.append(f"  {name.split('__')[-1]}: {mu} -> {u} (vias {m.get('vias')} -> {r['vias']})")
    else:
        lines.append(f"  {name.split('__')[-1]}: {u} (vias {r['vias']})")
print(f"{sys.argv[1]}: boards {n}, unconnected {tot}, complete {complete}, vias {vias}" + (f" | reference: unconnected {rt}, vias {rv}" if ref else ""))
print("\n".join(lines))
