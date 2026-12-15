#!/usr/bin/env bash
# @relation(SPH-PORT-097, SPH-SHIM-057, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Checks the register access of each linked kernel image that the arguments name. Each volatile
# access function of `hs_sophron_register::access` calls no other function, so it holds no check
# that can call the panic handler (SPH-PORT-097). Each other function of `hs_sophron_register` that
# the compiler did not inline calls only those access functions. The chip layer and the
# architecture layer access each register through them (SPH-SHIM-057). An image with no access
# function also fails, so that a renamed crate does not pass with nothing checked.
#
# Usage: check-register-access.sh <kernel-elf> ...
set -euo pipefail
(( $# > 0 )) || { echo "usage: check-register-access.sh <kernel-elf> ..." >&2; exit 2; }

failed=0
for kernel in "$@"; do
  # awk reads the whole dump: rust-objdump exits 101 when its pipe closes early, and pipefail stops the
  # script.
  report=$(rust-objdump -d --no-show-raw-insn --demangle "$kernel" | awk '
    # The name of a function, without its hash and without the suffix of a local copy.
    function plain(name) {
      sub(/::h[0-9a-f]+/, "", name)
      sub(/ \(\.llvm\.[0-9]+\)$/, "", name)
      return name
    }
    /^[0-9a-f]+ <.*>:$/ {
      name = $0
      sub(/^[0-9a-f]+ </, "", name)
      sub(/>:$/, "", name)
      name = plain(name)
      ours = name ~ /^hs_sophron_register::/
      access = name ~ /^hs_sophron_register::access::/
      if (access) accesses++
      next
    }
    # A branch through a register in the crate: the target is not known.
    ours && /\t(blx|bx|jalr|jr)\t/ && !/\tbx\tlr$/ && !/\tjr\tra$/ {
      print "an indirect branch in " name
      next
    }
    # A direct branch or call names its target. A branch inside the same function is not a call.
    ours && /<[^>]+>/ {
      target = $0
      sub(/^[^<]*</, "", target)
      sub(/>.*$/, "", target)
      sub(/\+0x[0-9a-f]+$/, "", target)
      target = plain(target)
      if (target == name) next
      if (access) print name " calls " target
      else if (target !~ /^hs_sophron_register::access::/) print name " calls " target
    }
    END { if (accesses == 0) print "no function of hs_sophron_register::access" }
  ')
  if [[ -n $report ]]; then
    echo "FAIL  $kernel: a register access can call other code (SPH-PORT-097):"
    sed 's/^/        /' <<<"$report"
    failed=1
  else
    echo "check-register-access: $(basename "$kernel"): each register access calls no other code"
  fi
done
exit "$failed"
