"""Generates the KiCad 10 schematic. Every pin gets a stub and a label, power symbol or no-connect."""
import os,uuid,math,sys,json
import sx
HERE=os.path.dirname(os.path.abspath(__file__)); HW=os.path.join(HERE,'..','hardware'); PROJ='earc_header'
NS=uuid.UUID('7d3c5d1e-0a53-4c5e-9f0e-4a7c1b2d3e4f')
def U(*k): return str(uuid.uuid5(NS,'/'.join(map(str,k))))
ROOT=U('root')
POWER={'GND':'GND','+3V3':'+3V3','+5V':'+5V'}
def esc(s): return s.replace('"','\\"')
def f(v): return ('%.4f'%v).rstrip('0').rstrip('.')
class Sheet:
    def __init__(s,file,title,paper='A3'):
        s.file,s.title,s.paper=file,title,paper; s.libs={}; s.items=[]; s.n=0; s.parts=[]; s.paths=[]
    def sym(s,lib,name):
        k=f'{lib}:{name}'
        if k not in s.libs:
            d=sx.get(lib,name,f'{HW}/earc.kicad_sym' if lib=='earc' else None); d[1]=f'"{k}"'; s.libs[k]=d
        return s.libs[k]
    def pt(s,p,x,y,rot):
        t=math.radians(rot); rx=p['x']*math.cos(t)-p['y']*math.sin(t); ry=p['x']*math.sin(t)+p['y']*math.cos(t)
        a=math.radians(p['rot']+180+rot); return round(x+rx,2),round(y-ry,2),round(math.cos(a)),round(-math.sin(a))
    def wire(s,x1,y1,x2,y2):
        s.n+=1; s.items.append(f'\t(wire (pts (xy {f(x1)} {f(y1)}) (xy {f(x2)} {f(y2)})) (stroke (width 0) (type default)) (uuid "{U(s.file,"w",s.n)}"))')
    def text(s,t,x,y,size=1.27,bold=False):
        s.n+=1; t=t.replace('\n','\\n'); s.items.append(f'\t(text "{esc(t)}" (exclude_from_sim no) (at {f(x)} {f(y)} 0) (effects (font (size {size} {size}){" (bold yes)" if bold else ""}) (justify left top)) (uuid "{U(s.file,"t",s.n)}"))')
    def box(s,x1,y1,x2,y2,title):
        s.n+=1; s.items.append(f'\t(rectangle (start {x1} {y1}) (end {x2} {y2}) (stroke (width 0.15) (type dash)) (fill (type none)) (uuid "{U(s.file,"b",s.n)}"))'); s.text(title,x1+1.5,y1+1.5,2,True)
    def label(s,net,x,y,dx,dy):
        ang={(1,0):0,(-1,0):180,(0,-1):90,(0,1):270}[(dx,dy)]; just='right' if ang in(180,270) else 'left'
        s.n+=1; kind='global_label'; shape=' (shape passive)'
        if net.startswith('~'): kind='label'; shape=''; net=net[1:]; just+=' bottom'
        elif net.startswith('^'): kind='hierarchical_label'; net=net[1:]
        ref=f'\n\t\t(property "Intersheetrefs" "${{INTERSHEET_REFS}}" (at {f(x)} {f(y)} 0) (hide yes) (effects (font (size 1.27 1.27))))' if kind=='global_label' else ''
        s.items.append(f'\t({kind} "{net}"{shape} (at {f(x)} {f(y)} {ang}) (effects (font (size 1.27 1.27)) (justify {just})) (uuid "{U(s.file,"l",s.n)}"){ref})')
    def power(s,net,x,y,dx,dy):
        if net=='GND': ang={(0,1):0,(1,0):90,(0,-1):180,(-1,0):270}[(dx,dy)]
        else: ang={(0,-1):0,(-1,0):90,(0,1):180,(1,0):270}[(dx,dy)]
        s.n+=1; s.place('power',net,'#PWR%s%03d'%(s.file[:2].upper(),s.n),net,x,y,ang,{},power=True)
    def conn(s,net,x,y,dx,dy,stub=2.54):
        if net is None:
            s.n+=1; s.items.append(f'\t(no_connect (at {f(x)} {f(y)}) (uuid "{U(s.file,"nc",s.n)}"))'); return
        s.wire(x,y,x+dx*stub,y+dy*stub); x+=dx*stub; y+=dy*stub
        (s.power if net in POWER else s.label)(net,x,y,dx,dy)
    def place(s,lib,name,ref,value,x,y,rot,nets,unit=1,fp=None,lcsc='',mpn='',dnp=False,power=False,default='ERR',stub=2.54,bom=True):
        """nets: pin number -> net. '~N' local label, '^N' hierarchical label, plain = global/power, None = no connect"""
        if not power: x,y=round(x/2.54)*2.54,round(y/2.54)*2.54
        d=s.sym(lib,name); pr=sx.props(d); allp=sx.pins(d); ps=[p for p in allp if p['unit'] in (0,unit)]
        fp=fp if fp is not None else pr.get('Footprint','')
        done={}; used=set()
        for p in ps:
            if power: break
            net=nets.get(p['num'],default); used.add(p['num'])
            if net=='ERR': raise SystemExit(f'{ref} pin {p["num"]} {p["name"]} not assigned')
            X,Y,dx,dy=s.pt(p,x,y,rot)
            if (X,Y) in done: assert done[(X,Y)]==net,(ref,p); continue
            done[(X,Y)]=net; s.conn(net,X,Y,dx,dy,stub)
        assert set(nets)<=used|{p['num'] for p in allp},(ref,set(nets)-used)
        small=len(allp)<=4 and not power; ys=[s.pt(p,x,y,rot)[1] for p in ps] or [y]
        xs=[s.pt(p,x,y,rot)[0] for p in ps] or [x]
        if small: rp,vp=(x,y-3.2),(x,y+3.4)
        else: rp,vp=(min(xs)+5.5,min(ys)-5.5-(2.54 if name.startswith('STM32') else 0)),(min(xs)+5.5,max(ys)+6.5)
        if power: rp,vp={0:((x,y),(x,y+4 if value=='GND' else y-3.6)),90:((x,y),(x+4.5 if value=='GND' else x-4.5,y)),180:((x,y),(x,y-4 if value=='GND' else y+3.6)),270:((x,y),(x-4.5 if value=='GND' else x+4.5,y))}[rot]
        s.parts.append(dict(ref=ref,value=value,fp=fp,lcsc=lcsc,mpn=mpn,dnp=dnp,unit=unit,power=power or ref[0]=='#',bom=bom))
        def prop(k,v,px,py,hide):
            # property angle is relative to the symbol: cancel 90/270 so text stays horizontal
            a=90 if rot in(90,270) else 0
            return f'\t\t(property "{k}" "{esc(v)}" (at {f(px)} {f(py)} {a}){" (hide yes)" if hide else ""} (effects (font (size 1.27 1.27))))'
        o=[f'\t(symbol (lib_id "{lib}:{name}") (at {f(x)} {f(y)} {rot}) (unit {unit}) (exclude_from_sim no) (in_bom {"no" if power or not bom else "yes"}) (on_board yes) (dnp {"yes" if dnp else "no"})',
           f'\t\t(uuid "{U(s.file,ref,unit)}")',prop('Reference',ref,*rp,power),prop('Value',value,*vp,False),prop('Footprint',fp,x,y,True),prop('Datasheet',pr.get('Datasheet','~') or '~',x,y,True)]
        if lcsc: o.append(prop('LCSC',lcsc,x,y,True))
        if mpn: o.append(prop('MPN',mpn,x,y,True))
        for num in dict.fromkeys(p['num'] for p in allp): o.append(f'\t\t(pin "{num}" (uuid "{U(s.file,ref,unit,"p",num)}"))')
        o.append('\t\t(instances (project "%s"'%PROJ)
        for path,fn in s.paths: o.append(f'\t\t\t(path "{path}" (reference "{fn(ref)}") (unit {unit}))')
        o.append('\t\t))\n\t)'); s.items.append('\n'.join(o))
    def write(s,u,extra='',inst=''):
        libs='\n'.join('\t\t'+sx.dump(d,2) for d in s.libs.values())
        open(f'{HW}/{s.file}','w').write(f'(kicad_sch\n\t(version 20260101)\n\t(generator "eeschema")\n\t(generator_version "10.0")\n\t(uuid "{u}")\n\t(paper "{s.paper}")\n\t(title_block (title "{s.title}") (date "2026-12-14") (rev "A draft") (company "8-port network audio to ARC"))\n\t(lib_symbols\n{libs}\n\t)\n'+'\n'.join(s.items)+'\n'+extra+inst+'\t(embedded_fonts no)\n)\n')
# ---- passive helpers: horizontal two-pin parts, pin 1 on the left
RES={'0R':'C21189','22R':'C23345','33R':'C23140','47R':'C23182','49.9R':'C23185','82R':'C23255','100R':'C22775','180R':'C22828','12k':'C22790','24k':'C23352','137R':'C317099','165R':'C137792','270R':'C22966','1k':'C21190','1.5k':'C22843','4.7k':'C23162','5.1k':'C23186','10k':'C25804','12.1k':'C123417','15k':'C22809','24.9k':'C25962','22k':'C31850','27k':'C22967','39k':'C23153','47k':'C25819','68k':'C23231','100k':'C25803','1M':'C22935'}
CAP={'100n':('C14663','C_0603_1608Metric','100nF 50V'),'1u':('C15849','C_0603_1608Metric','1uF 50V'),'2.2u':('C23630','C_0603_1608Metric','2.2uF 16V'),'470p':('C1620','C_0603_1608Metric','470pF'),'15p':('C1644','C_0603_1608Metric','15pF C0G'),'47p':('C1671','C_0603_1608Metric','47pF C0G'),
 '10u':('C15850','C_0805_2012Metric','10uF 25V'),'22u':('C45783','C_0805_2012Metric','22uF 25V'),'100n100V':('C28233','C_0805_2012Metric','100nF 100V'),'1n2kV':('C9196','C_1206_3216Metric','1nF 2kV')}
def R(s,ref,v,x,y,a,b,dnp=False): s.place('Device','R',ref,v+(' DNP' if dnp else ''),x,y,90,{'1':a,'2':b},fp='Resistor_SMD:R_0603_1608Metric',lcsc=RES[v],dnp=dnp)
CAP['100n0402']=('C1525','C_0402_1005Metric','100nF 16V')
def C(s,ref,v,x,y,a,b,dnp=False):
    l,fp,val=CAP[v]; s.place('Device','C',ref,val+(' DNP' if dnp else ''),x,y,90,{'1':a,'2':b},fp='Capacitor_SMD:'+fp,lcsc=l,dnp=dnp)
def flag(s,net,x,y):
    x,y=round(x/2.54)*2.54,round(y/2.54)*2.54
    s.n+=1; s.place('power','PWR_FLAG','#FLG%s%02d'%(s.file[:2].upper(),s.n),'PWR_FLAG',x,y,0,{},power=True); s.conn(net,x,y,0,1)
def grid(x0,y0,cols,dx=48.26,dy=10.16):
    i=0
    while True: yield x0+dx*(i%cols),y0+dy*(i//cols); i+=1
