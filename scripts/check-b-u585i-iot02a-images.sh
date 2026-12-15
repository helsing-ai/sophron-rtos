#!/usr/bin/env bash
# @relation(DEMO-U5-IOT-001, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Builds the demonstration system of the B-U585I-IOT02A in the release and the debug profile, and with
# the supervisor that faults, runs the internal hook on each build, and writes
# each set of images as one Intel HEX file into target/b-u585i-iot02a. The check recipe has no board,
# so it does not run the images.
set -euo pipefail
package=hs-sophron-demo-b-u585i-iot02a
manifest=demos/b-u585i-iot02a/manifest.toml
images=(kernel-b-u585i-iot02a supervisor health sensors blink console faults float)
target=thumbv8m.main-none-eabihf
out=target/b-u585i-iot02a
mkdir -p "$out"

# Builds one variant, checks it, and joins its images into one HEX file.
build() {
  local name=$1 profile=$2 target_dir=$3
  shift 3
  cargo build --locked -q --profile "$profile" --target "$target" -p "$package" \
    --target-dir "$target_dir" "$@"
  local dir="$target_dir/$target/$profile"
  local elves=()
  for image in "${images[@]}"; do elves+=("$dir/$image"); done
  ./scripts/seal-images.sh "$dir" "${images[@]}"
  ./scripts/internal-hook.sh images b-u585i-iot02a "$manifest" "${elves[@]}"
  ./scripts/check-register-access.sh "$dir/kernel-b-u585i-iot02a"
  ./scripts/check-reset-entry.sh "$dir/kernel-b-u585i-iot02a"
  : > "$out/$name.hex"
  for elf in "${elves[@]}"; do
    rust-objcopy -O ihex "$elf" "$out/part.hex"
    # Each part ends with its own end record; the joined file keeps only the last one.
    grep -v '^:00000001FF' "$out/part.hex" >> "$out/$name.hex"
  done
  echo ':00000001FF' >> "$out/$name.hex"
  rm -f "$out/part.hex"
  echo "check-b-u585i-iot02a-images: $out/$name.hex"
}

build release release target
build debug target-debug target
build safety-fault release target/u5-safety --features safety-fault
