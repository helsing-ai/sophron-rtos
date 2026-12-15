# @relation(SPH-PROC-064, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the list of checks that the test record writes for a recipe, of the split of the full
check into the quick check and the slow checks, and of the split of the full check into the parts
that CI runs. Run them with `python3 -m unittest discover -s scripts/tests`."""

import json
import re
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(SCRIPTS))

import test_record  # noqa: E402

# The parts of the full check, in the order that `check-code` lists them.
PARTS = ["check-build", "check-systems", "check-docs"]


def recipe(dependencies: list[str], body: bool) -> dict:
    return {"dependencies": [{"recipe": name} for name in dependencies], "body": [["x"]] if body else []}


class ChecksOf(unittest.TestCase):
    def test_a_check_recipe_that_lists_recipes_gives_its_checks_in_its_place(self) -> None:
        recipes = {
            "check-code": recipe(["check-quick", "slow"], True),
            "check-quick": recipe(["lint", "demos-quick"], False),
            "demos-quick": recipe(["demo-a"], False),
            "lint": recipe([], True),
            "slow": recipe([], True),
            "demo-a": recipe([], True),
        }
        self.assertEqual(test_record.checks_of(recipes, "check-code"), ["lint", "demos-quick", "slow"])

    def test_a_part_that_records_its_checks_gives_its_checks_in_its_place(self) -> None:
        recipes = {
            "check-code": recipe(["check-build", "check-docs"], False),
            "check-build": recipe(["lint"], True),
            "check-docs": recipe(["docs"], True),
            "lint": recipe([], True),
            "docs": recipe([], True),
        }
        self.assertEqual(test_record.checks_of(recipes, "check-code"), ["lint", "docs"])

    def test_a_check_recipe_that_lists_no_recipe_is_one_check(self) -> None:
        recipes = {
            "check": recipe(["check-code", "check-arch"], False),
            "check-code": recipe(["lint"], False),
            "check-arch": recipe([], True),
            "lint": recipe([], True),
        }
        self.assertEqual(test_record.checks_of(recipes, "check"), ["lint", "check-arch"])

    def test_a_check_is_named_once(self) -> None:
        recipes = {
            "check-code": recipe(["check-quick", "lint"], True),
            "check-quick": recipe(["lint"], False),
            "lint": recipe([], True),
        }
        self.assertEqual(test_record.checks_of(recipes, "check-code"), ["lint"])


class Justfile(unittest.TestCase):
    """The split of the full check in the justfile of the repository (SPH-PROC-064)."""

    @classmethod
    def setUpClass(cls) -> None:
        dump = subprocess.run(
            ["just", "--justfile", str(SCRIPTS.parent / "justfile"), "--dump", "--dump-format", "json"],
            check=True,
            capture_output=True,
            text=True,
        ).stdout
        cls.recipes = json.loads(dump)["recipes"]

    def test_the_full_check_holds_each_check_of_the_quick_check(self) -> None:
        full = test_record.checks_of(self.recipes, "check-code")
        quick = test_record.checks_of(self.recipes, "check-quick")
        self.assertEqual([check for check in quick if check not in full], [])

    def test_the_quick_check_runs_no_emulator_no_capacity_and_no_export(self) -> None:
        quick = test_record.checks_of(self.recipes, "check-quick")
        for slow in ["capacities", "demos", "demo-qemu", "demo-model-task", "gdb-proxy",
                     "internal-systems-check", "perf-qemu-check", "docs"]:
            self.assertNotIn(slow, quick)
        full = test_record.checks_of(self.recipes, "check-code")
        for slow in ["capacities", "demos", "internal-systems-check", "docs"]:
            self.assertIn(slow, full)

    def test_each_part_of_the_full_check_records_its_checks(self) -> None:
        for part in PARTS:
            with self.subTest(part):
                self.assertEqual(
                    self.recipes[part]["body"],
                    [[f"python3 scripts/test_record.py --checks {part}"]],
                    f"{part} writes the record of its checks as its last step",
                )

    def test_the_full_check_is_its_parts(self) -> None:
        dependencies = [dependency["recipe"] for dependency in self.recipes["check-code"]["dependencies"]]
        self.assertEqual(dependencies, PARTS)
        self.assertEqual(self.recipes["check-code"]["body"], [], "the parts write the records")


class Pipeline(unittest.TestCase):
    """CI runs each part of the full check in a job of its own (SPH-PROC-064)."""

    def test_the_check_job_runs_each_part_of_the_full_check(self) -> None:
        path = SCRIPTS.parent / ".gitlab-ci.yml"
        if not path.exists():
            self.skipTest("the tree holds no pipeline")
        pipeline = path.read_text()
        matrix = re.search(r"^\s*- CHECK: \[([^\]]*)\]$", pipeline, re.MULTILINE)
        self.assertIsNotNone(matrix, "the check job has a matrix of the parts")
        self.assertEqual([part.strip() for part in matrix.group(1).split(",")], PARTS)


if __name__ == "__main__":
    unittest.main()
