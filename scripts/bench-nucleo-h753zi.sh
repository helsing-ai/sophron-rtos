#!/usr/bin/env bash
# @relation(DEMO-NUCLEO-H7-002, DEMO-NUCLEO-H7-003, DEMO-NUCLEO-H7-004, DEMO-NUCLEO-H7-005, SPH-PORT-059, SPH-PORT-061, SPH-CHIP-H7-003, SPH-CHIP-H7-006, SPH-CHIP-H7-018, SPH-CHIP-H7-019, SPH-PORT-114, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(DEMO-NUCLEO-H7-003, DEMO-NUCLEO-H7-004, scope=file)
# Runs the demonstration system of the NUCLEO-H753ZI on the board, through its on-board ST-LINK with
# probe-rs, and reads the evidence:
#
# - the console on the virtual COM port: the start line of each task and each restart of the faults
#   task (DEMO-NUCLEO-H7-002). A read-back of the clock security system or of the memory error
#   reports that does not hold stops the system before the first task, so the lines also show that
#   each read-back held (SPH-PORT-114);
# - at the first trap, before the first task runs: the controlled pin PE1 and the clock registers
#   (DEMO-NUCLEO-H7-003, DEMO-NUCLEO-H7-004), VTOR against the vector table of the kernel image
#   (SPH-CHIP-H7-003), and the IC and DC bits of SCB_CCR (SPH-CHIP-H7-006);
# - the rate of TIM2 against the host clock (DEMO-NUCLEO-H7-004);
# - while the system runs with B1 released: PC13 low, and LD3 on PB14 an output at the low level
#   (DEMO-NUCLEO-H7-005). A press needs a person at the board;
# - with the build whose supervisor faults: PE1 and the program counter in the safe state
#   (DEMO-NUCLEO-H7-003).
#
# It selects the probe and the serial port by the serial number of the ST-LINK, and touches no other
# probe. It flashes the release build again at the end.
#
# Usage: bench-nucleo-h753zi.sh <serial-number> [<seconds>]
set -euo pipefail
serial=${1:?the serial number of the ST-LINK}
seconds=${2:-8}
probe=(--probe "0483:374e:$serial" --chip STM32H753ZITx)
# A plain attach fails while a Sophron image idles in WFI, so each access that resets
# the chip connects under reset. A read of the running system cannot reset it.
under_reset=("${probe[@]}" --connect-under-reset)
out=target/nucleo-h753zi
kernel=target/thumbv7em-none-eabihf/release/kernel-nucleo-h753zi
failures=0

mkdir -p "$out"
./scripts/check-nucleo-h753zi-images.sh > "$out/check.log"

fail() {
  echo "bench-nucleo-h753zi: FAIL $*" >&2
  failures=$((failures + 1))
}

flash() {
  probe-rs download "${under_reset[@]}" --binary-format hex "$out/$1.hex" > /dev/null
}

# Reads one word over SWD while the system runs.
read_word() {
  probe-rs read "${probe[@]}" b32 "$1" 1 | awk '{print $2}'
}

now() { python3 -c 'import time; print(f"{time.time():.6f}")'; }

# Waits up to 20 s for the console reader to open the port. The reset comes after the open, or the
# reader misses the first lines of the system.
wait_ready() { for _ in {1..200}; do [[ -e $1 ]] && return; sleep 0.1; done; }

# Runs gdb against the probe-rs gdb server with the commands of standard input, and prints the value
# of each `x/1wx` read as `address value`.
gdb_session() {
  local reset=$1
  local attach=("${probe[@]}")
  if [[ -n $reset ]]; then attach=("${under_reset[@]}"); fi
  probe-rs gdb "${attach[@]}" $reset --gdb-connection-string 127.0.0.1:13370 \
    > "$out/gdbserver.log" 2>&1 &
  local server=$!
  sleep 3
  local commands="$out/commands.gdb"
  { echo "set mem inaccessible-by-default off"; echo "target extended-remote 127.0.0.1:13370"
    cat; echo "detach"; } > "$commands"
  arm-none-eabi-gdb -q -batch -nx -x "$commands" "$kernel" 2>&1 \
    | awk '/^0x[0-9a-f]+:/ {print $1, $2} /^#[0-9]+ / {print "where", $0}'
  kill "$server" 2>/dev/null || true
  wait "$server" 2>/dev/null || true
}

# Gives the bits `shift` to `shift + width - 1` of a hexadecimal word.
bits() { echo $(( ($1 >> $2) & ((1 << $3) - 1) )); }

# The first connect under reset to this board can fail and the next one passes. The fault is in the
# attach and not in the system, so one attach whose result does not count comes before the checks.
probe-rs reset "${under_reset[@]}" > /dev/null 2>&1 || true

echo "--- console (DEMO-NUCLEO-H7-002)"
flash release
rm -f "$out/console.ready"
uv run --quiet --no-project --with pyserial python scripts/nucleo_console.py \
  --ready "$out/console.ready" "$serial" "$seconds" \
  "console: Sophron on the NUCLEO-H753ZI" "hello: unprivileged task, no board address" \
  "faults: write outside the regions" "faults: push below the stack" \
  "faults: run past the budget" "faults: undefined instruction" "faults: done" \
  "blink: LD1 on PB0" "button: B1 on PC13 shows on LD3" > "$out/console.txt" 2>&1 &
reader=$!
wait_ready "$out/console.ready"
probe-rs reset "${under_reset[@]}" > /dev/null
wait "$reader" || fail "the console does not show each line"
cat "$out/console.txt"

echo "--- before the first task (DEMO-NUCLEO-H7-003, DEMO-NUCLEO-H7-004, SPH-CHIP-H7-003, SPH-CHIP-H7-006)"
trap_address=$(rust-nm "$kernel" | awk '$3 == "sophron_trap" {print "0x" $1}')
vectors=$(rust-nm "$kernel" | awk '$3 == "__sophron_vectors" {print "0x" $1}')
reads=$(printf 'hbreak *%s\ncontinue\nx/1wx 0x58021000\nx/1wx 0x5802100C\nx/1wx 0x58021014\nx/1wx 0x58024400\nx/1wx 0x58024428\nx/1wx 0x5802442C\nx/1wx 0x58024430\nx/1wx 0x58024410\nx/1wx 0xE000ED08\nx/1wx 0xE000ED14\n' \
  "$trap_address" | gdb_session --reset-halt)
echo "$reads"
value() { echo "$reads" | awk -v address="$1:" '$1 == address {print $2}'; }
moder=$(value 0x58021000) pupdr=$(value 0x5802100c) odr=$(value 0x58021014)
[[ $(bits "$moder" 2 2) == 1 && $(bits "$pupdr" 2 2) == 2 && $(bits "$odr" 1 1) == 0 ]] \
  || fail "PE1 is not an output at the low level with the pull-down before the first task"
cr=$(value 0x58024400) pllckselr=$(value 0x58024428) pll1divr=$(value 0x58024430) cfgr=$(value 0x58024410)
# An 8 MHz external clock gives DIVM1 = 2 and DIVN1 = 240 (SPH-CHIP-H7-019).
[[ $(bits "$cr" 18 1) == 1 ]] || fail "HSEBYP is clear"
[[ $(bits "$pllckselr" 4 6) == 2 ]] || fail "DIVM1 is not 2"
[[ $(( $(bits "$pll1divr" 0 9) + 1 )) == 240 ]] || fail "DIVN1 is not 240"
[[ $(bits "$cfgr" 3 3) == 3 ]] || fail "the system clock is not PLL1"
echo "PE1: mode $(bits "$moder" 2 2), pull $(bits "$pupdr" 2 2), level $(bits "$odr" 1 1)"
# VTOR holds the vector table of the kernel image, not the table of the ROM bootloader
# (SPH-CHIP-H7-003). SCB_CCR bit 17 is IC and bit 16 is DC (PM0253, section 4.3.7)
# (SPH-CHIP-H7-006).
vtor=$(value 0xe000ed08) ccr=$(value 0xe000ed14)
[[ -n $vectors && $(( vtor )) == $(( vectors )) ]] \
  || fail "VTOR is $vtor, not the vector table of the kernel image at $vectors"
[[ $(bits "$ccr" 17 1) == 1 && $(bits "$ccr" 16 1) == 1 ]] \
  || fail "the instruction cache or the data cache is not enabled: SCB_CCR $ccr"
echo "VTOR $vtor (vectors $vectors), SCB_CCR IC $(bits "$ccr" 17 1), DC $(bits "$ccr" 16 1)"
echo "HSEBYP $(bits "$cr" 18 1), DIVM1 $(bits "$pllckselr" 4 6), DIVN1 $(( $(bits "$pll1divr" 0 9) + 1 )), SWS $(bits "$cfgr" 3 3)"

echo "--- TIM2 against the host clock (DEMO-NUCLEO-H7-004)"
probe-rs reset "${under_reset[@]}" > /dev/null
sleep 1
t0=$(now); first=$(read_word 0x40000024); t1=$(now)
sleep 30
t2=$(now); second=$(read_word 0x40000024); t3=$(now)
python3 - "$t0" "$t1" "$t2" "$t3" "$first" "$second" <<'EOF' || failures=$((failures + 1))
import sys
t0, t1, t2, t3 = (float(value) for value in sys.argv[1:5])
first, second = (int(value, 16) for value in sys.argv[5:7])
host = (t2 + t3) / 2 - (t0 + t1) / 2
uncertainty = ((t1 - t0) + (t3 - t2)) / 2
counts = (second - first) % (1 << 32)
rate = counts / host
error = rate / 1_000_000 - 1
print(f"TIM2: {counts} counts in {host:.3f} s of the host (each read within {uncertainty:.3f} s): "
      f"{rate:.0f} Hz, {error * 100:+.2f} %")
if abs(error) > 0.01:
    print("bench-nucleo-h753zi: FAIL TIM2 differs from 1 MHz by more than 1 %", file=sys.stderr)
    sys.exit(1)
EOF

echo "--- LD3 with B1 released (DEMO-NUCLEO-H7-005)"
idr=$(read_word 0x58020810) gpiob_moder=$(read_word 0x58020400) gpiob_odr=$(read_word 0x58020414)
[[ $(bits "0x$idr" 13 1) == 0 ]] || fail "PC13 is high with B1 released"
[[ $(bits "0x$gpiob_moder" 28 2) == 1 && $(bits "0x$gpiob_odr" 14 1) == 0 ]] \
  || fail "LD3 is not an output at the low level with B1 released"
echo "PC13: level $(bits "0x$idr" 13 1); PB14: mode $(bits "0x$gpiob_moder" 28 2), level $(bits "0x$gpiob_odr" 14 1)"

echo "--- the safe state (DEMO-NUCLEO-H7-003)"
flash safety-fault
kernel=target/nucleo-safety/thumbv7em-none-eabihf/release/kernel-nucleo-h753zi
probe-rs reset "${under_reset[@]}" > /dev/null
sleep 2
reads=$(printf 'x/1wx 0x58021000\nx/1wx 0x5802100C\nx/1wx 0x58021014\nbt 6\n' | gdb_session "")
echo "$reads"
moder=$(value 0x58021000) pupdr=$(value 0x5802100c) odr=$(value 0x58021014)
[[ $(bits "$moder" 2 2) == 1 && $(bits "$pupdr" 2 2) == 2 && $(bits "$odr" 1 1) == 0 ]] \
  || fail "PE1 is not an output at the low level with the pull-down in the safe state"
echo "$reads" | grep -qE "enter_safe_state|sophron_halt" || fail "the processor is not in the safe state"
echo "PE1: mode $(bits "$moder" 2 2), pull $(bits "$pupdr" 2 2), level $(bits "$odr" 1 1)"

flash release
probe-rs reset "${under_reset[@]}" > /dev/null
if (( failures > 0 )); then
  echo "bench-nucleo-h753zi: $failures checks failed" >&2
  exit 1
fi
echo "bench-nucleo-h753zi: each check passed"
