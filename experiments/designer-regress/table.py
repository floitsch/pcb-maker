#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
#
# The two tables of the designer-regress package from the runs' logs: the six designer boards
# and the expansion tier, per via price. python3 table.py [<the runs' directory>]
import json, os, sys
S = sys.argv[1] if len(sys.argv) > 1 else "/home/flo/programming/pcb-maker/build/scratch/designer-regress"
B = os.path.join(S, "..", "bisect-1210")
N = os.path.join(S, "..", "..", "nightly")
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
six("9e43def3 (before both)", f"{B}/base-542.log")
six("e237bd7e (dense-regress, old price)", f"{B}/e237-542.log")
six("df859d9a (inner pours free)", f"{B}/df85-542.log")
six("main 88b73000, free through exclusive planes only", f"{S}/six-x.log")
six("main 88b73000, the product again (this branch)", f"{S}/six-r.log")
print()

def tier(label, path):
    r = rows(path)
    if not r:
        print(f"| {label} | not run | | | |")
        return
    un = sum(d["native"]["unconnected"] for d in r.values() if d.get("native"))
    print(f"| {label} | {len(r)} | {un} | {sum(bool(d.get('pass')) for d in r.values())} | {sum(bool(d.get('pass_strict')) for d in r.values())} |")

print("| Expansion tier, route mode | Boards | Unconnected | Passes | Strict |")
print("| --- | ---: | ---: | ---: | ---: |")
tier("the night of 2026-12-09 (old price)", f"{N}/2026-12-09/expansion.log")
tier("main 88b73000 (inner pours free)", f"{S}/exp-main.log")
tier("free through exclusive planes only", f"{S}/exp-x.log")
tier("the product again (this branch)", f"{S}/exp-r.log")
print()
print("| hdmi-mipi-bridge, route mode | Kept attempt | Router's open terminals | KiCad unconnected | Vias |")
print("| --- | --- | ---: | ---: | ---: |")
for label, name in (("free through exclusive planes only", "hdmi-x"), ("the product again (this branch)", "hdmi-r")):
    try:
        r = json.load(open(f"{S}/route/{name}/board-router.json"))
        v = json.load(open(f"{S}/route/{name}/verdict.json"))
        kept = next((a["name"] for a in r.get("attempts", []) if a.get("selected")), "-")
        print(f"| {label} | {kept} | {r['unconnected_terminals']} | {v.get('kicad_unconnected_items')} | {r['vias']} |")
    except Exception as error:
        print(f"| {label} | not run ({type(error).__name__}) | | | |")
