#!/usr/bin/env bash
# @relation(SPH-PROC-006, SPH-PROC-042, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs clippy with warnings denied on each demonstration and system crate that builds for a
# microcontroller, on its own target triple, in each profile and with each feature variant that a
# check or a bench recipe builds (SPH-PROC-006). The code under `cfg(target_os = "none")` compiles
# only for the target, so the clippy run of the host does not read it.
#
# The support level of each crate selects which crates the script lints (SPH-PROC-042). A failure of
# a crate of level 1, 2 or 3 fails the script; the failure of a crate of level 1 names the crate. The
# script does not lint a crate of level 0.
#
# Usage: lint-target.sh
set -euo pipefail
level1=" $(python3 scripts/check_support.py --names 1) "
level0=" $(python3 scripts/check_support.py --names 0) "

# Lints one crate: lint CRATE TRIPLE PROFILE [FEATURE].
lint() {
  local crate=$1 triple=$2 profile=$3 feature=${4:-}
  local command=(cargo clippy --locked -q --profile "$profile" --target "$triple" -p "$crate")
  if [[ -n $feature ]]; then command+=(--features "$feature"); fi
  command+=(-- -D warnings)
  if [[ $level0 == *" $crate "* ]]; then
    echo "lint-target: $crate is level 0; not linted"
    return
  fi
  if [[ $level1 == *" $crate "* ]]; then
    ./scripts/run-level1.sh "$crate" "${command[@]}"
    return
  fi
  "${command[@]}"
  echo "lint-target: $crate $triple $profile ${feature:-default}"
}

v7em=thumbv7em-none-eabihf
v8m=thumbv8m.main-none-eabi
v8mhf=thumbv8m.main-none-eabihf
rv32=riscv32imac-unknown-none-elf

lint hs-sophron-demo-qemu "$v7em" release
lint hs-sophron-demo-qemu "$v7em" release safety-fault
lint hs-sophron-demo-qemu-v8 "$v8m" release
lint hs-sophron-demo-qemu-v8 "$v8m" release safety-fault
lint hs-sophron-demo-qemu-v8 "$v8m" target-debug
lint hs-sophron-demo-qemu-perf "$v7em" release
lint hs-sophron-demo-qemu-perf-v8 "$v8m" release
lint hs-sophron-demo-model-task "$v7em" release
lint hs-sophron-demo-nucleo-h753zi "$v7em" release
lint hs-sophron-demo-nucleo-h753zi "$v7em" target-debug
lint hs-sophron-demo-nucleo-h753zi "$v7em" release safety-fault
lint hs-sophron-demo-nucleo-h753zi-can "$v7em" release
lint hs-sophron-demo-nucleo-l433rc-p "$v7em" release
lint hs-sophron-demo-nucleo-l433rc-p "$v7em" target-debug
lint hs-sophron-demo-nucleo-l433rc-p "$v7em" release safety-fault
lint hs-sophron-demo-b-u585i-iot02a "$v8mhf" release
lint hs-sophron-demo-b-u585i-iot02a "$v8mhf" target-debug
lint hs-sophron-demo-b-u585i-iot02a "$v8mhf" release safety-fault
lint hs-sophron-stm32h7-fdcan "$v7em" release task
lint hs-sophron-stm32l4-bxcan "$v7em" release task
lint hs-sophron-target-image "$v7em" release
lint hs-sophron-demo-rp2350 "$v8m" release
lint hs-sophron-demo-rp2350 "$v8m" release safety-fault
lint hs-sophron-demo-rp2350 "$v8m" release core1-write
lint hs-sophron-demo-rp2350-compound "$v8m" release
lint hs-sophron-demo-rp2350-compound "$v8m" release shell-fault
lint hs-sophron-demo-rp2350-hybrid "$v8m" release
lint hs-sophron-demo-rp2350-hybrid-core1 "$rv32" release
lint hs-sophron-demo-s32k3 "$v7em" release
lint hs-sophron-demo-s32k3 "$v7em" release safety-fault
lint hs-sophron-demo-s32k3 "$v7em" target-debug
