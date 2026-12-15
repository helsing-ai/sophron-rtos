#!/usr/bin/env bash
# @relation(DEMO-RP2350-009, SPH-PORT-068, SPH-ARCH-RV32-016, SPH-ARCH-RV32-001, SPH-ARCH-RV32-011, SPH-ARCH-RV32-012, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(DEMO-RP2350-009, scope=file)
# Builds the compound USB demonstration with core 1 on RISC-V: core 0 for thumbv8m and core 1 for
# riscv32imac, each from its own package (SPH-BLD-036). It runs the internal hook on the images of
# each core. It checks the instruction set, the idle context and the earlier state of
# the images of core 1 (SPH-ARCH-RV32-001, SPH-ARCH-RV32-011, SPH-ARCH-RV32-012). The check recipe
# has no board, so it does not run the images.
set -euo pipefail
cargo build --locked -q --release --target thumbv8m.main-none-eabi -p hs-sophron-demo-rp2350-hybrid \
  --target-dir target/hybrid
cargo build --locked -q --release --target riscv32imac-unknown-none-elf \
  -p hs-sophron-demo-rp2350-hybrid-core1 --target-dir target/hybrid
arm=target/hybrid/thumbv8m.main-none-eabi/release
riscv=target/hybrid/riscv32imac-unknown-none-elf/release
core0=(kernel-rp2350-pizero supervisor console card usb server)
core1=(kernel-rp2350-pizero-core1 warden shell logfmt)
./scripts/seal-images.sh "$arm" "${core0[@]}"
./scripts/seal-images.sh "$riscv" "${core1[@]}"
./scripts/internal-hook.sh images rp2350-hybrid-core0 demos/rp2350-hybrid/manifest.toml \
  "${core0[@]/#/$arm/}"
./scripts/internal-hook.sh images rp2350-hybrid-core1 demos/rp2350-hybrid/manifest.toml \
  "${core1[@]/#/$riscv/}"
./scripts/check-reset-entry.sh "$riscv/kernel-rp2350-pizero-core1"
python3 scripts/check_rv32_images.py "${core1[@]/#/$riscv/}"
