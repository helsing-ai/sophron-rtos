#!/usr/bin/env bash
# @relation(SPH-PROC-042, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs one check of a component of support level 1. A failure names the component and fails the full
# check (SPH-PROC-042).
#
# Usage: run-level1.sh COMPONENT COMMAND [ARGUMENT ...]
set -uo pipefail
component=$1
shift
if "$@"; then
  echo "level 1: $component passes"
else
  echo "error: the level 1 component $component failed: $*" >&2
  exit 1
fi
