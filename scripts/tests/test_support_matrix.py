# @relation(SPH-PROC-047, SPH-PROC-048, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the support matrix generator. Each test gives it a small set of components. Run them
with `python3 -m unittest discover -s scripts/tests`.
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from check_support import Board, Components, Crate  # noqa: E402
from support_matrix import render, scope  # noqa: E402

PAGE = "Intro\n<!-- support-table: boards -->\nold row\n<!-- end support-table -->\nEnd"


def components() -> Components:
    return Components(
        [
            Board("q", "f", "boards/f/q.toml", ["armv7m-hf"], "c", 2, False, 3),
            Board("t", "t", "boards/t/t.toml", ["armv7m-hf"], "test", None, True),
            Board("x", "g", "internal/boards/g/x.toml", ["armv7m-hf"], "c", 3, False),
        ],
        [
            Crate("d", "demos/d", "demonstration", "baseline", 1, False, [], [], ["boards/f/q.toml"]),
            Crate("x", "crates/drivers/v/x", "driver", "safety", 2, False, [], [], [], 3),
            Crate("cores", "crates/lib/cores", "library", "qm", {"imu": 2, "can": 2, "sync": 1, "phy": 2}, False,
                  ["imu", "can", "sync", "phy"], [], [], None, {
                      "imu": {"class": "sensor", "part": "TDK ICM-45686", "kind": "6-axis IMU", "transport": "SPI"},
                      "can": {"class": "protocol", "part": "DroneCAN", "kind": "GNSS fix, air data",
                              "transport": "CAN"},
                      "sync": {"class": "feature", "kind": "Clock alignment"},
                      "phy": {"class": "controller", "part": "Microchip LAN8742A", "kind": "Ethernet PHY",
                              "transport": "MDIO"},
                  }),
        ],
    )


class RenderTest(unittest.TestCase):
    def test_a_table_comes_from_the_declarations(self) -> None:
        page = render(PAGE, scope(components(), internal=False))
        self.assertEqual(
            page.split("\n"),
            [
                "Intro",
                "<!-- support-table: boards -->",
                "| Board | Declaration | Architecture layers | Chip layer | Level | Target |",
                "| --- | --- | --- | --- | --- | --- |",
                "| `f/q` | `boards/f/q.toml` | `armv7m-hf` | `c` | 2 Maintained | 3 Assured |",
                "<!-- end support-table -->",
                "End",
            ],
        )

    def test_a_rendered_page_renders_to_itself(self) -> None:
        public = scope(components(), internal=False)
        page = render(PAGE, public)
        self.assertEqual(render(page, public), page)

    def test_the_public_matrix_holds_no_internal_component_and_no_fixture(self) -> None:
        page = render(PAGE, scope(components(), internal=False))
        self.assertNotIn("internal/", page)
        self.assertNotIn("t.toml", page)

    def test_the_internal_matrix_holds_the_internal_components_only(self) -> None:
        page = render(PAGE, scope(components(), internal=True))
        self.assertIn("internal/boards/g/x.toml", page)
        self.assertNotIn("boards/f/q.toml", page)

    def test_a_demonstration_names_its_boards(self) -> None:
        page = render("<!-- support-table: demonstrations -->\n<!-- end support-table -->",
                      scope(components(), internal=False))
        self.assertIn("| `demos/d` | `f/q` | 1 Unmaintained | — |", page)

    def test_a_driver_shows_its_level_and_its_target(self) -> None:
        page = render("<!-- support-table: drivers -->\n<!-- end support-table -->", scope(components(), internal=False))
        self.assertIn("| `crates/drivers/v/x` | safety | 2 Maintained | 3 Assured |", page)

    def test_device_cores_are_grouped_by_class_with_part_and_transport(self) -> None:
        public = scope(components(), internal=False)
        sensors = render("<!-- support-table: sensors -->\n<!-- end support-table -->", public)
        self.assertIn("| TDK ICM-45686 | 6-axis IMU | SPI | `imu` | 2 Maintained |", sensors)
        self.assertNotIn("DroneCAN", sensors)
        protocols = render("<!-- support-table: protocols -->\n<!-- end support-table -->", public)
        self.assertIn("| DroneCAN | GNSS fix, air data | CAN | `can` | 2 Maintained |", protocols)
        features = render("<!-- support-table: features -->\n<!-- end support-table -->", public)
        self.assertIn("| Clock alignment | `sync` | 1 Unmaintained |", features)
        self.assertNotIn("LAN8742A", features)
        controllers = render("<!-- support-table: controllers -->\n<!-- end support-table -->", public)
        self.assertIn("| Microchip LAN8742A | Ethernet PHY | MDIO | `phy` | 2 Maintained |", controllers)

    def test_a_table_without_an_end_marker_is_refused(self) -> None:
        with self.assertRaises(ValueError):
            render("<!-- support-table: boards -->\nrow", components())


if __name__ == "__main__":
    unittest.main()
