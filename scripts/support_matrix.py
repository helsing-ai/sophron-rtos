# @relation(SPH-PROC-047, SPH-PROC-048, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Writes the support matrix from the support level that each target component states (SPH-PROC-047).

A page holds each table between the markers `<!-- support-table: NAME -->` and
`<!-- end support-table -->`. The tables are `boards`, `arch`, `chip`, `drivers`, `sensors`,
`protocols`, `controllers`, `features` and `demonstrations`. Each table shows the level that a component meets and
the target level that it states. The device cores go into the table of their class, with their part
and their transport (SPH-PROC-048). A page of the public book shows the public components only. A page in the
internal directory shows the internal components only, so that the two matrices together hold
each component one time.

Usage:
  support_matrix.py          rewrite the tables in place
  support_matrix.py --check  fail when a table differs from the declarations
"""

import re
import sys
from pathlib import Path

from check_support import LEVEL_NAMES, Components, Crate, lowest, read_components

INTERNAL = "internal"
PAGES = ("docs/book/src", f"{INTERNAL}/docs")
START = re.compile(r"^<!-- support-table: ([a-z-]+) -->$")
END = "<!-- end support-table -->"


def level(support: object) -> str:
    value = lowest(support)
    return "—" if value is None else f"{value} {LEVEL_NAMES[value]}"


def device_rows(components: Components, kind: str) -> list[tuple[dict, str, object]]:
    """Gives the facts, the feature name and the level of each device core of the class `kind`."""
    rows = []
    for crate in components.crates:
        if crate.layer != "library" or not isinstance(crate.support, dict):
            continue
        for device, value in crate.support.items():
            entry = crate.devices.get(device) or {}
            if entry.get("class") == kind:
                rows.append((entry, device, value))
    return sorted(rows, key=lambda row: (row[0].get("part", ""), row[0].get("kind", ""), row[1]))


def code(text: str) -> str:
    return f"`{text}`"


def board_label(path: str) -> str:
    """Gives `family/board` of a declaration path: two families can each hold a board of one name."""
    parts = Path(path).parts
    return code(f"{parts[-2]}/{Path(path).stem}")


def short(crate: Crate) -> str:
    return crate.path.rsplit("/", 1)[-1] if crate.layer != "host" else "host"


def table(header: list[str], rows: list[list[str]]) -> list[str]:
    lines = ["| " + " | ".join(header) + " |", "|" + " --- |" * len(header)]
    lines.extend("| " + " | ".join(row) + " |" for row in rows)
    return lines


def boards_of_crate(components: Components, crate: Crate) -> list[str]:
    """Gives the boards that use an architecture or a chip layer crate."""
    names = []
    for board in components.boards:
        if board.fixture:
            continue
        architectures = [name.removesuffix("-hf") for name in board.architectures]
        uses = (crate.layer == "host" and board.chip == "host") or (
            crate.layer == "arch" and short(crate) in architectures
        ) or (crate.layer == "chip" and short(crate) == board.chip)
        if uses:
            names.append(board_label(board.path))
    return names


def render_table(name: str, components: Components) -> list[str]:
    crates = sorted((crate for crate in components.crates if not crate.fixture), key=lambda crate: crate.path)
    if name == "boards":
        rows = [
            [board_label(board.path), code(board.path), ", ".join(map(code, board.architectures)),
             code(board.chip), level(board.support), level(board.target)]
            for board in components.boards if not board.fixture
        ]
        return table(["Board", "Declaration", "Architecture layers", "Chip layer", "Level", "Target"], rows)
    if name in ("arch", "chip"):
        layers = ("arch", "host") if name == "arch" else ("chip", "host")
        rows = [
            [code(short(crate)), code(crate.path), ", ".join(boards_of_crate(components, crate)) or "—",
             level(crate.support), level(crate.target)]
            for crate in crates if crate.layer in layers
        ]
        title = "Architecture layer" if name == "arch" else "Chip layer"
        return table([title, "Crate", "Boards", "Level", "Target"], rows)
    if name == "drivers":
        rows = [[code(crate.path), crate.profile, level(crate.support), level(crate.target)]
                for crate in crates if crate.layer == "driver"]
        return table(["Driver", "Profile", "Level", "Target"], rows)
    if name == "sensors":
        rows = [[entry["part"], entry["kind"], entry["transport"], code(device), level(value)]
                for entry, device, value in device_rows(components, "sensor")]
        return table(["Part", "What it is", "Transport", "Feature", "Level"], rows)
    if name == "protocols":
        rows = [[entry["part"], entry["kind"], entry["transport"], code(device), level(value)]
                for entry, device, value in device_rows(components, "protocol")]
        return table(["Protocol", "What it reaches", "Transport", "Feature", "Level"], rows)
    if name == "controllers":
        rows = [[entry["part"], entry["kind"], entry["transport"], code(device), level(value)]
                for entry, device, value in device_rows(components, "controller")]
        return table(["Part", "What it is", "Management transport", "Feature", "Level"], rows)
    if name == "features":
        rows = [[entry["kind"], code(device), level(value)] for entry, device, value in device_rows(components, "feature")]
        return table(["What it does", "Feature", "Level"], rows)
    if name == "demonstrations":
        rows = [
            [code(crate.path), ", ".join(board_label(path) for path in crate.boards) or "—", level(crate.support),
             level(crate.target)]
            for crate in crates if crate.layer == "demonstration"
        ]
        return table(["Demonstration crate", "Boards", "Level", "Target"], rows)
    raise ValueError(f"unknown support table {name}")


def scope(components: Components, internal: bool) -> Components:
    """Gives the internal components or the public components only."""

    def keep(path: str) -> bool:
        return path.startswith(f"{INTERNAL}/") == internal

    return Components(
        [board for board in components.boards if keep(board.path)],
        [crate for crate in components.crates if keep(crate.path)],
    )


def render(text: str, components: Components) -> str:
    """Rewrites each marked table of a page."""
    lines = []
    inside = False
    for line in text.split("\n"):
        match = START.match(line)
        if match:
            lines.append(line)
            lines.extend(render_table(match.group(1), components))
            inside = True
            continue
        if inside:
            if line == END:
                inside = False
                lines.append(line)
            continue
        lines.append(line)
    if inside:
        raise ValueError("a support table has no end marker")
    return "\n".join(lines)


def pages(top: Path) -> list[Path]:
    found = []
    for directory in PAGES:
        if (top / directory).is_dir():
            found.extend(path for path in sorted((top / directory).glob("**/*.md"))
                         if "<!-- support-table: " in path.read_text(encoding="utf-8"))
    return found


def main(argv: list[str]) -> int:
    top = Path(__file__).resolve().parent.parent
    roots = [top] + ([top / INTERNAL] if (top / INTERNAL / "Cargo.toml").is_file() else [])
    components = read_components(roots, top)
    status = 0
    for page in pages(top):
        internal = page.relative_to(top).as_posix().startswith(f"{INTERNAL}/")
        text = page.read_text(encoding="utf-8")
        rendered = render(text, scope(components, internal))
        if len(argv) > 1 and argv[1] == "--check":
            if rendered != text:
                print(f"support-matrix: {page.relative_to(top)} differs from the declarations; run just support-matrix",
                      file=sys.stderr)
                status = 1
        elif rendered != text:
            page.write_text(rendered, encoding="utf-8")
            print(f"support-matrix: wrote {page.relative_to(top)}")
    return status


if __name__ == "__main__":
    sys.exit(main(sys.argv))
