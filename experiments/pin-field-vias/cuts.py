#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
#
# cuts.py <routed .kicad_pcb>...: the vias standing on another net's short link (pads' centres up to L apart, within KEEP of the segment).
import re,sys,math,itertools
L=float(__import__("os").environ.get("L","4")); KEEP=float(__import__("os").environ.get("KEEP","0.35"))
def block(s,start):
    d=0
    for j in range(start,len(s)):
        if s[j]=='(':d+=1
        elif s[j]==')':
            d-=1
            if d==0:return s[start:j+1]
for p in sys.argv[1:]:
    s=open(p).read()
    pads={}
    for m in re.finditer(r'\(footprint "', s):
        b=block(s,m.start())
        a=re.search(r'\(at ([\d.\-]+) ([\d.\-]+)(?: ([\d.\-]+))?\)',b); fx,fy,rot=float(a.group(1)),float(a.group(2)),float(a.group(3) or 0)
        for pm in re.finditer(r'\(pad "', b):
            pb=block(b,pm.start())
            a=re.search(r'\(at ([\d.\-]+) ([\d.\-]+)(?: ([\d.\-]+))?\)',pb); px,py=float(a.group(1)),float(a.group(2))
            net=re.search(r'\(net (?:\d+ )?"([^"]*)"',pb)
            if not net or not net.group(1): continue
            r=math.radians(rot); x=fx+px*math.cos(r)+py*math.sin(r); y=fy-px*math.sin(r)+py*math.cos(r)
            pads.setdefault(net.group(1),[]).append((x,y))
    links=[]
    for net,ps in pads.items():
        ps=list(set(ps))
        pairs=sorted((math.dist(a,b),i,j) for (i,a),(j,b) in itertools.combinations(enumerate(ps),2) if 1e-9<math.dist(a,b)<=L) if len(ps)<400 else []
        t=list(range(len(ps)))
        def root(n):
            while t[n]!=n: t[n]=t[t[n]]; n=t[n]
            return n
        for d,i,j in pairs:
            a,b=root(i),root(j)
            if a!=b: t[a]=b; links.append((net,ps[i],ps[j],d))
    vias=[]
    for m in re.finditer(r'\(via\b[^()]*(?:\((?:[^()]|\([^()]*\))*\)[^()]*)*\)', s):
        t=m.group(0)
        a=re.search(r'\(at ([\d.\-]+) ([\d.\-]+)\)',t); n=re.search(r'\(net (?:\d+ )?"([^"]*)"',t)
        vias.append((float(a.group(1)),float(a.group(2)),n.group(1) if n else ""))
    cut=0
    for x,y,n in vias:
        for net,a,b,d in links:
            if net==n: continue
            ux,uy=(b[0]-a[0])/d,(b[1]-a[1])/d
            al=max(0,min(d,(x-a[0])*ux+(y-a[1])*uy))
            if math.hypot(x-a[0]-al*ux,y-a[1]-al*uy)<KEEP:
                cut+=1; break
    print(f"{p.split('/')[-3][-34:]:36} vias {len(vias):5} short links {len(links):5} vias cutting one {cut:4} ({100*cut/max(1,len(vias)):.0f} %)")
