# @relation(SPH-PROC-011, SPH-PROC-013, SPH-PROC-061, SPH-PROC-063, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Summarises one or more llvm-cov JSON exports for each Safety crate (SPH-PROC-011).

Reports function (entry-point), region (statement), branch and MC/DC coverage of the
implementation files. It excludes verification files (`tests.rs`, `proofs.rs`, and files under
`tests/` or `proofs/`), and prints each excluded file, so that the figure names its scope
(SPH-PROC-013). The script fails when a figure is below the threshold that THRESHOLDS states, so
that a change of a threshold is a reviewed change.

It reports each branch that the tests do not cover in both directions as a guard or as a gap
(SPH-PROC-061). A guard is the fallback of a `let ... else` or an `if let`, or an index check
against the array length `N`, that no test takes. The class is syntactic: the justification record
of the crate states why no test reaches its guards, for example the invariant that the proofs of
the kernel show. Every other uncovered branch is a gap, named by file and line.

The reports of more than one workspace give one table and one total. The last line is
`Coverage: <percent>%`, the total region coverage, which CI reads from the job log (SPH-PROC-063). A report that measures no region of a Safety crate fails with no such line, so that
CI does not publish a figure for a run that measured nothing.
"""

import json
import re
import sys
from collections import defaultdict
from pathlib import Path

# The floor for each metric, in percent. Raise each value as the tests grow.
THRESHOLDS = {"functions": 90.0, "regions": 85.0, "branches": 80.0, "mcdc": 75.0}


def crate_of(path: str) -> str | None:
    """Gives the crate directory under `crates/`: the part of the path before `src/`, `tests/` or
    `proofs/`. A crate can lie at any depth under `crates/`."""
    marker = "/crates/"
    if marker not in path:
        return None
    parts = path.split(marker, 1)[1].split("/")
    for index, part in enumerate(parts[:-1]):
        if part in ("src", "tests", "proofs"):
            return "/".join(parts[:index])
    return None


def is_verification(path: str) -> bool:
    """Tells whether a file holds verification code (HA-SEPARATE-TESTS)."""
    parts = path.split("/")
    in_directory = "tests" in parts[:-1] or "proofs" in parts[:-1]
    return in_directory or parts[-1] in ("tests.rs", "proofs.rs")


# A statement whose fallback is the false direction of its branch: `let ... else` and `if let`.
PATTERN_GUARD = re.compile(r"^(let\s.*\belse\b|if let\s)")
# A check of an index against the array length, whose fallback is the true direction.
INDEX_GUARD = re.compile(r"^if \w+ >= N \{")


def statement_at(lines: list[str], line: int) -> str:
    """Gives the statement that starts at a line, up to the line that opens its block. A `let`
    with a tuple of bindings spans several lines before its `else`."""
    parts = []
    for text in lines[line - 1:line + 7]:
        parts.append(text.strip())
        if text.rstrip().endswith("{"):
            break
    return " ".join(parts)


def classify(statement: str, taken_true: int, taken_false: int) -> str:
    """Gives `guard` when only the fallback of a guard statement is never taken, else `gap`."""
    if PATTERN_GUARD.match(statement) and taken_true > 0 and taken_false == 0:
        return "guard"
    if INDEX_GUARD.match(statement) and taken_false > 0 and taken_true == 0:
        return "guard"
    return "gap"


def uncovered_branches(entry: dict) -> list[tuple[int, str, str]]:
    """Gives each branch of a file that is not taken in both directions, with its class and its
    statement. The export holds one record for each generic copy of a function, so the counts of
    each source position are added first."""
    taken: dict[tuple[int, int], list[int]] = defaultdict(lambda: [0, 0])
    for branch in entry.get("branches", []):
        counts = taken[(branch[0], branch[1])]
        counts[0] += branch[4]
        counts[1] += branch[5]
    if not taken:
        return []
    lines = Path(entry["filename"]).read_text(encoding="utf-8").splitlines()
    found = []
    for (line, _), (taken_true, taken_false) in sorted(taken.items()):
        if taken_true > 0 and taken_false > 0:
            continue
        statement = statement_at(lines, line)
        found.append((line, classify(statement, taken_true, taken_false), statement))
    return found


def print_branches(branches: dict[str, list[tuple[str, int, str, str]]]) -> None:
    """Prints the guard count and each gap of each crate (SPH-PROC-061)."""
    print()
    print("Uncovered branches: a guard is the fallback of a lookup or an index check that no test")
    print("takes, justified for its crate; each gap needs a test or a justification of its own.")
    for crate in sorted(branches):
        found = branches[crate]
        guards = sum(1 for _, _, kind, _ in found if kind == "guard")
        gaps = [(path, line, statement) for path, line, kind, statement in found if kind == "gap"]
        print(f"{crate:<36} guards {guards:>4}   gaps {len(gaps):>4}")
        for path, line, statement in gaps:
            print(f"  gap {path}:{line}  {statement[:90]}")


def main(report_paths: list[str]) -> int:
    files = []
    for report_path in report_paths:
        with open(report_path, encoding="utf-8") as report:
            files.extend(json.load(report)["data"][0]["files"])
    totals: dict[str, dict[str, list[int]]] = defaultdict(lambda: defaultdict(lambda: [0, 0]))
    excluded = []
    branches: dict[str, list[tuple[str, int, str, str]]] = defaultdict(list)
    for entry in files:
        crate = crate_of(entry["filename"])
        if crate is None:
            continue
        if is_verification(entry["filename"]):
            excluded.append(entry["filename"].split("/crates/", 1)[1])
            continue
        summary = entry["summary"]
        for metric in ("functions", "regions", "branches", "mcdc"):
            part = summary.get(metric, {"count": 0, "covered": 0})
            totals[crate][metric][0] += part.get("covered", 0)
            totals[crate][metric][1] += part.get("count", 0)
        path = entry["filename"].split("/crates/", 1)[1]
        for line, kind, statement in uncovered_branches(entry):
            branches[crate].append((path, line, kind, statement))
    failed = False
    print("Metrics: LLVM source-based coverage; functions = entry points, regions = statements,")
    print("branches, and MC/DC condition pairs. Excluded verification files:")
    for path in sorted(excluded):
        print(f"  {path}")
    if not excluded:
        print("  none in the report; cargo-llvm-cov leaves test files out of it")
    print()
    print(f"{'crate':<28} {'functions':>20} {'regions':>20} {'branches':>20} {'mcdc':>20}")
    overall: dict[str, list[int]] = defaultdict(lambda: [0, 0])
    for crate in sorted(totals):
        cells = []
        for metric in ("functions", "regions", "branches", "mcdc"):
            covered, count = totals[crate][metric]
            overall[metric][0] += covered
            overall[metric][1] += count
            cells.append("n/a" if count == 0 else f"{100.0 * covered / count:.1f}% ({covered}/{count})")
        print(f"{crate:<28} " + " ".join(f"{cell:>20}" for cell in cells))
    if overall["regions"][1] == 0:
        print("coverage_summary: the report measured no Safety crate", file=sys.stderr)
        return 1
    print()
    for metric, (covered, count) in overall.items():
        percent = 100.0 if count == 0 else 100.0 * covered / count
        ok = percent >= THRESHOLDS[metric]
        failed = failed or not ok
        state = "ok" if ok else f"BELOW {THRESHOLDS[metric]}%"
        print(f"total {metric:<10} {percent:6.1f}% ({covered}/{count}) {state}")
    print_branches(branches)
    covered, count = overall["regions"]
    print()
    print(f"Coverage: {100.0 * covered / count:.1f}%")
    return 1 if failed else 0


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit("usage: coverage_summary.py REPORT_JSON...")
    sys.exit(main(sys.argv[1:]))
