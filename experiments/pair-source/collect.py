#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""collect.py <judge directory>: the tables of queue_judge.sh, as far as its runs are through.

Per run: KiCad's unconnected items, the new findings by the strict rule, the router's pairs (found,
links, links coupled, coupled length, links given up) and, on the tester's board, the TMDS links
the router coupled at the socket (of 4, the named pairs) and at the FPGA (of 4, the nets behind the
series resistors), with the share of the eight links' track that runs parallel within 1.5 x (width
+ gap) (links.py). Then the short tier's result boards by their hashes."""
import hashlib, json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import links

ROOT = '/home/flo/programming/pcb-maker/build/scratch/pair-source'

def count(value):
    if isinstance(value, dict):
        return sum(count(item) for item in value.values())
    if isinstance(value, list):
        return len(value)
    return int(value or 0)

def row(run, tester):
    if not os.path.exists(run + '.exit'):
        return None
    status = open(run + '.exit').read().strip()
    try:
        verdict = json.load(open(os.path.join(run, 'verdict.json')))
        report = None
        for name in ('board-layout.json', 'board-router.json'):
            path = os.path.join(run, name)
            if os.path.exists(path):
                data = json.load(open(path))
                report = data.get('routed', data) if name == 'board-layout.json' else data
                break
        pairs = (report or {}).get('diff_pairs') or {}
        behind = [p for p in pairs.get('pairs', []) if 'continues' in p.get('source', '')]
        cells = [f"exit {status}", str(verdict.get('kicad_unconnected_items')), str(count(verdict.get('new_findings_strict'))),
                 f"{pairs.get('found')} / {pairs.get('links')} / {pairs.get('links_coupled')}", f"{pairs.get('coupled_mm', 0):.0f}",
                 f"{pairs.get('given_up', 0)}", f"{len(behind)} / {sum(1 for p in behind if p.get('links_coupled', 0) > 0)}"]
        if tester:
            rows, _ = links.report(run)
            socket = sum(1 for r in rows if r[1] == 'R->J6' and r[5].startswith('coupled'))
            fpga = sum(1 for r in rows if r[1] == 'FPGA->R' and r[5].startswith('coupled'))
            length = sum(r[2] for r in rows)
            share = sum(r[2] * r[3] for r in rows) / length if length else 0.0
            cells += [f"{socket} of 4", f"{fpga} of 4", f"{share:.2f}"]
        return cells
    except Exception as error:  # a run cut short has no report
        return [f"exit {status}", f"no report: {error}"]

def table(title, names, directory, tester):
    head = ['run', 'exit', 'unconnected', 'new strict', 'pairs found / links / coupled', 'coupled mm', 'links given up', 'behind series parts: pairs / coupled']
    if tester:
        head += ['TMDS coupled at the socket', 'TMDS coupled at the FPGA', 'parallel share of the TMDS track']
    print(f'## {title}\n')
    print('| ' + ' | '.join(head) + ' |')
    print('|' + ' --- |' * len(head))
    for name in names:
        cells = row(os.path.join(directory, name), tester)
        print('| ' + ' | '.join([name] + (cells or ['not run'])) + ' |')
    print()

def identity(out):
    print('## The short tier: the result boards on both sides\n')
    sides = {}
    for side in ('main', 'links'):
        directory = os.path.join(out, 'tier', f'short-{side}')
        if not os.path.exists(os.path.join(out, 'tier', f'short-{side}.log')):
            print(f'{side}: not through\n')
            return
        boards = {}
        for task in sorted(os.listdir(directory)):
            result = os.path.join(directory, task, 'layout', 'result')
            if not os.path.isdir(result):
                continue
            files = sorted(f for f in os.listdir(result) if f.endswith('.kicad_pcb'))
            data = open(os.path.join(result, files[0]), 'rb').read() if files else b''
            boards[task] = hashlib.sha256(data).hexdigest()[:16] if data else 'empty'
        sides[side] = boards
    print('| board | main | links | |')
    print('| --- | --- | --- | --- |')
    same = 0
    for task in sorted(set(sides['main']) | set(sides['links'])):
        a, b = sides['main'].get(task, 'missing'), sides['links'].get(task, 'missing')
        ok = a == b and a not in ('empty', 'missing')
        same += ok
        print(f"| {task} | {a} | {b} | {'identical' if ok else 'DIFFERENT OR EMPTY'} |")
    print(f"\n{same} of {len(set(sides['main']) | set(sides['links']))} boards identical and not empty.\n")

if __name__ == '__main__':
    out = sys.argv[1]
    seeds = (1, 101, 201)
    print('# pair-source judge\n')
    print('main = build/bin/pcb-maker-main-aa16a857; links = the branch pair-source-links. Rows marked "not run" are still queued.\n')
    table("The tester's board as imported, layouts, main, pairs requested (before)", [f'dp-s{s}' for s in seeds], os.path.join(ROOT, 'base'), True)
    table("The tester's board, layouts with main on the variants (swap: the FPGA's pair pins exchanged; keep: a keepout in front of the socket's pair pins; keepswap: both)",
          [f'{v}-main-s{s}' for v in ('swap', 'keep', 'keepswap') for s in seeds], os.path.join(out, 'layout'), True)
    table("The tester's board, route mode on those layouts' placements, main against links",
          [f'{v}-s{s}-{side}' for v in ('base', 'swap', 'keepswap') for s in seeds for side in ('main', 'links')], os.path.join(out, 'route'), True)
    table('Sisu_SSE-9, eis and hdmi-mipi-bridge, route mode, main against links',
          [f'{b}-{side}' for b in ('sisu', 'eis', 'hdmi') for side in ('main', 'links')], os.path.join(out, 'route'), False)
    identity(out)
