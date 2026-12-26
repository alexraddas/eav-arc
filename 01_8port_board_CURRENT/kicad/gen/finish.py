"""After routing: drop the routing-only keepouts, add ground fills and stitching vias. usage: finish.py in.kicad_pcb out.kicad_pcb"""
import pcbnew,sys,math
b=pcbnew.LoadBoard(sys.argv[1]); mm=pcbnew.FromMM; V=lambda x,y:pcbnew.VECTOR2I(mm(40+x),mm(40+y))
# the locked 5V_P escape vias: drop the ones the router did not use
gone=[]
for v in [t for t in b.GetTracks() if t.Type()==pcbnew.PCB_VIA_T and t.GetNetname().endswith('/5V_P') and t.IsLocked()]:
    hit=[t for t in b.GetTracks() if t.Type()==pcbnew.PCB_TRACE_T and t.GetNetname()==v.GetNetname() and t.HitTest(v.GetPosition(),mm(.3))]
    if any(t.GetLayer()==pcbnew.B_Cu for t in hit): continue
    gone.append(v)
    if len(hit)==1: gone.append(hit[0])
for t in gone: b.Delete(t)
for z in list(b.Zones()):
    if z.GetZoneName().startswith('ROUTE ONLY') or z.GetZoneName() in('GND F','GND B'): b.Delete(z)
N=b.GetNetInfo().NetsByName(); gnd=N['GND']
plane=next(z for z in b.Zones() if z.GetNetname()=='GND' and z.GetLayer()==pcbnew.In1_Cu)
for l,n in((pcbnew.F_Cu,'GND F'),(pcbnew.B_Cu,'GND B')):
    z=plane.Duplicate(False).Cast(); z.SetLayer(l); z.SetZoneName(n); b.Add(z)
# stitching vias: grid + chosen spots, only where nothing else is near on any layer
seg=[(t,t.GetStart().x/1e6-40,t.GetStart().y/1e6-40,t.GetEnd().x/1e6-40,t.GetEnd().y/1e6-40,t.GetWidth(pcbnew.F_Cu)/2e6 if t.Type()==pcbnew.PCB_VIA_T else t.GetWidth()/2e6) for t in b.GetTracks()]
pads=[p for f in b.GetFootprints() for p in f.Pads()]; keep=[z for z in b.Zones() if z.GetIsRuleArea() and z.GetDoNotAllowVias()]
other=[z for z in b.Zones() if not z.GetIsRuleArea() and z.GetNetname()!='GND' and z.GetLayer() in(pcbnew.F_Cu,pcbnew.B_Cu)]
def d(px,py,a): 
    _,x0,y0,x1,y1,w=a; L=(x1-x0)**2+(y1-y0)**2; t=0 if L==0 else max(0,min(1,((px-x0)*(x1-x0)+(py-y0)*(y1-y0))/L)); return math.hypot(px-x0-t*(x1-x0),py-y0-t*(y1-y0))-w
new=[]
def ok(x,y,r=.3,c=.22):
    if not(1<x<99 and 1<y<99): return False
    if not plane.Outline().Collide(V(x,y)) or plane.Outline().CollideEdge(V(x,y),None,mm(r+.3)): return False
    for a in seg:
        if d(x,y,a)<r+(2.05 if a[0].GetNetname().endswith('SHIELD') else c if a[0].GetNetname()!='GND' else .25): return False
    for p in pads:
        if p.GetParentFootprint().GetReference().startswith('FID'):
            if math.hypot(p.GetPosition().x/1e6-40-x,p.GetPosition().y/1e6-40-y)<1.5: return False
            continue
        q=p.GetEffectivePolygon(pcbnew.F_Cu) 
        if q.Collide(V(x,y),mm(r+(2.05 if p.GetNetname().endswith('SHIELD') else c if p.GetNetname()!='GND' else .1))): return False
        if p.GetDrillSize().x and math.hypot(p.GetPosition().x/1e6-40-x,p.GetPosition().y/1e6-40-y)<max(p.GetDrillSize().x,p.GetDrillSize().y)/2e6+r+.3: return False
    for z in keep+other:
        if z.Outline().Collide(V(x,y),mm(r+.25)): return False
    return all(math.hypot(x-a,y-e)>.9 for a,e in new)
def via(x,y):
    v=pcbnew.PCB_VIA(b); v.SetPosition(V(x,y)); v.SetWidth(mm(.6)); v.SetDrill(mm(.3)); v.SetNet(gnd); b.Add(v); new.append((x,y))
def near(x,y,R):
    for k in range(int(R/.25)+1):
        for a in range(max(1,k*8)):
            t=2*math.pi*a/max(1,k*8); p=(round(x+k*.25*math.cos(t),2),round(y+k*.25*math.sin(t),2))
            if ok(*p): via(*p); return True
    return False
miss=0
for x in range(4,98,6):
    for y in range(3,98,6): miss+=not near(x,y,2.5)
print('stitching vias',len(new),'spots without room',miss)
pcbnew.ZONE_FILLER(b).Fill(b.Zones()); pcbnew.SaveBoard(sys.argv[2],b)
