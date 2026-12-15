#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Validates the LikeC4 architecture model, and builds the architecture site into
# public/architecture. The first argument is the URL path of the site. A view that fails layout is
# dropped silently from the site, so the build log is checked. The LikeC4 version is the pin of the
# justfile. The script needs Node and no other tool, so CI runs it on a Node image.
set -euo pipefail
cd "$(dirname "$0")/.."
base="${1:-/}"
version="$(sed -n 's/^likec4_version := "\(.*\)"$/\1/p' justfile)"
[[ -n $version ]] || { echo "check-arch: no likec4_version in the justfile" >&2; exit 1; }
npx -y "likec4@${version}" validate architecture
mkdir -p build
rm -rf public/architecture
npx -y "likec4@${version}" build architecture -o public/architecture \
    --base "${base%/}/architecture/" --use-hash-history --no-use-dot 2>&1 | tee build/site-likec4.log
if grep -q 'Fail layout' build/site-likec4.log; then echo "check-arch: a view failed layout" >&2; exit 1; fi
