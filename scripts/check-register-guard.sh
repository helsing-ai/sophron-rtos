#!/usr/bin/env bash
# @relation(SPH-PORT-097, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Shows that the register crate refuses to build with debug assertions. A debug build adds a pointer
# check that can call the panic handler to each volatile access, so a workspace that leaves out the
# profile setting of the crate stops at the build (SPH-PORT-097). The build has its own target
# directory, so that the build of each other check stays as it is.
set -euo pipefail
log=$(mktemp)
trap 'rm -f "$log"' EXIT
if cargo build --locked -q -p hs-sophron-register --target-dir target/register-guard \
    --config 'profile.dev.package.hs-sophron-register.debug-assertions=true' 2> "$log"; then
  echo "check-register-guard: hs-sophron-register builds with debug assertions" >&2
  exit 1
fi
if ! grep -q "hs-sophron-register builds with debug assertions" "$log"; then
  echo "check-register-guard: hs-sophron-register failed to build for another reason:" >&2
  cat "$log" >&2
  exit 1
fi
echo "check-register-guard: hs-sophron-register refuses a build with debug assertions"
