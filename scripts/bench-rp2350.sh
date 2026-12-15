#!/usr/bin/env bash
# @relation(DEMO-RP2350-002, DEMO-RP2350-003, DEMO-RP2350-004, DEMO-RP2350-007, DEMO-RP2350-008, SPH-CHIP-RP2350-013, SPH-CHIP-RP2350-014, SPH-CHIP-RP2350-017, SPH-MC-005, SPH-MC-020, SPH-MC-032, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(DEMO-RP2350-003, DEMO-RP2350-004, DEMO-RP2350-009, scope=file)
# Flashes the demonstration system of the RP2350-PiZero through the SWD port with a SEGGER J-Link,
# runs it for a number of seconds, and reads the evidence over SWD: the console buffer of the console
# task, the regions of the memory protection unit, the fault status, the safe-state word and the
# state of each controlled pin. It then reads core 1: its program counter, its fault status, the
# safe-state word of its kernel, and the state of the core in the power-on state machine. With
# `safety-fault`, it flashes the build whose supervisor faults at its start, and reads the safe state
# of both cores. With `core1-write`, it flashes the build whose kernel of core 1 writes the memory of
# core 0, and shows that the word does not change. It needs JLinkExe and a J-Link on the SWD pads.
#
# With `compound`, it flashes the compound USB demonstration (DEMO-RP2350-008) instead; with
# `compound-shell-fault`, the build of it whose shell task faults at each tenth line.
#
# With `hybrid`, it flashes the compound USB demonstration with core 1 on its RISC-V core
# (DEMO-RP2350-009), and reads core 1 through its RISC-V debug port. With `hybrid-shell-fault`, the
# build of it whose shell task faults at each tenth line; with `hybrid-core1-write`, the build of it
# whose kernel of core 1 writes the memory of core 0.
#
# Usage: bench-rp2350.sh [<seconds>] [safety-fault|core1-write|compound|compound-shell-fault|hybrid|
#        hybrid-shell-fault|hybrid-core1-write]
set -euo pipefail
seconds=${1:-5}
variant=${2:-}
target_dir=target
package=hs-sophron-demo-rp2350
features=()
core0_images=(supervisor console hello faults card usb server)
core1_images=(warden compute)
core1_target=thumbv8m.main-none-eabi
core1_package=""
core1_device=RP2350B_M33_1
core1_features=()
if [[ $variant == hybrid* ]]; then
  package=hs-sophron-demo-rp2350-hybrid
  target_dir=target/hybrid
  if [[ $variant != hybrid ]]; then
    target_dir=target/$variant
    core1_features=(--features "${variant#hybrid-}")
  fi
  core0_images=(supervisor console card usb server)
  core1_images=(warden shell logfmt)
  core1_target=riscv32imac-unknown-none-elf
  core1_package=hs-sophron-demo-rp2350-hybrid-core1
  core1_device=RP2350B_RV32_1
elif [[ $variant == compound* ]]; then
  package=hs-sophron-demo-rp2350-compound
  target_dir=target/compound
  core0_images=(supervisor console card usb server)
  core1_images=(warden shell logfmt)
  if [[ $variant == compound-shell-fault ]]; then
    target_dir=target/compound-shell-fault
    features=(--features shell-fault)
  fi
elif [[ -n $variant ]]; then
  target_dir=target/$variant
  features=(--features "$variant")
fi
cargo build --locked -q --release --target thumbv8m.main-none-eabi -p "$package" \
  "${features[@]}" --target-dir "$target_dir"
if [[ -n $core1_package ]]; then
  cargo build --locked -q --release --target "$core1_target" -p "$core1_package" \
    "${core1_features[@]}" --target-dir "$target_dir"
fi
images="$target_dir/thumbv8m.main-none-eabi/release"
core1_dir="$target_dir/$core1_target/release"
./scripts/seal-images.sh "$images" kernel-rp2350-pizero "${core0_images[@]}"
./scripts/seal-images.sh "$core1_dir" kernel-rp2350-pizero-core1 "${core1_images[@]}"
kernel="$images/kernel-rp2350-pizero"
work="$target_dir/jlink"
mkdir -p "$work"

# Runs J-Link Commander with the commands of standard input, connected over SWD to core 0, or to the
# core that `core` names.
core=0
jlink() {
  local commands="$work/commands.jlink"
  local device=RP2350B_M33_0
  if [[ $core == 1 ]]; then device=$core1_device; fi
  { echo connect; cat; echo exit; } > "$commands"
  JLinkExe -NoGui 1 -device "$device" -if SWD -speed 4000 -autoconnect 1 \
    -CommandFile "$commands"
}
read_word() { echo "mem32 $1 1" | jlink | awk '/^[0-9A-F]{8} = / {print $3}'; }
symbol() { rust-nm "$1" | awk -v name="$2" '$3 == name {print "0x" $1}'; }

# Each image as Intel HEX, in one session. J-Link resets the core after the download; the boot code of
# the chip layer starts from any clock state that a reset of the core leaves (SPH-CHIP-RP2350-003).
{
  for image in kernel-rp2350-pizero "${core0_images[@]}"; do
    rust-objcopy -O ihex "$images/$image" "$work/$image.hex"
    echo "loadfile $work/$image.hex"
  done
  for image in kernel-rp2350-pizero-core1 "${core1_images[@]}"; do
    rust-objcopy -O ihex "$core1_dir/$image" "$work/$image.hex"
    echo "loadfile $work/$image.hex"
  done
  echo r
  echo g
} | jlink | grep -E "^(Error|Failed)" && exit 1
sleep "$seconds"

# The console task holds the RTT control block: the descriptor of its up-buffer starts at byte 24,
# with the buffer address in its word 1 and the write offset in its word 3.
control=$(symbol "$images/console" _SEGGER_RTT)
buffer=$(read_word "$(printf 0x%x $((control + 28)))")
length=$(read_word "$(printf 0x%x $((control + 36)))")
echo "savebin $work/console.bin 0x$buffer 0x$length" | jlink > /dev/null
echo "--- console"
strings -n 3 "$work/console.bin"

echo "--- registers"
echo "safe-state word: $(read_word "$(symbol "$kernel" SOPHRON_SAFE_STATE)")"
echo "CFSR $(read_word 0xE000ED28) MMFAR $(read_word 0xE000ED34)"
echo "CPACR $(read_word 0xE000ED88) VTOR $(read_word 0xE000ED08) NVIC_ISER0 $(read_word 0xE000E100)"
echo "CLK_SYS_CTRL $(read_word 0x4001003c) CLK_SYS_SELECTED $(read_word 0x40010044)"
# The kernel programs the MPU through MPU_RNR at each task switch, so a write of MPU_RNR by the
# debugger while the core runs moves the writes of the kernel into another slot. The core stays
# halted while the debugger reads the slots, and gets its MPU_RNR back before it runs again.
{
  echo halt
  echo "mem32 0xE000ED98 1"
  for slot in 0 1 2 3 4 5 6 7; do
    echo "w4 0xE000ED98 $slot"
    echo "mem32 0xE000ED98 3"
  done
} | jlink | awk '/^E000ED98 = / {print $3, $4, $5}' > "$work/mpu.txt"
for slot in 0 1 2 3 4 5 6 7; do
  awk -v slot="$slot" 'NR == slot + 2 {print "MPU slot " slot " RBAR RLAR " $2, $3}' "$work/mpu.txt"
done
printf 'w4 0xE000ED98 0x%s\ngo\n' "$(awk 'NR == 1 {print $1}' "$work/mpu.txt")" | jlink > /dev/null
# Each controlled pin of the board: its bit in SIO GPIO_OUT and GPIO_OE (the low word for GPIO0 to
# GPIO31), its control register and its pad register.
for pin in $(awk '/^\[\[controlled_pin\]\]/ {inside = 1} inside && /^pin =/ {print $3; inside = 0}' \
    boards/rp2350-arm/rp2350-pizero.toml); do
  out=$(read_word 0xd0000010)
  oe=$(read_word 0xd0000030)
  echo "controlled pin GPIO$pin: OUT $(( (0x$out >> pin) & 1 )) OE $(( (0x$oe >> pin) & 1 ))" \
    "CTRL $(read_word "$(printf 0x%x $((0x40028004 + 8 * pin)))") PAD $(read_word "$(printf 0x%x $((0x40038004 + 4 * pin)))")"
done

# Core 1: the debugger reads its registers through its own access port. The word of core 0 that the
# `core1-write` build writes is read through core 0, whose bus permission ACCESSCTRL does not limit.
kernel1="$core1_dir/kernel-rp2350-pizero-core1"
echo "--- core 1"
echo "PSM_DONE $(read_word 0x4001800c) PSM_FRCE_OFF $(read_word 0x40018004)"
echo "ACCESSCTRL LOCK $(read_word 0x40060000) FORCE_CORE_NS $(read_word 0x40060004)"
echo "core 0 word 0x20000100: $(read_word 0x20000100)"
echo "ARCHSEL_STATUS $(read_word 0x4012015c)"
# The safe-state word of core 1 is in a bank of core 1, which the access port of core 0 cannot read.
core=1
echo "safe-state word of core 1: $(read_word "$(symbol "$kernel1" SOPHRON_SAFE_STATE)")"
if [[ $core1_device == RP2350B_RV32_1 ]]; then
  printf 'h\nReadCSR 0x342\nReadCSR 0x341\nReadCSR 0x305\ng\n' | jlink | grep -E "^CSR|pc =" || true
else
  echo "CFSR $(read_word 0xE000ED28) BFAR $(read_word 0xE000ED38) HFSR $(read_word 0xE000ED2C)"
  echo "VTOR $(read_word 0xE000ED08)"
  echo "halt" | jlink | rg -o "PC = [0-9A-F]+" | head -1 || true
fi
