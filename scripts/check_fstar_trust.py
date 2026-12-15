# @relation(SPH-PROC-055, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Refuses an F* model that assumes a fact instead of proving it (SPH-PROC-055).

The proved F* modules come from the Rust source: hax extracts the code, and a lemma in a
`hax_lib::fstar` attribute arrives in the model as written. F* proves each definition, except an
`admit` and an `assume`, which it accepts with no proof. The check refuses each of them in the
committed models, with one exception: hax declares each derived trait of a type, for example
`Copy` or `PartialEq`, as an `assume val` of a trait instance, after each const parameter of the
type. The derived traits state no property that a proof uses.

Usage: check_fstar_trust.py [MODEL...]

With no argument, the check reads each file of each `proofs/fstar/extraction` directory below
`crates/`.
"""

import re
import sys
from pathlib import Path

# The traits that hax declares with `assume val` for a `derive` attribute.
DERIVED = (
    "Core_models.Clone.t_Clone",
    "Core_models.Cmp.t_Eq",
    "Core_models.Cmp.t_Ord",
    "Core_models.Cmp.t_PartialEq",
    "Core_models.Cmp.t_PartialOrd",
    "Core_models.Fmt.t_Debug",
    "Core_models.Hash.t_Hash",
    "Core_models.Marker.t_Copy",
    "Core_models.Marker.t_StructuralPartialEq",
)

WORD = re.compile(r"\b(admit|admit_smt_queries|assume)\b")
# A derived instance of a type with const parameters, for example `Kernel<const N: usize>`, takes
# each parameter first: `val impl_4': v_N: usize -> Core_models.Cmp.t_PartialEq (t_Kernel v_N) ...`.
DERIVED_VALUE = re.compile(r"^val \w+'\s*:\s*(?:v_\w+:\s*usize\s*->\s*)*(\S+)\s")


def find_defects(text: str) -> list[str]:
    """Gives each line of an F* model that assumes a fact, with its line number."""
    lines = text.split("\n")
    defects = []
    for index, line in enumerate(lines):
        if not WORD.search(line):
            continue
        following = lines[index + 1] if index + 1 < len(lines) else ""
        value = DERIVED_VALUE.match(following)
        derived = line.strip() == "assume" and value is not None and value.group(1) in DERIVED
        if not derived:
            defects.append(f"{index + 1}: {line.strip()}")
    return defects


def models(top: Path) -> list[Path]:
    return sorted(top.glob("crates/**/proofs/fstar/extraction/*.fst*"))


def main(argv: list[str]) -> int:
    top = Path(__file__).resolve().parent.parent
    paths = [Path(argument) for argument in argv[1:]] or models(top)
    failed = False
    for path in paths:
        for defect in find_defects(path.read_text(encoding="utf-8")):
            print(f"check-fstar-trust: {path}:{defect}", file=sys.stderr)
            failed = True
    if failed:
        print("check-fstar-trust: an F* model assumes a fact; prove it instead", file=sys.stderr)
        return 1
    print(f"check-fstar-trust: {len(paths)} models assume no fact")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
