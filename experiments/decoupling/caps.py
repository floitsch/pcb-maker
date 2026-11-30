#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""Decoupling capacitors of a KiCad board against the supply pins of its ICs.

  caps.py <board.kicad_pcb> [--table] [--within MM]

For every two-pad capacitor between ground and a net that carries an IC's
supply pin (pin type power_in, or a net named like a rail): its value, side,
the nearest supply pin on its net (pad centre to pad centre) and whether
that pin's IC is on the other side. Prints a summary line, and with --table
one row per capacitor. The names follow crates/pcb-kicad-route/src/quality.rs.
"""
import math
import re
import sys


def parse(text):
    tokens = re.findall(r'"(?:[^"\\]|\\.)*"|[()]|[^\s()]+', text)
    stack = [[]]
    for token in tokens:
        if token == "(":
            stack.append([])
        elif token == ")":
            done = stack.pop()
            stack[-1].append(done)
        else:
            stack[-1].append(token[1:-1] if token.startswith('"') else token)
    return stack[0][0]


def child(node, head):
    for item in node:
        if isinstance(item, list) and item and item[0] == head:
            return item
    return None


def own(net):
    return net.rsplit("/", 1)[-1].upper()


def ground(net):
    name = own(net)
    return "GND" in name or name == "0V" or name.startswith("VSS")


def rail_name(net):
    name = own(net)
    rest = name.lstrip("+")
    number = rest.lstrip("0123456789.")
    voltage = len(number) < len(rest) and number.startswith("V")
    return name.startswith("+") or voltage or any(
        name.startswith(p)
        for p in ("VCC", "VDD", "VBUS", "VIN", "VBAT", "VSYS", "VIO", "VREF", "VDDA", "AVCC", "AVDD", "DVDD", "V+")
    )


def footprints(board):
    out = []
    for fp in board:
        if not (isinstance(fp, list) and fp and fp[0] == "footprint"):
            continue
        at = child(fp, "at")
        x, y = float(at[1]), float(at[2])
        angle = float(at[3]) if len(at) > 3 else 0.0
        layer = child(fp, "layer")[1]
        props = {p[1]: p[2] for p in fp if isinstance(p, list) and p and p[0] == "property" and len(p) > 2}
        for text in fp:
            # KiCad 7 and older: (fp_text reference "C1" ...).
            if isinstance(text, list) and text and text[0] == "fp_text" and len(text) > 2:
                props.setdefault(text[1].capitalize(), text[2])
        pads = []
        rad = math.radians(angle)
        for pad in fp:
            if not (isinstance(pad, list) and pad and pad[0] == "pad"):
                continue
            pat = child(pad, "at")
            px, py = float(pat[1]), float(pat[2])
            net = child(pad, "net")
            pintype = child(pad, "pintype")
            size = child(pad, "size")
            pads.append({
                "name": pad[1],
                "at": (x + px * math.cos(rad) + py * math.sin(rad), y - px * math.sin(rad) + py * math.cos(rad)),
                "net": net[-1] if net else None,
                "power": bool(pintype and pintype[1] == "power_in"),
                "size": (float(size[1]), float(size[2])) if size else (0, 0),
            })
        out.append({"ref": props.get("Reference", ""), "value": props.get("Value", ""), "name": fp[1],
                    "at": (x, y), "layer": layer, "pads": pads})
    return out


def prefix(ref):
    return ref.rstrip("0123456789_")


def rows(path):
    parts = footprints(parse(open(path).read()))
    supplies = {}
    for part in parts:
        if prefix(part["ref"]) in ("U", "IC") and len(part["pads"]) >= 3:
            for pad in part["pads"]:
                net = pad["net"]
                if net and not ground(net) and (pad["power"] or rail_name(net)):
                    supplies.setdefault(net, []).append((part, pad))
    out = []
    for part in parts:
        if prefix(part["ref"]) != "C" or len(part["pads"]) != 2:
            continue
        a, b = part["pads"]
        if not a["net"] or not b["net"] or ground(a["net"]) == ground(b["net"]):
            continue
        hot = b if ground(a["net"]) else a
        pins = supplies.get(hot["net"])
        if not pins:
            continue
        ic, pin = min(pins, key=lambda s: math.dist(s[1]["at"], hot["at"]))
        out.append({
            "cap": part["ref"], "value": part["value"], "net": hot["net"], "side": part["layer"][0],
            "pin": f'{ic["ref"]}:{pin["name"]}', "ic_side": ic["layer"][0], "ic_pads": len(ic["pads"]),
            "mm": math.dist(pin["at"], hot["at"]), "pins_on_net": len(pins),
        })
    return out


def pins(path):
    """Every IC supply pin with the nearest capacitor on its net."""
    parts = footprints(parse(open(path).read()))
    hot = {}
    for part in parts:
        if prefix(part["ref"]) == "C" and len(part["pads"]) == 2:
            a, b = part["pads"]
            if a["net"] and b["net"] and ground(a["net"]) != ground(b["net"]):
                pad = b if ground(a["net"]) else a
                hot.setdefault(pad["net"], []).append((part["ref"], pad["at"]))
    out = []
    for part in parts:
        if prefix(part["ref"]) in ("U", "IC") and len(part["pads"]) >= 3:
            for pad in part["pads"]:
                net = pad["net"]
                if net and not ground(net) and (pad["power"] or rail_name(net)) and net in hot:
                    ref, at = min(hot[net], key=lambda c: math.dist(c[1], pad["at"]))
                    out.append((f'{part["ref"]}:{pad["name"]}', net, ref, math.dist(at, pad["at"])))
    return out


def main():
    args = sys.argv[1:]
    limit = float(args[args.index("--within") + 1]) if "--within" in args else 3.0
    table = rows(args[0])
    near = [r for r in table if r["mm"] <= limit]
    dist = sorted(r["mm"] for r in table)
    back = [r for r in table if r["side"] != r["ic_side"]]
    print(f'{len(table)} capacitors, {len(near)} within {limit:g} mm ({100 * len(near) / max(1, len(table)):.0f} %), '
          f'median {dist[len(dist) // 2]:.2f} mm, worst {dist[-1]:.2f} mm, '
          f'{len(back)} on the other side than their pin ({sum(r["mm"] <= limit for r in back)} of them within)')
    supply = pins(args[0])
    far = sorted(supply, key=lambda p: -p[3])
    print(f'{len(supply)} supply pins with a capacitor on their net, '
          f'{sum(p[3] <= limit for p in supply)} with one within {limit:g} mm, worst '
          + ", ".join(f"{p[0]} {p[3]:.1f} mm" for p in far[:3]))
    if "--table" in args:
        for r in sorted(table, key=lambda r: (r["net"], r["mm"])):
            print(f'{r["cap"]:6} {r["value"]:16} {r["net"]:22} {r["side"]} {r["pin"]:9} {r["ic_side"]} '
                  f'pads {r["ic_pads"]:3} pins {r["pins_on_net"]:2} {r["mm"]:6.2f}')


if __name__ == "__main__":
    main()
