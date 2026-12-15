# @relation(SPH-PROC-065, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Runs one set of cargo tests and writes the result of each test as JUnit XML.

The tests of each test binary run under cargo-nextest, which writes JUnit XML. The documentation
tests run under `cargo test --doc`, because nextest does not run them; the script reads the result
line of each one. The output holds one `testcase` for each test, with the name of the test, its
result, its crate as the class name, and the properties `target` (the host triple of the compiler),
`toolchain` (the compiler release) and `revision` (the commit, with `-dirty` when the tree holds a
change). The script exits with a failure when a test fails, after it writes the file.

Usage: test_record.py NAME CARGO_ARGUMENTS...
       test_record.py --python NAME DIRECTORY
       test_record.py --checks RECIPE

NAME names the output file build/test-results/NAME.xml. Run it in the directory of the workspace.
nextest reads the configuration `.config/nextest.toml` of that workspace, because a test filter of
one workspace names packages that another workspace does not hold.
The script runs the documentation tests only when the arguments select no single kind of target,
such as `--test` or `--tests`.

With `--python`, the script runs the Python unit tests of DIRECTORY, as `python3 -m unittest
discover` does, and writes the result of each one with the class name `python:DIRECTORY`.

With `--checks`, the script writes build/test-results/checks-RECIPE.xml with one passed `testcase` for
each check of the just recipe RECIPE. Run it as the last step of that recipe: just stops at the first
recipe that fails, so the file exists only when each check passed. Each part of the full check
writes its own file, so that the jobs of CI that run the parts write no file twice.
"""

import json
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

TOP = Path(__file__).resolve().parent.parent
CONFIG = Path(".config") / "nextest.toml"
PROFILE = "record"
DOC_HEADER = re.compile(r"^\s*Doc-tests (\S+)$")
DOC_RESULT = re.compile(r"^test (.+) \.\.\. (ok|FAILED|ignored)(?:, .*)?$")


def output(*command: str) -> str:
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout.strip()


def stamp() -> dict[str, str]:
    """Gives the properties of each test: the target, the toolchain and the revision."""
    version = output("rustc", "-vV")
    revision = output("git", "-C", str(TOP), "rev-parse", "HEAD")
    if output("git", "-C", str(TOP), "status", "--porcelain"):
        revision += "-dirty"
    return {"target": re.search(r"^host: (\S+)$", version, re.MULTILINE).group(1),
            "toolchain": re.search(r"^release: (\S+)$", version, re.MULTILINE).group(1),
            "revision": revision}


def read_nextest(path: Path) -> list[dict]:
    """Gives each test of a nextest JUnit file: its crate, name and result."""
    cases = []
    for case in ET.parse(path).getroot().iter("testcase"):
        if case.find("failure") is not None or case.find("error") is not None:
            result = "failed"
        elif case.find("skipped") is not None:
            result = "skipped"
        else:
            result = "passed"
        crate = case.get("classname", "").split("::", 1)[0]
        cases.append({"crate": crate, "name": case.get("name"), "result": result})
    return cases


def read_doctests(text: str, names: dict[str, str]) -> list[dict]:
    """Gives each documentation test of the output of `cargo test --doc`. `names` maps the library
    name of a crate to its package name."""
    cases = []
    library = None
    for line in text.splitlines():
        header = DOC_HEADER.match(line)
        if header:
            library = header.group(1)
            continue
        found = DOC_RESULT.match(line)
        if found and library is not None:
            result = {"ok": "passed", "FAILED": "failed", "ignored": "skipped"}[found.group(2)]
            cases.append({"crate": names.get(library, library), "name": f"doctest {found.group(1)}",
                          "result": result})
    return cases


def write(path: Path, name: str, cases: list[dict], properties: dict[str, str]) -> None:
    """Writes the cases as one JUnit test suite for each crate, in a fixed order."""
    root = ET.Element("testsuites", name=name, tests=str(len(cases)),
                      failures=str(sum(case["result"] == "failed" for case in cases)))
    for crate in sorted({case["crate"] for case in cases}):
        members = sorted((case for case in cases if case["crate"] == crate), key=lambda case: case["name"])
        suite = ET.SubElement(root, "testsuite", name=crate, tests=str(len(members)),
                              failures=str(sum(case["result"] == "failed" for case in members)))
        for case in members:
            element = ET.SubElement(suite, "testcase", name=case["name"], classname=crate)
            entries = ET.SubElement(element, "properties")
            for key in sorted(properties):
                ET.SubElement(entries, "property", name=key, value=properties[key])
            if case["result"] == "failed":
                ET.SubElement(element, "failure", message="the test failed")
            elif case["result"] == "skipped":
                ET.SubElement(element, "skipped")
    ET.indent(root)
    path.parent.mkdir(parents=True, exist_ok=True)
    ET.ElementTree(root).write(path, encoding="utf-8", xml_declaration=True)


def record_python(name: str, directory: str) -> int:
    """Runs the Python unit tests of a directory and writes the result of each one."""
    import unittest

    suite = unittest.defaultTestLoader.discover(directory, top_level_dir=directory)
    identifiers = []

    def collect(item) -> None:
        if isinstance(item, unittest.TestSuite):
            for member in item:
                collect(member)
        else:
            identifiers.append(item.id())

    # A suite releases each test after it runs it, so the identifiers come first.
    collect(suite)
    result = unittest.TestResult()
    suite.run(result)
    failed = {test.id() for test, _ in result.failures + result.errors}
    skipped = {test.id() for test, _ in result.skipped}
    cases = [{"crate": f"python:{directory}", "name": identifier,
              "result": "failed" if identifier in failed else "skipped" if identifier in skipped else "passed"}
             for identifier in identifiers]
    # A failure outside a test, for example in a class set-up, has an identifier of its own.
    cases += [{"crate": f"python:{directory}", "name": identifier, "result": "failed"}
              for identifier in sorted(failed - set(identifiers))]
    # The loader gives a module that does not import as a failed test of its own.
    write(TOP / "build" / "test-results" / f"{name}.xml", name, cases, stamp())
    for test, trace in result.failures + result.errors:
        print(f"test-record: {test.id()} failed\n{trace}", file=sys.stderr)
    print(f"test-record: {len(cases)} tests in build/test-results/{name}.xml")
    return 0 if result.wasSuccessful() else 1


def checks_of(recipes: dict, recipe: str) -> list[str]:
    """Gives each check of a just recipe, in its order: each dependency, and for a dependency named
    `check-...` that lists recipes, such as `check-quick` or a part of the full check, the checks of
    that recipe in its place. The body of a part only records its checks. A list such as `demos`,
    and a check recipe that lists no recipe, such as `check-arch`, is one check."""
    checks = []
    for dependency in recipes[recipe]["dependencies"]:
        name = dependency["recipe"]
        nested = name.startswith("check-") and bool(recipes[name]["dependencies"])
        for check in checks_of(recipes, name) if nested else [name]:
            if check not in checks:
                checks.append(check)
    return checks


def record_checks(recipe: str) -> int:
    """Writes one passed test case for each check of a just recipe."""
    dump = json.loads(output("just", "--justfile", str(TOP / "justfile"), "--dump", "--dump-format", "json"))
    checks = checks_of(dump["recipes"], recipe)
    cases = [{"crate": recipe, "name": check, "result": "passed"} for check in checks]
    name = f"checks-{recipe}"
    write(TOP / "build" / "test-results" / f"{name}.xml", name, cases, stamp())
    print(f"test-record: {len(cases)} checks of {recipe} in build/test-results/{name}.xml")
    return 0


def main(argv: list[str]) -> int:
    if argv[1] == "--checks":
        return record_checks(argv[2])
    if argv[1] == "--python":
        return record_python(argv[2], argv[3])
    name, arguments = argv[1], argv[2:]
    metadata = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"))
    # nextest keeps its store in target/nextest below the workspace root, also when cargo builds into
    # another target directory.
    junit = Path(metadata["workspace_root"]) / "target" / "nextest" / PROFILE / "junit.xml"
    junit.unlink(missing_ok=True)
    config = Path(metadata["workspace_root"]) / CONFIG
    tests = subprocess.run(["cargo", "nextest", "run", "--locked", "--no-fail-fast", "--config-file", str(config),
                            "--profile", PROFILE, *arguments], check=False)
    if not junit.is_file():
        print(f"test-record: nextest wrote no {junit}", file=sys.stderr)
        return 1
    cases = read_nextest(junit)
    # `cargo test --doc` runs the documentation tests of a library that states `doctest = false`, so
    # the script excludes each such library of the workspace.
    excluded = [argument for package in metadata["packages"] for target in package["targets"]
                if "lib" in target["kind"] and not target.get("doctest", True)
                for argument in ("--exclude", package["name"])]
    workspace = "--workspace" in arguments
    if any(argument in ("--test", "--tests", "--lib", "--bin", "--bins", "--example", "--bench") for argument in arguments):
        write(TOP / "build" / "test-results" / f"{name}.xml", name, cases, stamp())
        print(f"test-record: {len(cases)} tests in build/test-results/{name}.xml")
        return 1 if tests.returncode != 0 else 0
    # cargo writes the name of each documentation test binary to the error stream and the results to
    # the output stream, so the script reads both as one stream.
    doc = subprocess.run(["cargo", "test", "--locked", "--doc", *arguments, *(excluded if workspace else [])],
                         check=False, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    sys.stdout.write(doc.stdout)
    names = {target["name"]: package["name"] for package in metadata["packages"] for target in package["targets"]
             if "lib" in target["kind"]}
    cases += read_doctests(doc.stdout, names)
    write(TOP / "build" / "test-results" / f"{name}.xml", name, cases, stamp())
    failed = tests.returncode != 0 or doc.returncode != 0
    print(f"test-record: {len(cases)} tests in build/test-results/{name}.xml")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
