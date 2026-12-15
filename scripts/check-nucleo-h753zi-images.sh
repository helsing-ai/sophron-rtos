#!/usr/bin/env bash
# @relation(DEMO-NUCLEO-H7-001, SPH-BLD-037, SPH-BLD-038, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Builds the demonstration system of the NUCLEO-H753ZI in the release and the debug profile, and with
# the supervisor that faults, runs the internal hook on each build, and writes
# each set of images as one Intel HEX file into target/nucleo-h753zi. The check recipe has no board,
# so it does not run the images.
set -euo pipefail
package=hs-sophron-demo-nucleo-h753zi
manifest=demos/nucleo-h753zi/manifest.toml
images=(kernel-nucleo-h753zi supervisor console hello faults blink button net)
out=target/nucleo-h753zi
mkdir -p "$out"

# Builds one variant, checks it, and joins its images into one HEX file.
build() {
  local name=$1 profile=$2 target_dir=$3
  shift 3
  cargo build --locked -q --profile "$profile" --target thumbv7em-none-eabihf -p "$package" \
    --target-dir "$target_dir" "$@"
  local dir="$target_dir/thumbv7em-none-eabihf/$profile"
  local elves=()
  for image in "${images[@]}"; do elves+=("$dir/$image"); done
  ./scripts/seal-images.sh "$dir" "${images[@]}"
  ./scripts/internal-hook.sh images nucleo-h753zi "$manifest" "${elves[@]}"
  ./scripts/check-register-access.sh "$dir/kernel-nucleo-h753zi"
  ./scripts/check-reset-entry.sh --chip stm32h7 "$dir/kernel-nucleo-h753zi"
  : > "$out/$name.hex"
  for elf in "${elves[@]}"; do
    rust-objcopy -O ihex "$elf" "$out/part.hex"
    # Each part ends with its own end record; the joined file keeps only the last one.
    grep -v '^:00000001FF' "$out/part.hex" >> "$out/$name.hex"
  done
  echo ':00000001FF' >> "$out/$name.hex"
  rm -f "$out/part.hex"
  echo "check-nucleo-h753zi-images: $out/$name.hex"
}

build release release target
build debug target-debug target
build safety-fault release target/nucleo-safety --features safety-fault
