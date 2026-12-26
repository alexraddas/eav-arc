"""Build the JLCPCB order files from hardware/earc_header.kicad_pcb. Run with KiCad's python.
ROT: degrees to add so KiCad's angle matches JLCPCB's library drawing of that part, checked part by part on 2026-12-14.
OFF: library origin measured in the KiCad footprint's own frame (mm, y down)."""
import tempfile,shutil,pcbnew,csv,math,os,subprocess,zipfile,collections,glob
H=os.path.dirname(os.path.abspath(__file__))+'/..'; OUT=H+'/jlcpcb'; BRD=H+'/hardware/earc_header.kicad_pcb'
K='/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli'
ROT={'C7420331':180,'C20069148':180,'C19186143':180,'C2897372':270,'C7499334':270}
OFF={'C19186143':(0,-.35)}
NAME={'C19186143':'HDMI-A upright XDHF-1901-0150','C2897372':'Socket 1x9 2.54mm 8.5mm tall','C7499334':'Socket 1x16 2.54mm 8.5mm tall'}
HAND=set()   # parts to leave out of the BOM and CPL
b=pcbnew.LoadBoard(BRD); g=OUT+'/gerbers'
if HAND:
    d=tempfile.mkdtemp(); 
    for e in('pcb','pro','dru'): shutil.copy(BRD[:-3]+e,d)
    BRD=d+'/earc_header.kicad_pcb'; c=pcbnew.LoadBoard(BRD)
    for f in c.GetFootprints():
        if f.GetReference() in HAND:
            for q in f.Pads(): l=q.GetLayerSet(); l.RemoveLayer(pcbnew.F_Paste); q.SetLayerSet(l)
    c.Save(BRD)
os.makedirs(g,exist_ok=True)
for f in glob.glob(g+'/*'): os.remove(f)
subprocess.run([K,'pcb','export','gerbers',BRD,'-o',g+'/','--layers','F.Cu,In1.Cu,In2.Cu,B.Cu,F.Paste,B.Paste,F.Silkscreen,B.Silkscreen,F.Mask,B.Mask,Edge.Cuts','--subtract-soldermask','--no-x2'],check=True,stdout=subprocess.DEVNULL)
subprocess.run([K,'pcb','export','drill',BRD,'-o',g+'/','--format','excellon','--drill-origin','absolute','--excellon-units','mm','--excellon-separate-th','--excellon-oval-format','alternate'],check=True,stdout=subprocess.DEVNULL)
for f in glob.glob(g+'/*.gbrjob'): os.remove(f)
z=zipfile.ZipFile(OUT+'/1_gerbers_earc_header.zip','w',zipfile.ZIP_DEFLATED)
for f in sorted(glob.glob(g+'/*')): z.write(f,os.path.basename(f))
z.close()
bom=collections.defaultdict(list); cpl=[]
for f in b.GetFootprints():
    l=f.GetFieldText('LCSC') if f.HasField('LCSC') else ''
    if not l or f.IsDNP() or f.GetReference() in HAND: continue
    bom[l].append(f); a=f.GetOrientationDegrees(); t=math.radians(a); p=f.GetPosition(); x,y=p.x/1e6,p.y/1e6
    if l in OFF: dx,dy=OFF[l]
    elif f.GetAttributes()&pcbnew.FP_THROUGH_HOLE or l in('C78246',):  # pad-box centre
        xs=[];ys=[]
        for q in f.Pads():
            X=(q.GetPosition().x-p.x)/1e6; Y=(q.GetPosition().y-p.y)/1e6
            xs.append(X*math.cos(t)-Y*math.sin(t)); ys.append(X*math.sin(t)+Y*math.cos(t))
        dx,dy=(min(xs)+max(xs))/2,(min(ys)+max(ys))/2
    else: dx,dy=0,0
    x+=dx*math.cos(t)+dy*math.sin(t); y+=-dx*math.sin(t)+dy*math.cos(t)
    cpl.append((f.GetReference(),f'{x:.3f}mm',f'{-y:.3f}mm','Top' if f.GetLayer()==pcbnew.F_Cu else 'Bottom',int(round(a+ROT.get(l,0)))%360))
key=lambda r:(r.rstrip('0123456789'),int(''.join(c for c in r if c.isdigit())))
with open(OUT+'/2_parts_list_BOM.csv','w',newline='') as o:
    w=csv.writer(o); w.writerow(['Comment','Designator','Footprint','JLCPCB Part #'])
    for l,fs in sorted(bom.items(),key=lambda k:min(key(f.GetReference()) for f in k[1])):
        w.writerow([NAME.get(l,fs[0].GetValue()),','.join(sorted((f.GetReference() for f in fs),key=key)),str(fs[0].GetFPID().GetLibItemName()),l])
with open(OUT+'/3_placement_CPL.csv','w',newline='') as o:
    w=csv.writer(o); w.writerow(['Designator','Mid X','Mid Y','Layer','Rotation']); w.writerows(sorted(cpl,key=lambda r:key(r[0])))
print('bom lines',len(bom),'placements',len(cpl))
