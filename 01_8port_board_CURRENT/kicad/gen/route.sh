#!/bin/zsh
# GPU route from the command line. usage: TW=/path/to/tracewright ./route.sh in.kicad_pcb out.kicad_pcb
# TW = checkout of github.com/alexraddas/tracewright, built with: cargo +1.95.0 build --release --bin tracewright-cli
# Needs the .kicad_pro next to the input board (net classes) and filled planes (preroute.py fills them).
# GND and +5V are skipped because preroute.py already ties every pad to its plane; with them in, tracewright hangs.

set -e
: ${TW:?set TW to the tracewright checkout}
PY=/Applications/KiCad/KiCad.app/Contents/Frameworks/Python.framework/Versions/Current/bin/python3; CLI=$TW/target/release/tracewright-cli; HERE=${0:a:h}
[[ -f ${1%.kicad_pcb}.kicad_pro ]] || { echo "no .kicad_pro next to $1"; exit 1 }
W=$(mktemp -d)
$PY $TW/tools/kicad_dump.py $1 $W/board.json 2>/dev/null
$CLI route $W/board.json --backend ${BACKEND:-gpu} --settings $HERE/route_settings.json --out $W/result.json
$PY $TW/tools/kicad_apply.py $1 $W/board.json $W/result.json $2 2>/dev/null
