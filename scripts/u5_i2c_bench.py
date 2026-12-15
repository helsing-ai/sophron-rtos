# @relation(DEMO-U5-IOT-009, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""The I2C bring-up bench of the B-U585I-IOT02A (DEMO-U5-IOT-009).

It writes the I2C bring-up system to the board through the on-board STLINK-V3E, reads the console,
and fails when a device of the board declaration did not acknowledge. It reports the devices that
acknowledged and are not declared, and does not fail on them: a pin controls some of them.

It runs where the probe is, and imports the probe and console helpers of `u5_bench.py`, which the
bench script copies beside it.

Usage: u5_i2c_bench.py <serial-number> <seconds> <image.hex>
"""

import sys

START = "console: I2C bring-up on the B-U585I-IOT02A"
MISSING = "scan: missing "
UNEXPECTED = "scan: unexpected "
DONE = "scan: done"


def last_run(text: str) -> str:
    """Gives the text from the last start line: the text before it is the output of the run before
    the reset."""
    start = text.rfind(START)
    if start < 0:
        return text
    return text[start:]


def scan_failures(text: str) -> list[str]:
    """Gives a failure for each declared device that did not acknowledge, and for a scan that did not
    end."""
    run = last_run(text).splitlines()
    failures = [f"the declared device at {line[len(MISSING):]} did not acknowledge" for line in run if line.startswith(MISSING)]
    if DONE not in run:
        failures.append("the scan did not end")
    return failures


def unexpected(text: str) -> list[str]:
    """Gives each address that acknowledged and is not declared."""
    return [line[len(UNEXPECTED):] for line in last_run(text).splitlines() if line.startswith(UNEXPECTED)]


def main(arguments: list[str]) -> int:
    import u5_bench

    serial, seconds, image = arguments
    u5_bench.flash(serial, image)
    text = u5_bench.read_console(serial, float(seconds))
    print(text)
    for address in unexpected(text):
        print(f"u5_i2c_bench: a device that the board does not declare acknowledged at {address}")
    failures = scan_failures(text)
    for failure in failures:
        print(f"u5_i2c_bench: FAIL {failure}", file=sys.stderr)
    if failures:
        return 1
    print("u5_i2c_bench: each declared device acknowledged")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
