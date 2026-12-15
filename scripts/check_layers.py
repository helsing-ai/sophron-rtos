# @relation(SPH-PROC-033, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Refuses a workspace crate that leaves its layer (SPH-PROC-033).

Each crate states `layer` in `[package.metadata.helsing]`. The check refuses a crate with no layer,
a crate whose folder is not a folder of its layer, and a normal or build dependency between two
workspace crates that the layer table does not permit. A dev dependency is free: a test may use the
host port and the tools.

Usage: check_layers.py [METADATA_JSON]

With no argument, the script reads `cargo metadata --locked --format-version 1 --no-deps`. A test
gives a file instead.
"""

import json
import subprocess
import sys
from pathlib import PurePosixPath

# The layers that each layer may depend on through a normal dependency.
NORMAL = {
    "kernel": {"kernel"},
    "tool": {"kernel", "tool", "host"},
    "host": {"kernel", "tool", "library"},
    "arch": {"kernel"},
    "chip": {"kernel"},
    "driver": {"kernel", "library", "driver"},
    "library": {"kernel", "library"},
    "demonstration": None,
}

# The layers that each layer may also depend on through a build dependency: the coding-standard
# checker runs in the build script of each Safety crate.
BUILD = {layer: {"tool"} for layer in ("kernel", "arch", "chip", "driver", "library")}

# The folder of each layer, relative to the workspace root. A demonstration lives in demos/, or is
# the target check image.
FOLDERS = {
    "kernel": ("crates/kernel/",),
    "tool": ("crates/tools/",),
    "host": ("crates/host",),
    "arch": ("crates/targets/arch/",),
    "chip": ("crates/targets/chip/",),
    "driver": ("crates/drivers/",),
    "library": ("crates/lib/",),
    "demonstration": ("demos/", "target-image"),
}


def read_metadata(argv: list[str]) -> dict:
    if len(argv) > 1:
        with open(argv[1], encoding="utf-8") as file:
            return json.load(file)
    output = subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return json.loads(output)


def crate_folder(package: dict, root: str) -> str:
    manifest = PurePosixPath(package["manifest_path"]).parent
    return str(manifest.relative_to(root))


def check(metadata: dict) -> list[str]:
    """Gives one message for each violation, in package order."""
    root = metadata["workspace_root"]
    packages = sorted(metadata["packages"], key=lambda package: package["name"])
    layers = {}
    errors = []
    for package in packages:
        helsing = (package.get("metadata") or {}).get("helsing") or {}
        layer = helsing.get("layer")
        if layer not in NORMAL:
            errors.append(f"{package['name']}: no known layer in [package.metadata.helsing] (got {layer!r})")
            continue
        layers[package["name"]] = layer
        folder = crate_folder(package, root)
        if not any(folder == prefix.rstrip("/") or folder.startswith(prefix) for prefix in FOLDERS[layer]):
            errors.append(f"{package['name']}: layer {layer} is not in the folder {folder}")
    for package in packages:
        layer = layers.get(package["name"])
        if layer is None or NORMAL[layer] is None:
            continue
        for dependency in package["dependencies"]:
            target = layers.get(dependency["name"])
            if target is None:
                continue
            kind = dependency.get("kind") or "normal"
            if kind == "dev":
                continue
            permitted = NORMAL[layer] | (BUILD.get(layer, set()) if kind == "build" else set())
            if target not in permitted:
                errors.append(
                    f"{package['name']} ({layer}) has a {kind} dependency on {dependency['name']} ({target})"
                )
    return errors


def main(argv: list[str]) -> int:
    errors = check(read_metadata(argv))
    for error in errors:
        print(f"check-layers: {error}", file=sys.stderr)
    if errors:
        return 1
    print("check-layers: each crate stays in its layer")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
