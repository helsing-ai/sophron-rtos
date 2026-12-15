#!/usr/bin/env bash
# @relation(SPH-PROC-063, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Installs the pinned prebuilt cargo-llvm-cov into target/tools/bin, so that CI and a local run of
# `just mcdc` use one version (SPH-PROC-063). The script refuses an archive whose SHA-256 is not the
# pinned value of its platform. It records the digest of the installed archive in a stamp file, and
# does nothing when the stamp holds the pinned digest.
#
# Usage: install-llvm-cov.sh, then put target/tools/bin first in PATH. For the tests of the script,
# LLVM_COV_RELEASE replaces the URL of the release directory and LLVM_COV_DIGEST the pinned digest.
set -euo pipefail
version=0.8.7
dir=target/tools/bin
release=${LLVM_COV_RELEASE:-https://github.com/taiki-e/cargo-llvm-cov/releases/download/v$version}

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) triple=aarch64-apple-darwin
    digest=3efee732ed7e9a653e20d96c930e0ec799901289cce90f46bb20f627e2c0d2e9 ;;
  Darwin-x86_64) triple=x86_64-apple-darwin
    digest=288ce0cb976207a9a1ad5af4d7ec9a06c9af116727066fb2287df8d9d1026be9 ;;
  Linux-aarch64) triple=aarch64-unknown-linux-musl
    digest=b7bb2ad514166f3b19fc06874c577eefde0010e5ac571f9ae33ff45cd19a4785 ;;
  Linux-x86_64) triple=x86_64-unknown-linux-musl
    digest=967b5cc996c29d8baa52bbb4595ef1f53af35255af8e2036ddbc6468d7b523c7 ;;
  *) echo "install-llvm-cov: no pinned archive for $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac
digest=${LLVM_COV_DIGEST:-$digest}
stamp=$dir/cargo-llvm-cov.sha256

if [[ -x $dir/cargo-llvm-cov ]] && [[ -f $stamp ]] && [[ $(<"$stamp") == "$digest" ]]; then
  exit 0
fi

archive=$(mktemp)
trap 'rm -f "$archive"' EXIT
curl -sSfL -o "$archive" "$release/cargo-llvm-cov-$triple.tar.gz"
actual=$(python3 -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$archive")
if [[ $actual != "$digest" ]]; then
  echo "install-llvm-cov: the archive has SHA-256 $actual, not the pinned $digest" >&2
  exit 1
fi
mkdir -p "$dir"
rm -f "$stamp"
tar -xzf "$archive" -C "$dir" cargo-llvm-cov
echo "$digest" >"$stamp"
echo "install-llvm-cov: cargo-llvm-cov $version in $dir"
