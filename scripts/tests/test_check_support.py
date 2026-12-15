# @relation(SPH-PROC-040, SPH-PROC-041, SPH-PROC-042, SPH-PROC-048, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the support level check. Each test gives the check a small set of components, or a small
tree in a temporary directory, so that it needs no cargo run. Run them with
`python3 -m unittest discover -s scripts/tests`.
"""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from check_support import Board, Components, Crate, check, crates_at, read_components  # noqa: E402


def board(name: str, support: object, architectures=("armv7m-hf",), chip="qemu-mps2", fixture=False) -> Board:
    return Board(name, "f", f"boards/f/{name}.toml", list(architectures), chip, support, fixture)


def crate(name: str, path: str, layer: str, support: object, profile="safety", dependencies=(), boards=(),
          features=(), fixture=False, target=None, devices=None) -> Crate:
    return Crate(name, path, layer, profile, support, fixture, list(features), list(dependencies), list(boards),
                 target, devices or {})


def facts(names, **override) -> dict:
    """Gives the device facts of each device in `names`: a sensor on SPI unless `override` says so."""
    entry = {"class": "sensor", "part": "P", "kind": "IMU", "transport": "SPI"}
    entry.update(override)
    return {name: dict(entry) for name in names}


def arch(support: object = 3) -> Crate:
    return crate("arch", "crates/targets/arch/armv7m", "arch", support)


def chip(support: object = 2) -> Crate:
    return crate("chip", "crates/targets/chip/qemu-mps2", "chip", support)


class LevelTest(unittest.TestCase):
    def test_valid_levels_pass(self) -> None:
        components = Components([board("b", 2)], [arch(), chip()])
        self.assertEqual(check(components), [])

    def test_a_component_without_a_level_is_refused(self) -> None:
        errors = check(Components([board("b", None)], [arch(), chip(None)]))
        self.assertEqual(errors, ["boards/f/b.toml: no support level", "chip: no support level"])

    def test_a_level_outside_the_table_is_refused(self) -> None:
        for level in (4, -1, "2", True):
            errors = check(Components([], [arch(level)]))
            self.assertEqual(len(errors), 1, level)
            self.assertIn("the levels are 0 to 3", errors[0])

    def test_a_fixture_states_no_level(self) -> None:
        self.assertEqual(check(Components([board("t", None, fixture=True)], [])), [])
        errors = check(Components([board("t", 2, fixture=True)], [arch(), chip()]))
        self.assertEqual(errors, ["boards/f/t.toml: a fixture states no support level"])

    def test_device_cores_state_a_level_for_each_device(self) -> None:
        cores = crate("cores", "crates/lib/cores", "library", {"imu": 3, "can": 2}, profile="qm",
                      features=["imu", "can", "all"], devices=facts(["imu", "can"]))
        self.assertEqual(check(Components([], [cores])), [])

    def test_device_cores_refuse_a_single_level_or_an_unknown_device(self) -> None:
        single = crate("cores", "crates/lib/cores", "library", 2, profile="qm", features=["imu"])
        self.assertEqual(check(Components([], [single])), ["cores: no support table of devices"])
        unknown = crate("cores", "crates/lib/cores", "library", {"gps": 2}, profile="qm", features=["imu"],
                        devices=facts(["gps"]))
        self.assertEqual(check(Components([], [unknown])), ["cores: device gps is not a feature of the crate"])


class TargetTest(unittest.TestCase):
    def test_a_target_at_or_above_the_level_passes(self) -> None:
        for target in (2, 3):
            self.assertEqual(check(Components([], [chip(2), crate("a", "crates/targets/arch/armv7m", "arch", 2,
                                                                   target=target)])), [], target)

    def test_a_target_below_the_level_is_refused(self) -> None:
        errors = check(Components([], [crate("a", "crates/targets/arch/armv7m", "arch", 2, target=1)]))
        self.assertEqual(errors, ["a: target level 1 is below its level 2"])

    def test_a_target_outside_the_table_is_refused(self) -> None:
        errors = check(Components([], [crate("a", "crates/targets/arch/armv7m", "arch", 2, target=4)]))
        self.assertEqual(errors, ["a: target level 4; the levels are 0 to 3"])

    def test_a_target_of_a_board_is_checked(self) -> None:
        low = Board("b", "f", "boards/f/b.toml", ["armv7m-hf"], "qemu-mps2", 2, False, 1)
        errors = check(Components([low], [arch(), chip()]))
        self.assertEqual(errors, ["boards/f/b.toml: target level 1 is below its level 2"])

    def test_the_rules_on_parts_read_the_level_not_the_target(self) -> None:
        driver = crate("iwdg", "crates/drivers/st/iwdg", "driver", 2, dependencies=["chip"], target=3)
        self.assertEqual(check(Components([], [driver, chip(2)])), [])


class DeviceFactsTest(unittest.TestCase):
    def cores(self, devices: dict) -> Crate:
        return crate("cores", "crates/lib/cores", "library", {"imu": 2}, profile="qm", features=["imu"],
                     devices=devices)

    def test_a_device_without_facts_is_refused(self) -> None:
        self.assertEqual(check(Components([], [self.cores({})])), ["cores: device imu states no class"])

    def test_a_sensor_states_its_part_kind_and_transport(self) -> None:
        errors = check(Components([], [self.cores({"imu": {"class": "sensor", "kind": "IMU"}})]))
        self.assertEqual(errors, ["cores: device imu states no part", "cores: device imu states no transport"])

    def test_an_unknown_class_or_transport_is_refused(self) -> None:
        errors = check(Components([], [self.cores(facts(["imu"], **{"class": "gadget"}))]))
        self.assertEqual(errors, ["cores: device imu has class 'gadget'; the classes are sensor, protocol, controller, feature"])
        errors = check(Components([], [self.cores(facts(["imu"], transport="USB"))]))
        self.assertEqual(errors, ["cores: device imu has transport 'USB'; the transports of a sensor are SPI, I2C, CAN, serial"])

    def test_a_controller_on_its_management_interface_is_accepted(self) -> None:
        for part, transport in (("Microchip LAN8742A", "MDIO"), ("Microchip MCP2518FD", "SPI"), ("Part", "I2C")):
            controller = facts(["imu"], **{"class": "controller", "part": part, "transport": transport})
            self.assertEqual(check(Components([], [self.cores(controller)])), [], transport)

    def test_a_controller_on_another_transport_is_refused(self) -> None:
        errors = check(Components([], [self.cores(facts(["imu"], **{"class": "controller", "transport": "CAN"}))]))
        self.assertEqual(errors, ["cores: device imu has transport 'CAN'; the transports of a controller are SPI, I2C, MDIO"])

    def test_a_sensor_on_mdio_is_refused(self) -> None:
        errors = check(Components([], [self.cores(facts(["imu"], transport="MDIO"))]))
        self.assertEqual(errors, ["cores: device imu has transport 'MDIO'; the transports of a sensor are SPI, I2C, CAN, serial"])

    def test_a_feature_states_what_it_does_and_no_transport(self) -> None:
        feature = {"imu": {"class": "feature", "kind": "Clock alignment"}}
        self.assertEqual(check(Components([], [self.cores(feature)])), [])


class PartsTest(unittest.TestCase):
    def test_a_board_above_its_chip_layer_is_refused(self) -> None:
        errors = check(Components([board("b", 3)], [arch(3), chip(2)]))
        self.assertEqual(errors, ["boards/f/b.toml: level 3 is above chip (level 2)"])

    def test_a_board_above_the_architecture_of_another_core_is_refused(self) -> None:
        rv32 = crate("rv32", "crates/targets/arch/rv32", "arch", 0)
        errors = check(Components([board("b", 2, architectures=("armv7m-hf", "rv32"))], [arch(), chip(), rv32]))
        self.assertEqual(errors, ["boards/f/b.toml: level 2 is above rv32 (level 0)"])

    def test_a_board_with_an_unknown_layer_is_refused(self) -> None:
        errors = check(Components([board("b", 2, chip="absent")], [arch()]))
        self.assertEqual(errors, ["boards/f/b.toml: no crate of the chip layer `absent`"])

    def test_the_host_port_is_both_layers_of_the_host_board(self) -> None:
        host = crate("host", "crates/host", "host", 2, profile="baseline")
        self.assertEqual(check(Components([board("posix", 2, ("host",), "host")], [host])), [])

    def test_a_safety_crate_above_its_dependency_is_refused(self) -> None:
        driver = crate("iwdg", "crates/drivers/st/iwdg", "driver", 3, dependencies=["chip"])
        errors = check(Components([], [driver, chip(2)]))
        self.assertEqual(errors, ["iwdg: level 3 is above its dependency chip (level 2)"])

    def test_a_qm_crate_may_exceed_its_dependency(self) -> None:
        driver = crate("spi", "crates/drivers/st/spi", "driver", 3, profile="qm", dependencies=["chip"])
        self.assertEqual(check(Components([], [driver, chip(2)])), [])

    def test_a_demonstration_above_its_board_is_refused(self) -> None:
        demo = crate("demo", "demos/x", "demonstration", 3, profile="baseline", boards=["boards/f/b.toml"])
        errors = check(Components([board("b", 2)], [arch(), chip(), demo]))
        self.assertEqual(errors, ["demo: level 3 is above the board boards/f/b.toml (level 2)"])

    def test_a_demonstration_on_a_missing_board_is_refused(self) -> None:
        demo = crate("demo", "demos/x", "demonstration", 1, profile="baseline", boards=["boards/f/z.toml"])
        errors = check(Components([], [demo]))
        self.assertEqual(errors, ["demo: its manifest names the board boards/f/z.toml, which does not exist"])

    def test_device_cores_take_their_lowest_level_for_a_rule(self) -> None:
        cores = crate("cores", "crates/lib/cores", "library", {"imu": 3, "can": 1}, features=["imu", "can"],
                      profile="safety", devices=facts(["imu", "can"]))
        user = crate("user", "crates/drivers/x/user", "driver", 2, dependencies=["cores"])
        errors = check(Components([], [cores, user]))
        self.assertEqual(errors, ["user: level 2 is above its dependency cores (level 1)"])


class GroupingTest(unittest.TestCase):
    def test_device_cores_build_at_their_highest_level(self) -> None:
        cores = crate("cores", "crates/lib/cores", "library", {"imu": 3, "can": 1}, features=["imu", "can"])
        rv32 = crate("rv32", "crates/targets/arch/rv32", "arch", 0)
        components = Components([], [cores, rv32, chip(1)])
        self.assertEqual(crates_at(components, (3,)), ["cores"])
        self.assertEqual(crates_at(components, (0, 1)), ["rv32", "chip"])


class Level1Test(unittest.TestCase):
    def run_level1(self, command: str) -> subprocess.CompletedProcess:
        script = Path(__file__).resolve().parent.parent / "run-level1.sh"
        return subprocess.run([str(script), "demo-x", command], capture_output=True, text=True, check=False)

    def test_a_failure_of_a_level_1_component_fails_and_names_it(self) -> None:
        result = self.run_level1("false")
        self.assertEqual(result.returncode, 1)
        self.assertIn("error: the level 1 component demo-x failed", result.stderr)

    def test_a_pass_of_a_level_1_component_is_reported(self) -> None:
        result = self.run_level1("true")
        self.assertEqual((result.returncode, result.stdout), (0, "level 1: demo-x passes\n"))


class ReadTest(unittest.TestCase):
    def test_a_second_root_uses_the_boards_of_its_own_tree(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            top = Path(directory)
            (top / "boards/f").mkdir(parents=True)
            (top / "boards/f/f.toml").write_text('instruction_set = "thumbv7em"\n')
            (top / "boards/f/b.toml").write_text(
                'family = "f"\narchitecture = "armv8m"\nchip = "c"\nsupport = 1\n'
                '[[core]]\nindex = 1\narchitecture = "rv32"\n'
            )
            (top / "inner/boards/g").mkdir(parents=True)
            (top / "inner/boards/g/h.toml").write_text('family = "g"\narchitecture = "armv7m-hf"\nchip = "c"\n')
            (top / "inner/demos/d").mkdir(parents=True)
            (top / "inner/demos/d/manifest.toml").write_text('family = "g"\nboards = ["h"]\n')
            metadata = [
                {"packages": []},
                {"packages": [{
                    "name": "d",
                    "manifest_path": str(top / "inner/demos/d/Cargo.toml"),
                    "metadata": {"helsing": {"layer": "demonstration", "profile": "baseline", "support": 0}},
                    "dependencies": [],
                    "features": {},
                }]},
            ]
            components = read_components([top, top / "inner"], top, metadata)
        self.assertEqual([b.path for b in components.boards], ["boards/f/b.toml", "inner/boards/g/h.toml"])
        self.assertEqual(components.boards[0].architectures, ["armv8m", "rv32"])
        self.assertEqual(components.crates[0].boards, ["inner/boards/g/h.toml"])

    def test_a_family_linked_from_another_root_is_read_once(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            top = Path(directory)
            (top / "boards/f").mkdir(parents=True)
            (top / "boards/f/b.toml").write_text('family = "f"\narchitecture = "host"\nchip = "host"\n')
            (top / "inner/boards").mkdir(parents=True)
            (top / "inner/boards/f").symlink_to(top / "boards/f")
            components = read_components([top, top / "inner"], top, [{"packages": []}, {"packages": []}])
        self.assertEqual([b.path for b in components.boards], ["boards/f/b.toml"])


if __name__ == "__main__":
    unittest.main()
