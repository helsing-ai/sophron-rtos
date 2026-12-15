# @relation(SPH-PROC-056, SPH-PROC-057, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the SPDX header writer. Run them with `python3 -m unittest discover -s scripts/tests`."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from apply_spdx import header_of, licence_of, with_header  # noqa: E402

# REUSE-IgnoreStart
COPYRIGHT = "SPDX-FileCopyrightText: 2026 Helsing GmbH"


class LicenceTest(unittest.TestCase):
    def test_each_public_file_of_helsing_is_apache_2(self) -> None:
        self.assertEqual(licence_of("docs/book/src/intro.md"), "Apache-2.0")
        self.assertEqual(licence_of("crates/kernel/kernel/src/lib.rs"), "Apache-2.0")
        self.assertEqual(licence_of("scripts/check.py"), "Apache-2.0")

    def test_each_kind_gets_its_own_comment_form(self) -> None:
        self.assertEqual(header_of("a/lib.rs"), [f"// {COPYRIGHT}", "// SPDX-License-Identifier: Apache-2.0"])
        self.assertEqual(header_of("a/run.sh"), [f"# {COPYRIGHT}", "# SPDX-License-Identifier: Apache-2.0"])
        self.assertEqual(header_of("README.md"),
                         [f"<!-- {COPYRIGHT} -->", "<!-- SPDX-License-Identifier: Apache-2.0 -->"])
        self.assertEqual(header_of("a/memory.x"),
                         [f"/* {COPYRIGHT} */", "/* SPDX-License-Identifier: Apache-2.0 */"])

    def test_a_kind_with_no_comment_gets_no_header(self) -> None:
        self.assertIsNone(header_of("docs/requirements/10-stakeholder.sdoc"))
        self.assertIsNone(header_of("Cargo.lock"))
        self.assertIsNone(header_of("architecture/likec4.config.json"))


class PlacementTest(unittest.TestCase):
    HEADER = ["// one", "// two"]

    def test_the_header_goes_after_a_file_marker_so_that_the_marker_stays_first(self) -> None:
        text = "// @relation(SPH-X-001, scope=file)\n//! Doc.\n"
        self.assertEqual(with_header(text, self.HEADER),
                         "// @relation(SPH-X-001, scope=file)\n// one\n// two\n//! Doc.\n")

    def test_the_header_goes_after_an_interpreter_line_and_its_marker(self) -> None:
        text = "#!/usr/bin/env bash\n# @relation(SPH-X-001, scope=file)\nset -e\n"
        self.assertEqual(with_header(text, ["# one"]),
                         "#!/usr/bin/env bash\n# @relation(SPH-X-001, scope=file)\n# one\nset -e\n")

    def test_the_header_goes_after_an_interpreter_line_with_no_marker(self) -> None:
        self.assertEqual(with_header("#!/bin/sh\necho\n", ["# one"]), "#!/bin/sh\n# one\necho\n")

    def test_the_header_starts_a_file_with_no_line_that_must_stay_first(self) -> None:
        self.assertEqual(with_header("//! Doc.\n", self.HEADER), "// one\n// two\n//! Doc.\n")

    def test_the_header_goes_after_a_block_comment_that_holds_the_file_marker(self) -> None:
        text = "/*\n * @relation(SPH-X-001, scope=file)\n *\n * Doc.\n */\n#include <a.h>\n"
        self.assertEqual(with_header(text, ["// one"]),
                         "/*\n * @relation(SPH-X-001, scope=file)\n *\n * Doc.\n */\n// one\n#include <a.h>\n")

    def test_the_header_goes_after_an_html_document_type(self) -> None:
        self.assertEqual(with_header("<!doctype html>\n<html>\n", ["<!-- one -->"]),
                         "<!doctype html>\n<!-- one -->\n<html>\n")

    def test_a_block_comment_with_no_marker_does_not_move_the_header(self) -> None:
        text = "/* A note. */\nMEMORY\n"
        self.assertEqual(with_header(text, ["/* one */"]), "/* one */\n" + text)

    def test_a_function_marker_on_the_first_line_does_not_move_the_header(self) -> None:
        text = "/// @relation(SPH-X-001, scope=function)\nfn f() {}\n"
        self.assertEqual(with_header(text, self.HEADER), "// one\n// two\n" + text)


# REUSE-IgnoreEnd

if __name__ == "__main__":
    unittest.main()
