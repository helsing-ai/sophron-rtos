#!/usr/bin/env bash
# @relation(SPH-PROC-012, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Writes the crate tables of the book from the metadata of each crate, so that a table does not go
# out of date. Each crate below crates/ states, in [package.metadata.helsing] of its
# Cargo.toml, its profile, its area and its role. A page holds each table between the markers
# `<!-- crate-table: NAME -->` and `<!-- end crate-table -->`.
#
#   crate-tables.sh [--check] [--with PAGES ROWS]
#                             rewrite the tables in place, or with --check fail when a table differs
#                             from its metadata or a crate lacks a key. With --with, the script also
#                             writes the tables of the pages below PAGES, and the command `ROWS NAME`
#                             gives the rows of each table that this script does not write.
#   crate-tables.sh --list KEY      print the directory of each crate whose KEY is true, or whose
#                                   profile is KEY (for the justfile)
#   crate-tables.sh --packages KEY  the same, as package names
set -euo pipefail
cd "$(dirname "$0")/.."

metadata="$(cargo metadata --locked --format-version 1 --no-deps)"

# Each public crate below crates/: name, directory, description and its helsing metadata.
crates() {
  jq -c '
    (.workspace_root + "/") as $root
    | .packages[]
    | select(.manifest_path | test("/crates/.+/Cargo.toml$"))
    | {name, description, dir: (.manifest_path | sub("/Cargo.toml$"; "") | ltrimstr($root)),
       lib: ([.targets[] | select(.kind | index("lib")) | .name][0] // (.name | gsub("-"; "_"))),
       h: (.metadata.helsing // {})}' <<<"$metadata" | LC_ALL=C sort
}

if [ "${1:-}" = "--list" ] || [ "${1:-}" = "--packages" ]; then
  field=dir
  if [ "$1" = "--packages" ]; then field=name; fi
  crates | jq -r --arg key "$2" --arg field "$field" \
    'select(.h[$key] == true or .h.profile == $key) | .[$field]' | tr '\n' ' '
  exit 0
fi

# Refuse a crate whose metadata lacks a key that the tables need.
missing="$(crates | jq -r 'select((.h.profile // "") == "" or (.h.area // "") == "" or (.h.role // "") == "") | .dir')"
if [ -n "$missing" ]; then
  echo "crate-tables: these crates lack profile, area or role in [package.metadata.helsing]:" >&2
  echo "$missing" >&2
  exit 1
fi

check=0
pages_root=""
rows=""
if [ "${1:-}" = "--check" ]; then check=1; shift; fi
if [ "${1:-}" = "--with" ]; then
  pages_root="${2:?give the directory of the pages}"
  rows="${3:?give the command that gives the rows}"
  shift 3
fi
if [ $# -ne 0 ]; then echo "crate-tables: unknown argument $1" >&2; exit 2; fi

# The rows of one table, by its name.
table() {
  case "$1" in
    api-*)
      local area="${1#api-}"
      echo "| Crate | Profile | Description |"
      echo "| --- | --- | --- |"
      crates | jq -r --arg area "$area" 'select(.h.area as $a | ($area | split(",")) | index($a))
        | "| [`\(.lib)`](../api/\(.lib)/index.html) | `\(.h.profile)` | \(.description // "") |"' ;;
    *)
      if [ -z "$rows" ]; then echo "crate-tables: unknown table $1" >&2; return 1; fi
      "$rows" "$1" ;;
  esac
}

# Rewrites each marked region of a page; prints the new page on stdout.
render() {
  local page="$1" name="" in_table=0
  while IFS= read -r line || [ -n "$line" ]; do
    if [[ "$line" =~ ^\<!--\ crate-table:\ ([a-z,-]+)\ --\>$ ]]; then
      name="${BASH_REMATCH[1]}"; in_table=1
      echo "$line"; table "$name"
      continue
    fi
    if [ "$in_table" = 1 ]; then
      if [ "$line" = "<!-- end crate-table -->" ]; then in_table=0; echo "$line"; fi
      continue
    fi
    echo "$line"
  done <"$page"
}

# A search that finds no page checks nothing, so it fails.
roots=(docs/book/src)
if [ -n "$pages_root" ]; then roots+=("$pages_root"); fi
pages="$(grep -rlE '^<!-- crate-table: ' "${roots[@]}")" || { echo "crate-tables: no page holds a crate table" >&2; exit 1; }
status=0
for page in $pages; do
  rendered="$(render "$page")"
  if [ "$check" = 1 ]; then
    if ! diff -q <(echo "$rendered") "$page" >/dev/null; then
      echo "crate-tables: $page differs from the crate metadata; run just crate-tables" >&2
      diff <(echo "$rendered") "$page" | head -20 >&2
      status=1
    fi
  else
    echo "$rendered" >"$page"
  fi
done
exit "$status"
