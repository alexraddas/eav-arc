"""Part names on the top silkscreen, in fixed spots because every port has the same layout. usage: labels.py board.kicad_pcb
A port part is printed without its port number: R307 is R7, next to PORT 3."""
import pcbnew,sys
b=pcbnew.LoadBoard(sys.argv[1]); mm=pcbnew.FromMM; V=lambda x,y:pcbnew.VECTOR2I(mm(40+x),mm(40+y))
for f in b.GetFootprints():
    t=f.Reference(); t.SetVisible(True); t.SetLayer(pcbnew.F_Fab); t.SetPosition(f.GetPosition()); t.SetTextSize(pcbnew.VECTOR2I(mm(.5),mm(.5))); t.SetTextThickness(mm(.08))
def txt(s,x,y,rot=0,h=.8):
    t=pcbnew.PCB_TEXT(b); t.SetText(s); t.SetPosition(V(x,y)); t.SetTextSize(pcbnew.VECTOR2I(mm(h),mm(h))); t.SetTextThickness(mm(.13)); t.SetLayer(pcbnew.F_SilkS); t.SetTextAngleDegrees(rot); t.SetKeepUpright(False); b.Add(t)
port=dict(R8=(9.2,2.1),R7=(11.0,2.1),Q4=(15.6,2.8),R2=(17.0,2.1),R3=(18.8,2.1),C2=(20.6,2.1),C5=(2.9,-1.45),C6=(37.4,8.5),C3=(6.2,-2.1),R6=(8.1,-2.1),R5=(9.9,-2.1),R4=(11.7,-2.1),
 Q3=(16.25,-1.25),D1=(18.2,-1.45),C4=(20.3,0,90),R10=(2.45,-4.2,90),R11=(4.95,-4.2,90),R12=(7.45,-4.2,90),R13=(9.95,-4.2,90),Q2=(16.1,-5.25),Q1=(20.2,-5.25),R9=(21.7,-2.1),D2=(4.9,1.72),
 R14=(23.9,-3.4,90),R15=(25.05,-8.5),D3=(25.5,8.1),D4=(23.4,5.0),D5=(23.4,3.6),D6=(23.4,2.2),D7=(23.4,.8),D8=(23.4,-.6),J1=(31.5,-9.4),J2=(5.2,10.1),J3=(5.2,-10.1))
TY=[16,38.67,61.33,84]
assert {f.GetReference()[0]+f.GetReference()[2:].lstrip('0') for f in b.GetFootprints() if f.GetReference()[0] in 'RCDQJ' and len(f.GetReference())==4}==set(port)
for i in range(8):
    for n,(x,y,*r) in port.items(): txt(n,*((x,TY[i%4]+y) if i<4 else (100-x,TY[i%4]-y)),*r)
for n in range(1,14): p=b.FindFootprintByReference(f'R{n}').GetPosition(); txt(f'R{n}',46.4+.35*len(str(n)),p.y/1e6-40,0,1.0)
for n,x,y in (('C1',52.5,39.9),('C2',52.5,42.4),('C3',53.0,47.5),('J1',41.1,35.1),('J2',58.9,35.1),('J3',37.6,5)): txt(n,x,y,0,1.0)
b.Save(sys.argv[1])
