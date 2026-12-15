#!/usr/bin/env bash
# @relation(DEMO-NUCLEO-H7-014, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Builds the CAN self-test system of the NUCLEO-H753ZI in the release profile, runs the internal
# hook on its images, and writes them as one Intel HEX file into target/nucleo-h753zi.
# The check recipe has no board, so it does not run the images.
set -euo pipefail
package=hs-sophron-demo-nucleo-h753zi-can
manifest=demos/nucleo-h753zi-can/manifest.toml
images=(kernel-nucleo-h753zi supervisor console can)
out=target/nucleo-h753zi
dir=target/nucleo-can/thumbv7em-none-eabihf/release
mkdir -p "$out"
# A target directory of its own: the kernel and the console have the names of the first system.
cargo build --locked -q --release --target thumbv7em-none-eabihf -p "$package" --target-dir target/nucleo-can
elves=()
for image in "${images[@]}"; do elves+=("$dir/$image"); done
./scripts/seal-images.sh "$dir" "${images[@]}"
./scripts/internal-hook.sh images nucleo-h753zi-can "$manifest" "${elves[@]}"
: > "$out/can.hex"
for elf in "${elves[@]}"; do
  rust-objcopy -O ihex "$elf" "$out/part.hex"
  # Each part ends with its own end record; the joined file keeps only the last one.
  grep -v '^:00000001FF' "$out/part.hex" >> "$out/can.hex"
done
echo ':00000001FF' >> "$out/can.hex"
rm -f "$out/part.hex"
echo "check-nucleo-h753zi-can-images: $out/can.hex"
