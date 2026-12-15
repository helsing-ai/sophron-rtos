# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Type-check the hax extraction of each module that scripts/prove-fstar.sh names, among them the
# restart policy (SPH-PROC-015) and the cell and ring decisions (SPH-PROC-016).
#
# `just fstar` gives the inputs through scripts/prove-fstar.sh: FSTAR_BIN, HAX_SRC, the extraction
# directories in EXTRACTIONS and the proved modules in MODULES. The script holds the only list of
# the extracted code, so this file holds no path of a crate. Each path is relative to the
# repository root. The extraction itself is committed under crates/*/proofs/fstar/extraction, so
# that a change of the Rust code shows as a change of the model in review.
#
# F* writes the .checked file of a module only when each module that it depends on has one, so one
# run over each module writes none. The dependency graph that F* writes with --dep full gives make
# one rule for each module, in its order, so that each module is checked one time and its .checked
# file kept in CACHE_DIR. A run after a change checks only the changed modules and those that depend
# on them. F* records a hash of each source and of each dependency in a .checked file, and checks a
# module again when a hash differs.

FSTAR_BIN   ?= fstar.exe
HAX_SRC     ?= ../../build/hax
CACHE_DIR   ?= ../../build/fstar-cache
EXTRACTIONS ?=
MODULES     ?=

ROOT   = ../..
LIBS   = $(HAX_SRC)/hax-lib/proof-libs/fstar
MODELS = $(HAX_SRC)/hax-lib/proofs/fstar/extraction

INCLUDES = \
  --include $(LIBS)/rust_primitives \
  --include $(LIBS)/core \
  --include $(MODELS) \
  $(addprefix --include $(ROOT)/,$(EXTRACTIONS))

FSTAR = $(FSTAR_BIN) --cmi --warn_error -331 --z3version 4.13.3 \
  --cache_checked_modules --cache_dir $(CACHE_DIR) \
  --already_cached "+Prims+FStar+LowStar+C+Spec.Loops+TestLib" \
  $(INCLUDES)

ROOTS = $(addprefix $(ROOT)/,$(MODULES))
DEPEND = $(CACHE_DIR)/.depend

verify:
	$(if $(strip $(MODULES)),,$(error MODULES is empty; run `just fstar`))
	mkdir -p $(CACHE_DIR)
	$(FSTAR) --dep full $(ROOTS) > $(DEPEND).tmp
	# A module that names itself by its full path lists its own .checked file as a dependency; the
	# rule drops it, so that make reports no circular dependency.
	awk '/^[^\t].*\.checked:/ { target = $$1; sub(/:$$/, "", target) } $$1 != target' $(DEPEND).tmp > $(DEPEND)
	rm $(DEPEND).tmp
	$(MAKE) --no-print-directory -f Makefile checked

# Each proved module, through its .checked file. --timing writes the check time of each declaration,
# and the line `Verified module: M`, which the recorder of the results reads.
checked: $(addsuffix .checked,$(addprefix $(CACHE_DIR)/,$(notdir $(MODULES))))

-include $(DEPEND)

$(CACHE_DIR)/%.checked:
	$(FSTAR) --timing $<

.PHONY: verify checked
