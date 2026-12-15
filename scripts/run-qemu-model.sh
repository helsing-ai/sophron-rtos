#!/usr/bin/env bash
# @relation(DEMO-QEMU-003, SPH-AC-040, SPH-AC-041, SPH-AC-042, SPH-AC-043, SPH-AC-044, SPH-AC-045, DEMO-QEMU-004, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Builds the demonstration system in which a task runs a C++ model, runs the internal hook on its
# images, runs the system on the QEMU machine mps2-an386 with a time limit, and checks the UART
# output: the loop closes, and a wild write and an endless loop in the C++ code each fault the
# controller task, which restarts while the loop continues (DEMO-QEMU-003). `CXX` selects the C++ compiler; it needs
# the Arm back end of clang.
set -euo pipefail
images=target/model-task/thumbv7em-none-eabihf/release
cargo build --locked -q --release --target thumbv7em-none-eabihf -p hs-sophron-demo-model-task \
  --target-dir target/model-task
./scripts/seal-images.sh "$images" kernel-qemu-an386 supervisor console controller plant
./scripts/internal-hook.sh images model-task demos/model-task/manifest.toml \
  "$images/kernel-qemu-an386" \
  "$images/supervisor" "$images/console" "$images/controller" "$images/plant"
mkdir -p target/qemu
uart=target/qemu/model-task-uart0.log
console=target/qemu/model-task-console.log
: > "$uart"
status=0
# The emulator clock counts instructions, so the load of the host does not change the run (DEMO-QEMU-004).
timeout 20 qemu-system-arm -M mps2-an386 -nographic -monitor none -icount shift=5,sleep=off \
  -semihosting-config enable=on,target=native -serial "file:$uart" \
  -kernel "$images/kernel-qemu-an386" \
  -device "loader,file=$images/supervisor" -device "loader,file=$images/console" \
  -device "loader,file=$images/controller" -device "loader,file=$images/plant" \
  > "$console" 2>&1 || status=$?
cat "$uart"
# The plant task idles after its last step, so the time limit ends the run.
if [ "$status" -ne 124 ]; then
  echo "run-qemu-model: the emulator ended with status $status" >&2
  cat "$console" >&2
  exit 1
fi
expected="controller: model airspeed_ctrl initialised at boot
controller: C code writes through a wild pointer
controller: model airspeed_ctrl initialised at restart
controller: C code enters an endless loop
controller: model airspeed_ctrl initialised at restart"
if [ "$(grep '^controller:' "$uart")" != "$expected" ]; then
  echo "run-qemu-model: the controller task did not start, fault and restart in order" >&2
  exit 1
fi
if [ "$(grep -c '^plant: the controller faulted; the loop continues$' "$uart")" -ne 2 ]; then
  echo "run-qemu-model: the plant task did not see two faults of the controller" >&2
  exit 1
fi
if [ "$(grep -c '^plant: t=' "$uart")" -ne 15 ] || ! grep -q '^plant: done$' "$uart"; then
  echo "run-qemu-model: the closed loop did not run each second to the end" >&2
  exit 1
fi
if grep -q 'did not reply to a step' "$uart"; then
  echo "run-qemu-model: the controller missed a step" >&2
  exit 1
fi
echo "run-qemu-model: the C++ model closed the loop, and the kernel contained both C++ defects"
