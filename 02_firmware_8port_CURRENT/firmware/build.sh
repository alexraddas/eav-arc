#!/bin/sh
# Runs the host tests and builds everything:
#   out/*.uf2         first load over USB (bootloader and firmware together)
#   out/update/*.bin  updates over the network, sent with out/earcctl
#   out/earcctl       finds boards on the network, sends commands and updates
#   out/*.elf         the same programs for a debug probe
# rust-toolchain.toml picks the compiler, targets and llvm-tools; rustup fetches what is missing.
set -e
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
objcopy=$(find "$(rustc --print sysroot)" -name llvm-objcopy -type f | head -n 1)
[ -x "$objcopy" ] || { echo "llvm-objcopy not found: rustup component add llvm-tools"; exit 1; }
rm -rf out
mkdir -p out/update out/tmp
# One build time for every program, so versions can be told apart.
EARC_BUILD=$(date +%s)
export EARC_BUILD

echo "== host tests (shared code)"
(cd common && cargo test --quiet)

echo "== tools"
(cd tools/uf2 && cargo build --release --quiet)
(cd tools/earcctl && cargo build --release --quiet)
uf2=tools/uf2/target/release/uf2

# Keep this computer's folder names out of the firmware (panic messages carry source paths).
# Cargo adds these flags to those in each .cargo/config.toml.
fw() {
  t=$1; shift
  cargo build --release --quiet --config "target.$t.rustflags=['--remap-path-prefix=$HOME=/home']" "$@"
}
cp tools/earcctl/target/release/earcctl out/

echo "== bootloaders"
for c in "rp2040 thumbv6m-none-eabi" "rp2350 thumbv8m.main-none-eabihf"; do
  set -- $c
  (cd boot && fw "$2" --features "$1" --target "$2")
  "$objcopy" -O binary "boot/target/$2/release/earc-boot" "out/tmp/boot_$1.bin"
done

# pack <chip> <elf> <name>: offsets are from common/src/ota.rs, the same for both chips.
pack() {
  cp "$2" "out/$3.elf"
  "$objcopy" -O binary --remove-section=.boot2 "$2" "out/tmp/$3.bin"
  "$uf2" "$1" "out/$3.uf2" "out/tmp/boot_$1.bin@0" blank@0xF000 "out/tmp/$3.bin@0x10000"
}

echo "== port firmware (RP2040-Zero)"
(cd port && fw thumbv6m-none-eabi)
for b in port port_selftest; do
  pack rp2040 "port/target/thumbv6m-none-eabi/release/$b" "$b"
  cp "out/tmp/$b.bin" out/update/
done

echo "== parent firmware (RP2350-POE-ETH)"
(cd parent && fw thumbv8m.main-none-eabihf)
p=parent/target/thumbv8m.main-none-eabihf/release
pack rp2350 $p/parent parent
for b in pin_toggle port_monitor link_test; do
  pack rp2350 $p/$b parent_$b
done
cp out/tmp/parent.bin out/update/

# What is left between the variables and the top of the RAM is the stack. Buffers built on it
# (StaticCell::init) once made the parent crash at the start, so keep plenty.
nm=$(find "$(rustc --print sysroot)" -name llvm-nm -type f | head -n 1)
sym() { "$nm" out/parent.elf | awk -v n="$1" '$3 == n { print "0x" $1 }'; }
left=$(( $(sym _stack_start) - $(sym __euninit) ))
echo "parent stack: $left bytes"
[ "$left" -ge 40960 ] || { echo "too little stack left for the parent"; exit 1; }
rm -rf out/tmp
ls -l out out/update
