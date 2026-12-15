#!/usr/bin/env bash
# @relation(SPH-DRV-USB-002, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Fails when a task image calls a function of `core::panicking`, a panic of a `RefCell` borrow, or
# a length failure of a slice copy (SPH-DRV-USB-002). The linked image is the evidence: a lint sees
# the source, and the image holds each call that the compiler keeps (HA-PANIC-EVIDENCE).
#
# Usage: check-no-panic.sh <task-image>...
set -euo pipefail
sysroot="$(rustc --print sysroot)"
objdump=""
for candidate in "$sysroot"/lib/rustlib/*/bin/llvm-objdump; do
  objdump="$candidate"
done
if [ ! -x "$objdump" ]; then
  echo "check-no-panic: no llvm-objdump in $sysroot (rustup component llvm-tools)" >&2
  exit 2
fi
# A branch with link, or a branch, to a panic function. awk has no `\s`, so the pattern names the tab.
pattern='[[:space:]]bl?[[:space:]].*<(core::panicking::|core::cell::panic_already|core::slice::.*len_mismatch_fail|core::slice::index::)'
failed=0
for image in "$@"; do
  if [ ! -f "$image" ]; then
    echo "FAIL  $image does not exist"
    failed=1
    continue
  fi
  calls="$("$objdump" -d --no-show-raw-insn --demangle "$image" \
    | awk -v pattern="$pattern" '/^[0-9a-f]+ </ { function_name = $0 } $0 ~ pattern { print function_name }' \
    | sed -E 's/^[0-9a-f]+ //; s/::h[0-9a-f]{16}//g' | sort | uniq -c | sort -rn)"
  if [ -n "$calls" ]; then
    echo "FAIL  $image calls a panic (SPH-DRV-USB-002):"
    echo "$calls" | sed 's/^/        /'
    failed=1
  else
    echo "PASS  $image calls no panic (SPH-DRV-USB-002)"
  fi
done
exit "$failed"
