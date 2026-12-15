#!/usr/bin/env bash
# @relation(DEMO-S32K3-002, DEMO-S32K3-003, DEMO-S32K3-004, DEMO-S32K3-005, DEMO-S32K3-006, SPH-LIB-RTT-001, SPH-PORT-059, SPH-PORT-061, SPH-CHIP-S32K3-001, SPH-CHIP-S32K3-005, SPH-CHIP-S32K3-006, SPH-CHIP-S32K3-008, SPH-CHIP-S32K3-009, DEMO-S32K3-014, DEMO-S32K3-015, SPH-CHIP-S32K3-025, SPH-CHIP-S32K3-030, SPH-PORT-113, SPH-PORT-114, SPH-ARCH-V7M-022, SPH-CHIP-S32K3-031, SPH-CHIP-S32K3-032, SPH-CHIP-S32K3-033, SPH-CHIP-S32K3-034, SPH-CHIP-S32K3-035, SPH-CHIP-S32K3-036, SPH-CHIP-S32K3-037, SPH-CHIP-S32K3-038, SPH-CHIP-S32K3-039, SPH-CHIP-S32K3-040, SPH-CHIP-S32K3-041, SPH-CHIP-S32K3-042, SPH-CHIP-S32K3-043, SPH-CHIP-S32K3-044, SPH-CHIP-S32K3-045, SPH-CHIP-S32K3-046, SPH-CHIP-S32K3-047, SPH-CHIP-S32K3-048, SPH-CHIP-S32K3-049, SPH-CHIP-S32K3-050, SPH-CHIP-S32K3-051, BOARD-FRDM-S32K3-009, SPH-PORT-115, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(DEMO-S32K3-003, DEMO-S32K3-004, DEMO-S32K3-005, DEMO-S32K3-014, DEMO-S32K3-015, scope=file)
# Runs the demonstration system of the FRDM-A-S32K358 on the board through its on-board PEmicro probe,
# and reads the evidence:
#
# - the console in the RTT up-buffer of the console task: the start line of the hello task and each
#   fault of the faults task in order (DEMO-S32K3-002, DEMO-S32K3-006);
# - after the faults task ends, with the core halted: MPU_CTRL, the MPU regions and the fault status
#   (DEMO-S32K3-003);
# - after the faults task ends: each controlled pin of the board declaration, and the safe-state word
#   (DEMO-S32K3-004);
# - with the core halted: STM_0_CR and the rate of STM_0_CNT against the host clock (DEMO-S32K3-005);
# - with the core halted: ERM_0 SR0 to SR2, with no non-correctable event on an enabled channel
#   (DEMO-S32K3-014);
# - with the core halted: DCMROF19.LOCKSTEP_EN (SPH-CHIP-S32K3-001), and the routing of the alarm and
#   of the GMAC interrupt in MSCM_IRSPRCn, before and after a write that the lock refuses
#   (SPH-CHIP-S32K3-006);
# - with the core halted: the failed-check word of the start-up checks of the hardware safety
#   mechanisms, zero when each check and each injection test passed, and ENEDC and ENEDC1
#   (SPH-PORT-113, SPH-PORT-114, SPH-CHIP-S32K3-031 to SPH-CHIP-S32K3-051), and ESR.VLD of each
#   XBIC instance that the interconnect tests use (SPH-CHIP-S32K3-038); the safe state of a failed
#   check stops the run before the hello task, so the console check also fails;
# - with the core halted: the enables of DCM_GPR for NCF[4] and NCF[7], the channels, the NMI and
#   the state of the FCCU, each clock monitor running with no event after the run, and the EOUT pads
#   with their non-faulty levels (SPH-CHIP-S32K3-041, SPH-CHIP-S32K3-042, SPH-CHIP-S32K3-045 to
#   SPH-CHIP-S32K3-047, SPH-CHIP-S32K3-050, SPH-CHIP-S32K3-051, BOARD-FRDM-S32K3-009);
# - after a reset and a run: the cycles from the FCCU alarm interrupt, with each other interrupt
#   disabled, to the start of the safe-state operation of the chip layer, which drives the controlled
#   pins first, against FAULT_PATH_BOUND_US (SPH-PORT-115, SPH-SHIM-025);
# - with the build whose supervisor faults: each controlled pin and the safe-state word
#   (DEMO-S32K3-004), and FCCU_SW_NCF0, NCF[7] in the FAULT state and the faulty levels of the EOUT
#   pads (SPH-CHIP-S32K3-043);
# - with the release build, after the debugger disables the alarm interrupt of the FCCU and injects
#   a fake fault on NCF[0]: the safe-state word, which only the non-maskable interrupt of the FAULT
#   state can then set (SPH-CHIP-S32K3-041);
# - with the release build, after a power cycle of the bench hub and an attach with no reset: the
#   console, ERM_0 and the safe-state word (DEMO-S32K3-015).
#
# The recipe writes the kernel and the task images as one S-record file, and the programmer of the
# PEmicro server writes and verifies the whole file. It selects the probe by its serial number, and
# it touches no other probe. The debug commands run where the probe is: on this machine, or with
# `host` on the machine that SSH reaches by that name, which needs python3 and the PEmicro server but
# no Rust toolchain and no gdb. That machine also needs `bench-power-cycle`, which cycles the power of
# the bench hub, and every board on it, through `sudo`. The script copies the images and
# `scripts/pemicro_session.py` there.
#
# Usage: bench-s32k3.sh <pemicro-serial-number> [<seconds>] [<host>]
set -euo pipefail
probe=${1:?the serial number of the PEmicro probe, as pegdbserver_console -showhardware lists it}
seconds=${2:-8}
host=${3:-}
out=target/s32k3
board=boards/frdm-s32k3/frdm-a-s32k358.toml
release=target/thumbv7em-none-eabihf/release
safety=target/s32k3-safety/thumbv7em-none-eabihf/release
tasks=(supervisor console hello faults net)
remote=sophron-frdm-a-s32k358
# The time from the power-on of the bench hub to the attach: the probe enumerates again, and the
# system runs through the faults task.
power_on_s=30
failures=0
mkdir -p "$out"

./scripts/check-s32k3-images.sh > "$out/check.log"
cargo build --locked -q --release --target thumbv7em-none-eabihf -p hs-sophron-demo-s32k3 \
  --features safety-fault --target-dir target/s32k3-safety
./scripts/seal-images.sh "$safety" kernel-frdm-a-s32k358 "${tasks[@]}"

fail() {
  echo "bench-s32k3: FAIL $*" >&2
  failures=$((failures + 1))
}

# Writes one flash image of a build, at the base of the program flash.
image() {
  local dir=$1 name=$2
  python3 scripts/flash_image.py 0x00400000 0x007D4000 "$out/$name.srec" \
    "$dir/kernel-frdm-a-s32k358" "${tasks[@]/#/$dir/}" > /dev/null
}
image "$release" release
image "$safety" safety-fault

# Runs one session of the debug commands of standard input on the machine of the probe, and writes
# its output to the file that the first argument names. Each further argument names a file that the
# session saves, which the function copies back into $out. pemicro_session.py gives the commands.
session() {
  local log=$1
  shift
  if [[ -z $host ]]; then
    (cd "$out" && python3 ../../scripts/pemicro_session.py "$probe") > "$log" 2>&1
    return
  fi
  # A caller runs this function on the left of `||`, where `set -e` does not apply, so each
  # command gives its failure as the status of the function.
  ssh "$host" "cd $remote && python3 pemicro_session.py $probe" > "$log" 2>&1 || return 1
  local file
  for file in "$@"; do scp -q "$host:$remote/$file" "$out/$file" || return 1; done
}
# Cycles the power of the bench hub on the machine of the probe.
there_power_cycle() {
  if [[ -z $host ]]; then
    sudo bench-power-cycle 2
  else
    ssh "$host" "sudo bench-power-cycle 2"
  fi
}
symbol() { rust-nm "$1" | awk -v name="$2" '$3 == name {print "0x" $1}'; }
# Gives the address of the first symbol whose mangled name matches an extended regular expression.
symbol_matching() { rust-nm "$1" | awk -v pattern="$2" '$3 ~ pattern {print "0x" $1; exit}'; }
# Gives the digits of the value of a `pub const` of a source file, for example 240000000 for
# `pub const PROCESSOR_HZ: u32 = 240_000_000;`.
source_constant() { awk -v name="$2" '$1 == "pub" && $2 == "const" && $3 == name ":" {gsub(/[^0-9]/, "", $NF); print $NF}' "$1"; }
# Gives the address and the size of a symbol as `0xADDRESS 0xSIZE`.
symbol_span() { rust-nm -S "$1" | awk -v name="$2" '$4 == name {print "0x" $1, "0x" $2}'; }
# Gives column `c` (default 3) of the nth read of an address in a session log.
value() { awk -v a="$2" -v n="$3" -v c="${4:-3}" '$1 == a && ++seen == n {print $c}' "$1"; }
# Lists the controlled pins of the board declaration as `name index`. A pin is the index
# 32 * port + number, with the ports in the order A to H.
controlled_pins() {
  awk '/^\[\[controlled_pin\]\]/ {inside = 1}
    inside && /^name =/ {gsub(/"/, "", $3); name = $3}
    inside && /^port =/ {gsub(/"/, "", $3); port = index("abcdefgh", substr($3, 3, 1)) - 1}
    inside && /^pin =/ {print name, port * 32 + $3; inside = 0}' "$board"
}
# Gives the session reads of each controlled pin and of the safe-state word: the MSCR word and the
# GPDO byte of each pin.
pin_reads() {
  while read -r _ index; do
    printf 'read32 0x%x\nread8 0x%x\n' $((0x40290240 + 4 * index)) $((0x40291300 + (index ^ 3)))
  done < <(controlled_pins)
  echo "read32 $(symbol "$1" SOPHRON_SAFE_STATE)"
}
# Checks the pin reads of a session log against the expected safe-state word.
check_pins() {
  local log=$1 kernel=$2 expected=$3
  while read -r name index; do
    local mscr level
    mscr=$(value "$log" "$(printf %08X $((0x40290240 + 4 * index)))" 1)
    level=$(value "$log" "$(printf %08X $((0x40291300 + (index ^ 3))))" 1)
    echo "$name: MSCR 0x$mscr, level 0x$level"
    [[ -n $mscr && -n $level ]] || { fail "$name was not read"; continue; }
    (( ((16#$mscr >> 21) & 1) == 1 )) || fail "$name has its output buffer off"
    (( 16#$level == 0 )) || fail "$name is not at the low level"
  done < <(controlled_pins)
  local word
  word=$(value "$log" "$(printf %08X "$(symbol "$kernel" SOPHRON_SAFE_STATE)")" 1)
  echo "safe-state word: 0x$word"
  (( 16#${word:-0} == expected )) || fail "the safe-state word is 0x$word, not $(printf 0x%X "$expected")"
}

# Checks ERM_0 SR0 to SR2 in a session log (ERM_0 at 0x4025_C000, SRn at 0x10 + 4n). Channel 8k + m
# reports its non-correctable event in bit 30 - 4m of SRk (S32K3 reference manual, section 51.5.5).
# The masks hold the channels that the chip layer enables on ERM_0: 0 to 5, 10 to 12 and 17 to 19
# (SPH-CHIP-S32K3-025). Channel 10 is the ITCM of CM7_0.
erm_masks=(0x44444400 0x00444000 0x04440000)
check_erm() {
  local status
  read -r -a status < <(awk '$1 == "4025C010" {print $3, $4, $5}' "$1")
  echo "ERM_0 SR0 0x${status[0]:-unread} SR1 0x${status[1]:-unread} SR2 0x${status[2]:-unread}"
  if (( ${#status[@]} != 3 )); then
    fail "ERM_0 was not read"
    return
  fi
  local index
  for index in 0 1 2; do
    (( (16#${status[index]} & erm_masks[index]) == 0 )) \
      || fail "ERM_0 SR$index shows a non-correctable event on an enabled channel"
  done
}

# Gives the session reads of the EOUT pads of the board declaration, EOUT0 on PTE15 and EOUT1 on PTE16
# (BOARD-FRDM-S32K3-009): MSCR143 and MSCR144 (SIUL2 0x4029_0000 + 0x240 + 4n), and the GPDI words 35
# and 36. The input byte of pin n is at 0x1500 + (n XOR 3) (S32K3 reference manual, section 10.6.23),
# so PTE15 is bit 0 of word 35 and PTE16 is bit 24 of word 36.
eout_reads() {
  echo read32 0x4029047C 2
  echo read32 0x4029158C 2
}
# Checks the EOUT pads in a session log: each selects FCCU_ERR (SSS 1) with the output and the input
# buffer on (MSCR bits 21 and 19) and SMC set (bit 5), with which the pad shows the FAULT state, and
# EOUT0 and EOUT1 read the levels of the second and the third argument (SPH-CHIP-S32K3-050,
# SPH-CHIP-S32K3-051).
check_eout() {
  local log=$1 want0=$2 want1=$3
  local mscr0 mscr1 word35 word36 level0 level1 mscr
  mscr0=$(value "$log" 4029047C 1 3)
  mscr1=$(value "$log" 4029047C 1 4)
  word35=$(value "$log" 4029158C 1 3)
  word36=$(value "$log" 4029158C 1 4)
  level0=$((16#${word35:-0} & 1))
  level1=$(((16#${word36:-0} >> 24) & 1))
  echo "EOUT0 PTE15: MSCR 0x$mscr0, level $level0; EOUT1 PTE16: MSCR 0x$mscr1, level $level1"
  for mscr in "${mscr0:-0}" "${mscr1:-0}"; do
    (( (16#$mscr & 0x280020) == 0x280020 && (16#$mscr & 0xF) == 1 )) \
      || fail "an EOUT pad does not select FCCU_ERR with both buffers on and SMC: MSCR 0x$mscr"
  done
  (( level0 == want0 && level1 == want1 )) \
    || fail "EOUT0 and EOUT1 read $level0 and $level1, not $want0 and $want1"
}
# Gives the session reads of the mechanisms that the chip layer enables after the FCCU path: DCMRWD4,
# DCMRWD5 and DCMRWD15 (DCM_GPR 0x402A_C000 + 0x50C, 0x510 and 0x538); NCF_S0, NCF_E0, STAT and
# NMI_EN0 of the FCCU (0x4038_4000 + 0x80, 0x94, 0xC0 and 0x10C); GCR to IER of CMU_0, CMU_3 and CMU_4
# (0x402B_C000, 0x402B_C060 and 0x402B_C080); and the EOUT pads.
mechanism_reads() {
  echo read32 0x402AC50C
  echo read32 0x402AC510
  echo read32 0x402AC538
  echo read32 0x40384080
  echo read32 0x40384094
  echo read32 0x403840C0
  echo read32 0x4038410C
  echo read32 0x402BC000 6
  echo read32 0x402BC060 6
  echo read32 0x402BC080 6
  eout_reads
}
# Checks the reads of `mechanism_reads` after a run with no fault: the enables of the supplies and of
# the software NCF in DCM_GPR (SPH-CHIP-S32K3-042); NCF[0] to NCF[4] and NCF[7] enabled, the NMI of
# NCF[0] to NCF[4], the NORMAL state and no status (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-041); each
# clock monitor running with its window and interrupts and no event after the run
# (SPH-CHIP-S32K3-045 to SPH-CHIP-S32K3-047); and the non-faulty levels of EOUT
# (SPH-CHIP-S32K3-051). The windows are 100 µs: 4800 periods of FIRC for CMU_0 and CMU_4, 1600 of the
# 16 MHz crystal for CMU_3.
check_mechanisms() {
  local log=$1
  local d4 d5 d15 s0 e0 stat nmi
  d4=$(value "$log" 402AC50C 1)
  d5=$(value "$log" 402AC510 1)
  d15=$(value "$log" 402AC538 1)
  s0=$(value "$log" 40384080 1)
  e0=$(value "$log" 40384094 1)
  stat=$(value "$log" 403840C0 1)
  nmi=$(value "$log" 4038410C 1)
  echo "DCMRWD4 0x$d4, DCMRWD5 0x$d5, DCMRWD15 0x$d15; NCF_S0 0x$s0, NCF_E0 0x$e0, STAT 0x$stat, NMI_EN0 0x$nmi"
  (( (16#${d4:-0} & 0x0C000000) == 0x0C000000 )) || fail "DCMRWD4 does not hold the go/no-go enables"
  (( (16#${d5:-0} & 0x20) == 0x20 )) || fail "DCMRWD5 does not hold SW_NCF_0_EN"
  (( (16#${d15:-0} & 0x1800) == 0x1800 )) || fail "DCMRWD15 does not hold the go/no-go enables"
  (( 16#${e0:-0} == 0x9F )) || fail "NCF_E0 does not enable NCF[0] to NCF[4] and NCF[7]"
  (( 16#${nmi:-0} == 0x1F )) || fail "NMI_EN0 does not enable the NMI of NCF[0] to NCF[4]"
  (( (16#${stat:-7} & 7) == 0 )) || fail "the FCCU is not in the NORMAL state"
  # STAT.PhysicErrorPin (bits 5:4) is 01b while the FCCU drives EOUT0 high and EOUT1 low.
  (( ((16#${stat:-0} >> 4) & 3) == 1 )) || fail "the FCCU does not drive the non-faulty EOUT levels"
  (( 16#${s0:-1} == 0 )) || fail "the FCCU holds the status of a fault"
  local monitor base want_ier want_window gcr rccr htcr ltcr sr ier
  for monitor in "402BC000 3 4800" "402BC060 0 1600" "402BC080 0 4800"; do
    read -r base want_ier want_window <<<"$monitor"
    gcr=$(value "$log" "$base" 1 3)
    rccr=$(value "$log" "$base" 1 4)
    htcr=$(value "$log" "$base" 1 5)
    ltcr=$(value "$log" "$base" 1 6)
    sr=$(value "$log" "$base" 1 7)
    ier=$(value "$log" "$base" 1 8)
    echo "CMU at 0x$base: GCR 0x$gcr, RCCR 0x$rccr, HTCR 0x$htcr, LTCR 0x$ltcr, SR 0x$sr, IER 0x$ier"
    (( (16#${gcr:-0} & 1) == 1 )) || fail "the clock monitor at 0x$base does not run"
    (( (16#${sr:-3} & 3) == 0 )) || fail "the clock monitor at 0x$base holds an event"
    (( 16#${ier:-15} == want_ier )) || fail "the clock monitor at 0x$base has IER 0x$ier"
    (( 16#${rccr:-0} == want_window )) || fail "the clock monitor at 0x$base has RCCR 0x$rccr"
  done
  check_eout "$log" 1 0
}

# The RTT control block of the console task, with the storage of its up-buffer (SPH-LIB-RTT-003).
read -r rtt rtt_bytes < <(symbol_span "$release/console" _SEGGER_RTT)
[[ -n $rtt ]] || { echo "bench-s32k3: the console task holds no _SEGGER_RTT" >&2; exit 1; }

if [[ -n $host ]]; then
  ssh "$host" "rm -rf $remote && mkdir -p $remote"
  scp -q "$out/release.srec" "$out/safety-fault.srec" scripts/pemicro_session.py "$host:$remote/"
fi

echo "--- the system runs (DEMO-S32K3-002 to DEMO-S32K3-006)"
log="$out/session-release.log"
rm -f "$out/console.bin"
# The server reads no memory while the core runs, so the session halts the core after the run, and
# reads the system in the state that the run left.
{
  echo "program release.srec"
  echo connect
  echo go
  echo "sleep $((seconds * 1000))"
  echo halt
  pin_reads "$release/kernel-frdm-a-s32k358"
  echo "save console.bin $rtt $rtt_bytes"
  echo read32 0xE000ED94
  echo read32 0xE000ED28
  echo read32 0x4025C010 3
  for slot in $(seq 0 15); do printf 'write32 0xE000ED98 %d\nread32 0xE000ED9C 2\n' "$slot"; done
  echo read32 0x40274000
  echo read32 0x40274004
  echo sleep 5000
  echo read32 0x40274004
  echo read32 0x402AC348
  echo "read32 $(symbol "$release/kernel-frdm-a-s32k358" SOPHRON_FAILED_CHECK)"
  echo read32 0x40260600 2
  echo read32 0x40204008
  echo read32 0x40208008
  echo read32 0x40408008
  echo read16 0x402608CE
  echo read16 0x40260A40
  echo write16 0x40260A40 0x000F
  echo read16 0x40260A40
  mechanism_reads
  echo detach
} | session "$log" console.bin || { cat "$log"; fail "the debug session failed"; }
echo "--- console (DEMO-S32K3-002, DEMO-S32K3-006)"
python3 scripts/s32k3_console.py "$out/console.bin" \
  "hello: unprivileged task, no board address" "faults: write outside the regions" \
  "faults: push below the stack" "faults: run past the budget" "faults: undefined instruction" \
  "faults: done" || fail "the console does not show each line in order"

echo "--- controlled pins and the safe-state word after the run (DEMO-S32K3-004)"
check_pins "$log" "$release/kernel-frdm-a-s32k358" 0

echo "--- fault status and the memory protection unit (DEMO-S32K3-003)"
control=$(value "$log" E000ED94 1)
cfsr=$(value "$log" E000ED28 1)
echo "MPU_CTRL 0x$control, CFSR 0x$cfsr"
(( (16#$control & 1) == 1 )) || fail "the MPU is not enabled"
(( ((16#$cfsr >> 8) & 0xFF) == 0 )) || fail "the fault status shows a bus fault"
(( ((16#$cfsr >> 16) & 1) == 1 )) || fail "the fault status does not show the undefined instruction"
enabled=0
for slot in $(seq 1 16); do
  rbar=$(value "$log" E000ED9C "$slot" 3)
  rasr=$(value "$log" E000ED9C "$slot" 4)
  echo "MPU region $((slot - 1)) RBAR 0x$rbar RASR 0x$rasr"
  if (( (16#$rasr & 1) == 1 )); then enabled=$((enabled + 1)); fi
done
(( enabled > 0 )) || fail "no MPU region is enabled"

echo "--- STM_0 (DEMO-S32K3-005)"
cr=$(value "$log" 40274000 1)
first=$(value "$log" 40274004 1)
second=$(value "$log" 40274004 2)
python3 - "$cr" "$first" "$second" <<'EOF' || failures=$((failures + 1))
import sys
cr, first, second = (int(value, 16) for value in sys.argv[1:4])
counts = (second - first) % (1 << 32)
rate = counts / 5.0
error = rate / 1_000_000 - 1
print(f"STM_0_CR 0x{cr:08X} (FRZ {(cr >> 1) & 1}); {counts} counts in 5 s: {rate:.0f} Hz, {error * 100:+.2f} %")
if (cr >> 1) & 1:
    print("bench-s32k3: FAIL FRZ is set", file=sys.stderr)
    sys.exit(1)
if abs(error) > 0.01:
    print("bench-s32k3: FAIL STM_0 differs from 1 MHz by more than 1 %", file=sys.stderr)
    sys.exit(1)
EOF

echo "--- lockstep and interrupt routing (SPH-CHIP-S32K3-001, SPH-CHIP-S32K3-006)"
# DCMROF19 (DCM_GPR 0x402A_C000 + 0x348) bit 29 is LOCKSTEP_EN: CM7_0 and CM7_1 run in lockstep (S32K3
# reference manual, section 38.2.27). IRSPRC39 is the alarm of STM_0 and IRSPRC224 the GMAC; 0x8001 is
# LOCK with M7_0 only. A write of the reset value 0x000F to a locked routing has no effect (section
# 7.6.3.44).
dcmrof19=$(value "$log" 402AC348 1)
alarm_route=$(value "$log" 402608CE 1)
gmac_route=$(value "$log" 40260A40 1)
gmac_after=$(value "$log" 40260A40 2)
echo "DCMROF19 0x$dcmrof19; IRSPRC39 0x$alarm_route; IRSPRC224 0x$gmac_route, after a write of 0x000F 0x$gmac_after"
(( ((16#${dcmrof19:-0} >> 29) & 1) == 1 )) || fail "LOCKSTEP_EN is clear: CM7_0 and CM7_1 are decoupled"
(( 16#${alarm_route:-0} == 0x8001 )) || fail "the alarm is not routed to CM7_0 only and locked"
(( 16#${gmac_route:-0} == 0x8001 )) || fail "the GMAC interrupt is not routed to CM7_0 only and locked"
(( 16#${gmac_after:-0} == 0x8001 )) || fail "a write changed the routing of the GMAC interrupt: it is not locked"

echo "--- start-up checks of the hardware safety mechanisms (SPH-PORT-113, SPH-PORT-114)"
# The failed-check word names the first check that failed, and is zero after a start in which each
# check passed (crates/targets/chip/s32k3/src/checks.rs). ENEDC and ENEDC1 at 0x4026_0600 and
# 0x4026_0604 hold the enables of the end-to-end EDC checks (SPH-CHIP-S32K3-037).
failed_check=$(value "$log" "$(printf %08X "$(symbol "$release/kernel-frdm-a-s32k358" SOPHRON_FAILED_CHECK)")" 1)
enedc=$(value "$log" 40260600 1 3)
enedc1=$(value "$log" 40260600 1 4)
echo "failed check: 0x$failed_check; ENEDC 0x$enedc; ENEDC1 0x$enedc1"
(( 16#${failed_check:-1} == 0 )) || fail "start-up check $((16#${failed_check:-0})) of the hardware safety mechanisms failed"
(( 16#${enedc:-0} == 0x3FFEFEF7 )) || fail "ENEDC does not hold the checks of each path"
(( 16#${enedc1:-0} == 0x0001CC7C )) || fail "ENEDC1 does not hold the checks of each path"
# ESR of XBIC_0, XBIC_1 and XBIC_4 is at the base plus 0x8. VLD, bit 31, is clear after the
# interconnect tests, so ESR and EAR show no error that a test injected (SPH-CHIP-S32K3-038).
for esr_address in 40204008 40208008 40408008; do
  esr=$(value "$log" "$esr_address" 1)
  echo "XBIC ESR at 0x$esr_address: 0x$esr"
  (( (16#${esr:-80000000} >> 31) == 0 )) || fail "ESR.VLD at 0x$esr_address is set after the interconnect tests"
done

echo "--- the mechanisms after the FCCU path (SPH-CHIP-S32K3-041 to SPH-CHIP-S32K3-051)"
check_mechanisms "$log"

echo "--- memory errors (DEMO-S32K3-014)"
check_erm "$log"

echo "--- the time from the fault interrupt to the safe state (SPH-PORT-115, SPH-SHIM-025)"
# The session halts the running system, disables each interrupt but the FCCU alarm, IRQ 189, sets
# the alarm pending through NVIC_ISPR5, and runs to a breakpoint at the start of the safe-state
# operation of the chip layer, `target::enter_safe_state`, which drives the controlled pins first.
# With each other interrupt off, no kernel entry of another interrupt comes first; the integrator
# adds the longest kernel entry (SPH-AC-083). The default report of the chip layer reads no FCCU
# register, so the path is that of a fault. CYCCNT at 0xE000_1004, which DWT_CTRL bit 0 enables,
# does not count while the core is halted: the session reads it after a halted wait to show this,
# and its value at the breakpoint is the time of the path.
kernel="$release/kernel-frdm-a-s32k358"
safe_state=$(symbol_matching "$kernel" '21hs_sophron_chip_s32k36target16enter_safe_state')
bound_us=$(source_constant crates/targets/chip/s32k3/src/mechanisms.rs FAULT_PATH_BOUND_US)
processor_hz=$(source_constant crates/targets/chip/s32k3/src/oscillator.rs PROCESSOR_HZ)
log="$out/session-fault-path.log"
{
  echo connect
  echo go
  echo sleep 3000
  echo halt
  for word in $(seq 0 7); do
    printf 'write32 0x%X 0xFFFFFFFF\nwrite32 0x%X 0xFFFFFFFF\n' $((0xE000E180 + 4 * word)) $((0xE000E280 + 4 * word))
  done
  echo write32 0xE000E114 0x20000000
  echo write32 0xE0001000 1
  echo write32 0xE0001004 0
  echo sleep 100
  echo read32 0xE0001004
  echo "break $safe_state"
  echo write32 0xE000E214 0x20000000
  echo until 2000
  echo read32 0xE0001004
  echo "unbreak $safe_state"
  echo detach
} | session "$log" || { cat "$log"; fail "the debug session failed"; }
halted_count=$(value "$log" E0001004 1)
path_cycles=$(value "$log" E0001004 2)
if [[ -n $path_cycles && -n $bound_us && -n $processor_hz ]]; then
  path_us=$(awk -v c=$((16#$path_cycles)) -v hz="$processor_hz" 'BEGIN {printf "%.2f", c * 1e6 / hz}')
  echo "CYCCNT after a halted wait: 0x$halted_count; at the safe state: $((16#$path_cycles)) cycles, $path_us µs, bound $bound_us µs"
  (( 16#${halted_count:-1} == 0 )) || fail "CYCCNT counted while the core was halted, so the time is not that of the path"
  (( 16#$path_cycles > 0 && 16#$path_cycles * 1000000 <= bound_us * processor_hz )) \
    || fail "the fault path takes $path_us µs, more than FAULT_PATH_BOUND_US"
else
  fail "the fault path was not measured"
fi

echo "--- the safe state (DEMO-S32K3-004)"
log="$out/session-safety.log"
{
  echo "program safety-fault.srec"
  echo connect
  echo go
  echo sleep 3000
  echo halt
  pin_reads "$safety/kernel-frdm-a-s32k358"
  echo read32 0x402AC600
  echo read32 0x40384080
  echo read32 0x403840C0
  eout_reads
  echo detach
} | session "$log" || { cat "$log"; fail "the debug session failed"; }
check_pins "$log" "$safety/kernel-frdm-a-s32k358" $((0x5AFE5AFE))
# The safe state sets FCCU_SW_NCF0 (DCMRWF1 bit 2), so NCF[7] holds its status, and after the alarm
# timeout the FCCU is in the FAULT state (STAT.STATUS 011b) and EOUT shows the faulty levels
# (SPH-CHIP-S32K3-043).
dcmrwf1=$(value "$log" 402AC600 1)
ncf_status=$(value "$log" 40384080 1)
fccu_state=$(value "$log" 403840C0 1)
echo "DCMRWF1 0x$dcmrwf1; NCF_S0 0x$ncf_status; STAT 0x$fccu_state"
(( (16#${dcmrwf1:-0} & 4) == 4 )) || fail "the safe state did not set FCCU_SW_NCF0"
(( (16#${ncf_status:-0} & 0x80) == 0x80 )) || fail "NCF[7] holds no status after the safe state"
(( (16#${fccu_state:-0} & 7) == 3 )) || fail "the FCCU is not in the FAULT state after the safe state"
(( ((16#${fccu_state:-0} >> 4) & 3) == 2 )) || fail "the FCCU does not drive the faulty EOUT levels"
check_eout "$log" 0 1

echo "--- the non-maskable interrupt of the FAULT state (SPH-CHIP-S32K3-041)"
# ICER5 (0xE000_E194) bit 29 disables interrupt 189, the alarm of the FCCU, and NCFF (0x4038_40DC)
# = 0 injects a fake fault on NCF[0]. The FCCU then enters the ALARM state with no interrupt that the
# core takes, and the FAULT state after the alarm timeout. Only its non-maskable interrupt can then
# command the safe state.
log="$out/session-nmi.log"
{
  echo "program release.srec"
  echo connect
  echo go
  echo sleep 3000
  echo halt
  echo write32 0xE000E194 0x20000000
  echo write32 0x403840DC 0
  echo go
  echo sleep 1000
  echo halt
  echo read32 0x40384080
  echo read32 0x403840C0
  echo "read32 $(symbol "$release/kernel-frdm-a-s32k358" SOPHRON_SAFE_STATE)"
  eout_reads
  echo detach
} | session "$log" || { cat "$log"; fail "the debug session failed"; }
ncf_status=$(value "$log" 40384080 1)
fccu_state=$(value "$log" 403840C0 1)
word=$(value "$log" "$(printf %08X "$(symbol "$release/kernel-frdm-a-s32k358" SOPHRON_SAFE_STATE)")" 1)
echo "NCF_S0 0x$ncf_status; STAT 0x$fccu_state; safe-state word 0x$word"
(( (16#${ncf_status:-0} & 1) == 1 )) || fail "NCF[0] holds no status after the fake fault"
(( (16#${fccu_state:-0} & 7) == 3 )) || fail "the FCCU did not enter the FAULT state"
(( 16#${word:-0} == 0x5AFE5AFE )) || fail "the NMI of the FAULT state did not command the safe state"
check_eout "$log" 0 1

echo "--- the start after a power-on reset (DEMO-S32K3-015)"
# The reset of the PEmicro server hides a memory that no reset initialises: after it, an image with
# no ITCM initialisation read no error on channel 10, and after a power-on reset it read one. The
# recipe therefore leaves the release build on the board, cycles the power of the bench hub, and
# attaches with no reset, which runs no script of the server. The cycle also cuts the power of each
# other board on the hub.
printf 'program release.srec\nconnect\ndetach\n' | session "$out/session-program.log" \
  || { cat "$out/session-program.log"; fail "the debug session failed"; }
if there_power_cycle; then
  sleep "$power_on_s"
  log="$out/session-power-on.log"
  rm -f "$out/console-power-on.bin"
  {
    echo attach
    echo "save console-power-on.bin $rtt $rtt_bytes"
    echo read32 0x4025C010 3
    echo "read32 $(symbol "$release/kernel-frdm-a-s32k358" SOPHRON_SAFE_STATE)"
    echo detach
  } | session "$log" console-power-on.bin || { cat "$log"; fail "the debug session failed"; }
  python3 scripts/s32k3_console.py "$out/console-power-on.bin" \
    "hello: unprivileged task, no board address" "faults: done" > "$out/console-power-on.txt" \
    || fail "the console after the power-on reset does not show the hello task and the end of the faults task"
  check_erm "$log"
  word=$(value "$log" "$(printf %08X "$(symbol "$release/kernel-frdm-a-s32k358" SOPHRON_SAFE_STATE)")" 1)
  echo "safe-state word: 0x$word"
  (( 16#${word:-1} == 0 )) || fail "the system entered the safe state after the power-on reset"
else
  fail "the power cycle of the bench hub failed, so the start after a power-on reset was not read"
fi

if (( failures > 0 )); then
  echo "bench-s32k3: $failures checks failed" >&2
  exit 1
fi
echo "bench-s32k3: each check passed"
