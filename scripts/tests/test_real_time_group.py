# @relation(SPH-PROC-065, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests that the nextest configuration runs the real-time tests alone. Run them with
`python3 -m unittest discover -s scripts/tests`.

The tests read `cargo metadata`, which builds nothing, so they stay cheap in the quick check."""

import json
import subprocess
import tomllib
import unittest
from pathlib import Path

TOP = Path(__file__).resolve().parent.parent.parent
INTERNAL = TOP / "internal"
HOST = "hs-sophron-host"
ROOT_FILTER = "(rdeps(hs-sophron-host) & (kind(test) | kind(bin))) | (package(hs-sophron-cell) & binary(ring))"


def real_time_override(workspace: Path) -> dict:
    """Gives the one override of the default profile that puts tests in the real-time group."""
    config = tomllib.loads((workspace / ".config" / "nextest.toml").read_text())
    overrides = [entry for entry in config["profile"]["default"]["overrides"]
                 if entry.get("test-group") == "real-time"]
    if len(overrides) != 1:
        raise AssertionError(f"one override puts tests in the real-time group, not {len(overrides)}")
    if config["test-groups"]["real-time"]["max-threads"] != 1:
        raise AssertionError("the real-time group runs one test at a time")
    return overrides[0]


def host_dependants(workspace: Path) -> set[str]:
    """Gives each package of `workspace` that depends on the host port directly, in any dependency
    kind."""
    listed = subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
                            cwd=workspace, check=True, capture_output=True, text=True)
    packages = json.loads(listed.stdout)["packages"]
    return {package["name"] for package in packages
            if any(dependency["name"] == HOST for dependency in package["dependencies"])}


class RealTimeGroup(unittest.TestCase):
    def test_each_real_time_test_of_the_root_workspace_runs_alone(self) -> None:
        override = real_time_override(TOP)
        self.assertEqual(override["threads-required"], "num-test-threads")
        # rdeps takes each package that depends on the host port, now and later, and kind(bin)
        # takes the unit tests of a demonstration binary.
        self.assertEqual(override["filter"], ROOT_FILTER)

    def test_each_internal_host_port_package_runs_alone(self) -> None:
        if not INTERNAL.is_dir():
            self.skipTest("the tree holds no internal workspace")
        override = real_time_override(INTERNAL)
        self.assertEqual(override["threads-required"], "num-test-threads")
        # The host port is not a member of the internal workspace, so nextest cannot evaluate
        # rdeps there, and the filter names each package. A package that it forgets fails here.
        named = {term.strip().removeprefix("package(").removesuffix(")")
                 for term in override["filter"].split("|")}
        dependants = host_dependants(INTERNAL)
        self.assertTrue(dependants, "the internal workspace holds a host-port demonstration")
        self.assertEqual(named, dependants)


if __name__ == "__main__":
    unittest.main()
