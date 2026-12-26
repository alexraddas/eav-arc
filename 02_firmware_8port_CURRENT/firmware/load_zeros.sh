#!/bin/sh
# Loads out/port.uf2 onto RP2040-Zeros, one after another, as they are plugged in.
#   sh load_zeros.sh [how many]      (7 if not given; Ctrl-C stops)
# For each Zero, OFF the board: hold BOOT, plug it into the Mac, wait for the "loaded" message, unplug.
cd "$(dirname "$0")" || exit 1
WANT=${1:-7}
UF2=${UF2:-out/port.uf2}
VOL=${VOL:-/Volumes/RPI-RP2}
tell() { echo "$1"; [ -n "$QUIET" ] || say "$1" 2>/dev/null & }

[ -s "$UF2" ] || { echo "$UF2 is missing: run ./build.sh first"; exit 1; }
echo "Loading $UF2 ($(shasum "$UF2" | cut -c1-8)) onto $WANT Zeros."
n=0
while [ "$n" -lt "$WANT" ]; do
    echo "Waiting for Zero $((n + 1)) of $WANT: hold BOOT and plug it in."
    until [ -f "$VOL/INFO_UF2.TXT" ]; do sleep 0.5; done
    sleep 1
    # The main board (RP2350) must never get this file.
    if ! grep -q 'Board-ID: RPI-RP2' "$VOL/INFO_UF2.TXT" 2>/dev/null; then
        tell "This is not an RP2040. Unplug it."
        while [ -d "$VOL" ]; do sleep 0.5; done
        continue
    fi
    if ! cp -X "$UF2" "$VOL/"; then
        tell "The copy failed. Unplug it and try the same one again."
        while [ -d "$VOL" ]; do sleep 0.5; done
        continue
    fi
    # The Zero restarts into the firmware when it has the whole file, and the drive goes away.
    t=0
    while [ -d "$VOL" ] && [ "$t" -lt 30 ]; do sleep 0.5; t=$((t + 1)); done
    if [ -d "$VOL" ]; then
        tell "It did not restart. Unplug it and try the same one again."
        while [ -d "$VOL" ]; do sleep 0.5; done
        continue
    fi
    n=$((n + 1))
    tell "Zero $n of $WANT loaded. Unplug it."
done
tell "All $WANT done."
wait
