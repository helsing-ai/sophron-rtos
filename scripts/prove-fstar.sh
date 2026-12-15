#!/usr/bin/env bash
# @relation(SPH-PROC-015, SPH-PROC-016, SPH-PROC-050, SPH-PROC-051, SPH-PROC-052, SPH-PROC-055, SPH-PROC-059, SPH-PROC-060, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Extracts the Rust code to F* with hax, and proves the extraction with F*: the restart policy of
# the supervisor (SPH-PROC-015), the sequence decisions of the cell and the ring (SPH-PROC-016),
# the period start of the kernel core (SPH-PROC-050), the image table reader (SPH-PROC-051), the
# window rules of the watchdog task (SPH-PROC-052), the step function of the kernel core
# (SPH-PROC-059), and the buffer check and the source delivery of the shim core (SPH-PROC-060).
#
# Usage: prove-fstar.sh extract|prove HAX_REV
#
# - extract: writes the F* model of each crate below into its proofs/fstar/extraction directory.
# - prove: extracts, fails when the extraction differs from the committed model, so that the proof
#   is of the code as it is, fails when a model assumes a fact (SPH-PROC-055), then type-checks the
#   proved modules with F* and z3.
#
# F*, z3 and the proof libraries come from the pinned hax revision HAX_REV.
set -euo pipefail
mode=$1
hax_rev=$2

# The list below is the only list of the extracted code. Each entry gives the crate directory, the
# hax include filter, and the modules of its extraction that F* proves. A crate with no proved
# module is still extracted, because a proved module of another crate can use its types.
crate_dirs=()
filters=()
proved=()
add() {
  crate_dirs+=("$1")
  filters+=("$2")
  proved+=("$3")
}
add crates/kernel/task \
  '-** +hs_sophron_task::abi::** -hs_sophron_task::abi::Payload::from_slice +hs_sophron_task::capacity::** +hs_sophron_task::words::Span' \
  'Hs_sophron_task.Capacity.fst'
add crates/kernel/supervisor \
  '-** +hs_sophron_supervisor::decide +hs_sophron_supervisor::covered +hs_sophron_supervisor::obeys_restart_rule +hs_sophron_supervisor::verdict +hs_sophron_supervisor::current' \
  'Hs_sophron_supervisor.fst'
add crates/kernel/cell \
  '-** +hs_sophron_cell::seq::Attempt +hs_sophron_cell::seq::begin_sequence +hs_sophron_cell::seq::next_sequence +hs_sophron_cell::seq::counts_one_more +hs_sophron_cell::seq::classify +hs_sophron_cell::seq::classifies +hs_sophron_cell::seq::complete_sequence +hs_sophron_cell::seq::begin_push_sequence +hs_sophron_cell::seq::slot_read_complete +hs_sophron_cell::seq::overwritten +hs_sophron_cell::seq::counts_only_beyond_capacity +hs_sophron_cell::seq::Position +hs_sophron_cell::seq::position +hs_sophron_cell::seq::position_is_correct' \
  'Hs_sophron_cell.Seq.fst'
add crates/kernel/kernel \
  '-** +hs_sophron_kernel::**' \
  'Hs_sophron_kernel.State.fst Hs_sophron_kernel.Spec.fst Hs_sophron_kernel.Config.fst Hs_sophron_kernel.Event.fst Hs_sophron_kernel.Bundle.fst Hs_sophron_kernel.Period.fst Hs_sophron_kernel.Kernel.fst Hs_sophron_kernel.Control.fst Hs_sophron_kernel.Ipc.fst Hs_sophron_kernel.Fault.fst'
add crates/kernel/shim-core \
  '-** +hs_sophron_shim_core::check::contains +hs_sophron_shim_core::check::in_regions +hs_sophron_shim_core::check::holds +hs_sophron_shim_core::check::granted_at +hs_sophron_shim_core::sources::Record +hs_sophron_shim_core::sources::Delivery +hs_sophron_shim_core::sources::Sources +hs_sophron_shim_core::sources::bit +hs_sophron_shim_core::sources::deliver +hs_sophron_shim_core::sources::raises +hs_sophron_shim_core::sources::delivered +hs_sophron_shim_core::sources::delivered_below +hs_sophron_shim_core::sources::raised_at' \
  'Hs_sophron_shim_core.Check.fst Hs_sophron_shim_core.Sources.fst'
add crates/kernel/table \
  '-** +hs_sophron_table::read::** +hs_sophron_table::layout::**' \
  'Hs_sophron_table.Read.fst'
add crates/kernel/watchdog \
  '-** +hs_sophron_watchdog::check_in +hs_sophron_watchdog::tick +hs_sophron_watchdog::Tick +hs_sophron_watchdog::Verdict +hs_sophron_watchdog::Watch +hs_sophron_watchdog::Watching +hs_sophron_watchdog::Anchor +hs_sophron_watchdog::WatchWindow' \
  'Hs_sophron_watchdog.fst'

extraction_of() {
  echo "$1/proofs/fstar/extraction"
}

# The cargo cache of hax is off: with it, hax writes no model for a crate that cargo does not build
# again, so a stale committed model would pass the check below.
extract() {
  local index
  for index in "${!crate_dirs[@]}"; do
    (cd "${crate_dirs[$index]}" && nix shell "github:hacspec/hax/$hax_rev" -c cargo hax \
      --disable-cargo-cache into -i "${filters[$index]}" fstar)
  done
}

check_committed() {
  local extractions=() dir
  for dir in "${crate_dirs[@]}"; do
    extractions+=("$(extraction_of "$dir")")
  done
  if ! git diff --quiet -- "${extractions[@]}" ||
    [ -n "$(git ls-files --others --exclude-standard -- "${extractions[@]}")" ]; then
    echo "prove-fstar: the committed F* model is not the extraction of the code" >&2
    git status --short -- "${extractions[@]}" >&2
    exit 1
  fi
}

prove() {
  local extractions="" modules="" index dir module
  for index in "${!crate_dirs[@]}"; do
    dir=$(extraction_of "${crate_dirs[$index]}")
    extractions="$extractions $dir"
    for module in ${proved[$index]}; do
      modules="$modules $dir/$module"
    done
  done
  mkdir -p build
  if [ ! -d build/hax ]; then
    git clone -q --filter=blob:none --sparse https://github.com/hacspec/hax build/hax
    git -C build/hax sparse-checkout set hax-lib/proof-libs hax-lib/proofs
  fi
  git -C build/hax -c advice.detachedHead=false checkout -q "$hax_rev"
  local fstar z3_dir
  fstar="$(nix build --no-link --print-out-paths "github:hacspec/hax/$hax_rev#fstar")"
  # The F* package of the pin carries its solvers as z3-<version>; F* selects z3-4.13.3.
  z3_dir="$(nix-store -qR "$fstar" | grep -- '-fstar-z3-1$')/bin"
  PATH="$z3_dir:$PATH" make -C proofs/fstar verify FSTAR_BIN="$fstar/bin/fstar.exe" \
    EXTRACTIONS="$extractions" MODULES="$modules"
}

case "$mode" in
  extract)
    extract
    ;;
  prove)
    extract
    check_committed
    python3 scripts/check_fstar_trust.py
    prove
    ;;
  *)
    echo "prove-fstar: the mode must be extract or prove, not $mode" >&2
    exit 2
    ;;
esac
