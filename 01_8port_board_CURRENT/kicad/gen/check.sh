#!/bin/sh
set -e
# regenerate, run ERC, export netlist
cd "$(dirname "$0")"; K=/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli; O=${OUT:-/tmp}
python3 parts.py && python3 build_sch.py && cd ../hardware && $K sch erc earc_header.kicad_sch --format json -o $O/herc.json >/dev/null; $K sch export netlist earc_header.kicad_sch -o $O/hnet.net >/dev/null
python3 - $O <<'P'
import json,collections,sys
d=json.load(open(sys.argv[1]+'/herc.json')); ex={}
for s in d['sheets']:
    for v in s['violations']: ex.setdefault((v['severity'],v['type']),[]).append((s['path'],v['description'],[i['description'] for i in v['items']]))
for k,v in ex.items(): print(k,len(v)); [print('  ',x) for x in v[:4]]
print('ERC done')
P
