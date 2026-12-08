#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""geom.py <board.kicad_pcb>: per TMDS chain of the tester's board, the pads' absolute places
(FPGA, series resistors, socket), the rows' geometry against the FPGA's pads, and what stands
between. Reads only; a diagnosis aid."""
import math, re, sys

def parse(text):
    tokens = re.findall(r'"(?:[^"\\]|\\.)*"|[()]|[^\s()]+', text)
    stack = [[]]
    for token in tokens:
        if token == '(':
            stack.append([])
        elif token == ')':
            done = stack.pop(); stack[-1].append(done)
        else:
            stack[-1].append(token[1:-1] if token.startswith('"') else token)
    return stack[0][0]

def find(node, key):
    return [child for child in node if isinstance(child, list) and child and child[0] == key]

def footprints(board):
    out = {}
    for fp in find(board, 'footprint'):
        at = find(fp, 'at')[0]
        x, y = float(at[1]), float(at[2]); angle = float(at[3]) if len(at) > 3 else 0.0
        ref = next((p[2] for p in find(fp, 'property') if p[1] == 'Reference'), '?')
        layer = find(fp, 'layer')[0][1]
        pads = []
        for pad in find(fp, 'pad'):
            pat = find(pad, 'at')[0]
            px, py = float(pat[1]), float(pat[2])
            pangle = float(pat[3]) if len(pat) > 3 else 0.0
            a = math.radians(angle)
            # KiCad rotates clockwise on screen (y down): x' = x cos + y sin, y' = -x sin + y cos.
            ax = x + px * math.cos(a) + py * math.sin(a)
            ay = y - px * math.sin(a) + py * math.cos(a)
            size = find(pad, 'size')[0]
            w, h = float(size[1]), float(size[2])
            if round(pangle) % 180 == 90:
                w, h = h, w
            net = find(pad, 'net')
            name = net[0][-1] if net else ''
            pads.append(dict(pad=pad[1], x=ax, y=ay, w=w, h=h, net=name, kind=pad[2]))
        out[ref] = dict(ref=ref, x=x, y=y, angle=angle, layer=layer, pads=pads, name=fp[1])
    return out

if __name__ == '__main__':
    board = parse(open(sys.argv[1]).read())
    fps = footprints(board)
    nets = {}
    for fp in fps.values():
        for pad in fp['pads']:
            nets.setdefault(pad['net'], []).append((fp['ref'], pad))
    u1 = fps['U1']
    print(f"U1 at {u1['x']:.2f},{u1['y']:.2f} angle {u1['angle']} {u1['layer']}; J6 at {fps['J6']['x']:.2f},{fps['J6']['y']:.2f} angle {fps['J6']['angle']}")
    for name in ('d0', 'd1', 'd2', 'clk'):
        print(f'== {name}')
        for net in (f'/tmds_{name}_p', f'/tmds_{name}_n', f'/HDMI_{name.upper()}_P', f'/HDMI_{name.upper()}_N'):
            print('  ', net, '; '.join(f"{ref}.{pad['pad']} ({pad['x']:.2f},{pad['y']:.2f}) {pad['w']:.2f}x{pad['h']:.2f}" for ref, pad in nets.get(net, [])))
        # the row: the two resistors' centres, the FPGA pads' middle, the direction out of the FPGA
        fp_p = [pad for ref, pad in nets[f'/tmds_{name}_p'] if ref == 'U1'][0]
        fp_n = [pad for ref, pad in nets[f'/tmds_{name}_n'] if ref == 'U1'][0]
        r_p = [(ref, pad) for ref, pad in nets[f'/tmds_{name}_p'] if ref != 'U1'][0]
        r_n = [(ref, pad) for ref, pad in nets[f'/tmds_{name}_n'] if ref != 'U1'][0]
        mid_u = ((fp_p['x'] + fp_n['x']) / 2, (fp_p['y'] + fp_n['y']) / 2)
        mid_r = ((r_p[1]['x'] + r_n[1]['x']) / 2, (r_p[1]['y'] + r_n[1]['y']) / 2)
        out = (mid_u[0] - u1['x'], mid_u[1] - u1['y'])
        norm = math.hypot(*out); out = (out[0] / norm, out[1] / norm)
        to = (mid_r[0] - mid_u[0], mid_r[1] - mid_u[1]); dist = math.hypot(*to)
        cosine = (to[0] * out[0] + to[1] * out[1]) / dist
        # order: the cross product of (pad p -> pad n) with the direction to the row, at both ends
        def cross(a, b): return a[0] * b[1] - a[1] * b[0]
        at_u = cross((fp_n['x'] - fp_p['x'], fp_n['y'] - fp_p['y']), to)
        at_r = cross((r_n[1]['x'] - r_p[1]['x'], r_n[1]['y'] - r_p[1]['y']), to)
        rows = math.hypot(r_n[1]['x'] - r_p[1]['x'], r_n[1]['y'] - r_p[1]['y'])
        print(f"   FPGA pads' middle ({mid_u[0]:.2f},{mid_u[1]:.2f}) -> row's near pads' middle ({mid_r[0]:.2f},{mid_r[1]:.2f}): {dist:.2f} mm, "
              f"{math.degrees(math.acos(max(-1, min(1, cosine)))):.0f} deg off the pads' way out; row's pads {rows:.2f} apart; "
              f"order {'same' if at_u * at_r > 0 else 'CROSSED'} (sines {at_u / (dist * math.hypot(fp_n['x'] - fp_p['x'], fp_n['y'] - fp_p['y'])):.2f}, {at_r / (dist * rows):.2f})")
        # which pad of the resistor faces the FPGA
        for ref, pad in (r_p, r_n):
            other = [p for p in fps[ref]['pads'] if p['pad'] != pad['pad']][0]
            near = math.hypot(pad['x'] - mid_u[0], pad['y'] - mid_u[1]); far = math.hypot(other['x'] - mid_u[0], other['y'] - mid_u[1])
            print(f"   {ref} ({fps[ref]['name']}, {fps[ref]['layer']}, angle {fps[ref]['angle']}): its FPGA-side pad {near:.2f} from the pins, its other pad {far:.2f}{'  TURNED AWAY' if far < near else ''}")
        # other parts' pads within the box between
        x0, x1 = sorted((mid_u[0], mid_r[0])); y0, y1 = sorted((mid_u[1], mid_r[1]))
        between = set()
        for fp in fps.values():
            if fp['ref'] in ('U1', r_p[0], r_n[0]) or fp['layer'] != u1['layer']:
                continue
            for pad in fp['pads']:
                if x0 - 0.5 <= pad['x'] <= x1 + 0.5 and y0 - 0.5 <= pad['y'] <= y1 + 0.5:
                    between.add(f"{fp['ref']}({pad['net']})")
        print('   pads in the box between:', ', '.join(sorted(between)) or 'none')
