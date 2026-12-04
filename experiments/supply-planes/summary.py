#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Tables of the supply-plane census (docs/experiments/supply-planes.md).

    summary.py census.jsonl

Reads census.py's lines: `designer:<board>` and `trial:<board>` are the
designers' boards, `sweep:<board>` and `designer-tier` rows (`designer:` under
the night's designer tier are labelled `route:`) are ours. Run with python3 -I.
"""
import collections
import json
import statistics
import sys

POUR_SHARE = 0.1  # A zone this share of the board's box is a pour, as the router counts one.
PIECE_SHARE = 0.02  # A piece of a split layer.

rows = {}
for line in open(sys.argv[1]):
    row = json.loads(line)
    if "error" in row:
        continue
    label = row["board"]
    if label.startswith("designer:") and "/build/nightly/" in row["path"]:
        label = "route:" + label.split(":", 1)[1]
    rows[label] = row


def group(prefix, layers=4):
    return {k.split(":", 1)[1]: r for k, r in rows.items() if k.startswith(prefix) and r["copper"] >= layers}


designers = {**group("designer:"), **{"trial " + k: r for k, r in group("trial:").items()}}
print("Designer boards with four copper layers or more: %d (of %d designer boards read; %d trial boards among them)" % (
    len(designers), sum(k.startswith(("designer:", "trial:")) for k in rows), len(group("trial:"))))


def inner_zones(row, share):
    return [z for z in row["zones"] if z["layer"].startswith("In") and z["share"] >= share]


def med(values):
    return "%.2f" % statistics.median(values) if values else "-"


# --- Which nets designers pour on inner layers.
print("\n## Inner-layer pours of the designers\n")
count = collections.Counter()
supply_pours = collections.Counter()
split = 0
kinds = collections.Counter()
ranks = collections.Counter()
pads_of = collections.defaultdict(list)
unpoured_top = 0
detail = []
for name, row in sorted(designers.items()):
    pours = inner_zones(row, POUR_SHARE)
    pieces = inner_zones(row, PIECE_SHARE)
    grounds = {z["layer"] for z in pours if z["kind"] == "ground"}
    others = {z["net"] for z in pieces if z["kind"] != "ground"}
    big_others = {z["net"] for z in pours if z["kind"] != "ground"}
    count["any inner pour"] += bool(pours)
    count["a ground pour on an inner layer"] += bool(grounds)
    count["a non-ground pour (a tenth of the board) on an inner layer"] += bool(big_others)
    count["no inner pour at all"] += not pours
    supply_pours[min(len(others), 4)] += 1
    per_layer = collections.defaultdict(set)
    for z in pieces:
        if z["kind"] != "ground":
            per_layer[z["layer"]].add(z["net"])
    is_split = any(len(nets) >= 2 for nets in per_layer.values())
    split += is_split
    supplies = sorted(
        ((s["pads"], net) for net, s in row["supplies"].items() if s["kind"] != "ground"), reverse=True)
    order = [net for _, net in supplies]
    for net in others:
        zone = next(z for z in pieces if z["net"] == net)
        kinds[zone["kind"]] += 1
        pads_of[zone["kind"]].append(zone["pads"])
        ranks[min(order.index(net) + 1, 4) if net in order else 0] += 1
    if order and others and order[0] not in others:
        unpoured_top += 1
    detail.append((name, row["copper"], len(grounds), sorted(others), is_split, order[:3]))
print("| | boards |\n| --- | ---: |")
for key, value in count.items():
    print("| %s | %d |" % (key, value))
print("| an inner layer split among two non-ground nets or more (pieces of %.0f %% of the board or more) | %d |" % (
    100 * PIECE_SHARE, split))
print("\nNon-ground nets poured on inner layers per board (pieces of %.0f %% or more):\n" % (100 * PIECE_SHARE))
print("| nets | 0 | 1 | 2 | 3 | 4 or more |\n| --- | ---: | ---: | ---: | ---: | ---: |")
print("| boards | " + " | ".join(str(supply_pours[i]) for i in range(5)) + " |")
print("\nThe poured non-ground nets by how the tool tells a supply, and their rank by pads among the board's supplies:\n")
print("| kind | nets | pads (median) | pads (min) |\n| --- | ---: | ---: | ---: |")
for key in ("name+pin", "name", "pin", "signal"):
    values = pads_of[key]
    print("| %s | %d | %s | %s |" % (key, kinds[key], med(values), min(values) if values else "-"))
print("\n| rank by pads | 1 | 2 | 3 | 4 or lower | not a supply |\n| --- | ---: | ---: | ---: | ---: | ---: |")
print("| poured nets | " + " | ".join(str(ranks[i]) for i in (1, 2, 3, 4, 0)) + " |")
print("\nBoards that pour a non-ground net inside but not their supply of the most pads: %d" % unpoured_top)

print("\nBoards with two non-ground nets or more inside:\n")
print("| board | layers | ground layers | non-ground nets poured inside | split layer | supplies by pads |\n| --- | ---: | ---: | --- | --- | --- |")
for name, copper, grounds, others, is_split, order in detail:
    if len(others) >= 2:
        print("| %s | %d | %d | %s | %s | %s |" % (
            name, copper, grounds, ", ".join(others), "yes" if is_split else "no", ", ".join(order)))


# --- How supply pads reach their planes.
def reach(boards, title, poured_only=False):
    total = collections.Counter()
    per_board = collections.defaultdict(list)
    for name, row in boards.items():
        poured = {z["net"] for z in inner_zones(row, PIECE_SHARE)}
        for which in ("ground", "supply"):
            nets = [
                s for net, s in row["supplies"].items()
                if (s["kind"] == "ground") == (which == "ground") and s.get("smd") and (net in poured or not poured_only)
            ]
            smd = sum(s["smd"] for s in nets)
            if not smd:
                continue
            for key in ("smd", "via0", "via1", "via2", "vias", "track_surface_mm", "track_inner_mm", "dense_smd", "dense_via1"):
                total[which, key] += sum(s.get(key, 0) for s in nets)
            total[which, "boards"] += 1
            per_board[which, "via1"].append(sum(s["via1"] for s in nets) / smd)
            per_board[which, "track"].append(sum(s["track_surface_mm"] for s in nets) / smd)
            per_board[which, "vias"].append(sum(s["vias"] for s in nets) / smd)
    for which in ("ground", "supply"):
        smd = total[which, "smd"]
        if not smd:
            continue
        dense = total[which, "dense_smd"]
        print("| %s | %s | %d | %d | %.0f %% | %.0f %% | %.0f %% | %s | %.2f | %.2f | %.2f | %s | %s | %s |" % (
            title, which, total[which, "boards"], smd,
            100 * total[which, "via0"] / smd, 100 * total[which, "via1"] / smd, 100 * total[which, "via2"] / smd,
            "%.0f %%" % (100 * total[which, "dense_via1"] / dense) if dense else "-",
            total[which, "vias"] / smd, total[which, "track_surface_mm"] / smd, total[which, "track_inner_mm"] / smd,
            med(per_board[which, "via1"]), med(per_board[which, "vias"]), med(per_board[which, "track"])))


HEAD = ("| boards | nets | boards | SMD pads | via in pad | via within 1 mm | within 2 mm | pads of parts with 40 pads or more: via within 1 mm "
        "| vias per pad | surface track mm per pad | inner track mm per pad | per board median: via within 1 mm | vias per pad | surface mm per pad |\n"
        "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
sweep, route = group("sweep:"), group("route:")
corpus = {k: r for k, r in designers.items() if not k.startswith("trial ")}
common = sorted(set(corpus) & set(sweep) & set(route))
print("\n## How supply pads reach copper (SMD pads of supply nets; distance from the pad's rectangle to the nearest via of its net)\n")
print("All supply nets, the %d boards of four layers or more that all three have:\n" % len(common))
print(HEAD)
reach({k: corpus[k] for k in common}, "designers")
reach({k: sweep[k] for k in common}, "ours, layout sweep")
reach({k: route[k] for k in common}, "ours, designer tier (their placement)")
print("\nOnly the nets the board pours on an inner layer:\n")
print(HEAD)
reach({k: corpus[k] for k in common}, "designers", True)
reach({k: sweep[k] for k in common}, "ours, layout sweep", True)
reach({k: route[k] for k in common}, "ours, designer tier (their placement)", True)
print("\nOnly the nets the designer pours inside and we do not (same boards, our results):\n")
print(HEAD)
for title, ours in (("designers", None), ("ours, layout sweep", sweep), ("ours, designer tier", route)):
    picked = {}
    for name in common:
        theirs = {z["net"] for z in inner_zones(corpus[name], PIECE_SHARE)}
        row = ours[name] if ours else corpus[name]
        mine_route = {z["net"] for z in inner_zones(route[name], PIECE_SHARE)}
        mine_sweep = {z["net"] for z in inner_zones(sweep[name], PIECE_SHARE)}
        missing = theirs - mine_route - mine_sweep
        picked[name] = dict(row, supplies={n: s for n, s in row["supplies"].items() if n in missing})
    reach(picked, title)

print("\n## The trial boards (designer's board)\n")
print(HEAD)
for name, row in designers.items():
    if name.startswith("trial "):
        reach({name: row}, name)

# --- What our plan does on the same boards.
print("\n## Our pours on the same boards (the night's designer tier)\n")
ours_count = collections.Counter()
for name in common:
    theirs = {z["net"] for z in inner_zones(corpus[name], PIECE_SHARE) if z["kind"] != "ground"}
    mine = {z["net"] for z in inner_zones(route[name], PIECE_SHARE) if z["kind"] != "ground"}
    ours_count["designer pours a non-ground net inside"] += bool(theirs)
    ours_count["we pour a non-ground net inside"] += bool(mine)
    ours_count["designer pours non-ground nets inside that we do not"] += bool(theirs - mine)
    ours_count["non-ground nets the designer pours inside"] += len(theirs)
    ours_count["of them poured by us"] += len(theirs & mine)
print("| | count |\n| --- | ---: |")
for key, value in ours_count.items():
    print("| %s | %d |" % (key, value))
