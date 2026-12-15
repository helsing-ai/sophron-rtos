#!/usr/bin/env bash
# @relation(SPH-ARCH-ARM-001, SPH-SHIM-029, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Shows that the ARMv7-M layer refuses a target of the floating-point ABI that it does not hold, and
# that the ARMv8-M layer builds for both, so that no kernel links a layer with the wrong context
# layout (SPH-ARCH-ARM-001). The ARMv8-M layer holds both variants, and the ABI of the target selects
# one.
set -euo pipefail
log=$(mktemp)
trap 'rm -f "$log"' EXIT
refuse() {
  if cargo build --locked -q --target "$2" -p "$1" 2> "$log"; then
    echo "check-layer-abi: $1 builds for $2" >&2
    exit 1
  fi
  if ! grep -q "holds the $3 variant only" "$log"; then
    echo "check-layer-abi: $1 failed to build for $2 for another reason:" >&2
    cat "$log" >&2
    exit 1
  fi
  echo "check-layer-abi: $1 refuses $2"
}
builds() {
  if ! cargo build --locked -q --target "$2" -p "$1" 2> "$log"; then
    echo "check-layer-abi: $1 does not build for $2:" >&2
    cat "$log" >&2
    exit 1
  fi
  echo "check-layer-abi: $1 builds for $2"
}
refuse hs-sophron-arch-armv7m thumbv8m.main-none-eabi hard-float
builds hs-sophron-arch-armv8m thumbv8m.main-none-eabi
builds hs-sophron-arch-armv8m thumbv8m.main-none-eabihf
