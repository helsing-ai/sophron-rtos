#!/usr/bin/env bash
# @relation(DEMO-NUCLEO-H7-015, DEMO-NUCLEO-H7-014, SPH-DRV-STM32H7-054, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(DEMO-NUCLEO-H7-015, scope=file)
# Runs the CAN self-test system of the NUCLEO-H753ZI on the board, through its on-board ST-LINK with
# probe-rs, and reads the console on the virtual COM port (DEMO-NUCLEO-H7-015). Each line of the CAN
# task must show its expected result:
#
# - the classic start, the classic loopback and the refusal of an identifier that no filter accepts;
# - the CAN FD start and the loopback of a frame of 64 bytes with bit rate switching;
# - the health line of each mode with no error count and no bus-off.
#
# The internal loopback keeps FDCAN_TX recessive, and the board has no CAN transceiver. The recipe
# selects the probe and the serial port by the serial number of the ST-LINK, and touches no other
# probe. It connects under reset. It writes the console to target/nucleo-h753zi/can-console.txt.
#
# Usage: bench-nucleo-h753zi-can.sh <serial-number> [<seconds>]
set -euo pipefail
serial=${1:?the serial number of the ST-LINK}
seconds=${2:-6}
# A plain attach fails while a Sophron image idles in WFI, so each access connects under
# reset, with the chip named.
probe=(--probe "0483:374e:$serial" --chip STM32H753ZITx --connect-under-reset)
out=target/nucleo-h753zi

mkdir -p "$out"
./scripts/check-nucleo-h753zi-can-images.sh > "$out/can-check.log"
# The first connect under reset to this board can fail and the next one passes. The fault is in the
# attach and not in the system, so one attach whose result does not count comes before the checks.
probe-rs reset "${probe[@]}" > /dev/null 2>&1 || true
probe-rs download "${probe[@]}" --binary-format hex "$out/can.hex" > /dev/null
status=0
rm -f "$out/can-console.ready"
uv run --quiet --no-project --with pyserial python scripts/nucleo_console.py \
  --ready "$out/can-console.ready" "$serial" "$seconds" \
  "can: classic start ok" \
  "can: classic loopback ok pass" \
  "can: classic rejected-id missing pass" \
  "can: classic health tec 0 rec 0 passive 0 bus-off 0" \
  "can: fd start ok" \
  "can: fd-brs-64 loopback ok pass" \
  "can: fd health tec 0 rec 0 passive 0 bus-off 0" \
  "can: each self-test passed" > "$out/can-console.txt" 2>&1 &
reader=$!
# Waits up to 20 s for the console reader to open the port. The reset comes after the open, or the
# reader misses the first lines of the system.
for _ in {1..200}; do [[ -e $out/can-console.ready ]] && break; sleep 0.1; done
probe-rs reset "${probe[@]}" > /dev/null
wait "$reader" || status=1
grep "^can:" "$out/can-console.txt" || true
if (( status != 0 )); then
  echo "bench-nucleo-h753zi-can: FAIL a line of the CAN task is missing; see $out/can-console.txt" >&2
  exit 1
fi
echo "bench-nucleo-h753zi-can: each check passed"
