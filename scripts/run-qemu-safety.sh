#!/usr/bin/env bash
# @relation(SPH-ARCH-V7M-009, SPH-ARCH-V8M-010, SPH-CHIP-MPS2-002, SPH-CHIP-AN524-002, SPH-SHIM-039, SPH-SHIM-047, SPH-ARCH-V7M-014, SPH-ARCH-V8M-015, DEMO-QEMU-004, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs the QEMU demonstration system with a supervisor that faults at its start, and checks that the
# kernel commands the safe state: the emulator reports it through semihosting and ends with status
# 1, and no task writes to UART0 after it (SPH-CHIP-MPS2-002, SPH-CHIP-AN524-002).
set -euo pipefail
machine="$1"
seconds="$2"
images="$3"
log_dir=target/qemu
mkdir -p "$log_dir"
uart="$log_dir/$machine-safety-uart0.log"
console="$log_dir/$machine-safety-console.log"
: > "$uart"
status=0
# The emulator clock counts instructions, so the load of the host does not change the run (DEMO-QEMU-004).
timeout "$seconds" qemu-system-arm -M "$machine" -nographic -monitor none -icount shift=5,sleep=off \
  -semihosting-config enable=on,target=native -serial "file:$uart" \
  -kernel "$images/kernel-qemu-${machine#mps?-}" \
  -device "loader,file=$images/supervisor" -device "loader,file=$images/console" \
  -device "loader,file=$images/hello" -device "loader,file=$images/faults" \
  -device "loader,file=$images/disk" -device "loader,file=$images/writer" \
  -device "loader,file=$images/reader" -device "loader,file=$images/record" \
  > "$console" 2>&1 || status=$?
if [ "$status" -ne 1 ]; then
  echo "$machine: the emulator ended with status $status; the safe state ends it with 1" >&2
  cat "$console" >&2
  exit 1
fi
if ! grep -q "sophron: safe state" "$console"; then
  echo "$machine: no safe-state report" >&2
  cat "$console" >&2
  exit 1
fi
if grep -q "hello: the time call returned" "$uart"; then
  echo "$machine: a task ran after the safety task faulted" >&2
  cat "$uart" >&2
  exit 1
fi
echo "$machine: a safety task fault commanded the safe state"
