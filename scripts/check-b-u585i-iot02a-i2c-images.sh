#!/usr/bin/env bash
# @relation(DEMO-U5-IOT-009, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Builds the I2C bring-up system of the B-U585I-IOT02A in the release profile, runs the internal
# hook on its images, and writes them as one Intel HEX file into
# target/b-u585i-iot02a. The check recipe has no board, so it does not run the images.
set -euo pipefail
package=hs-sophron-demo-b-u585i-iot02a-i2c
manifest=demos/b-u585i-iot02a-i2c/manifest.toml
images=(kernel-b-u585i-iot02a supervisor console scan)
target=thumbv8m.main-none-eabihf
out=target/b-u585i-iot02a
# A target directory of its own: the kernel, the supervisor and the console have the names of the
# images of the demonstration system.
dir=target/u5-i2c/$target/release
mkdir -p "$out"
cargo build --locked -q --release --target "$target" -p "$package" --target-dir target/u5-i2c
elves=()
for image in "${images[@]}"; do elves+=("$dir/$image"); done
./scripts/seal-images.sh "$dir" "${images[@]}"
./scripts/internal-hook.sh images b-u585i-iot02a-i2c "$manifest" "${elves[@]}"
./scripts/check-register-access.sh "$dir/kernel-b-u585i-iot02a"
./scripts/check-reset-entry.sh "$dir/kernel-b-u585i-iot02a"
: > "$out/i2c.hex"
for elf in "${elves[@]}"; do
  rust-objcopy -O ihex "$elf" "$out/part.hex"
  # Each part ends with its own end record; the joined file keeps only the last one.
  grep -v '^:00000001FF' "$out/part.hex" >> "$out/i2c.hex"
done
echo ':00000001FF' >> "$out/i2c.hex"
rm -f "$out/part.hex"
echo "check-b-u585i-iot02a-i2c-images: $out/i2c.hex"
