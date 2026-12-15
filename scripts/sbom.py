# @relation(SPH-PROC-034, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Writes the software bill of materials of the target executables in SPDX 3.0.1 JSON-LD
(SPH-PROC-034).

A crate is in the bill when a product crate reaches it through normal dependencies on a target
platform. A product crate is a workspace crate of the layers `kernel`, `arch`, `chip`, `driver` and
`library`. A build or dev dependency goes into no executable, so it is not in the
bill.

Each workspace crate declares its licence, and the script fails on a workspace crate that declares
none. A registry crate with no licence field gets `NOASSERTION`.

Usage: sbom.py OUTPUT [METADATA_JSON...]

With no metadata file, the script reads `cargo metadata --locked` once for each target platform of
the boards. The revision and the time of the bill come from the last commit, so that the same
commit gives the same bill.
"""

import json
import subprocess
import sys
import tomllib
from pathlib import Path

PRODUCT_LAYERS = {"kernel", "arch", "chip", "driver", "library"}
PLATFORMS = ("thumbv7em-none-eabihf", "thumbv8m.main-none-eabi")
SPEC_VERSION = "3.0.1"
CONTEXT = "https://spdx.org/rdf/3.0.1/spdx-context.jsonld"


def read_metadata(platform: str) -> dict:
    output = subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", platform],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return json.loads(output)


def lock_checksums(lock_path: Path) -> dict[tuple[str, str], str]:
    """Gives the SHA-256 of each registry crate from the lock file, by name and version."""
    lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    sums = {}
    for package in lock.get("package", []):
        if "checksum" in package:
            sums[(package["name"], package["version"])] = package["checksum"]
    return sums


def product_closure(metadata: dict) -> set[str]:
    """Gives the package id of each crate that a product crate reaches through normal dependencies."""
    packages = {package["id"]: package for package in metadata["packages"]}
    members = set(metadata["workspace_members"])
    roots = set()
    for package_id in members:
        helsing = (packages[package_id].get("metadata") or {}).get("helsing") or {}
        if helsing.get("layer") in PRODUCT_LAYERS:
            roots.add(package_id)
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    reached = set()
    pending = sorted(roots)
    while pending:
        package_id = pending.pop()
        if package_id in reached:
            continue
        reached.add(package_id)
        for dependency in nodes[package_id]["deps"]:
            normal = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            if normal and not is_proc_macro(packages[dependency["pkg"]]):
                pending.append(dependency["pkg"])
    return reached


def is_proc_macro(package: dict) -> bool:
    """Tells whether a crate is a procedural macro. It runs in the compiler on the host, so neither it
    nor its dependencies go into a target executable."""
    return any("proc-macro" in target["kind"] for target in package["targets"])


def git(*arguments: str) -> str:
    return subprocess.run(["git", *arguments], check=True, capture_output=True, text=True).stdout.strip()


def build(metadatas: list[dict], checksums: dict[tuple[str, str], str], revision: str, created: str) -> dict:
    """Gives the SPDX document of the crates that the metadata of each platform reaches."""
    base = f"urn:sophron:sbom:{revision}:"
    packages = {}
    edges: dict[str, set[str]] = {}
    roots = set()
    for metadata in metadatas:
        by_id = {package["id"]: package for package in metadata["packages"]}
        closure = product_closure(metadata)
        nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
        for package_id in closure:
            packages[package_id] = by_id[package_id]
            targets = edges.setdefault(package_id, set())
            for dependency in nodes[package_id]["deps"]:
                if dependency["pkg"] in closure and any(kind["kind"] is None for kind in dependency["dep_kinds"]):
                    targets.add(dependency["pkg"])
            helsing = (by_id[package_id].get("metadata") or {}).get("helsing") or {}
            if helsing.get("layer") in PRODUCT_LAYERS:
                roots.add(package_id)

    def element_id(package_id: str) -> str:
        package = packages[package_id]
        return f"{base}package:{package['name']}@{package['version']}"

    creation = "_:creation"
    graph: list[dict] = [
        {
            "type": "CreationInfo",
            "@id": creation,
            "specVersion": SPEC_VERSION,
            "created": created,
            "createdBy": [f"{base}agent"],
            "createdUsing": [f"{base}tool"],
        },
        {"type": "Organization", "spdxId": f"{base}agent", "name": "Sophron", "creationInfo": creation},
        {"type": "Tool", "spdxId": f"{base}tool", "name": "scripts/sbom.py", "creationInfo": creation},
        {
            "type": "simplelicensing_LicenseExpression",
            "spdxId": f"{base}licence:CC0-1.0",
            "simplelicensing_licenseExpression": "CC0-1.0",
            "creationInfo": creation,
        },
    ]
    licences = {}
    for package_id in sorted(packages, key=element_id):
        package = packages[package_id]
        identifier = element_id(package_id)
        element = {
            "type": "software_Package",
            "spdxId": identifier,
            "name": package["name"],
            "software_packageVersion": package["version"],
            "software_packageUrl": f"pkg:cargo/{package['name']}@{package['version']}",
            "creationInfo": creation,
        }
        source = package.get("source")
        if source is None:
            element["software_downloadLocation"] = "NOASSERTION"
            element["software_sourceInfo"] = f"workspace crate at revision {revision}"
        else:
            element["software_downloadLocation"] = source.split("#")[0].removeprefix("registry+").removeprefix("git+")
            element["software_sourceInfo"] = source
        checksum = checksums.get((package["name"], package["version"]))
        if checksum is not None:
            element["verifiedUsing"] = [{"type": "Hash", "algorithm": "sha256", "hashValue": checksum}]
        graph.append(element)
        expression = package.get("license")
        if expression is None:
            if source is None:
                raise ValueError(f"the workspace crate {package['name']} declares no licence")
            expression = "NOASSERTION"
        licence_id = f"{base}licence:{expression}"
        if licence_id not in licences:
            licences[licence_id] = {
                "type": "simplelicensing_LicenseExpression",
                "spdxId": licence_id,
                "simplelicensing_licenseExpression": expression,
                "creationInfo": creation,
            }
        graph.append(
            {
                "type": "Relationship",
                "spdxId": f"{identifier}:licence",
                "from": identifier,
                "relationshipType": "hasDeclaredLicense",
                "to": [licence_id],
                "creationInfo": creation,
            }
        )
        targets = sorted(element_id(target) for target in edges.get(package_id, set()))
        if targets:
            graph.append(
                {
                    "type": "LifecycleScopedRelationship",
                    "spdxId": f"{identifier}:dependencies",
                    "from": identifier,
                    "relationshipType": "dependsOn",
                    "scope": "runtime",
                    "to": targets,
                    "creationInfo": creation,
                }
            )
    graph.extend(licences[key] for key in sorted(licences))
    root_ids = sorted(element_id(package_id) for package_id in roots)
    every_id = sorted(element["spdxId"] for element in graph if "spdxId" in element)
    graph.append(
        {
            "type": "software_Sbom",
            "spdxId": f"{base}sbom",
            "name": f"Sophron target executables at {revision}",
            "software_sbomType": ["build"],
            "rootElement": root_ids,
            "element": every_id,
            "creationInfo": creation,
        }
    )
    graph.append(
        {
            "type": "SpdxDocument",
            "spdxId": f"{base}document",
            "name": f"Sophron software bill of materials at {revision}",
            "dataLicense": f"{base}licence:CC0-1.0",
            "profileConformance": ["core", "software", "simpleLicensing", "security"],
            "rootElement": [f"{base}sbom"],
            "element": every_id + [f"{base}sbom"],
            "creationInfo": creation,
        }
    )
    return {"@context": CONTEXT, "@graph": graph}


def main(argv: list[str]) -> int:
    output = Path(argv[1])
    if len(argv) > 2:
        metadatas = [json.loads(Path(path).read_text(encoding="utf-8")) for path in argv[2:]]
    else:
        metadatas = [read_metadata(platform) for platform in PLATFORMS]
    root = Path(metadatas[0]["workspace_root"])
    document = build(
        metadatas,
        lock_checksums(root / "Cargo.lock"),
        git("rev-parse", "HEAD"),
        git("log", "-1", "--format=%cd", "--date=format-local:%Y-%m-%dT%H:%M:%SZ"),
    )
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(document, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    count = sum(1 for element in document["@graph"] if element["type"] == "software_Package")
    print(f"sbom: {count} packages in {output}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
