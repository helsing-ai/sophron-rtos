#!/usr/bin/env bash
# @relation(DEMO-S32K3-001, SPH-PROC-042, SPH-CHIP-S32K3-023, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Builds the demonstration system of the FRDM-A-S32K358 and runs the internal hook on its images.
# The check recipe has no board, so it does not run the images.
set -euo pipefail
cargo build --locked -q --release --target thumbv7em-none-eabihf -p hs-sophron-demo-s32k3
images=target/thumbv7em-none-eabihf/release
names=(kernel-frdm-a-s32k358 supervisor console hello faults net)
./scripts/seal-images.sh "$images" "${names[@]}"
./scripts/internal-hook.sh images s32k3 demos/s32k3/manifest.toml "${names[@]/#/$images/}"
./scripts/check-reset-entry.sh "$images/kernel-frdm-a-s32k358"
./scripts/check-register-access.sh "$images/kernel-frdm-a-s32k358"
