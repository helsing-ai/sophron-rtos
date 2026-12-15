# @relation(DEMO-U5-IOT-009, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the decisions of the I2C bring-up bench of the B-U585I-IOT02A."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import u5_i2c_bench  # noqa: E402

START = "console: I2C bring-up on the B-U585I-IOT02A"


def console(*lines: str) -> str:
    """Gives a console text with the start line and `lines`."""
    return "\n".join([START, *lines]) + "\n"


class Scan(unittest.TestCase):
    """@relation(DEMO-U5-IOT-009, scope=class, role=Verifies)"""

    def test_each_declared_device_found_passes(self):
        text = console(
            "scan: found 0x10",
            "scan: found 0x1e",
            "scan: found 0x5d",
            "scan: found 0x5f",
            "scan: found 0x6b",
            "scan: unexpected 0x10",
            "scan: done",
        )
        self.assertEqual(u5_i2c_bench.scan_failures(text), [])

    def test_a_missing_device_fails(self):
        text = console("scan: found 0x1e", "scan: missing 0x5f", "scan: done")
        self.assertEqual(u5_i2c_bench.scan_failures(text), ["the declared device at 0x5f did not acknowledge"])

    def test_a_scan_that_does_not_end_fails(self):
        self.assertEqual(u5_i2c_bench.scan_failures(console("scan: found 0x1e")), ["the scan did not end"])

    def test_the_output_before_the_reset_is_not_counted(self):
        before = "scan: missing 0x5f\nscan: done\n"
        self.assertEqual(u5_i2c_bench.scan_failures(before + console("scan: done")), [])

    def test_the_unexpected_devices_are_listed_for_the_report(self):
        text = console("scan: unexpected 0x10", "scan: unexpected 0x56", "scan: done")
        self.assertEqual(u5_i2c_bench.unexpected(text), ["0x10", "0x56"])


if __name__ == "__main__":
    unittest.main()
