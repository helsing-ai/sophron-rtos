# @relation(SPH-PROC-006, SPH-PROC-037, SPH-PROC-042, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the target lint script and of the fuzz build script.

Each test copies the script into a temporary root with a fake `cargo` on the path, so that it needs
no compiler run. The fake `cargo` records each call, and fails for the crate that the test names.
Run them with `python3 -m unittest discover -s scripts/tests`.
"""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent

# A fake `cargo`: it writes its working directory and its arguments to the log, and fails when its
# arguments name the package of FAIL_PACKAGE.
FAKE_CARGO = """#!/usr/bin/env bash
echo "$PWD $*" >> "$CARGO_LOG"
if [[ -n ${FAIL_PACKAGE:-} && " $* " == *" -p $FAIL_PACKAGE "* ]]; then exit 101; fi
exit 0
"""

# A fake support script: `--names N` gives the crates of level N from LEVEL0 and LEVEL1.
FAKE_SUPPORT = """import os, sys
print(os.environ.get("LEVEL" + sys.argv[2], ""))
"""


def run_in_root(script: str, environment: dict[str, str]) -> tuple[subprocess.CompletedProcess, list[str]]:
    """Runs `scripts/<script>` in a temporary root with the fakes, and gives the result and the
    calls of `cargo`."""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory).resolve()
        (root / "scripts").mkdir()
        (root / "fuzz").mkdir()
        for name in (script, "run-level1.sh"):
            shutil.copy(SCRIPTS / name, root / "scripts" / name)
        (root / "scripts" / "check_support.py").write_text(FAKE_SUPPORT, encoding="utf-8")
        bin_dir = root / "bin"
        bin_dir.mkdir()
        cargo = bin_dir / "cargo"
        cargo.write_text(FAKE_CARGO, encoding="utf-8")
        cargo.chmod(0o755)
        log = root / "cargo.log"
        log.touch()
        env = dict(os.environ, PATH=f"{bin_dir}{os.pathsep}{os.environ['PATH']}", CARGO_LOG=str(log))
        env.update(environment)
        result = subprocess.run(
            ["bash", f"scripts/{script}"],
            cwd=root,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        calls = [line.replace(str(root), "<root>") for line in log.read_text(encoding="utf-8").splitlines()]
        return result, calls


class LintTarget(unittest.TestCase):
    """The target lint denies warnings, and the support level selects how a failure counts."""

    def test_each_lint_denies_warnings_on_a_target_triple(self) -> None:
        result, calls = run_in_root("lint-target.sh", {})
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertTrue(calls)
        for call in calls:
            self.assertIn(" clippy --locked ", call)
            self.assertIn(" --target ", call)
            self.assertTrue(call.endswith(" -- -D warnings"), call)

    def test_each_profile_and_feature_of_a_target_build_is_linted(self) -> None:
        _, calls = run_in_root("lint-target.sh", {})
        for profile, package, feature in (
            ("target-debug", "hs-sophron-demo-qemu-v8", None),
            ("release", "hs-sophron-demo-nucleo-h753zi", "safety-fault"),
            ("target-debug", "hs-sophron-demo-nucleo-h753zi", None),
            ("release", "hs-sophron-demo-nucleo-l433rc-p", "safety-fault"),
            ("target-debug", "hs-sophron-demo-nucleo-l433rc-p", None),
            ("release", "hs-sophron-demo-s32k3", "safety-fault"),
            ("target-debug", "hs-sophron-demo-s32k3", None),
        ):
            matching = [
                call
                for call in calls
                if f" --profile {profile} " in call
                and f" -p {package} " in call
                and (feature is None or f" --features {feature} " in call)
            ]
            self.assertTrue(matching, (profile, package, feature))

    def test_a_finding_in_a_crate_of_level_2_fails_the_script(self) -> None:
        result, _ = run_in_root("lint-target.sh", {"FAIL_PACKAGE": "hs-sophron-demo-s32k3"})
        self.assertNotEqual(result.returncode, 0, result.stdout)

    def test_a_finding_in_a_crate_of_level_1_fails_the_script_and_names_it(self) -> None:
        result, _ = run_in_root(
            "lint-target.sh",
            {"FAIL_PACKAGE": "hs-sophron-demo-s32k3", "LEVEL1": "hs-sophron-demo-s32k3"},
        )
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("error: the level 1 component hs-sophron-demo-s32k3 failed", result.stderr)

    def test_a_crate_of_level_0_is_not_linted(self) -> None:
        result, calls = run_in_root("lint-target.sh", {"LEVEL0": "hs-sophron-demo-s32k3"})
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertFalse([call for call in calls if " -p hs-sophron-demo-s32k3 " in call])
        self.assertIn("hs-sophron-demo-s32k3 is level 0; not linted", result.stdout)


class FuzzBuild(unittest.TestCase):
    """The fuzz build checks each target in the fuzz crate with its lock file, and fails with it."""

    def test_the_build_checks_each_binary_of_the_fuzz_crate_with_its_lock_file(self) -> None:
        result, calls = run_in_root("fuzz-build.sh", {})
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(calls, ["<root>/fuzz check --locked -q --bins"])

    def test_a_target_that_does_not_build_fails_the_script(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            fake = Path(directory) / "cargo"
            fake.write_text("#!/usr/bin/env bash\nexit 101\n", encoding="utf-8")
            fake.chmod(0o755)
            with tempfile.TemporaryDirectory() as root_directory:
                root = Path(root_directory)
                (root / "scripts").mkdir()
                (root / "fuzz").mkdir()
                shutil.copy(SCRIPTS / "fuzz-build.sh", root / "scripts" / "fuzz-build.sh")
                result = subprocess.run(
                    ["bash", "scripts/fuzz-build.sh"],
                    cwd=root,
                    env=dict(os.environ, PATH=f"{directory}{os.pathsep}{os.environ['PATH']}"),
                    capture_output=True,
                    text=True,
                    check=False,
                )
        self.assertEqual(result.returncode, 101, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
