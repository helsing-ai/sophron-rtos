#!/usr/bin/env bash
# @relation(DEMO-RP2350-001, DEMO-RP2350-007, SPH-BLD-032, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(DEMO-RP2350-001, scope=file)
# Builds the demonstration system of the RP2350-PiZero, runs the internal hook on the images of
# each core, and shows that the boot block of the chip is in the boot area. The
# check recipe has no board, so it does not run the images.
set -euo pipefail
cargo build --locked -q --release --target thumbv8m.main-none-eabi -p hs-sophron-demo-rp2350
images=target/thumbv8m.main-none-eabi/release
core0=(kernel-rp2350-pizero supervisor console hello faults card usb server)
core1=(kernel-rp2350-pizero-core1 warden compute)
./scripts/seal-images.sh "$images" "${core0[@]}"
./scripts/seal-images.sh "$images" "${core1[@]}"
./scripts/internal-hook.sh images rp2350-core0 demos/rp2350/manifest.toml "${core0[@]/#/$images/}"
./scripts/internal-hook.sh images rp2350-core1 demos/rp2350/manifest.toml "${core1[@]/#/$images/}"
./scripts/check-register-access.sh "$images/kernel-rp2350-pizero" "$images/kernel-rp2350-pizero-core1"
./scripts/check-reset-entry.sh "$images/kernel-rp2350-pizero" "$images/kernel-rp2350-pizero-core1"
# The boot ROM looks for the IMAGE_DEF block in the first 4 KiB of flash (SPH-CHIP-RP2350-002).
read -r size address < <(rust-objdump -h "$images/kernel-rp2350-pizero" | awk '$2 == ".sophron.boot_block" {print $3, $4}')
end=$((0x$address + 0x$size))
if (( 0x$size == 0 || end > 0x10001000 )); then
  echo "check-rp2350-images: the boot block ends at $(printf 0x%x $end), past the boot area" >&2
  exit 1
fi
echo "check-rp2350-images: the boot block is at 0x$address, $((0x$size)) bytes, in the boot area"
