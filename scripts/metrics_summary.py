# @relation(SPH-PROC-012, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Summarises the metrics TSV of `ha-lint metrics` for each crate (SPH-PROC-012).

Prints the function count, the decision count, and the sum, maximum and 90th percentile of
cyclomatic complexity and the maximum of cognitive complexity for each crate. The decisions are the
points that the tests must take both ways, so they show the cost of verification better than a
count of lines.
"""

import csv
import sys
from collections import defaultdict


def percentile(values: list[int], fraction: float) -> int:
    if not values:
        return 0
    ordered = sorted(values)
    return ordered[round((len(ordered) - 1) * fraction)]


def main(path: str) -> int:
    crates: dict[str, dict] = defaultdict(lambda: {"functions": []})
    with open(path, encoding="utf-8") as table:
        for row in csv.DictReader(table, delimiter="\t"):
            crate = row["crate"].removeprefix("crates/")
            if row["function"] in ("<implementation>", "<tests>"):
                continue
            crates[crate]["functions"].append(
                (row["function"], int(row["decisions"]), int(row["cyclomatic"]), int(row["cognitive"]))
            )
    header = f"{'crate':<28} {'fns':>5} {'decisions':>9} {'CC sum':>7} {'CC max':>7} {'CC p90':>7} {'cog max':>8}"
    print(header)
    for crate in sorted(crates):
        info = crates[crate]
        decisions = [function[1] for function in info["functions"]]
        cyclomatic = [function[2] for function in info["functions"]]
        cognitive = [function[3] for function in info["functions"]]
        print(
            f"{crate:<28} {len(cyclomatic):>5} {sum(decisions):>9} "
            f"{sum(cyclomatic):>7} {max(cyclomatic, default=0):>7} {percentile(cyclomatic, 0.9):>7} "
            f"{max(cognitive, default=0):>8}"
        )
    print()
    print("Most complex functions (cyclomatic):")
    everything = [(crate, *function) for crate, info in crates.items() for function in info["functions"]]
    for crate, name, decisions, cyclomatic, cognitive in sorted(everything, key=lambda item: -item[3])[:10]:
        print(f"  {crate}/{name}: CC {cyclomatic}, cognitive {cognitive}, {decisions} decisions")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
