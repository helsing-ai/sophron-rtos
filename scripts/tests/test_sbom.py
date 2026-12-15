# @relation(SPH-PROC-034, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the software bill of materials. Each test gives the script a small metadata fixture, so
that it needs no cargo run. Run them with `python3 -m unittest discover -s scripts/tests`.
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from sbom import build  # noqa: E402

REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def package(name: str, layer=None, source=None, licence="MIT", proc_macro=False) -> dict:
    helsing = {} if layer is None else {"layer": layer}
    kind = ["proc-macro"] if proc_macro else ["lib"]
    return {
        "id": f"{name}-id",
        "name": name,
        "version": "1.0.0",
        "license": licence,
        "source": source,
        "metadata": {"helsing": helsing},
        "targets": [{"kind": kind}],
    }


def node(name: str, deps: list[tuple[str, str | None]]) -> dict:
    return {
        "id": f"{name}-id",
        "deps": [{"pkg": f"{target}-id", "dep_kinds": [{"kind": kind}]} for target, kind in deps],
    }


def metadata(workspace_licence: str | None = "Apache-2.0") -> dict:
    """A kernel crate with a registry dependency, a build dependency, a dev dependency and a
    procedural macro; and a tool crate with a registry dependency."""
    packages = [
        package("kernel", "kernel", licence=workspace_licence),
        package("tool", "tool", licence=workspace_licence),
        package("heapless", source=REGISTRY),
        package("serde-derive", source=REGISTRY, proc_macro=True),
        package("syn", source=REGISTRY),
        package("cc", source=REGISTRY),
        package("mock", source=REGISTRY),
        package("toml", source=REGISTRY),
    ]
    nodes = [
        node("kernel", [("heapless", None), ("serde-derive", None), ("cc", "build"), ("mock", "dev")]),
        node("tool", [("toml", None)]),
        node("heapless", []),
        node("serde-derive", [("syn", None)]),
        node("syn", []),
        node("cc", []),
        node("mock", []),
        node("toml", []),
    ]
    return {
        "workspace_root": "/repo",
        "workspace_members": ["kernel-id", "tool-id"],
        "packages": packages,
        "resolve": {"nodes": nodes},
    }


def names(document: dict) -> list[str]:
    return sorted(element["name"] for element in document["@graph"] if element["type"] == "software_Package")


class SbomTest(unittest.TestCase):
    def setUp(self) -> None:
        self.document = build([metadata()], {("heapless", "1.0.0"): "ab" * 32}, "0" * 40, "2026-10-11T00:00:00Z")

    def test_the_bill_holds_the_product_crates_and_their_normal_dependencies(self) -> None:
        self.assertEqual(names(self.document), ["heapless", "kernel"])

    def test_a_tool_a_build_dependency_a_dev_dependency_and_a_macro_are_not_in_the_bill(self) -> None:
        for absent in ("tool", "toml", "cc", "mock", "serde-derive", "syn"):
            self.assertNotIn(absent, names(self.document))

    def test_a_registry_crate_carries_its_checksum(self) -> None:
        heapless = next(e for e in self.document["@graph"] if e.get("name") == "heapless")
        self.assertEqual(heapless["verifiedUsing"], [{"type": "Hash", "algorithm": "sha256", "hashValue": "ab" * 32}])
        self.assertEqual(heapless["software_packageUrl"], "pkg:cargo/heapless@1.0.0")

    def test_each_package_has_a_declared_licence(self) -> None:
        graph = self.document["@graph"]
        licensed = {e["from"] for e in graph if e.get("relationshipType") == "hasDeclaredLicense"}
        packages = {e["spdxId"] for e in graph if e["type"] == "software_Package"}
        self.assertEqual(licensed, packages)
        expressions = {e["simplelicensing_licenseExpression"] for e in graph if e["type"] == "simplelicensing_LicenseExpression"}
        self.assertEqual(expressions, {"Apache-2.0", "CC0-1.0", "MIT"})

    def test_a_workspace_crate_with_no_licence_is_refused(self) -> None:
        with self.assertRaisesRegex(ValueError, "kernel"):
            build([metadata(workspace_licence=None)], {}, "0" * 40, "2026-10-11T00:00:00Z")

    def test_the_document_states_spdx_3_and_the_security_profile(self) -> None:
        document = next(e for e in self.document["@graph"] if e["type"] == "SpdxDocument")
        self.assertIn("security", document["profileConformance"])
        creation = next(e for e in self.document["@graph"] if e["type"] == "CreationInfo")
        self.assertEqual(creation["specVersion"], "3.0.1")

    def test_the_same_input_gives_the_same_bill(self) -> None:
        again = build([metadata()], {("heapless", "1.0.0"): "ab" * 32}, "0" * 40, "2026-10-11T00:00:00Z")
        self.assertEqual(again, self.document)


if __name__ == "__main__":
    unittest.main()
