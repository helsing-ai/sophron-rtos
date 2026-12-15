#!/usr/bin/env bash
# @relation(DEMO-U5-IOT-002, DEMO-U5-IOT-003, DEMO-U5-IOT-004, DEMO-U5-IOT-005, DEMO-U5-IOT-006, DEMO-U5-IOT-008, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs the demonstration system of the B-U585I-IOT02A on the board, through its on-board STLINK-V3E,
# and reads the evidence of DEMO-U5-IOT-002 to DEMO-U5-IOT-006 and DEMO-U5-IOT-008. The script builds and checks the
# images, and reads the address of the first trap and of the safe state from the kernel images. The
# checks run where the probe is: on this machine, or with `host` on the machine that SSH reaches by
# that name, which needs probe-rs, python3 and uv but no Rust toolchain and no gdb. The script copies
# the images and `scripts/u5_bench.py` there. It selects the probe and the serial port by the serial
# number of the STLINK-V3E, and touches no other probe.
#
# Usage: bench-b-u585i-iot02a.sh <serial-number> [<seconds>] [<host>]
set -euo pipefail
serial=${1:?the serial number of the STLINK-V3E}
seconds=${2:-20}
host=${3:-}
out=target/b-u585i-iot02a
release=target/thumbv8m.main-none-eabihf/release/kernel-b-u585i-iot02a
fault=target/u5-safety/thumbv8m.main-none-eabihf/release/kernel-b-u585i-iot02a

mkdir -p "$out"
./scripts/check-b-u585i-iot02a-images.sh > "$out/check.log"

# Gives the address of a symbol of a kernel image, in hexadecimal.
address() { rust-nm "$1" | awk -v name="$2" '$3 == name {print $1}'; }
# Gives `start:end` of each function of the safe state of a kernel image.
safe_ranges() {
  rust-nm --print-size --demangle "$1" | python3 -c '
import sys
for line in sys.stdin:
    fields = line.split()
    if len(fields) == 4 and (fields[3] == "sophron_halt" or fields[3].startswith("hs_sophron_chip_stm32u5::target::enter_safe_state")):
        start, size = int(fields[0], 16), int(fields[1], 16)
        print(f"{start:x}:{start + size:x}")'
}

trap_address=$(address "$release" sophron_trap)
mapfile -t ranges < <(safe_ranges "$fault")
[[ -n $trap_address && ${#ranges[@]} -gt 0 ]] || { echo "bench-b-u585i-iot02a: a symbol is missing" >&2; exit 1; }
arguments=("$serial" "$seconds" images "$trap_address" "${ranges[@]}")

if [[ -z $host ]]; then
  rm -rf "$out/images" && mkdir -p "$out/images" && cp "$out"/*.hex "$out/images/"
  cd "$out"
  exec uv run --quiet --no-project --with pyserial python ../../scripts/u5_bench.py "${arguments[@]}"
fi
remote=sophron-b-u585i-iot02a
ssh "$host" "rm -rf $remote && mkdir -p $remote/images"
scp -q "$out"/release.hex "$out"/safety-fault.hex "$host:$remote/images/"
scp -q scripts/u5_bench.py "$host:$remote/"
ssh "$host" "cd $remote && uv run --quiet --no-project --with pyserial python u5_bench.py ${arguments[*]}"
