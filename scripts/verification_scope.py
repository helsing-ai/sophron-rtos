# @relation(SPH-PROC-073, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Writes the tables of the verification scope page from the source (SPH-PROC-073).

The page `docs/book/src/verification-scope.md` holds each table between the markers
`<!-- verification-scope: NAME -->` and `<!-- end verification-scope -->`. The page holds each
table of `TABLES`, and the check fails when one is missing. The tables cover each crate below
`crates/`, and read these facts of the source:

- A Kani harness is a function with a `#[kani::proof]` or a `#[kani::proof_for_contract]`
  attribute below `src/`. Its property is the first paragraph of its doc comment, and the list
  after it when the paragraph ends with a colon.
- A proved F* module is a module that `scripts/prove-fstar.sh` gives to F* to prove. A function of
  the module has a contract when it has a hax `ensures` attribute.
- A fuzz target is a `[[bin]]` of `fuzz/Cargo.toml`. It uses a crate when its source names the
  library of the crate, also when it names only a type or a constant. Its description comes from
  its `//!` doc comment, as the property of a harness comes from its doc comment.
- The MC/DC measurement covers each crate that states `mcdc = true` in `[package.metadata.helsing]`:
  the recipe `mcdc` measures the same list.
- A crate has a host test when a file below `src/` or `tests/` holds a `#[test]` function.
- A device core is a device of the `support` table of a library. Its module is the module that the
  feature of the device gates. A harness or a fuzz target covers the device core whose module holds
  it or whose module it names; the longest module path wins.

Usage:
  verification_scope.py          rewrite the tables in place
  verification_scope.py --check  fail when a table differs from the source
"""

import re
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

from check_support import read_metadata

PAGE = "docs/book/src/verification-scope.md"
PROVE_FSTAR = "scripts/prove-fstar.sh"
FUZZ = "fuzz"
START = re.compile(r"^<!-- verification-scope: ([a-z-]+) -->$")
END = "<!-- end verification-scope -->"
TABLES = ("summary", "tests", "kani", "fstar", "fuzz", "mcdc", "device-cores", "gaps")
# The layers of the crates below `crates/`, in the order of the page, with their names.
LAYERS = {
    "kernel": "Kernel",
    "arch": "Architecture layer",
    "chip": "Chip layer",
    "driver": "Driver",
    "library": "Library",
    "tool": "Tool",
    "host": "Host port",
}
NONE = "—"
FUNCTION = re.compile(r"\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?fn (\w+)")
HARNESS = re.compile(r"^\s*#\[kani::proof(?:_for_contract\(.*\))?\]")
UNWIND = re.compile(r"#\[kani::unwind\((\d+)\)\]")
CONTRACT = ("hax_lib::ensures(", "impl_fn_decoration(ensures,")
GATED = re.compile(r'#\[cfg\(feature = "(\w+)"\)\]\s*\n\s*(?:pub(?:\([^)]*\))?\s+)?mod (\w+);')
PROVED = re.compile(r"^add (\S+) \\\n\s*'[^']*' \\\n\s*'([^']*)'$", re.MULTILINE)
ADD = re.compile(r"^add \S+ \\$", re.MULTILINE)


@dataclass
class Harness:
    """A Kani harness."""

    name: str
    # The source file, relative to `src/`.
    file: str
    module: list[str]
    unwind: int | None
    property: str


@dataclass
class Crate:
    """A crate below `crates/` and the facts of its source."""

    name: str
    path: str
    library: str
    layer: str
    profile: str
    mcdc: bool
    tests: bool
    harnesses: list[Harness] = field(default_factory=list)
    # The functions with an `ensures` contract, by F* module.
    contracts: dict[str, list[str]] = field(default_factory=dict)
    # The module path of each device core, by device name.
    devices: dict[str, list[str]] = field(default_factory=dict)
    # What each device core is: its part, or its kind for a device core with no part.
    device_parts: dict[str, str] = field(default_factory=dict)


@dataclass
class Target:
    """A fuzz target."""

    name: str
    description: str
    # The module paths that the source names below the library of each crate, by package name.
    uses: dict[str, list[list[str]]]


@dataclass
class Scope:
    """The facts of the tree that the page shows."""

    crates: list[Crate]
    targets: list[Target]
    # The proved F* modules, by crate directory.
    proved: dict[str, list[str]]


def module_path(source: Path, directory: Path) -> list[str]:
    """Gives the module path of a source file of a crate. `#[path]` is not permitted
    (HA-SEPARATE-TESTS), so the path follows the file layout."""
    parts = list(source.relative_to(directory / "src").with_suffix("").parts)
    if parts[-1] in ("lib", "main", "mod"):
        parts.pop()
    return parts


def read_doc(lines: list[str], index: int) -> list[str]:
    """Gives the paragraphs of the `///` doc comment above line `index`, past the attributes and
    plain comments between them, without the StrictDoc marker lines."""
    doc = []
    cursor = index - 1
    while cursor >= 0:
        line = lines[cursor].strip()
        if line.startswith("///"):
            doc.append(line[3:].strip())
        elif not (line.startswith(("#[", "//")) or line.endswith(")]")):
            break
        cursor -= 1
    return paragraphs(reversed(doc))


def paragraphs(lines) -> list[str]:
    """Gives the paragraphs of the lines of a comment, without the StrictDoc marker lines and
    without the marker of each list item."""
    found = [[]]
    for part in lines:
        if "@relation(" in part:
            continue
        if part:
            found[-1].append(part.removeprefix("- "))
        elif found[-1]:
            found.append([])
    return [" ".join(paragraph) for paragraph in found if paragraph]


def lead(found: list[str]) -> str:
    """Gives the first paragraph of a comment. A first paragraph that ends with a colon introduces
    a list, so the list follows it."""
    if len(found) > 1 and found[0].endswith(":"):
        return f"{found[0]} {found[1]}"
    return next(iter(found), "")


def read_harnesses(directory: Path) -> list[Harness]:
    """Gives each Kani harness below `src/` of a crate, in file order."""
    found = []
    for path in sorted((directory / "src").glob("**/*.rs")):
        lines = path.read_text(encoding="utf-8").split("\n")
        for index, line in enumerate(lines):
            if not HARNESS.match(line):
                continue
            cursor = index
            unwind = None
            while not FUNCTION.match(lines[cursor]):
                bound = UNWIND.search(lines[cursor])
                if bound:
                    unwind = int(bound.group(1))
                cursor += 1
            found.append(Harness(
                name=FUNCTION.match(lines[cursor]).group(1),
                file=path.relative_to(directory / "src").as_posix(),
                module=module_path(path, directory),
                unwind=unwind,
                property=lead(read_doc(lines, index)),
            ))
    return found


def fstar_module(library: str, module: list[str]) -> str:
    """Gives the name of the F* module that hax extracts from a Rust module."""
    return ".".join([library.capitalize(), *(part.capitalize() for part in module)])


def read_contracts(directory: Path, library: str) -> dict[str, list[str]]:
    """Gives each function below `src/` of a crate that has a hax `ensures` contract, by F*
    module, in file order. A method states its contract as an `impl_fn_decoration`, which names
    its type."""
    found: dict[str, list[str]] = {}
    for path in sorted((directory / "src").glob("**/*.rs")):
        lines = path.read_text(encoding="utf-8").split("\n")
        module = fstar_module(library, module_path(path, directory))
        for index, line in enumerate(lines):
            if not any(marker in line for marker in CONTRACT):
                continue
            last = index
            while not FUNCTION.match(lines[last]):
                last += 1
            owner = method_owner(" ".join(part.strip() for part in lines[index:last]))
            found.setdefault(module, []).append("::".join([*owner, FUNCTION.match(lines[last]).group(1)]))
    return found


def method_owner(attributes: str) -> list[str]:
    """Gives the type of a method whose contract is a hax `impl_fn_decoration`, as one path segment,
    or no segment for a free function. The type is the fourth argument of the decoration."""
    _, found, rest = attributes.partition("impl_fn_decoration(")
    if not found:
        return []
    arguments = top_level_split(rest[:balanced_end(rest)])
    return [arguments[3].split("<")[0].strip()]


def top_level_split(text: str) -> list[str]:
    """Splits `text` at each comma outside parentheses and angle brackets."""
    parts, depth, start = [], 0, 0
    for position, character in enumerate(text):
        if character in "(<":
            depth += 1
        elif character in ")>" and not text[position - 1:position + 1] == "->":
            depth -= 1
        elif character == "," and depth == 0:
            parts.append(text[start:position])
            start = position + 1
    return [*parts, text[start:]]


def balanced_end(text: str) -> int:
    """Gives the length of the leading part of `text` before the parenthesis that closes the
    attribute call."""
    depth = 0
    for position, character in enumerate(text):
        if character == "(":
            depth += 1
        elif character == ")":
            if depth == 0:
                return position
            depth -= 1
    raise ValueError(f"the attribute has no end: {text}")


def read_proved(text: str) -> dict[str, list[str]]:
    """Gives the F* modules that the proof script proves, by crate directory. Each entry of its
    list is a call `add DIRECTORY FILTER MODULES`, on three lines."""
    found = {directory: [name.removesuffix(".fst") for name in modules.split()]
             for directory, modules in PROVED.findall(text)}
    if not found or len(found) != len(ADD.findall(text)):
        raise ValueError(f"{PROVE_FSTAR}: an entry of the list of the extracted code is not "
                         "`add DIRECTORY FILTER MODULES` on three lines")
    return found


def read_device_modules(directory: Path, devices: list[str]) -> dict[str, list[str]]:
    """Gives the module path of each device core of a crate: the module that the feature of the
    device gates."""
    modules = {}
    for path in sorted((directory / "src").glob("**/*.rs")):
        for feature, name in GATED.findall(path.read_text(encoding="utf-8")):
            if feature in devices:
                modules[feature] = [*module_path(path, directory), name]
    missing = sorted(set(devices) - set(modules))
    if missing:
        raise ValueError(f"{directory}: no module is gated by the feature of the device {', '.join(missing)}")
    return modules


def device_of(modules: dict[str, list[str]], path: list[str]) -> str | None:
    """Gives the device core whose module holds the module path `path`: the longest match."""
    found = [device for device, module in modules.items() if path[:len(module)] == module]
    return max(found, key=lambda device: len(modules[device]), default=None)


def has_tests(directory: Path) -> bool:
    sources = [*(directory / "src").glob("**/*.rs"), *(directory / "tests").glob("**/*.rs")]
    return any("#[test]" in path.read_text(encoding="utf-8") for path in sources)


def read_crates(top: Path, metadata: dict) -> list[Crate]:
    """Gives each crate below `crates/` of the workspace, in the order of `LAYERS` and then of its
    path."""
    crates = []
    for package in metadata["packages"]:
        directory = Path(package["manifest_path"]).parent
        path = directory.resolve().relative_to(top.resolve()).as_posix()
        if not path.startswith("crates/"):
            continue
        helsing = (package.get("metadata") or {}).get("helsing") or {}
        layer = helsing.get("layer", "")
        if layer not in LAYERS:
            raise ValueError(f"{path}: the layer {layer!r} is not a layer below crates/")
        library = next((target["name"] for target in package["targets"] if "lib" in target["kind"]),
                       package["name"].replace("-", "_"))
        support = helsing.get("support")
        devices = sorted(support) if isinstance(support, dict) else []
        facts = {device: (helsing.get("devices") or {}).get(device) or {} for device in devices}
        crates.append(Crate(
            name=package["name"],
            path=path,
            library=library,
            layer=layer,
            profile=helsing.get("profile", ""),
            mcdc=helsing.get("mcdc") is True,
            tests=has_tests(directory),
            harnesses=read_harnesses(directory),
            contracts=read_contracts(directory, library),
            devices=read_device_modules(directory, devices) if devices else {},
            device_parts={device: entry.get("part") or entry.get("kind", "") for device, entry in facts.items()},
        ))
    return sorted(crates, key=lambda crate: (list(LAYERS).index(crate.layer), crate.path))


def library_names(metadata: dict) -> dict[str, str]:
    """Gives the name of the library target of each package, by package name."""
    return {package["name"]: target["name"] for package in metadata["packages"]
            for target in package["targets"] if "lib" in target["kind"]}


def read_targets(directory: Path, libraries: dict[str, str]) -> list[Target]:
    """Gives each fuzz target of the fuzz crate, in the order of its manifest. A dependency that
    the manifest renames is named by its key in the source; another is named by its library."""
    manifest = tomllib.loads((directory / "Cargo.toml").read_text(encoding="utf-8"))
    names = {}
    for key, value in manifest.get("dependencies", {}).items():
        if not isinstance(value, dict) or "path" not in value:
            continue
        package = value.get("package", key)
        renamed = "package" in value
        names[package] = key.replace("-", "_") if renamed else libraries.get(package, package.replace("-", "_"))
    targets = []
    for entry in manifest.get("bin", []):
        text = (directory / entry["path"]).read_text(encoding="utf-8")
        uses = {}
        for package, library in names.items():
            if re.search(rf"\b{library}::", text):
                uses[package] = [path.split("::") for path in re.findall(rf"\b{library}::((?:\w+::)*\w+)", text)]
        inner = [line.strip()[3:].strip() for line in text.split("\n") if line.strip().startswith("//!")]
        targets.append(Target(entry["name"], lead(paragraphs(inner)), uses))
    return targets


def short(crate: Crate) -> str:
    return f"`{crate.path.removeprefix('crates/')}`"


def cell(text: str) -> str:
    """Gives a comment as the text of a table cell: a rustdoc link `[`name`]` becomes its code,
    because the book has no target for it."""
    return re.sub(r"\[(`[^`]+`)\](?!\()", r"\1", text).replace("|", "\\|") if text else NONE


def count(value: int) -> str:
    return str(value) if value else NONE


def table(header: list[str], rows: list[list[str]]) -> list[str]:
    lines = ["| " + " | ".join(header) + " |", "|" + " --- |" * len(header)]
    lines.extend("| " + " | ".join(row) + " |" for row in rows)
    return lines


def targets_of(scope: Scope, crate: Crate) -> list[Target]:
    return [target for target in scope.targets if crate.name in target.uses]


def device_harnesses(crate: Crate, device: str) -> int:
    return sum(1 for harness in crate.harnesses if device_of(crate.devices, harness.module) == device)


def device_targets(scope: Scope, crate: Crate, device: str) -> list[str]:
    return [target.name for target in targets_of(scope, crate)
            if any(device_of(crate.devices, path) == device for path in target.uses[crate.name])]


def proved_modules(scope: Scope, crate: Crate) -> list[str]:
    return scope.proved.get(crate.path, [])


def covered(scope: Scope, crate: Crate) -> bool:
    return bool(crate.harnesses or proved_modules(scope, crate) or targets_of(scope, crate) or crate.mcdc)


def render_table(name: str, scope: Scope) -> list[str]:
    if name == "summary":
        rows = [[short(crate), LAYERS[crate.layer], crate.profile, count(len(crate.harnesses)),
                 count(len(proved_modules(scope, crate))), count(len(targets_of(scope, crate))),
                 "✓" if crate.mcdc else NONE] for crate in scope.crates]
        return table(["Crate", "Layer", "Profile", "Kani harnesses", "F\\* modules", "Fuzz targets", "MC/DC"], rows)
    if name == "tests":
        missing = [short(crate) for crate in scope.crates if not crate.tests]
        if not missing:
            return ["Each crate below `crates/` has host tests."]
        return ["Each crate below `crates/` has host tests, except these crates: " + ", ".join(missing) + "."]
    if name == "kani":
        lines = []
        for crate in scope.crates:
            if not crate.harnesses:
                continue
            rows = [[f"`{harness.name}`", f"`{harness.file}`", NONE if harness.unwind is None else str(harness.unwind),
                     cell(harness.property)] for harness in crate.harnesses]
            lines += [f"### {short(crate)}", "", *table(["Harness", "File", "Unwind", "Property"], rows), ""]
        return lines[:-1]
    if name == "fstar":
        rows = [[short(crate), f"`{module}`", ", ".join(f"`{function}`" for function in crate.contracts.get(module, []))
                 or NONE] for crate in scope.crates for module in sorted(proved_modules(scope, crate))]
        return table(["Crate", "F\\* module", "Functions with an `ensures` contract"], rows)
    if name == "fuzz":
        paths = {crate.name: crate for crate in scope.crates}
        rows = [[f"`{target.name}`", cell(target.description),
                 ", ".join(short(paths[package]) for package in sorted(target.uses, key=lambda name: paths[name].path)
                           if package in paths) or NONE] for target in scope.targets]
        return table(["Target", "What it fuzzes", "Crates that it uses"], rows)
    if name == "mcdc":
        return [f"- {short(crate)}" for crate in scope.crates if crate.mcdc]
    if name == "device-cores":
        rows = [[f"`{device}`", short(crate), cell(crate.device_parts[device]), count(device_harnesses(crate, device)),
                 ", ".join(f"`{target}`" for target in device_targets(scope, crate, device)) or NONE]
                for crate in scope.crates for device in sorted(crate.devices)]
        return table(["Device core", "Crate", "What it is", "Kani harnesses", "Fuzz targets"], rows)
    if name == "gaps":
        rows = [[short(crate), LAYERS[crate.layer], crate.profile] for crate in scope.crates
                if not covered(scope, crate)]
        rows += [[f"`{device}` of {short(crate)}", "Device core", crate.profile]
                 for crate in scope.crates if covered(scope, crate) for device in sorted(crate.devices)
                 if not device_harnesses(crate, device) and not device_targets(scope, crate, device)]
        return table(["Crate or device core", "Layer", "Profile"], rows)
    raise ValueError(f"unknown verification scope table {name}")


def render(text: str, scope: Scope) -> str:
    """Rewrites each marked table of the page, and fails when a table of `TABLES` is missing."""
    lines = []
    found = []
    inside = False
    for line in text.split("\n"):
        match = START.match(line)
        if match:
            lines.append(line)
            lines.extend(render_table(match.group(1), scope))
            found.append(match.group(1))
            inside = True
            continue
        if inside:
            if line == END:
                inside = False
                lines.append(line)
            continue
        lines.append(line)
    if inside:
        raise ValueError("a verification scope table has no end marker")
    missing = [name for name in TABLES if name not in found]
    if missing:
        raise ValueError(f"the page lacks the tables {', '.join(missing)}")
    return "\n".join(lines)


def read_scope(top: Path) -> Scope:
    """Reads the facts of the tree, and fails when the proof script names a directory that holds no
    crate below `crates/`."""
    metadata = read_metadata(top)
    crates = read_crates(top, metadata)
    proved = read_proved((top / PROVE_FSTAR).read_text(encoding="utf-8"))
    unknown = sorted(set(proved) - {crate.path for crate in crates})
    if unknown:
        raise ValueError(f"{PROVE_FSTAR} proves modules of {', '.join(unknown)}, which holds no crate below crates/")
    return Scope(crates, read_targets(top / FUZZ, library_names(metadata)), proved)


def main(argv: list[str]) -> int:
    top = Path(__file__).resolve().parent.parent
    page = top / PAGE
    text = page.read_text(encoding="utf-8")
    rendered = render(text, read_scope(top))
    if rendered == text:
        return 0
    if len(argv) > 1 and argv[1] == "--check":
        print(f"verification-scope: {PAGE} differs from the source; run just verification-scope", file=sys.stderr)
        return 1
    page.write_text(rendered, encoding="utf-8")
    print(f"verification-scope: wrote {PAGE}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
