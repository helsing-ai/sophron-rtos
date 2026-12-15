# @relation(SPH-PROC-020, SPH-PROC-023, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Compares the compiler that runs with the registered compiler (SPH-PROC-023).

The pin in rust-toolchain.toml states the intent. It does not stop an environment that supplies a
different compiler. This script reads `rustc -Vv` and fails when a registered field differs. The
file can name more than one host, so that each supported development host runs the check.
"""

import subprocess
import sys
import tomllib

REGISTER = ".config/registered-compiler.toml"
FIELDS = ("release", "commit-hash", "host")


def registered_fields(text: str) -> dict[str, list[str]]:
    """Gives the permitted values of each field of the registered compiler."""
    values = tomllib.loads(text)
    fields = {}
    for name in FIELDS:
        if name not in values:
            raise SystemExit(f"{REGISTER}: no registered value for `{name}`")
        value = values[name]
        fields[name] = value if isinstance(value, list) else [value]
    return fields


def running_fields(output: str) -> dict[str, str]:
    """Gives each field of the `rustc -Vv` output."""
    fields = {}
    for line in output.splitlines():
        name, separator, value = line.partition(": ")
        if separator:
            fields[name.strip()] = value.strip()
    return fields


def main() -> int:
    with open(REGISTER, encoding="utf-8") as register:
        expected = registered_fields(register.read())
    output = subprocess.run(["rustc", "-Vv"], check=True, capture_output=True, text=True).stdout
    actual = running_fields(output)
    differences = [name for name in FIELDS if actual.get(name) not in expected[name]]
    for name in differences:
        names = " or ".join(repr(value) for value in expected[name])
        print(f"toolchain: {name} is {actual.get(name)!r}, the register names {names}")
    if differences:
        return 1
    print(f"toolchain: rustc {actual['release']} ({actual['commit-hash'][:9]}) on {actual['host']} as registered")
    return 0


if __name__ == "__main__":
    sys.exit(main())
