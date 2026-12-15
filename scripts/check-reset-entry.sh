#!/usr/bin/env bash
# @relation(SPH-ARCH-V7M-017, SPH-ARCH-V7M-019, SPH-ARCH-V7M-014, SPH-ARCH-V8M-022, SPH-ARCH-V8M-023, SPH-ARCH-V8M-025, SPH-ARCH-V8M-015, SPH-ARCH-RV32-016, SPH-PORT-095, SPH-CHIP-S32K3-023, SPH-CHIP-S32K3-030, SPH-CHIP-H7-049, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Checks the reset path of each linked kernel image that the arguments name: the reset vector is
# the reset entry of the architecture layer, whose first call is `sophron_prepare_memory`, with no
# stack use before it, and which goes to `sophron_reset` after it. The memory preparation
# then runs before the first stack use. For an ARMv7-M or ARMv8-M image, it also checks that the first
# instruction of the reset entry masks the interrupts, that an ARMv8-M entry then reads ID_PFR1 and
# stays in a loop when its Security field is zero before any other write, and that each start of
# other code clears
# BASEPRI and FAULTMASK and then unmasks the interrupts before its hand-off. Each write of MSP outside
# the stack switches of the kernel is such a hand-off. An image with no path to other code, such as
# a release build, holds none. For the S32K3 image, it checks that the preparation writes the DTCM
# from 0x20000000 to 0x20020000 with word stores, and the ITCM from 0x00000000 to 0x00010000 with
# doubleword stores of two registers, with no stack. With `--chip stm32h7`, it checks that
# the preparation writes CM7_DTCMCR with EN and RMW, with no load and no stack. The caller states
# the chip, because a symbol of the chip crate can vanish into an inlined function; an image that
# links a symbol of the STM32H7 chip layer without the option fails, so that no STM32H7 image skips
# the check.
#
# Usage: check-reset-entry.sh [--chip stm32h7] <kernel-elf> ...
set -euo pipefail
chip=""
if [[ ${1:-} == --chip ]]; then
  chip=${2:?the chip after --chip}
  [[ $chip == stm32h7 ]] || { echo "check-reset-entry: unknown chip $chip" >&2; exit 2; }
  shift 2
fi
(( $# > 0 )) || { echo "usage: check-reset-entry.sh [--chip stm32h7] <kernel-elf> ..." >&2; exit 2; }

for kernel in "$@"; do
  symbols=$(rust-nm "$kernel")
  address_of() { awk -v name="$1" '$3 ~ name {print $1; exit}' <<<"$symbols"; }
  # The section .vectors holds the initial stack pointer, then the reset vector with the Thumb bit.
  # awk reads the whole dump: rust-objdump exits 101 when its pipe closes early, and pipefail stops the
  # script.
  vector_words=$(rust-objdump -s -j .vectors "$kernel" | awk '/^ +[0-9a-f]+ [0-9a-f]{8} / && !found {print $2, $3; found = 1}')
  stack_word=${vector_words%% *}
  reset_word=${vector_words##* }
  [[ -n $reset_word ]] || { echo "check-reset-entry: $kernel has no vector table" >&2; exit 1; }
  stack_top=$(( 0x${stack_word:6:2}${stack_word:4:2}${stack_word:2:2}${stack_word:0:2} ))
  reset=$(printf '%08x' $(( 0x${reset_word:6:2}${reset_word:4:2}${reset_word:2:2}${reset_word:0:2} & ~1 )))
  entry=$(address_of 'reset_entry')
  entry=$(printf '%08x' $((16#$entry)))
  [[ $reset == "$entry" ]] || { echo "check-reset-entry: $kernel: the reset vector 0x$reset is not the reset entry 0x$entry" >&2; exit 1; }
  body=$(rust-objdump -d --no-show-raw-insn --start-address=$((16#$entry)) --stop-address=$((16#$entry + 64)) "$kernel" \
    | grep -E '^ *[0-9a-f]+:' | sed -E 's/^ *[0-9a-f]+:[[:space:]]+//')
  # The first call of the entry is the memory preparation, and the reset handler follows it: on Arm
  # a `bl` then a `b`, on RV32 an `auipc` and `jalr ra` then an `auipc` and `jr`.
  prepare_line=$(grep -n '<sophron_prepare_memory>' <<<"$body" | head -1 | cut -d: -f1)
  reset_line=$(grep -n '<sophron_reset>' <<<"$body" | head -1 | cut -d: -f1)
  first_call=$(grep -nE '^(bl|jalr)[[:space:]]' <<<"$body" | head -1 | cut -d: -f1)
  [[ -n $prepare_line && $prepare_line == "$first_call" ]] || { echo "check-reset-entry: $kernel: the reset entry starts with '$(head -1 <<<"$body")'" >&2; exit 1; }
  [[ -z $reset_line || $reset_line -gt $prepare_line ]] || { echo "check-reset-entry: $kernel: the reset entry goes to sophron_reset first" >&2; exit 1; }
  # A write of MSP is not a use of the stack, so the check removes it first.
  if grep -vE '^msr[[:space:]]+msp,' <<<"$(head -n "$prepare_line" <<<"$body")" | grep -qE 'push|sp\b|str|sw[[:space:]]'; then
    echo "check-reset-entry: $kernel: the reset entry uses the stack before the memory preparation" >&2; exit 1
  fi
  echo "check-reset-entry: $(basename "$kernel"): reset vector -> memory preparation -> sophron_reset"
  # The checks of the reset entry and of each hand-off hold on ARMv7-M and ARMv8-M. ARMv8-M also has
  # MSPLIM, which the reset entry writes with zero before MSP (SPH-ARCH-V8M-023).
  v8=0
  grep -q 'hs_sophron_arch_armv8m' <<<"$symbols" && v8=1
  if (( v8 )) || grep -q 'hs_sophron_arch_armv7m' <<<"$symbols"; then
    [[ $(head -1 <<<"$body") =~ ^cpsid[[:space:]]+i ]] || { echo "check-reset-entry: $kernel: the reset entry does not mask the interrupts first" >&2; exit 1; }
    # Before the preparation, the entry writes CONTROL with a register that holds zero, and MSP with
    # a register that a movw and movt pair set to word 0 of the vector table (SPH-ARCH-V7M-019).
    before=$(head -n "$prepare_line" <<<"$body")
    if ! awk '/^movs?[[:space:]]+r[0-9]+, #0x0$/ {split($2, a, ","); zero[a[1]] = 1}
              /^msr[[:space:]]+control,/ {r = $3; ok = (r in zero)} END {exit !ok}' <<<"$before"; then
      echo "check-reset-entry: $kernel: the reset entry does not write CONTROL with zero before the preparation" >&2; exit 1
    fi
    # The Security check of ARMv8-M directly follows the mask (SPH-ARCH-V8M-025): r0 gets the address
    # of ID_PFR1, a load, a test of bits 7 to 4, a `bne` past the next instruction, and a branch to
    # itself, the loop of a processor without the Security Extension.
    if (( v8 )) && ! awk 'NR == 2 && /^movw[[:space:]]+r0, #0xed44$/ {n++} NR == 3 && /^movt[[:space:]]+r0, #0xe000$/ {n++}
              NR == 4 && /^ldr[[:space:]]+r0, \[r0\]$/ {n++} NR == 5 && /^tst(\.w)?[[:space:]]+r0, #0xf0$/ {n++}
              NR == 6 && $1 == "bne" {n++; sub(/^0x/, "", $2); over = $2}
              NR == 7 && $1 == "b" {n++; sub(/^0x/, "", $2); self = $2}
              END {exit !(n == 6 && over != "" && self != "" && over != self)}' <<<"$body"; then
      echo "check-reset-entry: $kernel: the reset entry does not check the Security Extension before any other write" >&2; exit 1
    fi
    if (( v8 )); then
      loop=$(sed -n '7p' <<<"$body" | awk '{print $2}')
      address=$(rust-objdump -d --no-show-raw-insn --start-address=$((16#$entry)) --stop-address=$((16#$entry + 64)) "$kernel" \
        | grep -E '^ *[0-9a-f]+:' | sed -n '7p' | awk '{sub(":", "", $1); print "0x" $1}')
      [[ $loop == "$address" ]] || { echo "check-reset-entry: $kernel: the reset entry does not check the Security Extension before any other write" >&2; exit 1; }
    fi
    if (( v8 )) && ! awk '/^movs?[[:space:]]+r[0-9]+, #0x0$/ {split($2, a, ","); zero[a[1]] = 1}
              /^msr[[:space:]]+msplim,/ {ok = ($3 in zero)} /^msr[[:space:]]+msp,/ {exit !ok} END {exit !ok}' <<<"$before"; then
      echo "check-reset-entry: $kernel: the reset entry does not write MSPLIM with zero before MSP" >&2; exit 1
    fi
    # The value of the register that the `msr msp` writes, from the `movw` and `movt` before it.
    # POSIX awk has no hexadecimal parse, so the shell computes the value.
    msp_register=$(awk '/^msr[[:space:]]+msp,/ {print $3}' <<<"$before" | head -1)
    low=$(awk -v r="$msp_register," '$1 == "movw" && $2 == r {print $3}' <<<"$before" | tail -1)
    high=$(awk -v r="$msp_register," '$1 == "movt" && $2 == r {print $3}' <<<"$before" | tail -1)
    loaded=""
    [[ -n $low && -n $high ]] && loaded=$(( ${high#\#} * 65536 + ${low#\#} ))
    if [[ -z $loaded || $loaded -ne $stack_top ]]; then
      echo "check-reset-entry: $kernel: the reset entry does not load MSP with word 0 of the vector table" >&2; exit 1
    fi
    # Each hand-off to other code outside the stack switch of the reset code: the instruction
    # before `msr msp` is `cpsie i`, and BASEPRI and FAULTMASK are written with a register that holds
    # zero earlier in the same function. `continue_with_stack` stays in the kernel, so it keeps the
    # mask.
    # `reset_entry`, `start_idle` and `continue_with_stack` are the stack switches of the kernel
    # itself. Each other
    # write of MSP shall be such a hand-off, so that a hand-off that the pattern does not match fails
    # and does not pass unchecked.
    starts=$(rust-objdump -d --no-show-raw-insn "$kernel" | awk '
      /^[0-9a-f]+ <.*>:$/ { inside_switch = /continue_with_stack|start_idle|reset_entry/; n = 0; basepri = 0; faultmask = 0; cleared = 0; delete zero; next }
      /^ *[0-9a-f]+:/ {
        line = $0; sub(/^ *[0-9a-f]+:[[:space:]]+/, "", line)
        # A register holds zero from `movs rN, #0x0` until another instruction writes it. A call may
        # change r0 to r3 and r12 (AAPCS), and a `pop` or an `ldm` writes registers that the field
        # does not name, so each of them ends each mark that it can reach.
        split(line, field, /[[:space:],]+/)
        if (line ~ /^movs?[[:space:]]+r[0-9]+, #0x0$/) zero[field[2]] = 1
        else if (line ~ /^blx?[[:space:]]/) { delete zero["r0"]; delete zero["r1"]; delete zero["r2"]; delete zero["r3"]; delete zero["r12"] }
        else if (line ~ /^(pop|ldm)/) delete zero
        else if (line !~ /^msr/ && field[2] ~ /^r[0-9]+$/) delete zero[field[2]]
        # The device interrupts are cleared by the call to `clear_interrupts` (SPH-ARCH-V7M-014).
        if (line ~ /^bl[[:space:]].*clear_interrupts/) cleared = 1
        if (line ~ /^msr[[:space:]]+basepri,/) basepri = (field[3] in zero)
        if (line ~ /^msr[[:space:]]+faultmask,/) faultmask = (field[3] in zero)
        if (!inside_switch && line ~ /^msr[[:space:]]+msp,/) writes++
        code[n % 4] = line; n++
        if (!inside_switch && n >= 3 && line ~ /^bx[[:space:]]+r([0-9]|1[0-2])$/ \
            && code[(n - 2) % 4] ~ /^isb/ && code[(n - 3) % 4] ~ /^msr[[:space:]]+msp,/) {
          handoffs++
          if (!(n >= 4 && code[(n - 4) % 4] ~ /^cpsie[[:space:]]+i$/)) print "masked"
          else if (!cleared) print "interrupts"
          else if (!(basepri && faultmask)) print "uncleared"
          else print "unmasked"
        }
      }
      END { if (writes != handoffs) print "unknown" }')
    if grep -q '^masked$' <<<"$starts"; then
      echo "check-reset-entry: $kernel: the start of other code keeps the interrupts masked" >&2; exit 1
    fi
    if grep -q '^interrupts$' <<<"$starts"; then
      echo "check-reset-entry: $kernel: the start of other code unmasks before it clears the device interrupts" >&2; exit 1
    fi
    if grep -q '^uncleared$' <<<"$starts"; then
      echo "check-reset-entry: $kernel: the start of other code unmasks before it clears BASEPRI and FAULTMASK" >&2; exit 1
    fi
    if grep -q '^unknown$' <<<"$starts"; then
      echo "check-reset-entry: $kernel: a write of MSP is neither a stack switch of the kernel nor a hand-off" >&2; exit 1
    fi
    echo "check-reset-entry: $(basename "$kernel"): the reset entry masks the interrupts first; the start of other code unmasks the interrupts"
  fi
  if [[ $chip != stm32h7 ]] && grep -q 'hs_sophron_chip_stm32h7x3' <<<"$symbols"; then
    echo "check-reset-entry: $kernel: the image links the STM32H7 chip layer, and the caller does not state --chip stm32h7" >&2; exit 1
  fi
  if [[ $chip == stm32h7 ]]; then
    prepare=$(rust-objdump -d --no-show-raw-insn "$kernel" | sed -n '/<sophron_prepare_memory>:/,/^$/p')
    grep -qE 'movw[[:space:]]+r0, #0xef94$' <<<"$prepare" && grep -qE 'movt[[:space:]]+r0, #0xe000$' <<<"$prepare" \
      || { echo "check-reset-entry: $kernel: the preparation does not address CM7_DTCMCR" >&2; exit 1; }
    grep -qE 'movs[[:space:]]+r1, #0x3$' <<<"$prepare" && grep -qE 'str[[:space:]]+r1, \[r0\]$' <<<"$prepare" \
      || { echo "check-reset-entry: $kernel: the preparation does not write CM7_DTCMCR with EN and RMW" >&2; exit 1; }
    if grep -qE 'push|pop|\bsp\b|ldr' <<<"$prepare"; then
      echo "check-reset-entry: $kernel: the preparation uses the stack or a load" >&2; exit 1
    fi
    echo "check-reset-entry: $(basename "$kernel"): the preparation enables the DTCM"
  fi
  if [[ $(basename "$kernel") == kernel-frdm-a-s32k358 ]]; then
    prepare=$(rust-objdump -d --no-show-raw-insn "$kernel" | sed -n '/<sophron_prepare_memory>:/,/^$/p')
    grep -qE 'movt[[:space:]]+r0, #0x2000$' <<<"$prepare" || { echo "check-reset-entry: the DTCM start is not 0x20000000" >&2; exit 1; }
    grep -qE 'movt[[:space:]]+r1, #0x2002$' <<<"$prepare" || { echo "check-reset-entry: the DTCM end is not 0x20020000" >&2; exit 1; }
    grep -qE 'str[[:space:]]+r2, \[r0\], #4' <<<"$prepare" || { echo "check-reset-entry: the preparation does not write whole words" >&2; exit 1; }
    # The ITCM loop follows the DTCM loop, and r0 holds the DTCM end when that loop exits, so the ITCM
    # loop must load its own start into r0 and its end into r1, after the branch of the DTCM loop.
    itcm=$(sed -n '/blo/,$p' <<<"$prepare" | sed '1d')
    grep -qE 'movw[[:space:]]+r0, #0x0$' <<<"$itcm" && grep -qE 'movt[[:space:]]+r0, #0x0$' <<<"$itcm" \
      || { echo "check-reset-entry: the ITCM start is not 0x00000000" >&2; exit 1; }
    grep -qE 'movw[[:space:]]+r1, #0x0$' <<<"$itcm" && grep -qE 'movt[[:space:]]+r1, #0x1$' <<<"$itcm" \
      || { echo "check-reset-entry: the ITCM end is not 0x00010000" >&2; exit 1; }
    grep -qE 'stm(ia)?(\.w)?[[:space:]]+r0!, \{r2, r3\}' <<<"$prepare" || { echo "check-reset-entry: the preparation does not write the ITCM in doublewords" >&2; exit 1; }
    if grep -qE 'push|pop|strb|strh|strd|\bsp\b|ldr' <<<"$prepare"; then
      echo "check-reset-entry: the preparation uses the stack, a narrow store, STRD or a load" >&2; exit 1
    fi
    echo "check-reset-entry: kernel-frdm-a-s32k358: the preparation writes 0x20000000..0x20020000 with word stores and 0x00000000..0x00010000 with doubleword stores"
  fi
done
