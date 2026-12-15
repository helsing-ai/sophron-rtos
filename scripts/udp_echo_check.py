# @relation(DEMO-NUCLEO-H7-013, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Sends UDP datagrams to the echo port of a board, and checks each reply (DEMO-NUCLEO-H7-010).

The script binds its socket to the host interface that the caller names, so that each datagram
goes over the direct link and reaches no other network. It sends datagrams of sizes from 1 to 1472
bytes, the largest UDP payload of one Ethernet frame. Each datagram holds a pattern of its index,
so that a reply to another datagram does not match. It exits with status 1 when a reply is missing,
late or differs, and prints the round-trip times.

Usage: udp_echo_check.py <interface> <address> <count>
"""

import socket
import statistics
import sys
import time

PORT = 7
LARGEST = 1472
TIMEOUT_S = 1.0


def sizes(count: int) -> list[int]:
    """Gives `count` sizes from 1 to the largest UDP payload, with both ends."""
    if count == 1:
        return [LARGEST]
    return [1 + (LARGEST - 1) * index // (count - 1) for index in range(count)]


def payload(index: int, size: int) -> bytes:
    """Gives the bytes of datagram `index`: its index, then a pattern that depends on it."""
    head = index.to_bytes(2, "big")
    body = bytes((index * 7 + offset) & 0xFF for offset in range(max(size - 2, 0)))
    return (head + body)[:size]


def bind_to_interface(sock: socket.socket, interface: str) -> None:
    """Sends each datagram of `sock` out of `interface` only."""
    index = socket.if_nametoindex(interface)
    if sys.platform == "darwin":
        ip_boundif = 25
        sock.setsockopt(socket.IPPROTO_IP, ip_boundif, index)
        return
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, interface.encode())


def main(arguments: list[str]) -> int:
    interface, address, count = arguments[0], arguments[1], int(arguments[2])
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    bind_to_interface(sock, interface)
    sock.settimeout(TIMEOUT_S)
    failures = 0
    times = []
    for index, size in enumerate(sizes(count)):
        sent = payload(index, size)
        start = time.monotonic()
        sock.sendto(sent, (address, PORT))
        try:
            received, source = sock.recvfrom(LARGEST + 1)
        except TimeoutError:
            print(f"udp_echo_check: no reply to datagram {index} of {size} bytes", file=sys.stderr)
            failures += 1
            continue
        times.append((time.monotonic() - start) * 1000)
        if received != sent or source[0] != address:
            print(f"udp_echo_check: the reply to datagram {index} of {size} bytes differs", file=sys.stderr)
            failures += 1
    replies = len(times)
    if times:
        print(
            f"udp_echo_check: {replies} of {count} replies match; round trip min "
            f"{min(times):.3f} ms, median {statistics.median(times):.3f} ms, max {max(times):.3f} ms"
        )
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
