"""Project symbols and footprints that KiCad's libraries don't have. Run first."""
import os
HW=os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','hardware')
def sym(name,ref,fp,left,right,ds='',w=15.24,desc=''):
    n=max(len(left),len(right)); top=round((n-1)*2.54/2/2.54)*2.54
    o=[f'\t(symbol "{name}"\n\t\t(pin_names (offset 1.016))\n\t\t(exclude_from_sim no)\n\t\t(in_bom yes)\n\t\t(on_board yes)']
    for i,(k,v) in enumerate([('Reference',ref),('Value',name),('Footprint',fp),('Datasheet',ds),('Description',desc)]):
        o.append(f'\t\t(property "{k}" "{v}"\n\t\t\t(at 0 {({0:top+5.08,1:-top-5.08}).get(i,0)} 0){"" if i<2 else " (hide yes)"}\n\t\t\t(effects (font (size 1.27 1.27)))\n\t\t)')
    o.append(f'\t\t(symbol "{name}_0_1"\n\t\t\t(rectangle (start {-w/2} {top+2.54}) (end {w/2} {top-2.54*(n-1)-2.54})\n\t\t\t\t(stroke (width 0.254) (type default)) (fill (type background)))\n\t\t)')
    o.append(f'\t\t(symbol "{name}_1_1"')
    for side,x,rot in ((left,-w/2-5.08,0),(right,w/2+5.08,180)):
        for i,p in enumerate(side):
            if p: o.append(f'\t\t\t(pin passive line (at {x} {round(top-2.54*i,2)} {rot}) (length 5.08)\n\t\t\t\t(name "{p[1]}" (effects (font (size 1.27 1.27))))\n\t\t\t\t(number "{p[0]}" (effects (font (size 1.27 1.27))))\n\t\t\t)')
    o.append('\t\t)\n\t)'); return '\n'.join(o)
# socket pin 1 is at the module's USB end in every case
ZL=['5V','GND','3V3','GP29','GP28','GP27','GP26','GP15','GP14']; ZR=[f'GP{i}' for i in range(9)]
PL=['GP0','GP1','GND','GP2','GP3','GP4','GP5','GND','GP6','GP7','GP8','GP9','GND','GP10','GP11','GP12']
PR=['VBUS','VSYS','GND','3V3_EN','3V3','ADC_VREF','GP28','AGND','GP27','GP26','RUN','GP22','GND','GP15','GP14','GP13']   # module pins 32 down to 17
S9,S16='Connector_PinSocket_2.54mm:PinSocket_1x09_P2.54mm_Vertical','Connector_PinSocket_2.54mm:PinSocket_1x16_P2.54mm_Vertical'
num=lambda l:[(str(i+1),n) for i,n in enumerate(l)]
Z='https://www.waveshare.com/wiki/RP2040-Zero'; R='https://www.waveshare.com/rp2350-poe-eth.htm'
L=[sym('RP2040_Zero_socket_5V_side','J',S9,num(ZL),[],Z,desc='1x9 socket for the left pin row of a Waveshare RP2040-Zero, pin 1 at the USB end'),
   sym('RP2040_Zero_socket_GP0_side','J',S9,num(ZR),[],Z,desc='1x9 socket for the right pin row of a Waveshare RP2040-Zero, pin 1 at the USB end'),
   sym('RP2350-POE-ETH_socket_1-16','J',S16,num(PL),[],R,desc='1x16 socket, module pins 1 to 16, pin 1 at the USB end'),
   sym('RP2350-POE-ETH_socket_32-17','J',S16,num(PR),[],R,desc='1x16 socket, module pins 32 (USB end) to 17')]
open(f'{HW}/earc.kicad_sym','w').write('(kicad_symbol_lib\n\t(version 20251024)\n\t(generator "earc_gen")\n\t(generator_version "10.0")\n'+'\n'.join(L)+'\n)\n')
# Upright HDMI-A socket, XDHF-1901-0150 drawing rev A. Origin: midpoint between the two side legs. Contacts on the +y side, pin 1 left, seen from above.
# A71-05H6-111N1 and HYC79-HDMIA19-105 use the same positions.
o=['(footprint "HDMI_A_Upright_LianXin_XDHF-1901-0150" (version 20241229) (generator "parts.py") (layer "F.Cu")','\t(descr "Upright HDMI type A receptacle, 10.5 mm tall, drawing XDHF-1901-0150 rev A")','\t(attr smd)',
 '\t(property "Reference" "REF**" (at 0 -6.2 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))','\t(property "Value" "HDMI_A_Upright" (at 0 -1 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))']
def line(x1,y1,x2,y2,l,w): o.append(f'\t(fp_line (start {x1} {y1}) (end {x2} {y2}) (stroke (width {w}) (type solid)) (layer "{l}"))')
def rect(x1,y1,x2,y2,l,w): [line(*a,l,w) for a in((x1,y1,x2,y1),(x2,y1,x2,y2),(x2,y2,x1,y2),(x1,y2,x1,y1))]
rect(-7.8,-4.6,7.8,2.0,'F.Fab',.1)
for a in((-8.4,-4.8,-1.3,-4.8),(1.3,-4.8,8.4,-4.8),(-8.4,-4.8,-8.4,2.2),(8.4,-4.8,8.4,2.2),(-8.4,2.2,-5.0,2.2),(8.4,2.2,5.6,2.2)): line(*a,'F.SilkS',.12)
line(-4.85,2.6,-4.85,3.6,'F.SilkS',.2)
o.append('\t(fp_rect (start -8.75 -5.1) (end 8.75 4.0) (stroke (width 0.05) (type solid)) (fill no) (layer "F.CrtYd"))')
for i in range(19): o.append(f'\t(pad "{i+1}" smd rect (at {round(-4.21+.5*i,2)} 2.6) (size 0.3 2.0) (layers "F.Cu" "F.Mask" "F.Paste"))')
for x,y in((-7.25,0),(7.25,0),(0,-3.3)): o.append(f'\t(pad "SH" thru_hole circle (at {x} {y}) (size 2.1 2.1) (drill 1.3) (layers "*.Cu" "*.Mask"))')
open(f'{HW}/earc.pretty/HDMI_A_Upright_LianXin_XDHF-1901-0150.kicad_mod','w').write('\n'.join(o)+'\n)\n')
open(f'{HW}/sym-lib-table','w').write('(sym_lib_table\n  (version 7)\n  (lib (name "earc")(type "KiCad")(uri "${KIPRJMOD}/earc.kicad_sym")(options "")(descr ""))\n)\n')
open(f'{HW}/fp-lib-table','w').write('(fp_lib_table\n  (version 7)\n  (lib (name "earc")(type "KiCad")(uri "${KIPRJMOD}/earc.pretty")(options "")(descr ""))\n)\n')
