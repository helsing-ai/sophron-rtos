#!/usr/bin/env bash
# @relation(SPH-PROC-037, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Builds each fuzz target on the stable toolchain, with the lock file of the fuzz crate unchanged.
# The fuzz crate is outside the workspace, so this is the one build that finds a change of an
# interface that a target uses.
set -euo pipefail
cd "$(dirname "$0")/../fuzz"
cargo check --locked -q --bins
