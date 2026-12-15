#!/usr/bin/env bash
# @relation(SPH-DBG-031, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(SPH-DBG-031, scope=file, role=Verifies)
# Writes the flashed images of the QEMU system without debug sections into target/flash, and shows
# that each loads the same bytes as its copy with debug information (SPH-DBG-031). A debugger loads
# the copy in target/thumbv7em-none-eabihf/release.
set -euo pipefail
images=target/thumbv7em-none-eabihf/release
mkdir -p target/flash
for image in "$@"; do
  rust-objcopy --strip-debug "$images/$image" "target/flash/$image"
  rust-objcopy -O binary "$images/$image" "target/flash/$image.debug.bin"
  rust-objcopy -O binary "target/flash/$image" "target/flash/$image.bin"
  if ! cmp -s "target/flash/$image.debug.bin" "target/flash/$image.bin"; then
    echo "ERROR: $image loads different bytes without its debug sections"
    exit 1
  fi
  # grep reads the whole list: rust-objdump exits 101 when its pipe closes early, and pipefail would
  # make the test false.
  if rust-objdump -h "target/flash/$image" | grep debug_ >/dev/null; then
    echo "ERROR: target/flash/$image holds debug sections"
    exit 1
  fi
  echo "debug-images: $image loads the same bytes with and without debug sections"
done
