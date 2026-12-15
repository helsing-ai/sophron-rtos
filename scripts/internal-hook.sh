#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs the internal hook of an event, the script internal/hooks/EVENT.sh, with the other arguments.
# When the internal directory does not exist, the script does nothing. When it exists, a missing
# hook is an error.
#
# Usage: internal-hook.sh EVENT [ARGUMENT...]
#
#   images SYSTEM MANIFEST IMAGE...   after a recipe builds the images of a system
#   qemu-images                       after a recipe builds the QEMU systems
#   coverage TOOLCHAIN                after the coverage run of the public crates
set -euo pipefail
event=${1:?give the event}
shift
if [ ! -d internal ]; then
  exit 0
fi
exec "./internal/hooks/$event.sh" "$@"
