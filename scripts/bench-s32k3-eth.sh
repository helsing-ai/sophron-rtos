#!/usr/bin/env bash
# @relation(DEMO-S32K3-007, DEMO-S32K3-008, DEMO-S32K3-009, DEMO-S32K3-010, DEMO-S32K3-011, DEMO-S32K3-012, DEMO-S32K3-013, BOARD-FRDM-S32K3-006, BOARD-FRDM-S32K3-007, BOARD-FRDM-S32K3-008, SPH-CHIP-S32K3-016, SPH-CHIP-S32K3-017, SPH-CHIP-S32K3-018, SPH-CHIP-S32K3-019, SPH-DRV-EQOS-012, SPH-DRV-EQOS-013, SPH-DRV-EQOS-015, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# @relation(DEMO-S32K3-013, scope=file)
# Runs the network task of the FRDM-A-S32K358 demonstration on the board through its on-board PEmicro
# probe, and checks it over the network of a host interface (DEMO-S32K3-013):
#
# - the host interface that the user names has the address 192.168.77.1/24;
# - the RTT console shows the MAC address, the address of the manifest, the KSZ8091 and the link at
#   100 Mbit/s full duplex (DEMO-S32K3-011, DEMO-S32K3-012);
# - one ICMP echo request with no check, then 20 ICMP echo requests, each with a reply
#   (DEMO-S32K3-009);
# - 100 UDP datagrams to port 7, of sizes from 1 to 1472 bytes, each with the same reply
#   (DEMO-S32K3-010);
# - the console shows no failure of the network task after the traffic;
# - the probe reads MAC_Configuration, the MMC interrupt masks and the queue registers of the GMAC.
#
# One session programs the system and starts it. The system then runs with no debugger halt while
# the host sends the traffic. A session that attaches does not reset the chip and runs no script of
# the server, so it reads the running system: it halts the core, saves the RTT control block, and
# lets the core run again. The recipe saves the console two times: after the link comes up, and
# after the traffic.
#
# The recipe selects the probe by its serial number, and touches no other probe. It reaches no
# address beyond the network of the host interface, and changes no setting of the host. The probe,
# the interface and the traffic are on this machine, or with `host` on the machine that SSH reaches by
# that name, which needs python3 and the PEmicro server but no Rust toolchain and no gdb.
#
# Usage: bench-s32k3-eth.sh <pemicro-serial-number> <interface> [<host>]
set -euo pipefail
probe=${1:?the serial number of the PEmicro probe, as pegdbserver_console -showhardware lists it}
interface=${2:?the host interface on the network of the board, for example en0}
host=${3:-}
interface_address=192.168.77.1
out=target/s32k3
release=target/thumbv7em-none-eabihf/release
tasks=(supervisor console hello faults net)
remote=sophron-frdm-a-s32k358
# The time from the start of the system to the first save of the console, in milliseconds.
link_ms=10000
failures=0
mkdir -p "$out"

fail() {
  echo "bench-s32k3-eth: FAIL $*" >&2
  failures=$((failures + 1))
}

# Runs a command on the machine of the probe and of the interface.
there() {
  if [[ -z $host ]]; then
    (cd "$out" && "$@")
  else
    ssh "$host" "cd $remote && $(printf '%q ' "$@")"
  fi
}
# Runs one session of the debug commands of standard input, and writes its output to the file that the
# first argument names. The second argument names a file that the session saves, which the function
# copies back into $out. pemicro_session.py gives the commands.
session() {
  there python3 pemicro_session.py "$probe" > "$1" 2>&1 || return 1
  if [[ -n $host && -n ${2:-} ]]; then scp -q "$host:$remote/$2" "$out/$2"; fi
}

# The address of the board, from the network table of the manifest (DEMO-S32K3-008).
network=$(awk -F'"' '/^\[network\]/ {inside = 1} inside && /^address =/ {print $2; exit}' \
  demos/s32k3/manifest.toml)
board=${network%/*}

echo "--- the host interface"
if ! there ifconfig "$interface" 2>/dev/null | grep -q "inet $interface_address netmask 0xffffff00"; then
  if ! there ip -4 address show "$interface" 2>/dev/null | grep -q "inet $interface_address/24"; then
    echo "bench-s32k3-eth: $interface does not have the address $interface_address/24." >&2
    echo "The how-to guide 'Connect the FRDM-A-S32K358 to Ethernet' gives the command." >&2
    exit 1
  fi
fi
echo "$interface has $interface_address/24; the board has $network"

./scripts/check-s32k3-images.sh > "$out/check.log"
python3 scripts/flash_image.py 0x00400000 0x007D4000 "$out/release.srec" \
  "$release/kernel-frdm-a-s32k358" "${tasks[@]/#/$release/}" > /dev/null
if [[ -z $host ]]; then
  cp scripts/pemicro_session.py scripts/udp_echo_check.py "$out/"
else
  ssh "$host" "rm -rf $remote && mkdir -p $remote"
  scp -q "$out/release.srec" scripts/pemicro_session.py scripts/udp_echo_check.py "$host:$remote/"
fi

symbol_span() { rust-nm -S "$1" | awk -v name="$2" '$4 == name {print "0x" $1, "0x" $2}'; }
read -r rtt rtt_bytes < <(symbol_span "$release/console" _SEGGER_RTT)
[[ -n $rtt ]] || { echo "bench-s32k3-eth: the console task holds no _SEGGER_RTT" >&2; exit 1; }

# The registers of the GMAC that the session reads after the traffic: MAC_Configuration,
# MAC_RxQ_Ctrl0, MMC_Rx_Interrupt_Mask, MMC_Tx_Interrupt_Mask, MTL_TxQ0_Operation_Mode,
# MTL_RxQ0_Operation_Mode, DMA_SysBus_Mode and DMA_CH0_Status.
gmac=0x40484000
offsets=(0x000 0x0A0 0x70C 0x710 0xD00 0xD30 0x1004 0x1160)
names=(MAC_Configuration MAC_RxQ_Ctrl0 MMC_Rx_Interrupt_Mask MMC_Tx_Interrupt_Mask
  MTL_TxQ0_Operation_Mode MTL_RxQ0_Operation_Mode DMA_SysBus_Mode DMA_CH0_Status)

echo "--- the console (DEMO-S32K3-011, DEMO-S32K3-012)"
rm -f "$out/console-link.bin" "$out/console-traffic.bin"
printf 'program release.srec\nconnect\ngo\nsleep %d\nhalt\nsave console-link.bin %s %s\ndetach\n' \
  "$link_ms" "$rtt" "$rtt_bytes" | session "$out/session-link.log" console-link.bin \
  || { cat "$out/session-link.log"; fail "the debug session failed"; }
if [[ -s $out/console-link.bin ]]; then
  python3 scripts/s32k3_console.py "$out/console-link.bin" \
    "net: MAC " ", $network from the manifest, PHY KSZ8091" \
    "net: link up, 100 Mbit/s, full duplex" || fail "the console does not show the start and the link"
else
  fail "the session saved no console after the start"
fi

echo "--- ICMP echo (DEMO-S32K3-009)"
if [[ "$(there uname)" == "Darwin" ]]; then
  ping_bound=(-b "$interface" -W 1000)
else
  ping_bound=(-I "$interface" -W 1)
fi
# The board learns the hardware address of the host only from an ARP packet, and drops the reply to
# an echo request from a host that it does not know. The host keeps the address of the board across
# the reset, so it sends the first request with no ARP request. One request with no check gives the
# board the address of the host (DEMO-S32K3-009, DEMO-S32K3-013).
there ping -c 1 "${ping_bound[@]}" "$board" > /dev/null 2>&1 || true
if there ping -c 20 -i 0.2 "${ping_bound[@]}" "$board" > "$out/ping-eth.txt" 2>&1; then
  tail -2 "$out/ping-eth.txt"
  grep -qE " 0(\.0)?% packet loss" "$out/ping-eth.txt" || fail "an ICMP echo request has no reply"
else
  cat "$out/ping-eth.txt"
  fail "an ICMP echo request has no reply"
fi

echo "--- UDP echo on port 7 (DEMO-S32K3-010)"
there python3 udp_echo_check.py "$interface" "$board" 100 || fail "a UDP reply is missing or differs"

echo "--- the console after the traffic"
log="$out/session-traffic.log"
{
  echo attach
  echo "save console-traffic.bin $rtt $rtt_bytes"
  for offset in "${offsets[@]}"; do printf 'read32 0x%08X\n' $((gmac + offset)); done
  echo detach
} | session "$log" console-traffic.bin || { cat "$log"; fail "the debug session failed"; }
if [[ -s $out/console-traffic.bin ]]; then
  python3 scripts/s32k3_console.py "$out/console-traffic.bin" > "$out/console-traffic.txt" || true
  grep "^net:" "$out/console-traffic.txt" || true
  if grep -qE "^net: (fatal|the MAC|the PHY|no |the UDP|the manifest)" "$out/console-traffic.txt"; then
    fail "the network task reported a failure"
  fi
else
  fail "the session saved no console after the traffic"
fi

echo "--- the registers of the GMAC (SPH-DRV-EQOS-012, SPH-DRV-EQOS-013, SPH-DRV-EQOS-015)"
for index in "${!offsets[@]}"; do
  address=$(printf %08X $((gmac + offsets[index])))
  value=$(awk -v a="$address" '$1 == a {print $3; exit}' "$log")
  echo "${names[index]} 0x${value:-unread}"
done

if (( failures > 0 )); then
  echo "bench-s32k3-eth: $failures checks failed" >&2
  exit 1
fi
echo "bench-s32k3-eth: each check passed"
