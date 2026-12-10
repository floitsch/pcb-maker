# Copyright (C) 2026 Florian Loitsch.
#
# Lists the segments and vias of a routed board inside a box, by net.
import re,sys
path,x0,y0,x1,y1=sys.argv[1],*map(float,sys.argv[2:6])
t=open(path).read()
nets={}
for m in re.finditer(r'\(net (\d+) "([^"]*)"\)',t): nets[m.group(1)]=m.group(2)
def inb(x,y): return x0<=x<=x1 and y0<=y<=y1
out={}
for m in re.finditer(r'\(segment\s*\(start ([-\d.]+) ([-\d.]+)\)\s*\(end ([-\d.]+) ([-\d.]+)\)\s*\(width ([\d.]+)\)\s*\(layer "([^"]+)"\)(.*?)\(net ("[^"]*"|\d+)',t,re.S):
    a=tuple(map(float,m.group(1,2)));b=tuple(map(float,m.group(3,4)))
    if inb(*a) or inb(*b):
        n=m.group(8).strip('"'); n=nets.get(n,n)
        out.setdefault(n,[]).append(f"{m.group(6)[:3]} {a[0]:.2f},{a[1]:.2f}>{b[0]:.2f},{b[1]:.2f}")
for m in re.finditer(r'\(via\s*(?:\w+\s*)?\(at ([-\d.]+) ([-\d.]+)\)(.*?)\(net ("[^"]*"|\d+)',t,re.S):
    a=tuple(map(float,m.group(1,2)))
    if inb(*a):
        n=m.group(4).strip('"'); n=nets.get(n,n)
        out.setdefault(n,[]).append(f"VIA {a[0]:.2f},{a[1]:.2f}")
for n in sorted(out): print(n, len(out[n]), '; '.join(out[n][:int(sys.argv[6]) if len(sys.argv)>6 else 12]))
