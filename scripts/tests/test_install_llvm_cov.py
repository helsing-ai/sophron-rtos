# @relation(SPH-PROC-063, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the installer of the pinned cargo-llvm-cov. Run them with
`python3 -m unittest discover -s scripts/tests`. The tests give the script a local release directory,
so they reach no network."""

import hashlib
import io
import os
import re
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "install-llvm-cov.sh"


def archive_of(release: Path, name: str) -> None:
    """Writes an archive `name` into `release` with an executable `cargo-llvm-cov` that is not the
    pinned tool."""
    body = b"#!/bin/sh\necho 'cargo-llvm-cov 0.0.0'\n"
    with tarfile.open(release / name, "w:gz") as archive:
        member = tarfile.TarInfo("cargo-llvm-cov")
        member.size = len(body)
        member.mode = 0o755
        archive.addfile(member, io.BytesIO(body))


TRIPLES = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-unknown-linux-musl",
    "x86_64-unknown-linux-musl",
]


def release_in(work: Path) -> tuple[Path, str]:
    """Writes one archive into `work/release` under the name of each platform, and gives the
    directory and the SHA-256 of the archive. The files are copies of one archive, because gzip
    writes the file name into its header, and the script fetches the archive of its own platform."""
    release = work / "release"
    release.mkdir()
    archive_of(release, "archive.tar.gz")
    body = (release / "archive.tar.gz").read_bytes()
    for triple in TRIPLES:
        (release / f"cargo-llvm-cov-{triple}.tar.gz").write_bytes(body)
    return release, hashlib.sha256(body).hexdigest()


def install(work: Path, release: Path, digest: str | None = None) -> subprocess.CompletedProcess:
    env = {**os.environ, "LLVM_COV_RELEASE": release.as_uri()}
    if digest is not None:
        env["LLVM_COV_DIGEST"] = digest
    return subprocess.run([str(SCRIPT)], cwd=work, env=env, capture_output=True, text=True, check=False)


class Installer(unittest.TestCase):
    def test_an_archive_with_another_digest_is_refused(self) -> None:
        """An archive whose SHA-256 is not the pinned value of the platform installs nothing
        (SPH-PROC-063)."""
        with tempfile.TemporaryDirectory() as work:
            release, _ = release_in(Path(work))
            result = install(Path(work), release)
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn("not the pinned", result.stderr)
            self.assertFalse((Path(work) / "target/tools/bin/cargo-llvm-cov").exists())

    def test_an_archive_with_the_pinned_digest_is_installed(self) -> None:
        """An archive whose SHA-256 is the pinned value gives a binary that runs (SPH-PROC-063)."""
        with tempfile.TemporaryDirectory() as work:
            release, digest = release_in(Path(work))
            result = install(Path(work), release, digest)
            self.assertEqual(result.returncode, 0, result.stderr)
            binary = Path(work) / "target/tools/bin/cargo-llvm-cov"
            ran = subprocess.run([str(binary)], capture_output=True, text=True, check=True)
            self.assertEqual(ran.stdout.strip(), "cargo-llvm-cov 0.0.0")

    def test_an_install_with_the_pinned_stamp_is_reused(self) -> None:
        """A second run fetches nothing when the stamp holds the pinned digest."""
        with tempfile.TemporaryDirectory() as work:
            release, digest = release_in(Path(work))
            self.assertEqual(install(Path(work), release, digest).returncode, 0)
            for archive in release.iterdir():
                archive.unlink()
            result = install(Path(work), release, digest)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "", "a reused install prints nothing")

    def test_an_install_without_the_pinned_stamp_is_replaced(self) -> None:
        """A binary that the script did not install from the pinned archive is not trusted, even
        when it prints the pinned version (SPH-PROC-063)."""
        with tempfile.TemporaryDirectory() as work:
            release, digest = release_in(Path(work))
            bin_dir = Path(work) / "target/tools/bin"
            bin_dir.mkdir(parents=True)
            stranger = bin_dir / "cargo-llvm-cov"
            stranger.write_text("#!/bin/sh\necho 'cargo-llvm-cov 0.8.7'\n", encoding="utf-8")
            stranger.chmod(0o755)
            result = install(Path(work), release, digest)
            self.assertEqual(result.returncode, 0, result.stderr)
            ran = subprocess.run([str(stranger)], capture_output=True, text=True, check=True)
            self.assertEqual(ran.stdout.strip(), "cargo-llvm-cov 0.0.0")

    def test_each_platform_has_a_pinned_digest(self) -> None:
        """The script pins one SHA-256 for each platform of the development machines and the
        runners."""
        text = SCRIPT.read_text(encoding="utf-8")
        for platform in ["Darwin-arm64", "Darwin-x86_64", "Linux-aarch64", "Linux-x86_64"]:
            self.assertIn(f"{platform})", text)
        self.assertEqual(len(re.findall(r"^\s+digest=[0-9a-f]{64} ;;$", text, re.MULTILINE)), 4)


if __name__ == "__main__":
    unittest.main()
