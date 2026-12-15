#!/usr/bin/env bash
# @relation(SPH-PORT-099, SPH-STK-054, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs the kernel image of mps2-an386 on machines that the chip layer does not serve, and checks
# that the start-up commands the safe state before the kernel starts: the emulator reports the safe
# state through semihosting and ends with status 1, and the kernel never reports its image
# (SPH-PORT-099). The kernel images of mps2-an386 and mps2-an500 run on each other's machine,
# because the chip layer serves both with one image (SPH-PORT-058); the demonstration recipe runs
# each on its own machine.
#
# Two machines cover the two ways in which another chip stops the image:
#
# - mps2-an385 has the identity registers of the image at their addresses, and names another FPGA
#   image with a Cortex-M3. The identity check compares them and refuses the machine. A Cortex-M3
#   has no DSP instructions, so this run uses a kernel of the same source built for the Cortex-M3:
#   the first argument is its directory.
# - netduinoplus2 is a Cortex-M4 with no SCC at the address of the identity register. The read of
#   the register faults, and the fault before the kernel starts commands the safe state. This run
#   uses the image of the demonstration.
#
# Usage: check-qemu-identity.sh CORTEX_M3_IMAGE_DIRECTORY
set -euo pipefail
m3_images=${1:?the directory of the Cortex-M3 build of kernel-qemu-an386}
images=target/thumbv7em-none-eabihf/release
log_dir=target/qemu
mkdir -p "$log_dir"

# Runs kernel image $1 on machine $2, and fails unless it stops in the safe state before the kernel
# starts.
stops_on() {
  local kernel=$1 machine=$2 console status=0
  console="$log_dir/identity-an386-on-$machine.log"
  timeout 20 qemu-system-arm -M "$machine" -nographic -monitor none -icount shift=5,sleep=off \
    -semihosting-config enable=on,target=native -serial null -kernel "$kernel" \
    > "$console" 2>&1 || status=$?
  if [ "$status" -ne 1 ] || ! grep -q "sophron: safe state" "$console"; then
    echo "check-qemu-identity: $kernel on $machine ended with status $status, not in the safe state" >&2
    cat "$console" >&2
    exit 1
  fi
  if grep -q "sophron: kernel image" "$console"; then
    echo "check-qemu-identity: $kernel on $machine started the kernel" >&2
    exit 1
  fi
  echo "check-qemu-identity: $kernel on $machine stopped in the safe state before the kernel started"
}

stops_on "$m3_images/kernel-qemu-an386" mps2-an385
stops_on "$images/kernel-qemu-an386" netduinoplus2
