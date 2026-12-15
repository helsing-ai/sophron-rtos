#!/usr/bin/env bash
# @relation(DEMO-NUCLEO-H7-007, DEMO-NUCLEO-H7-008, DEMO-NUCLEO-H7-009, DEMO-NUCLEO-H7-010, DEMO-NUCLEO-H7-011, DEMO-NUCLEO-H7-012, DEMO-NUCLEO-H7-013, BOARD-NUCLEO-H7-009, BOARD-NUCLEO-H7-010, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(DEMO-NUCLEO-H7-013, scope=file)
# Runs the network task of the NUCLEO-H753ZI demonstration on the board, and checks it from the host
# over the direct link of the RJ45 connector (DEMO-NUCLEO-H7-013):
#
# - the host interface that the user names has the address 192.168.77.1/24;
# - the console shows the MAC address, the address of the manifest, the PHY part and the link at
#   100 Mbit/s full duplex (DEMO-NUCLEO-H7-011, DEMO-NUCLEO-H7-012);
# - 20 ICMP echo requests, each with a reply (DEMO-NUCLEO-H7-009);
# - 100 UDP datagrams to port 7, of sizes from 1 to 1472 bytes, each with the same reply
#   (DEMO-NUCLEO-H7-010).
#
# It selects the probe and the serial port by the serial number of the ST-LINK, and touches no other
# probe. It reaches no address beyond the direct link. It changes no setting of the host.
#
# Usage: bench-nucleo-h753zi-eth.sh <serial-number> <interface>
set -euo pipefail
serial=${1:?the serial number of the ST-LINK}
interface=${2:?the host interface on the direct link, for example en0}
# The address of the board, from the network table of the manifest (DEMO-NUCLEO-H7-008).
network=$(awk -F'"' '/^\[network\]/ {inside = 1} inside && /^address =/ {print $2; exit}' \
  demos/nucleo-h753zi/manifest.toml)
board=${network%/*}
host=192.168.77.1
probe=(--probe "0483:374e:$serial" --chip STM32H753ZI)
out=target/nucleo-h753zi
failures=0

fail() {
  echo "bench-nucleo-h753zi-eth: FAIL $*" >&2
  failures=$((failures + 1))
}

echo "--- the host interface"
if ! ifconfig "$interface" 2>/dev/null | grep -q "inet $host netmask 0xffffff00"; then
  if ! ip -4 address show "$interface" 2>/dev/null | grep -q "inet $host/24"; then
    echo "bench-nucleo-h753zi-eth: $interface does not have the address $host/24." >&2
    echo "The how-to guide 'Connect the NUCLEO-H753ZI to Ethernet' gives the command." >&2
    exit 1
  fi
fi
echo "$interface has $host/24"

mkdir -p "$out"
./scripts/check-nucleo-h753zi-images.sh > "$out/check.log"

echo "--- the console (DEMO-NUCLEO-H7-011, DEMO-NUCLEO-H7-012)"
probe-rs download "${probe[@]}" --binary-format hex "$out/release.hex" > /dev/null
rm -f "$out/net-console.ready"
uv run --quiet --no-project --with pyserial python scripts/nucleo_console.py \
  --ready "$out/net-console.ready" "$serial" 8 \
  ", $network from the manifest, PHY LAN8742A" "net: link up, 100 Mbit/s, full duplex" \
  > "$out/net-console.txt" 2>&1 &
reader=$!
# Waits up to 20 s for the console reader to open the port. The reset comes after the open, or the
# reader misses the first lines of the system.
for _ in {1..200}; do [[ -e $out/net-console.ready ]] && break; sleep 0.1; done
probe-rs reset "${probe[@]}" > /dev/null
wait "$reader" || fail "the console does not show the start line and the link"
grep "^net:" "$out/net-console.txt" || true

echo "--- ICMP echo (DEMO-NUCLEO-H7-009)"
# The reply timeout of ping is in milliseconds on macOS and in seconds on Linux.
if [[ "$(uname)" == "Darwin" ]]; then
  ping_bound=(-b "$interface" -W 1000)
else
  ping_bound=(-I "$interface" -W 1)
fi
# The board learns the hardware address of the host only from an ARP packet, and drops the reply to
# an echo request from a host that it does not know. The host keeps the address of the board across
# the reset, so it sends the first request with no ARP request. One request with no check gives the
# board the address of the host (DEMO-NUCLEO-H7-009).
ping -c 1 "${ping_bound[@]}" "$board" > /dev/null 2>&1 || true
if ping -c 20 -i 0.2 "${ping_bound[@]}" "$board" > "$out/ping.txt" 2>&1; then
  tail -2 "$out/ping.txt"
  # macOS gives the loss as "0.0%", Linux as "0%".
  grep -qE " 0(\.0)?% packet loss" "$out/ping.txt" || fail "an ICMP echo request has no reply"
else
  cat "$out/ping.txt"
  fail "an ICMP echo request has no reply"
fi

echo "--- UDP echo on port 7 (DEMO-NUCLEO-H7-010)"
python3 scripts/udp_echo_check.py "$interface" "$board" 100 || fail "a UDP reply is missing or differs"

if (( failures > 0 )); then
  echo "bench-nucleo-h753zi-eth: $failures checks failed" >&2
  exit 1
fi
echo "bench-nucleo-h753zi-eth: each check passed"
