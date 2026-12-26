from sch import *
sheets={}; N=8
def new(file,title,paths,paper='A3'):
    s=Sheet(file,title,paper); s.paths=paths; sheets[file]=s; return s
same=lambda r:r
H9=dict(lcsc='C2897372',mpn='PM254-1-09-Z-8.5'); H16=dict(lcsc='C7499334',mpn='ZX-PM2.54-1-16PY')
S9='Connector_PinSocket_2.54mm:PinSocket_1x09_P2.54mm_Vertical'
# ================= parent
s=new('parent.kicad_sch','RP2350-POE-ETH socket, power and link',[(f'/{ROOT}/{U("sh","parent")}',same)])
s.box(12,12,205,200,'WAVESHARE RP2350-POE-ETH (plugs in; network and PoE are on the module)')
pl=['~M_D1','~M_D2','GND','~M_D3','~M_D4','~M_D5','~M_D6','GND','~M_D7','~M_D8','~M_BCLK','~M_SYNC','GND','CTL_SDA','CTL_SCL','ATTN']
pr=[None,'+5V','GND',None,'+3V3',None,'~X_GP28','GND','~X_GP27','~X_GP26',None,'~X_GP22','GND','~X_GP15','~X_GP14','~X_GP13']
s.place('earc','RP2350-POE-ETH_socket_1-16','J1','Parent socket 1-16',76.2,71.12,0,{str(i+1):n for i,n in enumerate(pl)},**H16)
s.place('earc','RP2350-POE-ETH_socket_32-17','J2','Parent socket 32-17',152.4,71.12,0,{str(i+1):n for i,n in enumerate(pr)},**H16)
s.place('Connector_Generic','Conn_01x09','J3','Spare pins (not fitted)',152.4,160.02,0,{'1':'+3V3','2':'GND','3':'~X_GP28','4':'~X_GP27','5':'~X_GP26','6':'~X_GP22','7':'~X_GP15','8':'~X_GP14','9':'~X_GP13'},fp=S9,dnp=True)
s.text('J1 = module pins 1 to 16. J2 = module pins 32 down to 17. Pin 1 of both is at the USB end.\n+5V is the module\'s VSYS pin: PoE or USB, whichever is present, after the module\'s own diodes (about 4.7 V, 2 A at most).\n+3V3 is the module\'s regulator. Here it only feeds the pull-ups.',20,122)
s.box(210,12,408,200,'LINK TO THE PORTS'); g=grid(240,30,3)
for i in range(N): R(s,f'R{1+i}','33R',*next(g),f'~M_D{i+1}',f'DAT{i+1}')
R(s,'R9','33R',*next(g),'~M_BCLK','BCLK'); R(s,'R10','33R',*next(g),'~M_SYNC','SYNC')
for r,n in (('R11','CTL_SDA'),('R12','CTL_SCL'),('R13','ATTN')): R(s,r,'1.5k',*next(g),n,'+3V3')
C(s,'C1','22u',*next(g),'+5V','GND'); C(s,'C2','22u',*next(g),'+5V','GND'); C(s,'C3','100n',*next(g),'+3V3','GND')
s.text('Audio: the module clocks out BCLK, SYNC and one data line per port from one PIO program (GP0-GP7 data, GP8 BCLK, GP9 SYNC).\nControl: I2C1 on GP10/GP11, shared by all ports. Each port\'s address comes from its slot straps.\nATTN: shared, open drain, pulled low by any port that wants attention. A pull-up this strong wins over the\npull-downs inside eight RP2040s that have no firmware yet.',220,110)
for i,n in enumerate(('+5V','GND','+3V3')): flag(s,n,225+i*17.78,165)
for i in range(5): s.place('Mechanical','MountingHole',f'H{i+1}','M3',300+i*18,165,0,{},fp='MountingHole:MountingHole_3.2mm_M3',bom=False)
for i in range(3): s.place('Mechanical','Fiducial',f'FID{i+1}','Fiducial',300+i*18,185,0,{},fp='Fiducial:Fiducial_1mm_Mask2mm',bom=False)
for i,(n,v) in enumerate((('TP1','+5V'),('TP2','+3V3'),('TP3','GND'))): s.place('Connector','TestPoint',n,v,225+i*25,185,0,{'1':v},fp='TestPoint:TestPoint_Pad_D1.5mm',bom=False)
# ================= port x8
paths=[(f'/{ROOT}/{U("sh","port",i+1)}',(lambda k:lambda r:r[:len(r.rstrip("0123456789"))]+str(int(r[len(r.rstrip("0123456789")):])+100*k))(i+1)) for i in range(N)]
s=new('port.kicad_sch','ARC output port (used eight times)',paths)
s.box(12,12,150,140,'HDMI SOCKET (this board acts as the TV)'); s.box(12,145,150,280,'RP2040-ZERO (plugs in)'); s.box(155,12,408,200,'PORT CIRCUITS')
h={k:None for k in ('1','3','4','6','7','9')}
s.place('Connector','HDMI_A','J1','HDMI ARC',91.44,66.04,0,{**h,'10':'~CKP','12':'~CKN','2':'GND','5':'GND','8':'GND','11':'GND','17':'GND','SH':'GND','13':'~CEC_L','14':'~ARC','15':'~SCL_L','16':'~SDA_L','18':'~5V_P','19':'~HPD'},fp='earc:HDMI_A_Upright_LianXin_XDHF-1901-0150',lcsc='C19186143',mpn='XDHF-1901-0150')
s.place('earc','RP2040_Zero_socket_5V_side','J2','Zero socket 5V side',60.96,180.34,0,{str(i+1):n for i,n in enumerate(['~5V_Z','GND','~3V3_Z','^ID1','^ID0','~CEC','~SPDIF','~5VS','~HPD_G'])},**H9)
s.place('earc','RP2040_Zero_socket_GP0_side','J3','Zero socket GP0 side',116.84,180.34,0,{str(i+1):n for i,n in enumerate(['^DAT','^SYNC','^BCLK','^ATTN','^CTL_SDA','^CTL_SCL','~SDA','~SCL','^ID2'])},**H9)
s.text('Pin 1 of both sockets is at the Zero\'s USB end. The Zero\'s five bottom pins (GP9-GP13) are not used.\nGP26 (ARC), GP27 (CEC), GP6 and GP7 (DDC) match the XIAO ARC test.\nThe amp 5 V sense and HPD are on GP15 and GP14, not GP29 and GP28: the amp can be on while the Zero is off, and only\nGP0-GP25 tolerate a voltage with no supply.\nGP0-GP2 are SPI0 RX, CSn, SCK, so the link can use SPI or PIO. GP4/GP5 are I2C0.\nID0-ID2 (GP28, GP29, GP8): tied to GND or left open on the board, read with internal pull-ups. Never drive them.',17,200)
for k,n in enumerate(('HPD','5V_P','SDA_L','SCL_L','ARC','CEC_L')): s.place('Device','D_TVS',f'D{3+k}','H5VL10B',175+(k%3)*25,40+(k//3)*30,90,{'1':'~'+n,'2':'GND'},fp='Diode_SMD:D_SOD-882',lcsc='C7420372',mpn='H5VL10B')
for k,(g_,a,c) in enumerate((('~3V3_Z','~SCL','~SCL_L'),('~3V3_Z','~SDA','~SDA_L'),('~3V3_Z','~CEC','~CEC_L'),('~HPD_G','GND','~HPD'))): s.place('Transistor_FET','Q_NMOS_GSD',f'Q{1+k}','2SK3018',175+(k%2)*40,110+(k//2)*25,0,{'1':g_,'2':a,'3':c},fp='Package_TO_SOT_SMD:SOT-23',lcsc='C20069148',mpn='2SK3018')
g=grid(255,28,3)
R(s,'R2','180R',*next(g),'~SPDIF','~ARC_N'); R(s,'R3','82R',*next(g),'~ARC_N','GND'); C(s,'C2','1u',*next(g),'~ARC_N','~ARC'); C(s,'C3','100n',*next(g),'~3V3_Z','GND')
R(s,'R4','1k',*next(g),'~5V_P','~HPD'); R(s,'R5','22k',*next(g),'~5V_P','~HPD_G'); R(s,'R6','39k',*next(g),'~HPD_G','GND')
R(s,'R7','10k',*next(g),'~5V_P','~5VS'); R(s,'R8','15k',*next(g),'~5VS','GND'); C(s,'C4','100n',*next(g),'~5V_P','GND')
R(s,'R9','47k',*next(g),'~5V_P','~SCL_L'); R(s,'R10','10k',*next(g),'~3V3_Z','~SCL'); R(s,'R11','10k',*next(g),'~3V3_Z','~SDA')
s.place('Device','D_Schottky','D1','B5819WS',*next(g),180,{'2':'~3V3_Z','1':'~CEC_PU'},fp='Diode_SMD:D_SOD-323',lcsc='C7420331',mpn='B5819WS'); R(s,'R12','27k',*next(g),'~CEC_PU','~CEC_L'); R(s,'R13','100k',*next(g),'~3V3_Z','~CEC')
R(s,'R14','49.9R',*next(g),'~CKP','~3V3_Z',dnp=True); R(s,'R15','49.9R',*next(g),'~CKN','~3V3_Z',dnp=True)
s.place('Device','D_Schottky','D2','SS34',*next(g),180,{'2':'+5V','1':'~5V_Z'},fp='Diode_SMD:D_SMA',lcsc='C8678',mpn='SS34'); C(s,'C5','10u',*next(g),'~5V_Z','GND'); C(s,'C6','100n',*next(g),'+5V','GND')
s.text('ARC level: the Zero\'s GP26 at 12 mA drive, through 180R/82R, gives about 0.5 Vpp into the amp\'s 55R. C2 couples it.\nHPD stays low (amp sees no TV) until GP14 pulls HPD_G low, also with no Zero fitted or no power.\nThe amp supplies 5V_P. The Zero answers EDID reads over SCL/SDA.\nCEC pull-up is behind D1 so an unpowered port does not load the bus.\nD2 stops a USB cable in a Zero from feeding the rest of the board. The Zero still has 5 V on its USB socket, so unplug it from the board to use its USB.\nR14/R15 fake a TMDS receiver, only to be fitted if an amp refuses to wake without one.',235,125)
for i,n in enumerate(('~5V_P','~5V_Z','~3V3_Z')): flag(s,n,250+i*20,180)
# ================= root
r=new(f'{PROJ}.kicad_sch','8-port network audio to ARC, plug-in modules',[(f'/{ROOT}',same)],'A3')
def sheet(name,file,key,x,y,w,h,pins):
    u=U('sh',*key); r.items.append(f'\t(sheet (at {x} {y}) (size {w} {h}) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (stroke (width 0.15) (type solid)) (fill (color 0 0 0 0.0)) (uuid "{u}")\n\t\t(property "Sheetname" "{name}" (at {x} {y-0.8} 0) (effects (font (size 1.6 1.6) (bold yes)) (justify left bottom)))\n\t\t(property "Sheetfile" "{file}" (at {x} {y+h+0.6} 0) (effects (font (size 1 1)) (justify left top)))\n'+
      ''.join(f'\t\t(pin "{p}" passive (at {x} {f(y+5.08+2.54*i)} 180) (uuid "{U("pin",*key,p)}") (effects (font (size 1.27 1.27)) (justify left)))\n' for i,(p,n) in enumerate(pins))+
      f'\t\t(instances (project "{PROJ}" (path "/{ROOT}" (page "{sheet.page}"))))\n\t)'); sheet.page+=1
    for i,(p,n) in enumerate(pins): r.conn(n,x,round(y+5.08+2.54*i,2),-1,0)
sheet.page=2
sheet('Parent','parent.kicad_sch',('parent',),30.48,40.64,50.8,35.56,[])
for i in range(N): sheet(f'Port {i+1}','port.kicad_sch',('port',i+1),132.08+72*(i%4)//1.27*1.27 if 0 else 127+71.12*(i%4),40.64+76.2*(i//4),30.48,33.02,[('DAT',f'DAT{i+1}')]+[(p,p) for p in('BCLK','SYNC','ATTN','CTL_SDA','CTL_SCL')]+[(f'ID{b}',None if i>>b&1 else 'GND') for b in range(3)])
r.text('UniFi EAV-Bridge multicast audio -> RP2350-POE-ETH (receives up to 8 stereo streams) -> shared clock + one data line per port -> RP2040-Zero per port -> ARC on HDMI pin 14 -> Sonos amp\nPower: PoE add-on or USB-C on the RP2350 module -> +5V -> one Schottky per port -> each Zero\'s own 3.3 V regulator.\nSlot straps: port number minus 1 in binary on ID2 ID1 ID0, GND = 0, open = 1.',30,200,1.8)
r.text('Sheets are generated by gen/build_sch.py. If you edit in KiCad, stop using the generator.',30,225,1.5)
for k,v in sheets.items(): v.write(ROOT if v is r else U('file',k),inst='\t(sheet_instances (path "/" (page "1")))\n' if v is r else '')
pro=f'{HW}/{PROJ}.kicad_pro'
if not os.path.exists(pro): json.dump({'meta':{'filename':PROJ+'.kicad_pro','version':3},'board':{},'schematic':{},'net_settings':{'classes':[]},'sheets':[],'text_variables':{}},open(pro,'w'),indent=1)
print('ok',{k:len([p for p in v.parts if not p['power']]) for k,v in sheets.items()})
