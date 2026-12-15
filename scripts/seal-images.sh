#!/usr/bin/env bash
# @relation(SPH-BLD-049, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Writes the image CRCs into the image table of a linked kernel executable (SPH-BLD-049). The kernel
# checks them at boot and enters the safe state when one differs (SPH-SHIM-058), so each build of a
# kernel that runs calls this after the link.
#
# Usage: seal-images.sh <directory> <kernel> <task>...
#
# Each name is a file in the directory; the name of a task file is the name of its task. A second
# seal of the same images writes the same bytes.
set -euo pipefail
dir=$1
kernel=$2
shift 2
cargo build --locked -q -p hs-sophron-build
./target/debug/sophron-build seal "$dir/$kernel" "${@/#/$dir/}"
