"""Words and module outlines on the top silkscreen. usage: silk.py board.kicad_pcb"""
import pcbnew,sys
b=pcbnew.LoadBoard(sys.argv[1]); mm=pcbnew.FromMM; V=lambda x,y:pcbnew.VECTOR2I(mm(40+x),mm(40+y)); S=pcbnew.F_SilkS
def txt(s,x,y,h=1.0,rot=0):
    t=pcbnew.PCB_TEXT(b); t.SetText(s); t.SetPosition(V(x,y)); t.SetTextSize(pcbnew.VECTOR2I(mm(h),mm(h))); t.SetTextThickness(mm(max(.13,h*.15))); t.SetLayer(S); t.SetTextAngleDegrees(rot); t.SetKeepUpright(False); b.Add(t)
def line(x0,y0,x1,y1,w=.15):
    s=pcbnew.PCB_SHAPE(b,pcbnew.SHAPE_T_SEGMENT); s.SetStart(V(x0,y0)); s.SetEnd(V(x1,y1)); s.SetWidth(mm(w)); s.SetLayer(S); b.Add(s)
for f in b.GetFootprints():
    if f.GetReference()[0]=='H' or f.GetReference()[:2] in('TP','FI'): f.Reference().SetLayer(pcbnew.F_Fab)
TY=[16,38.67,61.33,84]
for i in range(8):
    L=i<4; g=(lambda x:x) if L else (lambda x:100-x); y=TY[i%4]; s=1 if L else -1
    for k in(-9.15,9.15): line(g(.9),y+k,g(24),y+k)
    txt(f'PORT {i+1}',g(19.2),y+11.2,1.3); txt('< USB END' if L else 'USB END >',g(10),y+11.2,1.0)
    txt('5V' ,g(2.1),y+s*10.1,.8); txt('GP0',g(2.1),y-s*10.1,.8)
    txt(f'HDMI {i+1}',g(37.2),y,1.2,90)
for x in(39.4,60.6): line(x,36.2,x,97)
line(43,36,46,36); line(54,36,57,36)
txt('RP2350-POE-ETH',50,84,1.2); txt('^ USB END ^',50,34.2,1.0); txt('STICK-ON FOOT HERE',50,89,.9); txt('UNPLUG A ZERO TO USE ITS USB',50,31.6,.8); txt('NETWORK JACK THIS END',50,94.5,1.0)
txt('8-PORT AUDIO TO HDMI ARC',50,26.4,1.2); txt('REV A   2026-12-14',50,28.8,1.0); txt('PART NAMES: R7 AT PORT 3 IS R307',50,20,.8)
for x,s in((44,'+5V'),(50,'3V3'),(56,'GND')): txt(s,x,14,.9)
txt('SPARE PINS',50,2.2,.9)
for k,s in enumerate(('3V3','GND','28','27','26','22','15','14','13')): txt(s,39.84+2.54*k,7.9 if len(s)>2 else 7.6,.8,90)
b.Save(sys.argv[1])
