#!/usr/bin/env bash
# @relation(SPH-BLD-011, SPH-BLD-009, SPH-ARCH-V7M-017, SPH-ARCH-V8M-022, SPH-BLD-049, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Verifies the linked QEMU kernel and task images. Runs the internal hook, then
# checks the reset entry and register accesses of each kernel image.
set -euo pipefail
images=target/thumbv7em-none-eabihf/release
v8=target/thumbv8m.main-none-eabi/release
./scripts/internal-hook.sh qemu-images
./scripts/check-reset-entry.sh "$images/kernel-qemu-an386" "$images/kernel-qemu-an500" "$v8/kernel-qemu-an524"
./scripts/check-register-access.sh "$images/kernel-qemu-an386" "$images/kernel-qemu-an500" "$v8/kernel-qemu-an524" \
  target/thumbv8m.main-none-eabi/target-debug/kernel-qemu-an524
