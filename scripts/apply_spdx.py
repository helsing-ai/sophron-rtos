# @relation(SPH-PROC-056, SPH-PROC-057, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Writes the SPDX header of each public source file that has none (SPH-PROC-056).

A public file is a file that git tracks outside the internal directory. The script writes these two
lines into each public file whose kind can hold a comment, and that holds no SPDX header:
REUSE-IgnoreStart

    SPDX-FileCopyrightText: 2026 Helsing GmbH
    SPDX-License-Identifier: <licence>
REUSE-IgnoreEnd

Each public file of Helsing has the licence Apache-2.0 (SPH-PROC-057). The script puts the lines
after a `#!` interpreter line or an HTML document type, and after a `@relation(..., scope=file)`
marker that starts the file, also when the marker is in a block comment. Else it puts them at the
start of the file. A marker must stay the first content of the file, or StrictDoc and tracey ignore
it.

The script does not change a file of a crate that holds third-party code: each such file states the
licence of its origin. `REUSE.toml` gives the licence of each file that cannot hold a comment.

Usage: apply_spdx.py [--check]

With `--check`, the script writes nothing and exits with a failure when a file needs a header.
"""

import subprocess
import sys
from pathlib import Path

TOP = Path(__file__).resolve().parent.parent
INTERNAL = "internal/"
COPYRIGHT = "2026 Helsing GmbH"

# The directories of third-party code. Each file in them keeps the licence of its origin.
THIRD_PARTY = ("crates/lib/exfat/", "crates/lib/usb-device/", "crates/lib/usbd-serial/")

# The comment form of each kind of file, by suffix or by file name.
LINE_COMMENT = {
    ".rs": "//", ".c": "//", ".h": "//", ".cpp": "//", ".c4": "//", ".JLinkScript": "//",
    ".styx": "//", ".py": "#", ".sh": "#", ".toml": "#", ".yml": "#", ".gdb": "#",
}
NAME_COMMENT = {"cmath": "//", "Makefile": "#", "justfile": "#", ".gitignore": "#", "CODEOWNERS": "#"}
BLOCK_COMMENT = {".ld": ("/*", "*/"), ".x": ("/*", "*/"), ".md": ("<!--", "-->"), ".html": ("<!--", "-->")}


def licence_of(path: str) -> str:
    """Gives the licence of a public file of Helsing (SPH-PROC-057)."""
    del path
    return "Apache-2.0"


# REUSE-IgnoreStart
def header_of(path: str) -> list[str] | None:
    """Gives the header lines of a file, or None when its kind holds no comment."""
    name = Path(path).name
    suffix = Path(path).suffix
    tags = [f"SPDX-FileCopyrightText: {COPYRIGHT}", f"SPDX-License-Identifier: {licence_of(path)}"]
    prefix = LINE_COMMENT.get(suffix) or NAME_COMMENT.get(name)
    if prefix is not None:
        return [f"{prefix} {tag}" for tag in tags]
    block = BLOCK_COMMENT.get(suffix)
    if block is not None:
        opening, closing = block
        return [f"{opening} {tag} {closing}" for tag in tags]
    return None


# REUSE-IgnoreEnd


def is_file_marker(line: str) -> bool:
    """Tells whether a line holds a file-scope traceability marker."""
    return "@relation(" in line and "scope=file" in line


def leading_lines(lines: list[str]) -> int:
    """Gives the count of lines at the start of a file that must stay before the header: an
    interpreter line or an HTML document type, then a file-scope marker. A marker inside a block
    comment that opens on the first line keeps the whole comment before the header."""
    count = 0
    if count < len(lines) and (lines[count].startswith("#!") or lines[count].lower().startswith("<!doctype")):
        count += 1
    if count < len(lines) and is_file_marker(lines[count]):
        return count + 1
    opens_block = count < len(lines) and lines[count].lstrip().startswith("/*") and "*/" not in lines[count]
    if opens_block and count + 1 < len(lines) and is_file_marker(lines[count + 1]):
        end = next(index for index in range(count, len(lines)) if "*/" in lines[index])
        return end + 1
    return count


def with_header(text: str, header: list[str]) -> str:
    """Gives the text of a file with the header after the lines that must stay first."""
    lines = text.splitlines(keepends=True)
    block = "".join(f"{line}\n" for line in header)
    count = leading_lines(lines)
    return "".join(lines[:count]) + block + "".join(lines[count:])


def public_files() -> list[str]:
    """Gives each file that git tracks outside the internal directory, with no symbolic link."""
    listed = subprocess.run(["git", "-C", str(TOP), "ls-files"], check=True, capture_output=True, text=True)
    return [path for path in listed.stdout.splitlines()
            if not path.startswith(INTERNAL) and not (TOP / path).is_symlink()]


def main(argv: list[str]) -> int:
    check = "--check" in argv[1:]
    missing = []
    for path in public_files():
        if path.startswith(THIRD_PARTY):
            continue
        header = header_of(path)
        if header is None:
            continue
        file = TOP / path
        text = file.read_text(encoding="utf-8")
        # REUSE-IgnoreStart
        if "SPDX-License-Identifier:" in text:
            # REUSE-IgnoreEnd
            continue
        missing.append(path)
        if not check:
            file.write_text(with_header(text, header), encoding="utf-8")
    if check and missing:
        for path in missing:
            print(f"apply-spdx: {path} holds no SPDX header", file=sys.stderr)
        return 1
    print(f"apply-spdx: {'checked' if check else 'wrote'} {len(missing)} files")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
