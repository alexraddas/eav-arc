"""Net classes . Run after place.py (SaveBoard rewrites the project file)."""
import json,os
HW=os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','hardware'); f=f'{HW}/earc_header.kicad_pro'
d=json.load(open(f)); base=dict(bus_width=12,wire_width=6,line_style=0,microvia_diameter=.3,microvia_drill=.1,diff_pair_gap=.2,diff_pair_via_gap=.25,diff_pair_width=.2,pcb_color='rgba(0, 0, 0, 0.000)',schematic_color='rgba(0, 0, 0, 0.000)',tuning_profile='')
def c(n,w,cl,v,dr,p): return {**base,'name':n,'track_width':w,'clearance':cl,'via_diameter':v,'via_drill':dr,'priority':p}
d['net_settings']['classes']=[c('Default',.15,.15,.6,.3,2147483647),c('Supply5V',.5,.2,.8,.4,1),c('Rail',.25,.15,.6,.3,2),c('ARC',.2,.15,.6,.3,5),c('Link',.18,.15,.6,.3,6)]
P=[]
def a(n,*ps): P.extend({'netclass':n,'pattern':p} for p in ps)
a('Supply5V','+5V','/Port ?/5V_Z'); a('Rail','+3V3','GND','/Port ?/3V3_Z','/Port ?/5V_P'); a('ARC','/Port ?/ARC*','/Port ?/SPDIF'); a('Link','BCLK','SYNC','DAT?','/Parent/M_*')
d['net_settings']['netclass_patterns']=P; d['net_settings']['netclass_assignments']=None
r=d['board']['design_settings']['rules']; r.update(min_clearance=.127,min_track_width=.127,min_via_diameter=.45,min_through_hole_diameter=.2,min_hole_clearance=.2,min_hole_to_hole=.25,min_copper_edge_clearance=.4,min_via_annular_width=.1,min_resolved_spokes=1)
json.dump(d,open(f,'w'),indent=2)
