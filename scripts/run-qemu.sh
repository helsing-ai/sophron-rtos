#!/usr/bin/env bash
# @relation(SPH-ARCH-V7M-003, SPH-ARCH-V7M-004, SPH-ARCH-V7M-005, SPH-ARCH-V7M-008, SPH-ARCH-V7M-011, DEMO-QEMU-001, SPH-ARCH-V8M-003, SPH-ARCH-V8M-004, SPH-ARCH-V8M-005, SPH-ARCH-V8M-006, SPH-ARCH-V8M-009, SPH-ARCH-V8M-012, DEMO-QEMU-002, SPH-KRN-051, SPH-PORT-036, SPH-PORT-053, SPH-SHIM-032, SPH-SHIM-033, SPH-SHIM-034, SPH-SHIM-038, SPH-SHIM-041, SPH-SHIM-031, DEMO-QEMU-004, SPH-STK-046, DEMO-QEMU-007, SPH-PORT-111, SPH-BLD-062, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs the QEMU demonstration system on one machine with a time limit, and checks the UART output of
# the task images. The task images are the same files on each machine of one family: the ARMv7-M
# images for the MPS2 machines, and the ARMv8-M images for mps3-an524.
set -euo pipefail
machine="$1"
seconds="$2"
images=target/thumbv7em-none-eabihf/release
if [ "$machine" = "mps3-an524" ]; then
  images=target/thumbv8m.main-none-eabi/release
fi
log_dir=target/qemu
mkdir -p "$log_dir"
uart="$log_dir/$machine-uart0.log"
console="$log_dir/$machine-console.log"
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
# The system idles after the supervisor stops restarting the task, so the time limit ends the run.
if [ "$status" -ne 124 ]; then
  echo "$machine: the emulator ended with status $status" >&2
  cat "$console" >&2
  exit 1
fi
runs=$(grep -c "hello: the time call returned" "$uart" || true)
if [ "$runs" -ne 3 ]; then
  echo "$machine: the task ran $runs times; one start and two restarts give 3" >&2
  cat "$console" "$uart" >&2
  exit 1
fi
echo "$machine: hello ran 3 times through the console task, and the supervisor restarted it twice"

# The faults task commits each kind of task fault in order, and the supervisor restarts it after
# each one (SPH-ARCH-V7M-004, SPH-ARCH-V7M-005, SPH-ARCH-V7M-008, SPH-ARCH-V8M-005, SPH-ARCH-V8M-006, SPH-ARCH-V8M-009,
# SPH-KRN-051). Each line comes before its fault, so the order shows that each fault ended one start.
expected="faults: write outside the regions
faults: push below the stack
faults: run past the budget
faults: undefined instruction
faults: done"
if [ "$(grep '^faults:' "$uart")" != "$expected" ]; then
  echo "$machine: the faults task did not commit each fault in order" >&2
  cat "$console" "$uart" >&2
  exit 1
fi
echo "$machine: each task fault ended one start of the faults task, and the supervisor restarted it"

# The two block clients of the disk task: one through its shared block buffer, one in chunks, each on
# its own range (SPH-PORT-036, SPH-PORT-053).
for line in "writer: 3 blocks through the shared buffer, range enforced" "reader: 2 blocks in chunks on its own range"; do
  if ! grep -qF "$line" "$uart"; then
    echo "$machine: missing \"$line\"" >&2
    cat "$console" "$uart" >&2
    exit 1
  fi
done
echo "$machine: two block clients reached the disk task, one through a shared buffer"

# The task `record` reads the read-only task memory area of the board, then writes it. The line
# after the read shows that the read did not fault. The task has no restart, and it writes a third
# line when the write does not fault, so the two lines show that the write faulted the task
# (DEMO-QEMU-007, SPH-PORT-111, SPH-BLD-062).
expected="record: read the product record
record: write the product record"
if [ "$(grep '^record:' "$uart")" != "$expected" ]; then
  echo "$machine: the task record did not read its read-only area, or its write did not fault" >&2
  cat "$console" "$uart" >&2
  exit 1
fi
echo "$machine: the task record read its read-only area of the board, and its write faulted"
