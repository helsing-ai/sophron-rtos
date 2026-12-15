#!/usr/bin/env bash
# @relation(DEMO-NUCLEO-L4-002, DEMO-NUCLEO-L4-003, DEMO-NUCLEO-L4-004, DEMO-NUCLEO-L4-005, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs the demonstration system of the NUCLEO-L433RC-P on the board, through its on-board
# ST-LINK/V2-1, and reads the evidence of DEMO-NUCLEO-L4-002 to DEMO-NUCLEO-L4-005. The script builds
# and checks the images, and reads the address of the first trap and of the safe state from the
# kernel images. The checks run where the probe is: on this machine, or with `host` on the machine
# that SSH reaches by that name, which needs probe-rs, python3 and uv but no Rust toolchain and no
# gdb. The script copies the images and `scripts/l4_bench.py` there. It selects the probe and the
# serial port by the serial number of the ST-LINK, and touches no other probe.
#
# Usage: bench-nucleo-l433rc-p.sh <serial-number> [<seconds>] [<host>]
set -euo pipefail
serial=${1:?the serial number of the ST-LINK}
seconds=${2:-8}
host=${3:-}
out=target/nucleo-l433rc-p
release=target/thumbv7em-none-eabihf/release/kernel-nucleo-l433rc-p
fault=target/nucleo-l4-safety/thumbv7em-none-eabihf/release/kernel-nucleo-l433rc-p

mkdir -p "$out"
./scripts/check-nucleo-l433rc-p-images.sh > "$out/check.log"

# Gives the address of a symbol of a kernel image, in hexadecimal.
address() { rust-nm "$1" | awk -v name="$2" '$3 == name {print $1}'; }
# Gives `start:end` of each function of the safe state of a kernel image.
safe_ranges() {
  rust-nm --print-size --demangle "$1" | python3 -c '
import sys
for line in sys.stdin:
    fields = line.split()
    if len(fields) == 4 and (fields[3] == "sophron_halt" or fields[3].startswith("hs_sophron_chip_stm32l4::target::enter_safe_state")):
        start, size = int(fields[0], 16), int(fields[1], 16)
        print(f"{start:x}:{start + size:x}")'
}

trap_address=$(address "$release" sophron_trap)
# The reset handler of the vector table, with the Thumb bit clear: the address of the halt of
# `monitor reset halt`.
reset_vector=$(rust-objdump -s -j .vectors "$release" | awk '/^ +[0-9a-f]+ [0-9a-f]{8} / && !found {print $3; found = 1}' \
  | python3 -c 'import sys; word = sys.stdin.read().strip(); print(f"{int.from_bytes(bytes.fromhex(word), "little") & ~1:x}")')
mapfile -t ranges < <(safe_ranges "$fault")
[[ -n $trap_address && -n $reset_vector && ${#ranges[@]} -gt 0 ]] || { echo "bench-nucleo-l433rc-p: a symbol is missing" >&2; exit 1; }
arguments=("$serial" "$seconds" images "$trap_address" "$reset_vector" "${ranges[@]}")

if [[ -z $host ]]; then
  rm -rf "$out/images" && mkdir -p "$out/images" && cp "$out"/release.hex "$out"/safety-fault.hex "$out/images/"
  cd "$out"
  exec uv run --quiet --no-project --with pyserial python ../../scripts/l4_bench.py "${arguments[@]}"
fi
remote=sophron-nucleo-l433rc-p
ssh "$host" "rm -rf $remote && mkdir -p $remote/images"
scp -q "$out"/release.hex "$out"/safety-fault.hex "$host:$remote/images/"
scp -q scripts/l4_bench.py "$host:$remote/"
ssh "$host" "cd $remote && uv run --quiet --no-project --with pyserial python l4_bench.py ${arguments[*]}"
