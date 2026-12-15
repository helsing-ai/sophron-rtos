# @relation(DEMO-S32K3-002, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the console check of the FRDM-A-S32K358 bench."""

import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import s32k3_console  # noqa: E402


def block(storage: bytes, write: int, read: int = 0, ident: bytes = s32k3_console.ID) -> bytes:
    """Gives a saved control block with one up-buffer over `storage`."""
    header = ident + struct.pack("<II", 1, 0)
    descriptor = struct.pack("<IIIIII", 0x20400000, 0x20404830, len(storage), write, read, 1)
    return header + descriptor + storage


class ConsoleText(unittest.TestCase):
    """@relation(DEMO-S32K3-002, scope=class, role=Verifies)"""

    def test_the_text_is_between_the_read_and_the_write_offsets(self):
        self.assertEqual(s32k3_console.console_text(block(b"hello\n\0\0", 6)), "hello\n")

    def test_the_text_wraps_at_the_end_of_the_storage(self):
        self.assertEqual(s32k3_console.console_text(block(b"cd\0\0\0\0ab", 2, 6)), "abcd")

    def test_a_block_with_no_identifier_is_refused(self):
        with self.assertRaises(s32k3_console.ConsoleError):
            s32k3_console.console_text(block(b"text", 2, ident=b"\xef\xbe\xad\xde" * 4))

    def test_an_offset_outside_the_storage_is_refused(self):
        with self.assertRaises(s32k3_console.ConsoleError):
            s32k3_console.console_text(block(b"text", 4))


class MissingLines(unittest.TestCase):
    """@relation(DEMO-S32K3-002, scope=class, role=Verifies)"""

    def test_lines_in_order_are_found(self):
        text = "hello: a\nfaults: one\nfaults: two\n"
        self.assertEqual(s32k3_console.missing_lines(text, ["hello: a", "faults: one", "faults: two"]), [])

    def test_a_line_out_of_order_is_missing(self):
        text = "faults: two\nfaults: one\n"
        self.assertEqual(s32k3_console.missing_lines(text, ["faults: one", "faults: two"]), ["faults: two"])

    def test_an_absent_line_is_missing(self):
        self.assertEqual(s32k3_console.missing_lines("hello\n", ["hello", "done"]), ["done"])


if __name__ == "__main__":
    unittest.main()
