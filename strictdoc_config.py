# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""StrictDoc project configuration for Sophron.

Export from the repository root with this config:

    uvx --with "tree-sitter==0.25.2" --from strictdoc strictdoc export . --config strictdoc_config.py

`source_root_path` resolves against the export input, so an export of
`docs/requirements/` finds no source.
"""

from strictdoc.core.project_config import ProjectConfig


def create_config() -> ProjectConfig:
    return ProjectConfig(
        project_title="Sophron — Static Isolation Executor: Requirements",
        project_features=[
            "TABLE_SCREEN",
            "TRACEABILITY_SCREEN",
            "DEEP_TRACEABILITY_SCREEN",
            "SEARCH",
            "PROJECT_STATISTICS_SCREEN",
            "TRACEABILITY_MATRIX_SCREEN",
            "REQUIREMENT_TO_SOURCE_TRACEABILITY",
            "TREE_MAP_SCREEN",
        ],
        source_root_path=".",
        include_doc_paths=[
            "/docs/requirements/*.sdoc",
            "/docs/requirements/*.sgra",
            "/docs/requirements/libraries/*.sdoc",
            "/docs/requirements/libraries/*.sgra",
            "/docs/requirements/demos/*.sdoc",
            "/docs/requirements/demos/*.sgra",
            "/docs/requirements/targets/*.sdoc",
            "/docs/requirements/targets/*.sgra",
            "/docs/requirements/drivers/*.sdoc",
            "/docs/requirements/drivers/*.sgra",
            "/docs/requirements/boards/*.sdoc",
            "/docs/requirements/boards/*.sgra",
            # The internal documents. When internal/ does not exist, the patterns match nothing.
            "/internal/**/*.sdoc",
            "/internal/**/*.sgra",
        ],
        exclude_doc_paths=[
            "/.*/*",
            "/target/**",
            "/build/**",
        ],
        # StrictDoc's `**/` needs at least one intermediate directory, so
        # `crates/**/*.rs` matches every file under `crates/<crate>/src/`.
        include_source_paths=[
            "/crates/**/*.rs",
            "/demos/**/*.rs",
            "/scripts/*.py",
            "/scripts/tests/*.py",
            "/scripts/*.sh",
            "/scripts/tests/*.sh",
            "/architecture/*.c4",
            "/internal/**/*.rs",
            "/internal/**/*.py",
            "/internal/**/*.sh",
            "/internal/**/*.typ",
        ],
        # A mask with no leading "/" matches at each depth, so the build output is anchored to the
        # root: "build/**" would also exclude the crate crates/tools/build. Each Cargo target
        # directory, at any depth, stays excluded.
        exclude_source_paths=[
            "/.*/*",
            "target/**",
            "/build/**",
        ],
    )
