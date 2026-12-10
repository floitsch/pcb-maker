#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
#
# The tables of the pin-field-vias package from the runs' logs (run.sh): the six designer
# boards, the expansion tier with the boards that differ, the short tier in route mode.
# python3 table.py [<the runs' directory>]
import json, os, sys
S = sys.argv[1] if len(sys.argv) > 1 else "/home/flo/programming/pcb-maker/build/scratch/pin-field-vias"
D = os.path.join(S, "..", "designer-regress")
B = os.path.join(S, "..", "bisect-1210")
SIX = ["BAGEL-MK1.1-Avocado", "DSP-ADAU1452", "MokyaLora", "koeg-board-pcb", "poly_kybd_split72_left", "poly_kybd_split72_right"]

def rows(path):
    out = {}
    if os.path.exists(path):
        for line in open(path):
            if line.startswith('{"name"'):
                d = json.loads(line)
                out[d["name"]] = d
    return out

def six(label, path):
    r = rows(path)
    cells, strict = [], 0
    for board in SIX:
        d = next((v for k, v in r.items() if k.endswith(board)), None)
        if d is None:
            cells.append("not run")
        else:
            cells.append(str(d["native"]["unconnected"]))
            strict += bool(d.get("pass_strict"))
    print(f"| {label} | " + " | ".join(cells) + f" | {strict} of {sum(c != 'not run' for c in cells)} |")

print("| Binary (scale 0.542) | " + " | ".join(SIX) + " | Strict |")
print("| --- | " + "---: | " * len(SIX) + "--- |")
six("e237bd7e (the product over the pours)", f"{B}/e237-542.log")
six("df859d9a (inner pours free)", f"{B}/df85-542.log")
six("the pin field (this branch)", f"{D}/six-pf2.log")
print()

def total(r, key):
    return sum((d.get("native") or {}).get(key) or 0 for d in r.values())

def tier(label, r):
    if not r:
        print(f"| {label} | not run | | | | |")
        return
    vias = sum(d.get("vias") or 0 for d in r.values())
    print(f"| {label} | {len(r)} | {total(r, 'unconnected')} | {sum(bool(d.get('pass')) for d in r.values())} | {sum(bool(d.get('pass_strict')) for d in r.values())} | {vias} |")

def differ(a, b):
    for name in sorted(a):
        if name in b:
            x, y = a[name]["native"]["unconnected"], b[name]["native"]["unconnected"]
            if x != y or bool(a[name].get("pass_strict")) != bool(b[name].get("pass_strict")):
                print(f"| {name.split('__')[-1]} | {x} | {y} | {bool(a[name].get('pass_strict'))} -> {bool(b[name].get('pass_strict'))} |")

for title, main, mine in (("Expansion tier, route mode", "exp-main", "exp-pf2"), ("Short tier, route mode on the night's placements", "short-main", "short-pf2")):
    a, b = rows(f"{S}/{main}.log"), rows(f"{S}/{mine}.log")
    print(f"| {title} | Boards | Unconnected | Passes | Strict | Vias |")
    print("| --- | ---: | ---: | ---: | ---: | ---: |")
    tier("main eb8263e5", a)
    tier("the pin field", b)
    print()
    print("| Board | main | pin field | strict |")
    print("| --- | ---: | ---: | --- |")
    differ(a, b)
    print()

def length(d):
    return d.get("length_mm") or (d.get("router") or {}).get("length_mm") or 0

a, b = rows(f"{S}/short-main.log"), rows(f"{S}/short-pf2.log")
print("| Short tier board | unconnected | vias | length (mm) |")
print("| --- | --- | --- | --- |")
for name in sorted(a):
    if name in b:
        x, y = a[name], b[name]
        print(f"| {name.split('__')[-1]} | {x['native']['unconnected']} -> {y['native']['unconnected']} | {x.get('vias')} -> {y.get('vias')} | {length(x):.0f} -> {length(y):.0f} |")
print()
print("| hdmi-mipi-bridge, route mode | Kept attempt | Router's open terminals | KiCad unconnected | Vias |")
print("| --- | --- | ---: | ---: | ---: |")
for label, name in (("the pin field", "hdmi-pf2"),):
    try:
        r = json.load(open(f"{S}/route/{name}/board-router.json"))
        v = json.load(open(f"{S}/route/{name}/verdict.json"))
        kept = next((a["name"] for a in r.get("attempts", []) if a.get("selected")), "-")
        print(f"| {label} | {kept} | {r['unconnected_terminals']} | {v.get('kicad_unconnected_items')} | {r['vias']} |")
    except Exception as error:
        print(f"| {label} | not run ({type(error).__name__}) | | | |")
