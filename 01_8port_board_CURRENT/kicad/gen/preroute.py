"""Planes, the HDMI pin to ESD diode tracks, and a via for every GND and +5V pad. Everything drawn here is locked."""
import pcbnew,sys,os
HW=os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','hardware'); F=f'{HW}/earc_header.kicad_pcb'
b=pcbnew.LoadBoard(F); mm=pcbnew.FromMM; V=lambda x,y:pcbnew.VECTOR2I(mm(40+x),mm(40+y))
L=dict(F=pcbnew.F_Cu,G=pcbnew.In1_Cu,P=pcbnew.In2_Cu,B=pcbnew.B_Cu); N=b.GetNetInfo().NetsByName()
def net(n):
    assert n in N,n; return N[n]
def T(n,l,w,*pts):
    for p,q in zip(pts,pts[1:]):
        if p==q: continue
        t=pcbnew.PCB_TRACK(b); t.SetStart(V(*p)); t.SetEnd(V(*q)); t.SetWidth(mm(w)); t.SetLayer(L[l]); t.SetNet(net(n)); t.SetLocked(True); b.Add(t)
def Via(n,*pts,d=.6,h=.3):
    for p in pts:
        v=pcbnew.PCB_VIA(b); v.SetPosition(V(*p)); v.SetWidth(mm(d)); v.SetDrill(mm(h)); v.SetNet(net(n)); v.SetLocked(True); b.Add(v)
def Z(n,l,pts,pr=0,cl=.2,solid=False,name=''):
    z=pcbnew.ZONE(b); z.SetLayer(L[l]); z.SetNet(net(n)); o=z.Outline(); o.NewOutline()
    for p in pts: o.Append(V(*p))
    z.SetAssignedPriority(pr); z.SetLocalClearance(mm(cl)); z.SetMinThickness(mm(.2)); z.SetThermalReliefGap(mm(.25)); z.SetThermalReliefSpokeWidth(mm(.35))
    z.SetPadConnection(pcbnew.ZONE_CONNECTION_FULL if solid else pcbnew.ZONE_CONNECTION_THERMAL); z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS); z.SetZoneName(name or f'{n} {l}'); b.Add(z); return z
def Keep(layers,pts,name,tracks=True,pour=True):
    z=pcbnew.ZONE(b); z.SetIsRuleArea(True); s=pcbnew.LSET(); [s.AddLayer(L[l]) for l in layers]; z.SetLayerSet(s); o=z.Outline(); o.NewOutline()
    for p in pts: o.Append(V(*p))
    z.SetDoNotAllowTracks(tracks); z.SetDoNotAllowVias(tracks); z.SetDoNotAllowZoneFills(pour); z.SetDoNotAllowPads(False); z.SetDoNotAllowFootprints(False); z.SetZoneName(name); b.Add(z)

import math
full=[(.5,.5),(99.5,.5),(99.5,99.5),(.5,99.5)]
Z('GND','G',full); Z('+5V','P',full)
for x,y in ((3.5,3.1),(96.5,3.1),(3.5,96.9),(96.5,96.9),(50,58)): Keep('FB',[(x+3.2*math.cos(k*math.pi/8),y+3.2*math.sin(k*math.pi/8)) for k in range(16)],'ROUTE ONLY screw head',pour=False)
# HDMI signals: straight from each connector pin through its ESD diode pad. Left-hand tile coordinates; ports 5-8 are the same turned half round
TY=[16,38.67,61.33,84]
for i in range(8):
    g=(lambda x,y:(round(x,3),round(TY[i%4]+y,3))) if i<4 else (lambda x,y:(round(100-x,3),round(TY[i%4]-y,3)))
    for n,w,pts in (('CEC_L',.15,[(27.75,1.79),(26.45,1.79),(26.3,1.64),(26.3,-.45),(26.15,-.6),(25.45,-.6)]),('ARC',.2,[(27.75,2.29),(26.15,2.29),(25.95,2.09),(25.95,1.0),(25.75,.8),(25.45,.8)]),
      ('SCL_L',.15,[(27.75,2.79),(25.9,2.79),(25.45,2.34),(25.45,2.2)]),('SDA_L',.15,[(27.75,3.29),(26.1,3.29),(25.79,3.6),(25.45,3.6)]),('5V_P',.2,[(27.75,4.29),(26.3,4.29),(25.59,5.0),(25.45,5.0)]),('HPD',.15,[(27.75,4.79),(26.35,4.79),(26.2,4.94),(26.2,6.75),(26.05,6.9),(25.45,6.9)])): T(f'/Port {i+1}/{n}','F',w,*[g(*q) for q in pts])
    T(f'/Port {i+1}/5V_P','F',.25,g(25.45,5.0),g(25.5,5.95)); Via(f'/Port {i+1}/5V_P',g(25.5,5.95))
def fanout():
    pads=[x for f in b.GetFootprints() for x in f.Pads()]; trk=list(b.GetTracks())
    rules=[z for z in b.Zones() if z.GetIsRuleArea() and z.GetDoNotAllowVias()]; pours=[z for z in b.Zones() if not z.GetIsRuleArea() and z.GetLayer() in(L['F'],L['B'])]
    smd=[(x.GetNetname(),x.GetEffectivePolygon(L['F'])) for x in pads if x.GetAttribute()==pcbnew.PAD_ATTRIB_SMD and x.IsOnLayer(L['F'])]
    planes={z.GetNetname():z for z in b.Zones() if z.GetNetname() in('GND','+5V') and z.GetLayer() in(L['G'],L['P'])}
    P=lambda v:(v.x/1e6-40,v.y/1e6-40)
    OB=[]  # obstacles: (kind, net, shape on F, shape on B, position, drill)
    def add(i):
        on=lambda l:i.GetEffectiveShape(l) if i.IsOnLayer(l) else None
        OB.append((i.GetNetname(),on(L['F']),on(L['B']),P(i.GetPosition()),(max(i.GetDrillSize().x,i.GetDrillSize().y) if i.Type()==pcbnew.PCB_PAD_T else i.GetDrill() if i.Type()==pcbnew.PCB_VIA_T else 0)/1e6))
    for i in pads+trk: add(i)
    def free(n,p,q,w,vr=.3,c=.16):
        if not(.8<q[0]<99.2 and .8<q[1]<99.2) or not planes[n].Outline().Collide(V(*q)): return False
        sg=pcbnew.SEG(V(*p),V(*q)); pt=pcbnew.SEG(V(*q),V(*q))
        for z in rules:
            if z.Outline().Collide(sg,mm(.32)): return False
        for z in pours:
            if z.GetNetname()!=n and z.GetLayer()==L['F'] and z.Outline().Collide(pt,mm(vr+.2)): return False
            if z.GetNetname()!=n and z.GetLayer()==L['F'] and z.Outline().Collide(sg,mm(w/2+.2)): return False
        if any(nn==n and s.Collide(V(*q),mm(.24)) for nn,s in smd): return False
        for nn,sf,sb,pos,dr in OB:
            if abs(pos[0]-q[0])>14 and dr: continue
            if dr and math.hypot(pos[0]-q[0],pos[1]-q[1])<dr/2+.15+.26: return False
            if nn==n: continue
            if sf and (sf.Collide(sg,mm(w/2+c)) or sf.Collide(pt,mm(vr+(2.05 if nn.endswith('SHIELD') else c)))): return False
            if sb and sb.Collide(pt,mm(vr+(.21 if '5V_POE' in nn or nn=='+5V' else c))): return False
        return True
    done=0; bad=[]
    touched={}  # pads that already have a locked track or via of their own net
    for x in pads:
        n=x.GetNetname()
        if n not in planes or x.GetParentFootprint().GetReference() in('J3',) or x.GetAttribute()!=pcbnew.PAD_ATTRIB_SMD or not x.GetNumber(): continue
        if any(t.GetNetname()==n and t.GetEffectiveShape(L['F']).Collide(x.GetPosition(),mm(.35)) for t in trk if t.IsOnLayer(L['F'])): continue
        if n=='+5V' and any(z.GetNetname()==n and z.GetLayer()==L['F'] and z.Outline().Collide(x.GetPosition()) for z in pours): continue
        f=x.GetParentFootprint(); p=P(x.GetPosition()); s=x.GetSize(); small=min(s.x,s.y)/1e6; w=min(.3,small) if small>.28 else .2; hs=max(s.x,s.y)/2e6
        fp=P(f.GetPosition()); ok=False
        ring=f.GetReference()=='U1'
        cand=[]
        for r in [k*.05 for k in range(10,72)]:
            for k in range(16):
                t=k*math.pi/8; q=(round(p[0]+r*math.cos(t),3),round(p[1]+r*math.sin(t),3))
                inward=math.hypot(q[0]-fp[0],q[1]-fp[1])<math.hypot(p[0]-fp[0],p[1]-fp[1])
                cand.append((r+(.0 if (inward if ring else not inward) else 1.2 if ring else .25),q))
        for _,q in sorted(cand):
            if x.GetEffectivePolygon(L['F']).Collide(V(*q),mm(.24)): continue   # no via in pad
            if free(n,p,q,w):
                T(n,'F',w,p,q); Via(n,q); k=list(b.GetTracks())[-2:]; 
                for i in b.GetTracks():
                    if i.GetNetname()==n and (math.dist(P(i.GetPosition()),q)<.01 or (i.Type()==pcbnew.PCB_TRACE_T and math.dist(P(i.GetEnd()),q)<.01)): add(i)
                ok=True; done+=1; break
        if not ok: bad.append(f"{f.GetReference()}.{x.GetNumber()}")
    print('plane fan-out',done,'failed',bad)
fanout()
pcbnew.ZONE_FILLER(b).Fill(b.Zones())
pcbnew.SaveBoard(F,b); print('tracks',len(b.GetTracks()))
