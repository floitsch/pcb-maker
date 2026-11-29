#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The tables of docs/experiments/dense-spacing.md from evidence.py's outputs.

    tables.py night EVIDENCE.json     one stored night: ours against the designers'
    tables.py runs WITHIN.json        judge.sh's runs: within a board across placements,
                                      and the on side per board against the designer
    tables.py pico DESIGNER-DIR LABEL=RESULT-DIR...   one board's stored layouts

A pair's need is e_a + e_b, a part's escape width e = N * pitch / (4 * layers).
"""
import json
import math
import statistics as st
import sys
from collections import defaultdict
from pathlib import Path


def pearson(xs, ys):
    if len(xs) < 3:
        return float('nan')
    mx, my = st.mean(xs), st.mean(ys)
    den = math.sqrt(sum((x - mx) ** 2 for x in xs) * sum((y - my) ** 2 for y in ys))
    return sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / den if den else float('nan')


def ranks(values):
    order = sorted(range(len(values)), key=lambda i: values[i])
    out = [0.0] * len(values)
    i = 0
    while i < len(order):
        j = i
        while j + 1 < len(order) and values[order[j + 1]] == values[order[i]]:
            j += 1
        for k in range(i, j + 1):
            out[order[k]] = (i + j) / 2
        i = j + 1
    return out


def spearman(xs, ys):
    return pearson(ranks(xs), ranks(ys))


def mean(xs):
    xs = list(xs)
    return st.mean(xs) if xs else float('nan')


def night(path):
    data = {k: v for k, v in json.load(open(path)).items() if v and v.get('parts')}
    parts = [p for r in data.values() for p in r['parts'] if not p['fixed']]
    pairs = [p for r in data.values() for p in r['pairs']]
    print(f"boards with dense parts {len(data)}, movable dense parts {len(parts)}, pairs not both held {len(pairs)}")
    ours = [p['ours'] / p['need'] for p in pairs]
    theirs = [p['designer'] / p['need'] for p in pairs]
    print(f"pairs: gap over need, median ours {st.median(ours):.2f} designer {st.median(theirs):.2f}; "
          f"ours closer {sum(p['ours'] < p['designer'] - 0.1 for p in pairs)}, farther {sum(p['ours'] > p['designer'] + 0.1 for p in pairs)}")
    print("pairs by the scale k of the need: ours < k need <= designer | designer < k need <= ours | both below | both above "
          "(pairs, open pads on the two parts, pairs with an open pad)")
    for k in (1, 2, 4, 8):
        cells = []
        for a, b in ((True, False), (False, True), (True, True), (False, False)):
            chosen = [p for p in pairs if (p['ours'] < k * p['need']) == a and (p['designer'] < k * p['need']) == b]
            cells.append(f"{len(chosen)}, {mean(p['open'] for p in chosen):.1f}, {sum(p['open'] > 0 for p in chosen)}")
        print(f"  k={k}: " + ' | '.join(cells))
    opened = [p['open'] for p in parts]
    for key in ('free_e', 'free_2', 'nearest'):
        a = [p['ours'][key] for p in parts]
        b = [p['designer'][key] for p in parts]
        diff = [x - y for x, y in zip(a, b)]
        low = [o for o, x in zip(opened, diff) if x < -0.02]
        rest = [o for o, x in zip(opened, diff) if x >= -0.02]
        print(f"parts, {key}: median ours {st.median(a):.2f} designer {st.median(b):.2f}; ours lower on {sum(x < -0.02 for x in diff)}, "
              f"higher on {sum(x > 0.02 for x in diff)}; spearman(open, ours) {spearman(opened, a):+.2f}, (open, designer's) {spearman(opened, b):+.2f}, "
              f"(open, ours - designer's) {spearman(opened, diff):+.2f}; open pads per part where ours is lower {mean(low):.2f} (n {len(low)}), else {mean(rest):.2f} (n {len(rest)})")
    best = {}
    for name, r in data.items():
        for p in r['pairs']:
            for ref in (p['a'], p['b']):
                o, t = best.get((name, ref), (9e9, 9e9))
                best[(name, ref)] = (min(o, p['ours'] / p['need']), min(t, p['designer'] / p['need']))
    rows = [(best[(name, p['ref'])], p['open']) for name, r in data.items() for p in r['parts'] if not p['fixed'] and (name, p['ref']) in best]
    print(f"parts with a pair ({len(rows)}): spearman(open, the least gap/need of its pairs) {spearman([r[1] for r in rows], [r[0][0] for r in rows]):+.2f}, "
          f"(open, ours over the designer's) {spearman([r[1] for r in rows], [math.log((r[0][0] + 0.05) / (r[0][1] + 0.05)) for r in rows]):+.2f}")
    table = []
    for name, r in data.items():
        movable = [p for p in r['parts'] if not p['fixed']]
        if not movable:
            continue
        near = [p for p in r['pairs'] if min(p['ours'], p['designer']) < 4 * p['need']]
        table.append(dict(name=name, ours=(r['unconnected'] or 0) / r['copies'], designer=r['designer_unconnected'] or 0,
                          closer=sum(p['ours'] < p['designer'] - 0.1 for p in near), farther=sum(p['ours'] > p['designer'] + 0.1 for p in near),
                          free=mean(p['ours']['free_2'] - p['designer']['free_2'] for p in movable),
                          least=(min((p['ours'] / p['need'] for p in r['pairs']), default=float('nan')),
                                 min((p['designer'] / p['need'] for p in r['pairs']), default=float('nan')))))
    for label, chosen in (("ours worse than the designer's by more than 2 items", [x for x in table if x['ours'] > x['designer'] + 2]),
                          ("the others", [x for x in table if x['ours'] <= x['designer'] + 2])):
        print(f"{label}: {len(chosen)} boards; pairs within 4 need: ours closer {sum(x['closer'] for x in chosen)}, farther {sum(x['farther'] for x in chosen)}; "
              f"free_2 ours less the designer's {mean(x['free'] for x in chosen):+.3f}, boards below {sum(x['free'] < -0.01 for x in chosen)}, above {sum(x['free'] > 0.01 for x in chosen)}")
    if '--boards' in sys.argv:
        print("board | unconnected per cell ours | designer | least gap/need ours | designer | pairs within 4 need closer / farther | free_2 ours less designer's")
        for x in sorted(table, key=lambda x: -x['ours']):
            print(f"{x['name'][:44]:44} {x['ours']:6.1f} {x['designer']:4} {x['least'][0]:6.2f} {x['least'][1]:6.2f} {x['closer']:3}/{x['farther']:3} {x['free']:+.2f}")


def runs(path):
    data = json.load(open(path))
    groups = defaultdict(lambda: defaultdict(list))
    sides = defaultdict(list)
    for key, r in data.items():
        if not r or not r.get('parts'):
            continue
        run, name = key.split('/', 1)
        tier, _, side = run.split('-')
        movable = [p for p in r['parts'] if not p['fixed']]
        if not movable:
            continue
        unconnected = r['unconnected'] or 0
        group = (tier, name, side)
        groups['free share of the 2 mm ring, mean'][group].append((mean(p['ours']['free_2'] for p in movable), unconnected))
        groups['free share of the ring of width e, mean'][group].append((mean(p['ours']['free_e'] for p in movable), unconnected))
        if r['pairs']:
            groups['least gap/need of the pairs (capped at 8)'][group].append((min(8.0, min(p['ours'] / p['need'] for p in r['pairs'])), unconnected))
        if tier == 'sweep':
            near = [p for p in r['pairs'] if min(p['ours'], p['designer']) < 4 * p['need']]
            sides[(name, side)].append(dict(
                unconnected=unconnected / r['copies'], dense_open=sum(p['open'] for p in movable),
                free_e=mean(p['ours']['free_e'] - p['designer']['free_e'] for p in movable),
                free_2=mean(p['ours']['free_2'] - p['designer']['free_2'] for p in movable),
                closer=sum(p['ours'] < p['designer'] - 0.1 for p in near), farther=sum(p['ours'] > p['designer'] + 0.1 for p in near),
                least=min((p['ours'] / p['need'] for p in r['pairs']), default=float('nan')),
                designer=min((p['designer'] / p['need'] for p in r['pairs']), default=float('nan'))))
    print("within a board and a side across its seeds: the board's unconnected items against the measure (negative: more room, fewer open)")
    for label, by in groups.items():
        xs, ys, negative, positive = [], [], 0, 0
        for rows in by.values():
            if len(rows) < 3:
                continue
            sx, sy = st.pstdev([r[0] for r in rows]), st.pstdev([r[1] for r in rows])
            if sx < 1e-9 or sy < 1e-9:
                continue
            mx, my = st.mean(r[0] for r in rows), st.mean(r[1] for r in rows)
            xs += [r[0] - mx for r in rows]
            ys += [(r[1] - my) / sy for r in rows]
            c = pearson([r[0] for r in rows], [r[1] for r in rows])
            negative += c < 0
            positive += c > 0
        print(f"  {label:44} groups {negative + positive:3}, points {len(xs):3}, pooled r {pearson(xs, ys):+.2f}, negative in {negative}, positive in {positive}")
    print("the on side per board, the mean of its seeds: unconnected per cell on (off) | open pads on movable dense parts | free_e, free_2 ours less the designer's | "
          "pairs within 4 need closer / farther (the seeds summed) | least gap/need ours, designer's")
    names = sorted({n for n, s in sides if s == 'on'}, key=lambda n: -mean(x['unconnected'] for x in sides[(n, 'on')]))
    for name in names:
        on, off = sides[(name, 'on')], sides.get((name, 'off'), [])
        print(f"{name[:44]:44} {mean(x['unconnected'] for x in on):6.1f} ({mean(x['unconnected'] for x in off):6.1f}) {mean(x['dense_open'] for x in on):6.1f} "
              f"{mean(x['free_e'] for x in on):+.2f} {mean(x['free_2'] for x in on):+.2f} {sum(x['closer'] for x in on):3}/{sum(x['farther'] for x in on):3} "
              f"{mean(x['least'] for x in on):6.2f} {mean(x['designer'] for x in on):6.2f}")


def pico(designer, labelled):
    sys.path.insert(0, str(Path(__file__).parent))
    import evidence
    for item in labelled:
        label, directory = item.split('=', 1)
        r = evidence.measure_dirs(Path(directory), Path(designer), None)
        dense = sorted((p for p in r['parts']), key=lambda p: -p['n'])[:2]
        refs = {p['ref'] for p in dense}
        pair = next((p for p in r['pairs'] if {p['a'], p['b']} == refs), None)
        gap = f"gap {pair['ours']:.1f} mm (designer {pair['designer']:.1f}, need {pair['need']:.2f})" if pair else "held"
        parts = '; '.join(f"{p['ref']} N {p['n']} free_e {p['ours']['free_e']:.2f}/{p['designer']['free_e']:.2f} "
                          f"free_2 {p['ours']['free_2']:.2f}/{p['designer']['free_2']:.2f} open {p['open']:.0f}" for p in dense)
        print(f"{label}: unconnected {r['unconnected']}, {gap}; {parts}")


if __name__ == '__main__':
    if sys.argv[1] == 'night':
        night(sys.argv[2])
    elif sys.argv[1] == 'runs':
        runs(sys.argv[2])
    else:
        pico(sys.argv[2], sys.argv[3:])
