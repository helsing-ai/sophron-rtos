#!/usr/bin/env bash
# @relation(DEMO-RP2350-008, DEMO-RP2350-009, SPH-CHIP-RP2350-018, SPH-CHIP-RP2350-020, SPH-CHIP-RP2350-021, SPH-CHIP-RP2350-023, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs the compound USB demonstration of two cores on the RP2350-PiZero (DEMO-RP2350-008). It flashes
# the system through the bench recipe, waits for the host to see the drive and the serial port, reads
# a file from the drive while the serial session runs, and shows that the shell of core 1 answers,
# that the server of core 0 replies and refuses, and that the log text of core 0 arrives. With
# `shell-fault`, it flashes the build whose shell faults at each tenth line, and shows that the drive
# and the serial port keep running while the warden restarts the shell. It needs macOS, JLinkExe, a
# J-Link on the SWD pads, the USB connector J2 on the host and uv. Before it flashes, it fills SRAM8
# with a pattern, so that a session that works shows that core 0 clears the memory of both cores
# before it starts core 1 (SPH-CHIP-RP2350-018).
#
# With `hybrid`, it runs the same checks on the build whose core 1 runs RISC-V (DEMO-RP2350-009), and
# shows from ARCHSEL_STATUS that core 1 runs RISC-V; `hybrid-shell-fault` is that build with the
# faulting shell.
#
# Usage: bench-rp2350-compound.sh [shell-fault|hybrid|hybrid-shell-fault]
set -euo pipefail
case ${1:-} in
  "") variant=compound ;;
  shell-fault) variant=compound-shell-fault ;;
  hybrid | hybrid-shell-fault) variant=$1 ;;
  *) echo "bench-rp2350-compound: unknown variant $1" >&2; exit 1 ;;
esac
mkdir -p target
{
  echo connect
  echo halt
  for offset in $(seq 0 4 4092); do printf 'w4 0x%08x 0xdeadbeef\n' $((0x20080000 + offset)); done
  echo exit
} > target/fill-sram8.jlink
JLinkExe -NoGui 1 -device RP2350B_M33_0 -if SWD -speed 4000 -autoconnect 1 \
  -CommandFile target/fill-sram8.jlink > /dev/null
./scripts/bench-rp2350.sh 3 "$variant" > "target/bench-$variant.log"
if [[ $variant == hybrid* ]] && ! grep -q "^ARCHSEL_STATUS 00000002$" "target/bench-$variant.log"; then
  echo "bench-rp2350-compound: core 1 does not run RISC-V" >&2
  exit 1
fi
port=""
disk=""
for _ in $(seq 1 30); do
  port=$(ls /dev/cu.usbmodemSOPHRON_0003* 2>/dev/null | head -1 || true)
  disk=$(diskutil list external physical | awk '/^\/dev\/disk/ {print $1}' | while read -r candidate; do
    if diskutil info "$candidate" | grep -q "Media Name:.*SOPHRON SD CARD"; then echo "$candidate"; fi
  done | head -1)
  if [[ -n $port && -n $disk ]]; then break; fi
  sleep 1
done
if [[ -z $port || -z $disk ]]; then
  echo "bench-rp2350-compound: the host does not see the serial port and the drive" >&2
  exit 1
fi
echo "bench-rp2350-compound: serial port $port, drive $disk"
# The drive works while the serial port is in use: the host mounts the volume of the card and reads
# each of its files, and the bytes it read are counted. The host probes a new drive for some seconds,
# so the mount is tried again for a bounded time.
volume="${disk}s1"
mount_point=""
for _ in $(seq 1 10); do
  if diskutil mount "$volume" > /dev/null 2>&1; then
    mount_point=$(diskutil info "$volume" | awk -F': *' '/Mount Point/ {print $2}')
    break
  fi
  sleep 3
done
if [[ -z $mount_point ]]; then
  echo "bench-rp2350-compound: the host does not mount $volume" >&2
  exit 1
fi
(find "$mount_point" -maxdepth 2 -type f -size -8M -print0 | xargs -0 cat | wc -c) \
  > "target/bench-$variant-read.log" 2>&1 &
reader=$!
session=(uv run --quiet --no-project --with pyserial python scripts/serial-session.py "$port")
if [[ $variant == *shell-fault ]]; then
  session+=(shell-fault)
fi
"${session[@]}"
wait "$reader"
read_bytes=$(tr -d ' ' < "target/bench-$variant-read.log")
diskutil unmount "$volume" > /dev/null 2>&1 || true
echo "bench-rp2350-compound: the host read $read_bytes bytes of files from the drive during the session"
if [[ ! $read_bytes =~ ^[0-9]+$ || $read_bytes -eq 0 ]]; then
  echo "bench-rp2350-compound: the host read nothing from the drive" >&2
  exit 1
fi
sed -n '/--- core 1/,$p' "target/bench-$variant.log"
