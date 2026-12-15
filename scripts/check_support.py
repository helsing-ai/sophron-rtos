# @relation(SPH-PROC-040, SPH-PROC-041, SPH-PROC-042, SPH-PROC-048, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Reads the support level of each target component, and refuses a level that breaks a rule.

The components and their declarations:

- a board states `support = N` in its declaration `boards/F/B.toml`;
- a crate of the layers `arch`, `chip`, `driver`, `host` and `demonstration` states `support = N` in
  `[package.metadata.helsing]`;
- a library of the area `driver` holds device cores, and states a table with one level for each
  device: `support = { icm45686 = 2, dronecan = 2 }`. Each key is a feature of the crate. Each device
  states its facts in `[package.metadata.helsing.devices.NAME]`: its class (`sensor`, `protocol`,
  `controller` or `feature`), its kind, and for a sensor, a protocol or a controller its part and
  its transport (SPH-PROC-048).

A component may state `support_target = N`, the level that the project aims for. The rules on
levels read `support`, the level that the component meets.

A board or a crate that only a test uses states `fixture = true` instead of a level. It is not a
target, and no table names it.

The check refuses (SPH-PROC-040, SPH-PROC-041, SPH-PROC-048):

- a component with no level, or with a level that is not 0, 1, 2 or 3;
- a target level that is not 0, 1, 2 or 3, or that is below the level;
- a device core that does not state its facts, or whose transport is not one of its class;
- a board with a higher level than its architecture layer, the architecture layer of each other
  core, or its chip layer;
- a crate of the Safety profile with a higher level than a workspace crate that it depends on;
- a demonstration system with a higher level than a board that its manifest names.

Usage: check_support.py [ROOT ...]
       check_support.py --names LEVELS  the name of each crate of the repository root whose level
                                        is in LEVELS, a list such as `0,1`
       check_support.py --paths LEVELS  the same, as the directory of each crate
       check_support.py --exclude       `--exclude NAME` for each crate of the repository root below
                                        level 2, for the cargo runs whose failure fails the check

Each root is a directory with a Cargo workspace and, optionally, a `boards` directory. The default
root is the repository root. The roots together are one set of components, so a second workspace
can use the boards and the crates of the first one.
"""

import json
import subprocess
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

LEVELS = (0, 1, 2, 3)
LEVEL_NAMES = {0: "Experimental", 1: "Unmaintained", 2: "Maintained", 3: "Assured"}
CLASSES = ("sensor", "protocol", "controller", "feature")
# The transports of each class that connects to a part. A controller states its management
# interface; the MII and RMII of an Ethernet PHY carry its frames and are not the transport
# (SPH-PROC-048). A feature has no transport.
BUS_TRANSPORTS = ("SPI", "I2C", "CAN", "serial")
TRANSPORTS = {"sensor": BUS_TRANSPORTS, "protocol": BUS_TRANSPORTS, "controller": ("SPI", "I2C", "MDIO")}

# The layers whose crates are target components.
TARGET_LAYERS = ("arch", "chip", "driver", "host", "demonstration")


@dataclass
class Board:
    """A board declaration."""

    name: str
    family: str
    path: str
    architectures: list[str]
    chip: str
    support: object
    fixture: bool
    target: object = None


@dataclass
class Crate:
    """A workspace crate that is a target component."""

    name: str
    path: str
    layer: str
    profile: str
    support: object
    fixture: bool
    features: list[str]
    dependencies: list[str]
    # The boards that the manifest of a demonstration system names, as declaration paths.
    boards: list[str] = field(default_factory=list)
    target: object = None
    # The facts of each device core, by its feature name (SPH-PROC-048).
    devices: dict = field(default_factory=dict)


@dataclass
class Components:
    """Each board and each target crate of a set of roots."""

    boards: list[Board]
    crates: list[Crate]

    def crate(self, name: str) -> Crate | None:
        for crate in self.crates:
            if crate.name == name:
                return crate
        return None

    def board(self, path: str) -> Board | None:
        for board in self.boards:
            if board.path == path:
                return board
        return None


def valid_level(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value in LEVELS


def lowest(support: object) -> int | None:
    """Gives the level of a component for a rule: the lowest level of its devices."""
    if isinstance(support, dict):
        levels = [value for value in support.values() if valid_level(value)]
        return min(levels) if levels else None
    return support if valid_level(support) else None


def highest(support: object) -> int | None:
    """Gives the level of a crate as one build unit: the highest level of its devices."""
    if isinstance(support, dict):
        levels = [value for value in support.values() if valid_level(value)]
        return max(levels) if levels else None
    return support if valid_level(support) else None


def relative(path: Path, top: Path) -> str:
    return path.resolve().relative_to(top.resolve()).as_posix()


def read_boards(root: Path, top: Path) -> list[Board]:
    boards = []
    directory = root / "boards"
    if not directory.is_dir():
        return boards
    # A family that is a symbolic link is a family of another root, which a manifest of this root
    # uses: the other root reads it.
    families = (path for path in directory.iterdir() if path.is_dir() and not path.is_symlink())
    for family in sorted(families):
        for file in sorted(family.glob("*.toml")):
            if file.stem == family.name:
                continue
            with open(file, "rb") as handle:
                text = tomllib.load(handle)
            architectures = [text.get("architecture", "")]
            for core in text.get("core", []):
                if "architecture" in core:
                    architectures.append(core["architecture"])
            boards.append(
                Board(
                    name=file.stem,
                    family=family.name,
                    path=relative(file, top),
                    architectures=architectures,
                    chip=text.get("chip", ""),
                    support=text.get("support"),
                    fixture=text.get("fixture") is True,
                    target=text.get("support_target"),
                )
            )
    return boards


def read_metadata(root: Path) -> dict:
    output = subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return json.loads(output)


def boards_root(directory: Path) -> Path | None:
    """Gives the `boards` directory of the nearest parent that holds one, as the build tool does."""
    for parent in [directory, *directory.parents]:
        if (parent / "boards").is_dir():
            return parent / "boards"
    return None


def manifest_boards(directory: Path, top: Path) -> list[str]:
    """Gives the declaration path of each board that the manifest of a demonstration names."""
    manifest = directory / "manifest.toml"
    if not manifest.is_file():
        return []
    with open(manifest, "rb") as handle:
        text = tomllib.load(handle)
    catalogue = boards_root(directory)
    if catalogue is None:
        return []
    family = text.get("family", "")
    return [relative(catalogue / family / f"{board}.toml", top) for board in text.get("boards", [])]


def is_target(layer: str, helsing: dict) -> bool:
    return layer in TARGET_LAYERS or (layer == "library" and helsing.get("area") == "driver")


def read_crates(metadata: dict, top: Path) -> list[Crate]:
    crates = []
    for package in sorted(metadata["packages"], key=lambda package: package["name"]):
        helsing = (package.get("metadata") or {}).get("helsing") or {}
        layer = helsing.get("layer", "")
        if not is_target(layer, helsing):
            continue
        directory = Path(package["manifest_path"]).parent
        dependencies = [
            dependency["name"]
            for dependency in package["dependencies"]
            if (dependency.get("kind") or "normal") in ("normal", "build")
        ]
        crates.append(
            Crate(
                name=package["name"],
                path=relative(directory, top),
                layer=layer,
                profile=helsing.get("profile", ""),
                support=helsing.get("support"),
                fixture=helsing.get("fixture") is True,
                features=sorted(package.get("features", {})),
                dependencies=dependencies,
                boards=manifest_boards(directory, top) if layer == "demonstration" else [],
                target=helsing.get("support_target"),
                devices=helsing.get("devices") or {},
            )
        )
    return crates


def read_components(roots: list[Path], top: Path, metadata: list[dict] | None = None) -> Components:
    """Reads the boards and the target crates of each root. A test gives the metadata."""
    boards = []
    crates = []
    for index, root in enumerate(roots):
        boards.extend(read_boards(root, top))
        crates.extend(read_crates(metadata[index] if metadata else read_metadata(root), top))
    return Components(boards, crates)


def level_errors(name: str, support: object, fixture: bool, features: list[str] | None) -> list[str]:
    """SPH-PROC-040: a component states one valid level, or a table of valid levels for a crate
    of device cores, or that it is a fixture."""
    if fixture:
        if support is not None:
            return [f"{name}: a fixture states no support level"]
        return []
    if features is not None:
        if not isinstance(support, dict) or not support:
            return [f"{name}: no support table of devices"]
        errors = []
        for device, level in sorted(support.items()):
            if device not in features:
                errors.append(f"{name}: device {device} is not a feature of the crate")
            if not valid_level(level):
                errors.append(f"{name}: device {device} has support level {level!r}; the levels are 0 to 3")
        return errors
    if support is None:
        return [f"{name}: no support level"]
    if not valid_level(support):
        return [f"{name}: support level {support!r}; the levels are 0 to 3"]
    return []


def target_errors(name: str, support: object, target: object) -> list[str]:
    """SPH-PROC-040: a target level is a level of the table, and is not below the level."""
    if target is None:
        return []
    if not valid_level(target):
        return [f"{name}: target level {target!r}; the levels are 0 to 3"]
    level = lowest(support)
    if level is not None and target < level:
        return [f"{name}: target level {target} is below its level {level}"]
    return []


def device_errors(name: str, support: object, devices: dict) -> list[str]:
    """SPH-PROC-048: each device core states its class and kind, and a sensor, a protocol or a controller
    states its part and a transport of its class."""
    if not isinstance(support, dict):
        return []
    errors = []
    for device in sorted(support):
        entry = devices.get(device) or {}
        kind = entry.get("class")
        if kind is None:
            errors.append(f"{name}: device {device} states no class")
            continue
        if kind not in CLASSES:
            errors.append(f"{name}: device {device} has class {kind!r}; the classes are {', '.join(CLASSES)}")
            continue
        allowed = TRANSPORTS.get(kind)
        needed = ["kind"] if allowed is None else ["kind", "part", "transport"]
        for key in needed:
            if not entry.get(key):
                errors.append(f"{name}: device {device} states no {key}")
        transport = entry.get("transport")
        if allowed is not None and transport and transport not in allowed:
            errors.append(
                f"{name}: device {device} has transport {transport!r}; the transports of a {kind} are {', '.join(allowed)}"
            )
    return errors


def layer_crate(components: Components, layer: str, name: str) -> Crate | None:
    """Gives the crate of an architecture or a chip layer of a board. The `-hf` variant of an
    architecture is the same crate (SPH-ARCH-ARM-001), and the host port is both layers."""
    if name == "host":
        return next((crate for crate in components.crates if crate.layer == "host"), None)
    if layer == "arch":
        name = name.removesuffix("-hf")
    folder = f"crates/targets/{layer}/{name}"
    return next((crate for crate in components.crates if crate.layer == layer and crate.path == folder), None)


def board_errors(components: Components, board: Board) -> list[str]:
    """SPH-PROC-041: a board has no higher level than its architecture and chip layers."""
    level = lowest(board.support)
    if board.fixture or level is None:
        return []
    errors = []
    parts = [("arch", name) for name in board.architectures] + [("chip", board.chip)]
    for layer, name in parts:
        crate = layer_crate(components, layer, name)
        if crate is None:
            errors.append(f"{board.path}: no crate of the {layer} layer `{name}`")
            continue
        part = lowest(crate.support)
        if part is not None and level > part:
            errors.append(f"{board.path}: level {level} is above {crate.name} (level {part})")
    return errors


def crate_errors(components: Components, crate: Crate) -> list[str]:
    """SPH-PROC-041: a Safety crate has no higher level than a target crate that it depends on, and
    a demonstration has no higher level than a board that it runs on."""
    level = lowest(crate.support)
    if crate.fixture or level is None:
        return []
    errors = []
    if crate.profile == "safety":
        for name in crate.dependencies:
            dependency = components.crate(name)
            part = None if dependency is None else lowest(dependency.support)
            if part is not None and level > part:
                errors.append(f"{crate.name}: level {level} is above its dependency {name} (level {part})")
    for path in crate.boards:
        board = components.board(path)
        if board is None:
            errors.append(f"{crate.name}: its manifest names the board {path}, which does not exist")
            continue
        part = lowest(board.support)
        if part is not None and level > part:
            errors.append(f"{crate.name}: level {level} is above the board {path} (level {part})")
    return errors


def check(components: Components) -> list[str]:
    """Gives one message for each violation."""
    errors = []
    for board in components.boards:
        errors.extend(level_errors(board.path, board.support, board.fixture, None))
        errors.extend(target_errors(board.path, board.support, board.target))
    for crate in components.crates:
        devices = crate.features if crate.layer == "library" else None
        errors.extend(level_errors(crate.name, crate.support, crate.fixture, devices))
        errors.extend(target_errors(crate.name, crate.support, crate.target))
        if crate.layer == "library":
            errors.extend(device_errors(crate.name, crate.support, crate.devices))
    for board in components.boards:
        errors.extend(board_errors(components, board))
    for crate in components.crates:
        errors.extend(crate_errors(components, crate))
    return errors


def roots_of(argv: list[str], top: Path) -> list[Path]:
    return [top / argument for argument in argv] if argv else [top]


def crates_at(components: Components, levels: tuple[int, ...], key: str = "name") -> list[str]:
    """Gives the name or the path of each crate whose build level is in `levels`. A crate of device
    cores builds as one unit, so its build level is the highest level of its devices (SPH-PROC-042)."""
    return [getattr(crate, key) for crate in components.crates if highest(crate.support) in levels]


def main(argv: list[str]) -> int:
    top = Path(__file__).resolve().parent.parent
    if len(argv) > 1 and argv[1] in ("--names", "--paths", "--exclude"):
        components = read_components([top], top)
        if argv[1] == "--exclude":
            print(" ".join(f"--exclude {name}" for name in crates_at(components, (0, 1))))
        else:
            levels = tuple(int(level) for level in argv[2].split(","))
            print(" ".join(crates_at(components, levels, "name" if argv[1] == "--names" else "path")))
        return 0
    errors = check(read_components(roots_of(argv[1:], top), top))
    for error in errors:
        print(f"check-support: {error}", file=sys.stderr)
    if errors:
        return 1
    print("check-support: each target component states a valid level, and no level exceeds its parts")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
