#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The sides of the designers' boards against the tool's:
census.py <compact-outline scratch> <tag> [--parts]
Per board: the parts on the back of the designer's board and of the
tool's layout (runs/<tag>/<name>-default/result), by kind; then the pooled
table by kind. A part's kind is read from its reference, its pads and its
courtyard: through-hole, connector/switch (a part someone reaches), an IC
of 32 pads and more, a smaller IC, a two-pad passive, another small part."""
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path


def parse(text):
    """A minimal s-expression reader: lists of lists and strings."""
    stack, token, i, n = [[]], None, 0, len(text)
    while i < n:
        c = text[i]
        if c == "(":
            stack.append([])
        elif c == ")":
            done = stack.pop()
            stack[-1].append(done)
        elif c == '"':
            j = i + 1
            out = []
            while text[j] != '"':
                if text[j] == "\\":
                    j += 1
                out.append(text[j])
                j += 1
            stack[-1].append("".join(out))
            i = j
        elif not c.isspace():
            j = i
            while j < n and not text[j].isspace() and text[j] not in "()":
                j += 1
            stack[-1].append(text[i:j])
            i = j - 1
        i += 1
    return stack[0][0]


def footprints(path):
    root = parse(Path(path).read_text())
    parts = {}
    for form in root:
        if not isinstance(form, list) or form[0] != "footprint":
            continue
        fields = {}
        pads, through, xs, ys, nets = 0, 0, [], [], set()
        layer = None
        for child in form[2:]:
            if not isinstance(child, list):
                continue
            if child[0] == "layer":
                layer = child[1]
            elif child[0] == "property" and child[1] in ("Reference", "Value"):
                fields[child[1]] = child[2]
            elif child[0] == "fp_text" and child[1] == "reference":
                fields.setdefault("Reference", child[2])
            elif child[0] == "pad":
                if child[2] == "np_thru_hole":
                    continue
                pads += 1
                through += child[2] == "thru_hole"
                for sub in child[3:]:
                    if isinstance(sub, list) and sub[0] == "at":
                        xs.append(float(sub[1]))
                        ys.append(float(sub[2]))
                    if isinstance(sub, list) and sub[0] == "net":
                        nets.add(sub[-1])
        reference = fields.get("Reference", "?")
        if pads == 0:
            continue
        span = (max(xs) - min(xs), max(ys) - min(ys)) if xs else (0, 0)
        parts.setdefault(reference, {"layer": layer, "library": form[1], "pads": pads, "through": through,
                                     "span": span, "nets": nets, "value": fields.get("Value", "")})
    return parts


def kind(reference, part):
    prefix = re.sub(r"[0-9_.\-]+.*$", "", reference).upper()
    library = part["library"].lower()
    if prefix in ("J", "P", "CN", "CON", "USB", "X", "XS", "SW", "S", "BTN", "BT", "KEY", "K", "MX") and prefix != "X" \
            or any(word in library for word in ("connector", "conn_", "switch", "button", "battery", "usb", "header")):
        return "through-hole reached" if part["through"] else "SMD reached"
    if part["through"]:
        return "through-hole other"
    if part["pads"] >= 32:
        return "IC >= 32 pads"
    if part["pads"] > 2 and prefix in ("U", "IC", "Q", "T", "VR", "REG"):
        return "IC/transistor < 32 pads"
    if prefix == "C":
        return "capacitor"
    if prefix == "R":
        return "resistor"
    if prefix in ("D", "LED"):
        return "diode/LED"
    if prefix in ("L", "FB", "F", "Y", "X"):
        return "inductor/crystal/fuse"
    return "other SMD"


def main():
    scratch, tag = Path(sys.argv[1]), sys.argv[2]
    boards = json.loads((scratch / "all.json").read_text())
    pooled = defaultdict(lambda: [0, 0, 0, 0])  # designer front, back, tool front, back
    agree = defaultdict(lambda: [0, 0])
    print("| Board | Parts matched | Designer: back, of them SMD | Designer's back by kind | Tool: back | Tool's back by kind | Same side |")
    print("| --- " * 7 + "|")
    one_sided = [0, 0]
    two_sided = []
    for name, facts in sorted(boards.items(), key=lambda item: item[1]["parts"]):
        designer = footprints(facts["designer"])
        result = scratch / "runs" / tag / f"{name}-default" / "result"
        files = sorted(result.glob("*.kicad_pcb")) if result.exists() else []
        if not files:
            print(f"| {name} | no result | | | | | |")
            continue
        tool = footprints(files[0])
        common = [ref for ref in tool if ref in designer]
        back = lambda parts: [ref for ref in common if parts[ref]["layer"] == "B.Cu"]
        by_kind = lambda refs, parts: ", ".join(f"{count} {what}" for what, count in
                                                Counter(kind(ref, parts[ref]) for ref in refs).most_common())
        d_back, t_back = back(designer), back(tool)
        # The designer's sides up to a mirror: the fuller side is the front.
        flipped = len(d_back) > len(common) / 2
        d_side = lambda ref: (designer[ref]["layer"] == "B.Cu") != flipped
        same = sum(d_side(ref) == (tool[ref]["layer"] == "B.Cu") for ref in common)
        d_minor = [ref for ref in common if d_side(ref)]
        one_sided[0] += not d_minor
        one_sided[1] += not t_back
        for ref in common:
            what = kind(ref, designer[ref])
            pooled[what][1 if d_side(ref) else 0] += 1
            pooled[what][3 if tool[ref]["layer"] == "B.Cu" else 2] += 1
            agree[what][0] += d_side(ref) == (tool[ref]["layer"] == "B.Cu")
            agree[what][1] += 1
        smd = sum(not designer[ref]["through"] for ref in d_minor)
        print(f"| {name} | {len(common)} of {len(tool)} | {len(d_minor)}, {smd}{' (mirrored)' if flipped else ''} | "
              f"{by_kind(d_minor, designer)} | {len(t_back)} | {by_kind(t_back, tool)} | {same} |")
        if len(d_minor) >= 10:
            # Decoupling: a capacitor whose nets are all rails (more than 8 parts).
            size = Counter(net for part in designer.values() for net in part["nets"])
            rail = lambda ref: all(size[net] > 8 for net in designer[ref]["nets"])
            caps = [ref for ref in common if kind(ref, designer[ref]) == "capacitor"]
            two_sided.append((name, len(common), len(d_minor), sum(d_side(ref) for ref in caps), len(caps),
                              sum(d_side(ref) and rail(ref) for ref in caps), sum(rail(ref) for ref in caps),
                              max((designer[ref]["pads"] for ref in d_minor), default=0)))
        if "--parts" in sys.argv:
            for ref in sorted(d_minor):
                part = designer[ref]
                print(f"    designer back: {ref} {part['value']} {part['library']} pads {part['pads']} span {part['span'][0]:.1f} x {part['span'][1]:.1f}")
    print()
    print(f"one-sided boards: designers {one_sided[0]}, tool {one_sided[1]}")
    print()
    print("| Designers' two-sided board | Parts | On the less full side | Capacitors there, of all | Rail-to-rail capacitors there, of all | Most pads of a part there |")
    print("| --- " * 6 + "|")
    for name, parts, minor, caps_minor, caps, rail_minor, rails, pads in two_sided:
        print(f"| {name} | {parts} | {minor} | {caps_minor} of {caps} | {rail_minor} of {rails} | {pads} |")
    print()
    print("| Kind | Designers: main side | less full side | share | Tool: front | back | share | Same side |")
    print("| --- " * 8 + "|")
    for what, (df, db, tf, tb) in sorted(pooled.items(), key=lambda item: -sum(item[1][:2])):
        print(f"| {what} | {df} | {db} | {db / (df + db):.0%} | {tf} | {tb} | {tb / (tf + tb):.0%} | {agree[what][0]} of {agree[what][1]} |")


if __name__ == "__main__":
    main()
