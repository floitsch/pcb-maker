#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
#
# Vias of a routed MokyaLora board in the field between the resistor rows and U2, and the kept attempt.
import re,sys,json,os
d=sys.argv[1]
s=open(os.path.join(d,"route/MokyaLora.kicad_pcb")).read()
near=[]; total=0
for m in re.finditer(r'\(via\b[^()]*(?:\((?:[^()]|\([^()]*\))*\)[^()]*)*\)', s):
    t=m.group(0); total+=1
    a=re.search(r'\(at ([\d.\-]+) ([\d.\-]+)\)',t); x,y=float(a.group(1)),float(a.group(2))
    if 128.9<=x<=133.4 and 96.4<=y<=101.7:
        near.append((x,y,re.search(r'\(net (?:\d+ )?"([^"]*)"',t).group(1)))
r=json.load(open(os.path.join(d,"route/board-router.json")))
v=json.load(open(os.path.join(d,"route/verdict.json")))
kept=next((a["name"] for a in r.get("attempts",[]) if a.get("selected")),"-")
print(d.split("/")[-2], "| kept:",kept,"| attempts:",len(r.get("attempts",[])),"| open terminals",r["unconnected_terminals"],"| kicad",v.get("kicad_unconnected_items"),"| vias",r["vias"], "| in field:",len(near))
for n in sorted(near): print("   ",n)
