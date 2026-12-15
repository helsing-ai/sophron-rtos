# @relation(SPH-PROC-011, SPH-PROC-063, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the coverage summary. Run them with `python3 -m unittest discover -s scripts/tests`."""

import contextlib
import io
import json
import re
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import coverage_summary  # noqa: E402

# The regular expression of the `coverage:` keyword of the CI job.
CI_PATTERN = re.compile(r"Coverage: (\d+(?:\.\d+)?)%")


def report(regions: tuple[int, int], filename: str = "/repo/crates/kernel/task/src/lib.rs") -> dict:
    """An llvm-cov export of one implementation file with `regions` = (covered, count), and each
    other metric at its full count, so that only the region figure varies."""
    full = {"count": 10, "covered": 10}
    return {
        "data": [
            {
                "files": [
                    {
                        "filename": filename,
                        "summary": {
                            "functions": full,
                            "regions": {"count": regions[1], "covered": regions[0]},
                            "branches": full,
                            "mcdc": full,
                        },
                    }
                ]
            }
        ]
    }


def run(*reports: dict) -> tuple[int, str]:
    with tempfile.TemporaryDirectory() as root:
        paths = []
        for index, data in enumerate(reports):
            path = Path(root) / f"coverage-{index}.json"
            path.write_text(json.dumps(data))
            paths.append(str(path))
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
            status = coverage_summary.main(paths)
    return status, out.getvalue()


class CoverageLineTest(unittest.TestCase):
    def test_the_total_region_coverage_is_one_line_that_ci_reads(self) -> None:
        status, out = run(report((873, 1000)))
        self.assertEqual(status, 0, out)
        found = CI_PATTERN.findall(out)
        self.assertEqual(found, ["87.3"], out)

    def test_the_line_is_printed_when_a_figure_is_below_its_threshold(self) -> None:
        status, out = run(report((500, 1000)))
        self.assertEqual(status, 1, out)
        self.assertEqual(CI_PATTERN.findall(out), ["50.0"], out)

    def test_a_report_that_measures_no_safety_crate_fails_with_no_line(self) -> None:
        data = report((873, 1000))
        data["data"][0]["files"][0]["filename"] = "/elsewhere/kernel/task/src/lib.rs"
        status, out = run(data)
        self.assertEqual(status, 1, out)
        self.assertEqual(CI_PATTERN.findall(out), [], out)


    def test_the_reports_of_two_workspaces_give_one_table_and_one_line(self) -> None:
        status, out = run(report((850, 1000)), report((100, 100), "/other/crates/tools/check/src/lib.rs"))
        self.assertEqual(status, 0, out)
        self.assertEqual(CI_PATTERN.findall(out), ["86.4"], out)
        self.assertIn("kernel/task", out)
        self.assertIn("tools/check", out)


if __name__ == "__main__":
    unittest.main()
