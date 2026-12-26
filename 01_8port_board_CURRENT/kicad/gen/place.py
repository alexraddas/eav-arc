"""Builds the board from the netlist: outline, stack-up, placement. Ports 1-4 run down the left edge, 5-8 down the right (turned half round)."""
import pcbnew,sys,os,math,json
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); import sx
HERE=os.path.dirname(os.path.abspath(__file__)); HW=os.path.join(HERE,'..','hardware'); BRD=f'{HW}/earc_header.kicad_pcb'
NET=sys.argv[1]; OX,OY=40,40; W,H=100,100
mm=pcbnew.FromMM
def V(x,y): return pcbnew.VECTOR2I(mm(OX+x),mm(OY+y))
PY=[16,38.67,61.33,84]   # tile centres
# left-hand tile: x from the board edge, y from the tile centre. Zero PCB covers x 0.5-24, y -9 to 9, USB to the left.
port={'J2':(2.09,7.62,90),'J3':(2.09,-7.62,90),'J1':(30.95,0,270),'C6':(37.4,6.3,90),
 'D8':(25.1,-0.6,180),'D7':(25.1,0.8,180),'D6':(25.1,2.2,180),'D5':(25.1,3.6,180),'D4':(25.1,5.0,180),'D3':(25.1,6.9,180),
 'D2':(4.5,4.05,0),'R8':(9.2,4.2,90),'R7':(11.0,4.2,90),'Q4':(14.0,4.05,0),'R2':(17.0,4.2,90),'R3':(18.8,4.2,90),'C2':(20.6,4.2,90),
 'C5':(2.9,0.1,0),'C3':(6.2,0,90),'R6':(8.1,0,90),'R5':(9.9,0,90),'R4':(11.7,0,90),'Q3':(14.6,0,0),'D1':(18.2,0.2,0),'C4':(21.4,0,90),
 'R10':(3.7,-4.2,90),'R11':(6.2,-4.2,90),'R12':(8.7,-4.2,90),'R13':(11.2,-4.2,90),'Q2':(14.5,-4.05,0),'Q1':(18.6,-4.05,0),'R9':(21.6,-4.2,90),'R14':(25.05,-3.4,90),'R15':(25.05,-6.5,90)}
P={}
for i in range(8):
    for r,(x,y,a) in port.items():
        n=len(r.rstrip('0123456789')); k=r[:n]+str(int(r[n:])+100*(i+1)); yc=PY[i%4]
        P[k]=(x,yc+y,a) if i<4 else (100-x,yc-y,(a+180)%360)
# parent module: PCB covers x 39.5-60.5, y 36-99, USB up, network jack at the bottom edge
M1,M2,MY=41.11,58.89,37.35
P['J1']=(M1,MY,0); P['J2']=(M2,MY,0)
for r,pin in zip(range(1,11),(1,2,4,5,6,7,9,10,11,12)): P[f'R{r}']=(44.4,MY+2.54*(pin-1),0)
for r,pin in ((11,14),(12,15),(13,16)): P[f'R{r}']=(44.4,MY+2.54*(pin-1),0)
P.update(C1=(55.2,39.9,180),C2=(55.2,42.4,180),C3=(55.6,47.5,180),J3=(39.84,5,90),TP1=(44,12,0),TP2=(50,12,0),TP3=(56,12,0),
 H1=(3.5,3.1,0),H2=(96.5,3.1,0),H3=(3.5,96.9,0),H4=(96.5,96.9,0),H5=(50,58,0),FID1=(35.5,4.2,0),FID2=(64.5,4.2,0),FID3=(35.5,95.8,0))
def build():
    for f in (BRD,):
        if os.path.exists(f): os.remove(f)
    b=pcbnew.BOARD(); b.SetFileName(BRD); b.SetCopperLayerCount(4)
    ds=b.GetDesignSettings(); ds.SetBoardThickness(mm(1.6)); ds.m_CopperEdgeClearance=mm(0.4); ds.m_HoleToHoleMin=mm(0.25); ds.m_HoleClearance=mm(0.2); ds.m_MinClearance=mm(0.127); ds.m_TrackMinWidth=mm(0.127); ds.m_ViasMinSize=mm(0.45); ds.m_MinThroughDrill=mm(0.2); ds.m_ViasMinAnnularWidth=mm(0.1)
    for l,n in ((pcbnew.In1_Cu,'GND.Cu'),(pcbnew.In2_Cu,'PWR.Cu')): b.SetLayerName(l,n); b.SetLayerType(l,pcbnew.LT_POWER)
    d=sx.parse(open(NET).read()); S=lambda n:[a for a in d if a[0]==n][0][1:]
    q=lambda s:s.strip('"').replace('\\"','"'); g=lambda c,k:[a for a in c if isinstance(a,list) and a[0]==k]
    nets={}
    for n in S('nets'):
        name=q(g(n,'name')[0][1]); ni=pcbnew.NETINFO_ITEM(b,name); b.Add(ni)
        for nd in g(n,'node'): nets[(q(g(nd,'ref')[0][1]),q(g(nd,'pin')[0][1]))]=ni
    miss=[]
    for c in S('components'):
        ref,val,fp=(q(g(c,k)[0][1]) for k in('ref','value','footprint')); lib,nm=fp.split(':')
        path=f'{HW}/earc.pretty' if lib=='earc' else f'/Applications/KiCad/KiCad.app/Contents/SharedSupport/footprints/{lib}.pretty'
        f=pcbnew.FootprintLoad(path,nm)
        if not f: raise SystemExit(f'no footprint {fp}')
        f.SetFPID(pcbnew.LIB_ID(lib,nm)); f.SetReference(ref); f.SetValue(val)
        sp=g(c,'sheetpath')[0]; ts=q(g(sp,'tstamps')[0][1]); u=q(g(c,'tstamps')[0][1]); f.SetPath(pcbnew.KIID_PATH(ts+u))
        for p in g(c,'property'):
            k=q(g(p,'name')[0][1]); v=g(p,'value')
            if k in('LCSC','MPN') and v: f.SetField(k,q(v[0][1])); [z.SetVisible(False) for z in f.GetFields() if z.GetName()==k]
            if k=='dnp': f.SetDNP(True)
            if k=='exclude_from_bom': f.SetExcludedFromBOM(True)
        b.Add(f)
        if ref not in P: miss.append(ref); P[ref]=(110+6*(len(miss)%8),5*(len(miss)//8),0)
        x,y,r=P[ref]; f.SetPosition(V(x,y)); f.SetOrientationDegrees(r)
        for p in f.Pads():
            n=nets.get((ref,p.GetNumber()))
            if n: p.SetNet(n)
        t=f.Reference(); t.SetTextSize(pcbnew.VECTOR2I(mm(.8),mm(.8))); t.SetTextThickness(mm(.13)); f.Value().SetVisible(False)
        if len(list(f.Pads()))<=2 and ref[0] in 'RCL' : t.SetLayer(pcbnew.F_Fab); t.SetPosition(f.GetPosition())
    if miss: print('UNPLACED',miss)
    r=pcbnew.PCB_SHAPE(b,pcbnew.SHAPE_T_RECT); r.SetStart(V(0,0)); r.SetEnd(V(W,H)); r.SetLayer(pcbnew.Edge_Cuts); r.SetWidth(mm(.1)); b.Add(r)
    return b
if __name__=='__main__':
    b=build(); pcbnew.SaveBoard(BRD,b); print('saved',len(b.GetFootprints()))
