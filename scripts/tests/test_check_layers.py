# @relation(SPH-PROC-033, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the layer check. Each test gives the check a small metadata fixture, so that it needs no
cargo run. Run them with `python3 -m unittest discover -s scripts/tests`.
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from check_layers import check  # noqa: E402

ROOT = "/repo"


def package(name: str, folder: str, layer: str | None, dependencies=()) -> dict:
    helsing = {} if layer is None else {"layer": layer}
    return {
        "name": name,
        "manifest_path": f"{ROOT}/{folder}/Cargo.toml",
        "metadata": {"helsing": helsing},
        "dependencies": [{"name": target, "kind": kind} for target, kind in dependencies],
    }


def metadata(*packages: dict) -> dict:
    return {"workspace_root": ROOT, "packages": list(packages)}


class CheckLayersTest(unittest.TestCase):
    def test_a_permitted_graph_passes(self) -> None:
        errors = check(
            metadata(
                package("kernel", "crates/kernel/kernel", "kernel", [("ha-lint", "build")]),
                package("ha-lint", "crates/tools/ha-lint", "tool"),
                package("chip", "crates/targets/chip/x", "chip", [("kernel", None)]),
                package("demo", "demos/x", "demonstration", [("chip", None), ("kernel", None)]),
            )
        )
        self.assertEqual(errors, [])

    def test_a_kernel_crate_may_not_depend_on_a_library(self) -> None:
        errors = check(
            metadata(
                package("kernel", "crates/kernel/kernel", "kernel", [("exfat", None)]),
                package("exfat", "crates/lib/exfat", "library"),
            )
        )
        self.assertEqual(errors, ["kernel (kernel) has a normal dependency on exfat (library)"])

    def test_a_chip_layer_may_not_depend_on_an_architecture_layer(self) -> None:
        errors = check(
            metadata(
                package("chip", "crates/targets/chip/x", "chip", [("arch", None)]),
                package("arch", "crates/targets/arch/x", "arch"),
            )
        )
        self.assertEqual(errors, ["chip (chip) has a normal dependency on arch (arch)"])

    def test_a_tool_is_a_build_dependency_only(self) -> None:
        errors = check(
            metadata(
                package("kernel", "crates/kernel/kernel", "kernel", [("ha-lint", None)]),
                package("ha-lint", "crates/tools/ha-lint", "tool"),
            )
        )
        self.assertEqual(errors, ["kernel (kernel) has a normal dependency on ha-lint (tool)"])

    def test_a_dev_dependency_is_free(self) -> None:
        errors = check(
            metadata(
                package("io", "crates/lib/io", "library", [("host", "dev")]),
                package("host", "crates/host", "host"),
            )
        )
        self.assertEqual(errors, [])

    def test_a_crate_without_a_layer_is_refused(self) -> None:
        errors = check(metadata(package("x", "crates/lib/x", None)))
        self.assertEqual(len(errors), 1)
        self.assertIn("no known layer", errors[0])

    def test_a_crate_in_the_folder_of_another_layer_is_refused(self) -> None:
        errors = check(metadata(package("x", "crates/lib/x", "driver")))
        self.assertEqual(errors, ["x: layer driver is not in the folder crates/lib/x"])


if __name__ == "__main__":
    unittest.main()
