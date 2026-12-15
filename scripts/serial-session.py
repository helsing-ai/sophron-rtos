# @relation(DEMO-RP2350-008, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Runs the serial session of the compound USB demonstration (DEMO-RP2350-008).

It opens the serial port of the device, sends each command of the session, and checks the text that
comes back: the shell of core 1 answers, the server of core 0 replies to an accepted command,
refuses a forbidden one, and the log text of core 0 arrives. It prints the text, and exits with 1 when
an expectation is not met.

Usage: serial-session.py <port> [shell-fault]
"""

import sys
import time

import serial

# Each command, and the text that its answer holds. The reply of core 0 reaches the host as a line of
# the log of core 0, which names the sequence number of the command. The supervisor is task 0 of core 0, a safety
# task, so a restart of it is forbidden (reason 4). Code 9 is no command (reason 2). Task 3 is the
# usb task, a QM task, so its state is given.
SESSION = [
    (b"help", b"commands:"),
    (b"ping", b"core0: done, values 0 0 (command 1)"),
    (b"uptime", b"(command 2)"),
    (b"state 3", b"core0: done, values 0 0 (command 3)"),
    (b"restart 0", b"core0: refused, reason 4, values 0 0 (command 4)"),
    (b"raw 9 0", b"core0: refused, reason 2, values 0 0 (command 5)"),
    (b"stats", b"core1: lines"),
]


# The time for which the session sends nothing and expects the log text of core 0 each second.
QUIET_SECONDS = 4


def read_for(port, seconds):
    """Reads what arrives within `seconds`."""
    end = time.monotonic() + seconds
    text = b""
    while time.monotonic() < end:
        text += port.read(256)
    return text


def flat(text):
    """Gives the text without line endings: a reply of core 0 can arrive between the echo of the
    shell and the end of its line."""
    return text.replace(b"\r", b"").replace(b"\n", b"")


def read_until(port, log, expected, seconds):
    """Reads until `expected` is in the log, or `seconds` pass. Gives the log and whether it came."""
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        log += port.read(256)
        if expected in flat(log):
            return log, True
    return log, False


def main():
    """Runs the session and checks each answer."""
    device = sys.argv[1]
    shell_fault = len(sys.argv) > 2 and sys.argv[2] == "shell-fault"
    failures = []
    with serial.Serial(device, 115200, timeout=0.1) as port:
        log = read_for(port, 3.0)
        port.write(b"\r")
        read_for(port, 0.5)
        for command, expected in SESSION:
            port.write(command + b"\r")
            log, came = read_until(port, log, expected, 5.0)
            if not came:
                failures.append(f"`{command.decode()}` gives no `{expected.decode()}`")
        if shell_fault:
            # The shell faults at each tenth line; the warden restarts it, and the device stays up.
            for _ in range(5):
                port.write(b"ping\r")
                log += read_for(port, 0.6)
            log += read_for(port, 3.0)
            before = len(log)
            port.write(b"ping\r")
            log, _ = read_until(port, log, b"zz-never", 4.0)
            if b"core0: done" not in flat(log[before:]):
                failures.append("the restarted shell does not answer")
            if b"shell ready" not in log.split(b"stats", 1)[-1]:
                failures.append("the shell did not start again after its fault")
        # The host sends nothing for some seconds: the log text of core 0 still arrives, one line
        # each second, with no other event to wake the usb task.
        quiet = read_for(port, QUIET_SECONDS)
        log += quiet
    if quiet.count(b"core0: up ") < QUIET_SECONDS - 1:
        failures.append("the log text of core 0 does not arrive while the host is quiet")
    sys.stdout.write(log.decode(errors="replace"))
    for failure in failures:
        print(f"serial-session: {failure}", file=sys.stderr)
    sys.exit(1 if failures else 0)


main()
