#!/usr/bin/env bash
# @relation(DEMO-RP2350-008, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Builds the compound USB demonstration of the RP2350-PiZero, and runs the internal hook on the
# images of each core. The check recipe has no board, so it does not run the images.
set -euo pipefail
cargo build --locked -q --release --target thumbv8m.main-none-eabi -p hs-sophron-demo-rp2350-compound \
  --target-dir target/compound
images=target/compound/thumbv8m.main-none-eabi/release
core0=(kernel-rp2350-pizero supervisor console card usb server)
core1=(kernel-rp2350-pizero-core1 warden shell logfmt)
./scripts/seal-images.sh "$images" "${core0[@]}"
./scripts/seal-images.sh "$images" "${core1[@]}"
./scripts/internal-hook.sh images rp2350-compound-core0 demos/rp2350-compound/manifest.toml \
  "${core0[@]/#/$images/}"
./scripts/internal-hook.sh images rp2350-compound-core1 demos/rp2350-compound/manifest.toml \
  "${core1[@]/#/$images/}"
./scripts/check-register-access.sh "$images/kernel-rp2350-pizero" "$images/kernel-rp2350-pizero-core1"
./scripts/check-reset-entry.sh "$images/kernel-rp2350-pizero" "$images/kernel-rp2350-pizero-core1"
