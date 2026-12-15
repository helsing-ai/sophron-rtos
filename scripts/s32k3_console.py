# @relation(DEMO-S32K3-002, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Reads the console of the FRDM-A-S32K358 from a copy of its RTT control block (DEMO-S32K3-002).

The console task holds the RTT control block `_SEGGER_RTT` and the storage of its up-buffer
(SPH-LIB-RTT-003). The bench recipe saves the bytes of the symbol through the debug port. This
script reads the text between the read offset and the write offset, prints it, and exits with
status 1 when the block has no identifier, or when the text does not show each expected line in
the order that the arguments give.

Usage: s32k3_console.py <saved control block> [<expected line> ...]
"""

import struct
import sys

ID = b"SEGGER RTT\0\0\0\0\0\0"
# The control block: the identifier, the up and down counts, then the descriptor of the up-buffer
# (name, storage, size, write offset, read offset, flags) and the storage, in 32-bit words.
DESCRIPTOR = 24
STORAGE = DESCRIPTOR + 24


class ConsoleError(Exception):
    """The saved bytes are not a started RTT control block."""


def console_text(block: bytes) -> str:
    """Gives the text of the up-buffer of a saved control block."""
    if block[:16] != ID:
        raise ConsoleError("the block has no RTT identifier: the console task did not start it")
    size, write, read = struct.unpack_from("<III", block, DESCRIPTOR + 8)
    storage = block[STORAGE : STORAGE + size]
    if len(storage) != size or write >= size or read >= size:
        raise ConsoleError(f"the descriptor is not valid: size {size}, write {write}, read {read}")
    data = storage[read:write] if read <= write else storage[read:] + storage[:write]
    return data.decode("ascii", errors="replace").replace("\r", "")


def missing_lines(text: str, expected: list[str]) -> list[str]:
    """Gives each expected line that the text lacks after the line that precedes it."""
    problems = []
    position = 0
    for line in expected:
        found = text.find(line, position)
        if found < 0:
            problems.append(line)
        else:
            position = found + len(line)
    return problems


def main(arguments: list[str]) -> int:
    path, *expected = arguments
    with open(path, "rb") as file:
        block = file.read()
    try:
        text = console_text(block)
    except ConsoleError as error:
        print(f"s32k3_console: {error}", file=sys.stderr)
        return 1
    print(text, end="" if text.endswith("\n") else "\n")
    problems = missing_lines(text, expected)
    for line in problems:
        print(f"s32k3_console: the console does not show `{line}` in order", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
