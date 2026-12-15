# @relation(SPH-PROC-014, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Runs Kani proof harnesses one at a time, with a time limit for each harness (SPH-PROC-014).

Usage:
  run_kani.py [CRATE] [HARNESS] [--limit SECONDS]

An empty CRATE selects each crate below crates/ that holds Kani harnesses. An empty HARNESS selects
each harness of the selected crates. One CBMC process runs at a time, because a parallel run needs
one CBMC memory peak for each harness at the same time.
"""

import json
import os
import re
import signal
import subprocess
import sys
import time
from pathlib import Path

LIMIT = 600
PROOF = re.compile(r"^\s*#\[kani::proof(?:_for_contract\([^)]*\))?\]")
FUNCTION = re.compile(r"\s*(?:pub(?:\([^)]*\))?\s+)?fn (\w+)")


def module_path(source: Path, directory: Path) -> list[str]:
    parts = list(source.relative_to(directory / "src").with_suffix("").parts)
    if parts[-1] in ("lib", "main", "mod"):
        parts.pop()
    return parts


def read_harnesses(directory: Path) -> list[dict]:
    harnesses = []
    for source in sorted((directory / "src").glob("**/*.rs")):
        lines = source.read_text(encoding="utf-8").splitlines()
        module = module_path(source, directory)
        for index, line in enumerate(lines):
            if not PROOF.match(line):
                continue
            name = None
            for cursor in range(index + 1, min(index + 20, len(lines))):
                found = FUNCTION.match(lines[cursor])
                if found:
                    name = found.group(1)
                    break
            if name:
                harnesses.append({"harness": name, "path": "::".join([*module, name])})
    return harnesses


def read_kani_crates(top: Path) -> list[dict]:
    output = subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
                            cwd=top, check=True, capture_output=True, text=True).stdout
    metadata = json.loads(output)
    prefix = str(Path(metadata["workspace_root"]).resolve()) + os.sep
    crates = []
    for package in metadata["packages"]:
        manifest = Path(package["manifest_path"]).resolve()
        if not str(manifest).startswith(prefix):
            continue
        directory = manifest.parent.relative_to(Path(metadata["workspace_root"]).resolve())
        if not directory.parts or directory.parts[0] != "crates":
            continue
        harnesses = read_harnesses(top / directory)
        if harnesses:
            crates.append({"dir": directory.as_posix(), "name": package["name"], "harnesses": harnesses})
    return sorted(crates, key=lambda entry: entry["dir"])


def run_limited(command: list[str], cwd: Path, limit: int) -> tuple[int | None, float]:
    start = time.monotonic()
    process = subprocess.Popen(command, cwd=cwd, start_new_session=True)
    try:
        return process.wait(timeout=limit), time.monotonic() - start
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()
        return None, time.monotonic() - start


def main(argv: list[str]) -> int:
    top = Path(__file__).resolve().parent.parent
    crate = argv[1] if len(argv) > 1 and not argv[1].startswith("--") else ""
    harness = argv[2] if len(argv) > 2 and not argv[2].startswith("--") else ""
    limit = LIMIT
    if "--limit" in argv:
        limit = int(argv[argv.index("--limit") + 1])

    selected = []
    for entry in read_kani_crates(top):
        if crate and entry["dir"] != crate:
            continue
        for found in entry["harnesses"]:
            if harness and found["harness"] != harness:
                continue
            selected.append((entry, found))
    if not selected:
        print(f"kani: no harness matches crate={crate!r} harness={harness!r}", file=sys.stderr)
        return 1

    failures = 0
    for entry, found in selected:
        command = ["cargo", "--locked", "kani", "--output-format", "terse", "--exact", "--harness", found["path"]]
        code, seconds = run_limited(command, top / entry["dir"], limit)
        if code == 0:
            print(f"kani: {entry['dir']} {found['harness']}: Verified, {max(1, round(seconds))} s")
        elif code is None:
            print(f"kani: {entry['dir']} {found['harness']}: Timed out after {limit} s", file=sys.stderr)
            failures += 1
        else:
            print(f"kani: {entry['dir']} {found['harness']}: Failed (exit {code})", file=sys.stderr)
            failures += 1
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
