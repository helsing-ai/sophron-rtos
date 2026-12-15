#!/usr/bin/env bash
# @relation(DEMO-RP2350-005, DEMO-RP2350-006, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(DEMO-RP2350-006, scope=file)
# Shows the TF card of the RP2350-PiZero as a USB drive on the host (DEMO-RP2350-006). It flashes the
# demonstration system through the bench recipe, waits for the host to see the USB device, writes a
# file of random bytes to the file system of the card, ejects the drive, mounts it again, and
# compares the file. It reports the write rate and the read rate. It needs macOS, JLinkExe, a J-Link
# on the SWD pads and the USB connector J2 on the host. The test file goes; nothing else on the card
# changes.
#
# Usage: bench-rp2350-usb.sh [<megabytes>]
set -euo pipefail
megabytes=${1:-4}
./scripts/bench-rp2350.sh 5 > /dev/null
product="Sophron RP2350 card"
disk=""
for _ in $(seq 1 30); do
  disk=$(diskutil list external physical | awk '/^\/dev\/disk/ {print $1}' | while read -r candidate; do
    if diskutil info "$candidate" | grep -q "Media Name:.*SOPHRON SD CARD"; then echo "$candidate"; fi
  done | head -1)
  if [[ -n $disk ]]; then break; fi
  sleep 1
done
if [[ -z $disk ]]; then
  echo "bench-rp2350-usb: the host does not see the drive \"$product\"" >&2
  exit 1
fi
volume="${disk}s1"
# Mounts the volume. The host probes a new drive for some seconds after it appears, and refuses a
# mount until it ends, so the mount is tried again for a bounded time.
mount_volume() {
  for _ in $(seq 1 10); do
    if diskutil mount "$volume" > /dev/null 2>&1; then
      diskutil info "$volume" | awk -F': *' '/Mount Point/ {print $2}'
      return 0
    fi
    sleep 3
  done
  echo "bench-rp2350-usb: the host does not mount $volume" >&2
  return 1
}
mount_point=$(mount_volume)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
head -c $((megabytes * 1048576)) /dev/urandom > "$work/pattern.bin"
now() { python3 -c 'import time; print(time.time())'; }
rate() { python3 -c "print('%.0f' % ($megabytes * 1024 / ($2 - $1)))"; }
start=$(now)
cp "$work/pattern.bin" "$mount_point/sophron-bench.bin"
diskutil unmount force "$volume" > /dev/null
written=$(now)
mount_point=$(mount_volume)
read_start=$(now)
if ! cmp -s "$work/pattern.bin" "$mount_point/sophron-bench.bin"; then
  echo "bench-rp2350-usb: the file that the card gives back differs from the file written" >&2
  exit 1
fi
read_end=$(now)
rm "$mount_point/sophron-bench.bin"
diskutil unmount force "$volume" > /dev/null
echo "bench-rp2350-usb: $megabytes MiB written at $(rate "$start" "$written") KiB/s and read back" \
  "identical after a new mount at $(rate "$read_start" "$read_end") KiB/s"
