# @relation(SPH-PROC-011, SPH-PROC-013, SPH-PROC-023, SPH-PROC-061, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the process scripts: the coverage summary and the compiler check.

Each test runs the script on a fixture in a temporary directory, so that it needs no compiler run
and no coverage run. Run them with `python3 -m unittest discover -s scripts/tests`.
"""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent


def report(files: list[tuple[str, dict[str, tuple[int, int]]]]) -> dict:
    """Gives an llvm-cov JSON export with a summary for each file."""
    entries = []
    for name, metrics in files:
        summary = {metric: {"covered": covered, "count": count} for metric, (covered, count) in metrics.items()}
        entries.append({"filename": name, "summary": summary})
    return {"data": [{"files": entries}]}


def full(covered: int, count: int) -> dict[str, tuple[int, int]]:
    return {metric: (covered, count) for metric in ("functions", "regions", "branches", "mcdc")}


def run_summary(data: dict) -> subprocess.CompletedProcess:
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "coverage.json"
        path.write_text(json.dumps(data), encoding="utf-8")
        return subprocess.run(
            [sys.executable, str(SCRIPTS / "coverage_summary.py"), str(path)],
            capture_output=True,
            text=True,
            check=False,
        )


class CoverageSummary(unittest.TestCase):
    """The coverage summary fails below a threshold and names its metrics and its exclusions."""

    def test_figures_above_the_thresholds_pass(self) -> None:
        result = run_summary(report([("/w/crates/kernel/src/kernel.rs", full(95, 100))]))
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn("total mcdc", result.stdout)

    def test_a_figure_below_its_threshold_fails(self) -> None:
        metrics = full(95, 100)
        metrics["mcdc"] = (10, 100)
        result = run_summary(report([("/w/crates/kernel/src/kernel.rs", metrics)]))
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("BELOW 75.0%", result.stdout)

    def test_each_figure_names_its_metric(self) -> None:
        result = run_summary(report([("/w/crates/cell/src/lib.rs", full(9, 10))]))
        self.assertIn("functions = entry points, regions = statements", result.stdout)
        for metric in ("functions", "regions", "branches", "mcdc"):
            self.assertIn(f"total {metric}", result.stdout)

    def test_excluded_verification_files_are_named_and_not_counted(self) -> None:
        result = run_summary(
            report(
                [
                    ("/w/crates/kernel/src/kernel.rs", full(95, 100)),
                    ("/w/crates/kernel/src/proofs.rs", full(0, 100)),
                    ("/w/crates/kernel/tests/period.rs", full(0, 100)),
                ]
            )
        )
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn("  kernel/src/proofs.rs", result.stdout)
        self.assertIn("  kernel/tests/period.rs", result.stdout)
        self.assertIn("(95/100)", result.stdout)

    def test_each_crate_has_its_own_line_at_any_depth(self) -> None:
        result = run_summary(
            report(
                [
                    ("/w/crates/kernel/kernel/src/lib.rs", full(95, 100)),
                    ("/w/crates/kernel/task/src/words.rs", full(90, 100)),
                    ("/w/crates/drivers/st/stm32h7-spi/src/lib.rs", full(99, 100)),
                ]
            )
        )
        self.assertEqual(result.returncode, 0, result.stdout)
        lines = result.stdout.splitlines()
        for crate, figure in (("kernel/kernel", "(95/100)"), ("kernel/task", "(90/100)"),
                              ("drivers/st/stm32h7-spi", "(99/100)")):
            match [line for line in lines if line.startswith(crate + " ")]:
                case [line]:
                    self.assertIn(figure, line)
                case other:
                    self.fail(f"{crate}: expected one line, found {other}")


SOURCE = """fn pick(index: usize) -> u8 {
    let Some(value) = TABLE.get(index) else {
        return 0;
    };
    if at >= N {
        return 1;
    }
    if value > 9 {
        return 2;
    }
    let (Some(first), Some(second)) = (
        TABLE.get(0),
        TABLE.get(1),
    ) else {
        return 3;
    };
    *value
}
"""


def run_branches(branches: list[list[int]]) -> subprocess.CompletedProcess:
    """Runs the summary on one source file with the branch records of the llvm-cov export: line,
    column, end line, end column, true count, false count, and three fields the script ignores."""
    with tempfile.TemporaryDirectory() as directory:
        source = Path(directory) / "crates" / "kernel" / "kernel" / "src" / "pick.rs"
        source.parent.mkdir(parents=True)
        source.write_text(SOURCE, encoding="utf-8")
        data = report([(str(source), full(95, 100))])
        data["data"][0]["files"][0]["branches"] = branches
        path = Path(directory) / "coverage.json"
        path.write_text(json.dumps(data), encoding="utf-8")
        return subprocess.run(
            [sys.executable, str(SCRIPTS / "coverage_summary.py"), str(path)],
            capture_output=True,
            text=True,
            check=False,
        )


def branch(line: int, taken_true: int, taken_false: int) -> list[int]:
    return [line, 5, line, 20, taken_true, taken_false, 0, 0, 4]


class UncoveredBranches(unittest.TestCase):
    """Each uncovered branch is a guard or a gap, and each gap is named (SPH-PROC-061)."""

    def kernel_line(self, result: subprocess.CompletedProcess) -> str:
        match [line for line in result.stdout.splitlines() if line.startswith("kernel/kernel ")]:
            case [_, line]:
                return line
            case other:
                self.fail(f"expected a coverage line and a branch line, found {other}")

    def test_a_lookup_fallback_and_an_index_check_that_no_test_takes_are_guards(self) -> None:
        result = run_branches([branch(2, 5, 0), branch(5, 0, 5), branch(11, 5, 0)])
        self.assertEqual(result.returncode, 0, result.stdout)
        line = self.kernel_line(result)
        self.assertRegex(line, r"guards\s+3\s+gaps\s+0")
        self.assertNotIn("  gap ", result.stdout)

    def test_a_guard_whose_main_path_no_test_takes_is_a_gap(self) -> None:
        result = run_branches([branch(2, 0, 5), branch(5, 5, 0)])
        self.assertRegex(self.kernel_line(result), r"guards\s+0\s+gaps\s+2")
        self.assertIn("gap kernel/kernel/src/pick.rs:2", result.stdout)
        self.assertIn("gap kernel/kernel/src/pick.rs:5", result.stdout)

    def test_any_other_uncovered_branch_is_a_gap_named_by_file_and_line(self) -> None:
        result = run_branches([branch(8, 5, 0)])
        self.assertRegex(self.kernel_line(result), r"guards\s+0\s+gaps\s+1")
        self.assertIn("gap kernel/kernel/src/pick.rs:8  if value > 9 {", result.stdout)

    def test_the_counts_of_each_generic_copy_are_added_before_the_class(self) -> None:
        result = run_branches([branch(8, 5, 0), branch(8, 0, 5)])
        self.assertNotIn("pick.rs:8", result.stdout)


REGISTER = """release = "1.96.0"
commit-hash = "ac68faa20aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
host = ["aarch64-apple-darwin", "aarch64-unknown-linux-gnu"]
"""


def run_toolchain(rustc_output: str) -> subprocess.CompletedProcess:
    """Runs the compiler check in a directory with the register fixture and a fake `rustc`."""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / ".config").mkdir()
        (root / ".config" / "registered-compiler.toml").write_text(REGISTER, encoding="utf-8")
        bin_dir = root / "bin"
        bin_dir.mkdir()
        rustc = bin_dir / "rustc"
        rustc.write_text(f"#!/bin/sh\ncat <<'END'\n{rustc_output}END\n", encoding="utf-8")
        rustc.chmod(0o755)
        environment = dict(os.environ, PATH=f"{bin_dir}{os.pathsep}{os.environ['PATH']}")
        return subprocess.run(
            [sys.executable, str(SCRIPTS / "check_toolchain.py")],
            cwd=root,
            env=environment,
            capture_output=True,
            text=True,
            check=False,
        )


RUSTC = """rustc 1.96.0 (ac68faa20 2026-05-25)
binary: rustc
commit-hash: ac68faa20aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
host: aarch64-apple-darwin
release: 1.96.0
"""


class CompilerCheck(unittest.TestCase):
    """The compiler check fails when a registered field differs."""

    def test_the_registered_compiler_passes(self) -> None:
        result = run_toolchain(RUSTC)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("as registered", result.stdout)

    def test_each_registered_host_passes(self) -> None:
        result = run_toolchain(RUSTC.replace("aarch64-apple-darwin", "aarch64-unknown-linux-gnu"))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_each_field_that_differs_fails(self) -> None:
        for field, value in (
            ("release", "1.97.0"),
            ("commit-hash", "0000000000000000000000000000000000000000"),
            ("host", "x86_64-unknown-linux-gnu"),
        ):
            lines = [
                f"{field}: {value}" if line.startswith(f"{field}: ") else line
                for line in RUSTC.splitlines()
            ]
            result = run_toolchain("\n".join(lines) + "\n")
            self.assertEqual(result.returncode, 1, field)
            self.assertIn(f"toolchain: {field} is '{value}'", result.stdout)


if __name__ == "__main__":
    unittest.main()
