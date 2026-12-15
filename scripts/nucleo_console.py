# @relation(DEMO-NUCLEO-H7-002, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Reads the console of the NUCLEO-H753ZI on the virtual COM port of the ST-LINK (DEMO-NUCLEO-H7-002).

The script finds the serial port by the USB serial number of the ST-LINK, so that it never opens the
port of another probe. It reads for a number of seconds, prints each line, and exits with status 1
when the console does not show each line that the arguments name. With `--ready`, it creates the
file when the port is open: a caller that resets the board after that loses no line.

Usage: nucleo_console.py [--ready <file>] <serial-number> <seconds> [<expected line> ...]
"""

import sys
import time
from pathlib import Path

import serial
from serial.tools import list_ports

BAUD = 115200


def find_port(serial_number: str) -> str:
    """Gives the device of the serial port whose USB serial number is `serial_number`."""
    for port in list_ports.comports():
        if port.serial_number == serial_number:
            return port.device
    raise SystemExit(f"nucleo_console: no serial port of the ST-LINK {serial_number}")


def missing_lines(text: str, expected: list[str]) -> list[str]:
    """Gives each expected line that the console text does not hold."""
    return [line for line in expected if line not in text]


def main(arguments: list[str]) -> int:
    ready = None
    if arguments[:1] == ["--ready"]:
        ready, arguments = arguments[1], arguments[2:]
    serial_number, seconds, *expected = arguments
    device = find_port(serial_number)
    received = bytearray()
    with serial.Serial(device, BAUD, timeout=0.2) as port:
        if ready is not None:
            Path(ready).touch()
        end = time.monotonic() + float(seconds)
        while time.monotonic() < end:
            received += port.read(256)
    text = received.decode("ascii", errors="replace").replace("\r", "")
    print(text, end="" if text.endswith("\n") else "\n")
    missing = missing_lines(text, expected)
    for line in missing:
        print(f"nucleo_console: the console does not show `{line}`", file=sys.stderr)
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
