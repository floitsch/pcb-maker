# Copyright (C) 2026 Florian Loitsch.
"""The supply-width census (docs/experiments/supply-widths.md).

Reads the lines the ignored test supply_widths::tests::census writes
(PCB_SUPPLY_CENSUS=<tasks.json> PCB_SUPPLY_CENSUS_OUT=<file>
 cargo test --release -p pcb-kicad-route supply_widths::tests::census -- --ignored)
and prints how wide designers route supplies against their class and their
board's signals, by kind of net, pads, pad size and voltage, and what the
rule does.  python3 -I census.py <census.jsonl>"""
import collections
import json
import re
import statistics
import sys

rows = [json.loads(line) for line in open(sys.argv[1])]
# Nets the designer routed with tracks (3 mm at least) and whose class is known.
tracked = [r for r in rows if r["designer_length_mm"] >= 3 and r["class_width_mm"]]


def kind(r):
    if r["ground"]:
        return "ground"
    name, pin = r["rail_name"], r["power_pins"] > 0
    if name and pin:
        return "supply: name and pin"
    if name:
        return "supply: name only"
    if pin:
        return "supply: pin only"
    return "signal"


def supply(r):
    return kind(r).startswith("supply")


def volts(net):
    name = net.rsplit("/", 1)[-1].upper().lstrip("+")
    m = re.match(r"(\d+)V(\d*)", name) or re.match(r"(\d+)\.(\d+)V", name)
    if not m:
        return None
    return float(m.group(1) + "." + (m.group(2) or "0"))


def quartiles(values):
    if not values:
        return "-"
    if len(values) < 4:
        return "%.2f (n<4)" % statistics.median(values)
    q = statistics.quantiles(values, n=4)
    return "%.2f / %.2f / %.2f" % (q[0], q[1], q[2])


def table(title, groups, value):
    print("\n" + title)
    print("| group | nets | boards | designer / class (q1 / median / q3) | designer / board's signal width | 1.5 x class or more |")
    print("| --- | ---: | ---: | --- | --- | ---: |")
    for name, members in groups:
        if not members:
            continue
        ratios = [value(r) for r in members]
        signal = [r["designer_width_mm"] / r["signal_width_mm"] for r in members if r["signal_width_mm"]]
        wide = sum(1 for ratio in ratios if ratio >= 1.5 - 1e-9)
        print("| %s | %d | %d | %s | %s | %.0f %% |" % (
            name, len(members), len({r["board"] for r in members}), quartiles(ratios), quartiles(signal),
            100 * wide / len(members)))


def ratio(r):
    return r["designer_width_mm"] / r["class_width_mm"]


boards = {r["board"] for r in rows}
print("%d boards, %d nets, %d with 3 mm of the designer's tracks or more" % (len(boards), len(rows), len(tracked)))

default = [r for r in tracked if r["class"] == "Default" and not r["ruled"]]
kinds = ["ground", "supply: name and pin", "supply: name only", "supply: pin only", "signal"]
table("Nets without a width of their own (class Default, no custom width rule), by kind",
      [(k, [r for r in default if kind(r) == k]) for k in kinds], ratio)
classed = [r for r in tracked if r["class"] != "Default"]
table("Nets in a project class with a width, by kind",
      [(k, [r for r in classed if kind(r) == k]) for k in kinds], ratio)

unclassed = [r for r in default if supply(r)]
table("Unclassed supplies by pads",
      [("2 pads", [r for r in unclassed if r["pads"] == 2]),
       ("3 or 4", [r for r in unclassed if 3 <= r["pads"] <= 4]),
       ("5 to 9", [r for r in unclassed if 5 <= r["pads"] <= 9]),
       ("10 or more", [r for r in unclassed if r["pads"] >= 10])], ratio)
rails = [r for r in unclassed if r["pads"] >= 3]
table("Unclassed supplies (3 pads or more) by the voltage in the name",
      [("no voltage", [r for r in rails if volts(r["net"]) is None]),
       ("up to 3.3 V", [r for r in rails if (volts(r["net"]) or 99) <= 3.3]),
       ("3.3 to 5.5 V", [r for r in rails if 3.3 < (volts(r["net"]) or 0) <= 5.5]),
       ("above 5.5 V", [r for r in rails if (volts(r["net"]) or 0) > 5.5])], ratio)
table("Unclassed supplies (3 pads or more) by the narrower side of the median pad",
      [("under 0.3 mm", [r for r in rails if r["median_pad_mm"] < 0.3]),
       ("0.3 to 0.6", [r for r in rails if 0.3 <= r["median_pad_mm"] < 0.6]),
       ("0.6 to 1.0", [r for r in rails if 0.6 <= r["median_pad_mm"] < 1.0]),
       ("1.0 or more", [r for r in rails if r["median_pad_mm"] >= 1.0])], ratio)
table("Unclassed supplies (3 pads or more) by the narrowest pad",
      [("under 0.25 mm", [r for r in rails if r["smallest_pad_mm"] < 0.25]),
       ("0.25 to 0.4", [r for r in rails if 0.25 <= r["smallest_pad_mm"] < 0.4]),
       ("0.4 or more", [r for r in rails if r["smallest_pad_mm"] >= 0.4])], ratio)
table("Unclassed supplies (3 pads or more) by copper layers",
      [("%d layers" % n, [r for r in rails if r["layers"] == n]) for n in sorted({r["layers"] for r in rails})], ratio)
table("Unclassed supplies and grounds, poured or not",
      [("supply, a zone on the net", [r for r in rails if r["poured"]]),
       ("supply, no zone", [r for r in rails if not r["poured"]]),
       ("ground, a zone on the net", [r for r in default if r["ground"] and r["poured"]]),
       ("ground, no zone", [r for r in default if r["ground"] and not r["poured"]])], ratio)

within = sum(1 for r in rails if r["designer_width_mm"] <= r["median_pad_mm"] + 1e-6)
print("\nThe designer's width is at most the median pad's narrower side on %.0f %% of the %d rails, at most the largest pad's on %.0f %%" % (
    100 * within / len(rails), len(rails),
    100 * sum(1 for r in rails if r["designer_width_mm"] <= r["largest_pad_mm"] + 1e-6) / len(rails)))

per_board = collections.defaultdict(list)
for r in rails:
    per_board[r["board"]].append(ratio(r))
medians = sorted(statistics.median(values) for values in per_board.values())
print("\nBoard-weighted (the median unclassed rail of each of %d boards): designer / class %s; boards at 1.2 x or more: %d, 1.5 x: %d, 2 x: %d, 3 x: %d" % (
    len(medians), quartiles(medians), sum(m >= 1.2 - 1e-9 for m in medians), sum(m >= 1.5 - 1e-9 for m in medians),
    sum(m >= 2 - 1e-9 for m in medians), sum(m >= 3 - 1e-9 for m in medians)))

every = collections.defaultdict(lambda: [0, 0])
for r in rows:
    if supply(r) and r["pads"] >= 3:
        every[r["board"]][r["class"] == "Default" and not r["ruled"]] += 1
print("\nBoards with a supply net of 3 pads or more: %d; with one that has no width of its own: %d; supplies with a class width: %d, without: %d" % (
    len(every), sum(1 for counts in every.values() if counts[1]), sum(c[0] for c in every.values()), sum(c[1] for c in every.values())))

chosen = [r for r in rows if r.get("supply_width_mm")]
if chosen:
    acted = sorted({r["board"] for r in chosen})
    print("\nThe rule acts on %d nets of %d boards; width / class %s" % (
        len(chosen), len(acted), quartiles([r["supply_width_mm"] / r["class_width_mm"] for r in chosen])))
    seen = [r for r in chosen if r["designer_length_mm"] >= 3]
    print("ours / designer on the %d of them the designer routed with tracks: at the class width %s, with the rule %s; wider than the designer's widest on %d" % (
        len(seen), quartiles([r["class_width_mm"] / r["designer_width_mm"] for r in seen]),
        quartiles([r["supply_width_mm"] / r["designer_width_mm"] for r in seen]),
        sum(1 for r in seen if r["supply_width_mm"] > r["designer_widest_mm"] + 1e-6)))
    counts = collections.Counter(r["board"] for r in chosen)
    print("per board: " + ", ".join("%s %d" % (board.split("__")[-1], counts[board]) for board in acted))
