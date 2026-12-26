#!/bin/zsh
# whole pipeline: schematic to routed board. usage: TW=/path/to/tracewright ./all.sh workdir
set -e
cd "$(dirname "$0")"; W=$1; mkdir -p $W; PY=/Applications/KiCad/KiCad.app/Contents/Frameworks/Python.framework/Versions/Current/bin/python3; K=/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli; B=../hardware/earc_header
OUT=$W sh check.sh
setopt pipefail; q() { sed -E '/traits|Debug/d' }
$PY place.py $W/hnet.net 2>&1 | q; $PY preroute.py 2>&1 | q; python3 rules.py
for e in pcb pro dru; do cp $B.kicad_$e $W/in.kicad_$e; cp $B.kicad_$e $W/out.kicad_$e; done
./route.sh $W/in.kicad_pcb $W/out.kicad_pcb 2>&1 | grep -v negotiating | tail -8
$PY finish.py $W/out.kicad_pcb $B.kicad_pcb 2>&1 | q
$PY silk.py $B.kicad_pcb 2>&1 | q; $PY labels.py $B.kicad_pcb 2>&1 | q
$K pcb drc $B.kicad_pcb --schematic-parity --severity-all --format json -o $W/hdrc.json >/dev/null
