#!/usr/bin/env bash
# @relation(SPH-PERF-001, SPH-PERF-002, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Builds the window plugin of `just perf-qemu` against the plugin header of the QEMU on the path, and
# prints the path of the plugin. The plugin API changes between QEMU releases, so the header must
# come from the QEMU that loads the plugin: the script finds it in the `include` directory next to
# the `bin` directory of `qemu-system-arm`, after it resolves each symbolic link. Homebrew and
# nixpkgs both install it there.
#
# The plugin needs the public layout of two GLib array types and three GLib functions, which the
# QEMU process provides at load time. A small header states them, so the build needs no GLib
# headers and no pkg-config.
#
# Usage: build-qemu-plugin.sh OUTPUT_DIRECTORY
set -euo pipefail
out="$1"
qemu=$(command -v qemu-system-arm) || { echo "build-qemu-plugin: no qemu-system-arm on the path" >&2; exit 1; }
# `readlink -f` is in macOS 13 and later and in GNU coreutils.
prefix=$(dirname "$(dirname "$(readlink -f "$qemu")")")
header="$prefix/include/qemu-plugin.h"
if [ ! -f "$header" ]; then
  echo "build-qemu-plugin: $header does not exist; the QEMU on the path installs no plugin header" >&2
  exit 1
fi
cc=${CC:-cc}
mkdir -p "$out"
case "$(uname)" in
  Darwin) plugin="$out/libwindow.dylib"; link=(-undefined dynamic_lookup) ;;
  *) plugin="$out/libwindow.so"; link=() ;;
esac
shim="$out/glib-shim"
mkdir -p "$shim"
cat > "$shim/glib.h" <<'EOF'
/* The public layouts of the GLib arrays, and the GLib functions that the plugin calls. */
typedef struct _GArray { char *data; unsigned int len; } GArray;
typedef struct _GByteArray { unsigned char *data; unsigned int len; } GByteArray;
GByteArray *g_byte_array_new(void);
void g_byte_array_set_size(GByteArray *array, unsigned int length);
char *g_array_free(GArray *array, int free_segment);
EOF
"$cc" -shared -fPIC -O2 -Wall -Werror -std=c11 -D_DEFAULT_SOURCE -I"$shim" -I"$prefix/include" \
  -o "$plugin" scripts/qemu-plugins/window.c "${link[@]}"
echo "$plugin"
