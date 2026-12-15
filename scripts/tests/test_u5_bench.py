# @relation(DEMO-U5-IOT-002, DEMO-U5-IOT-003, DEMO-U5-IOT-004, DEMO-U5-IOT-005, DEMO-U5-IOT-006, DEMO-U5-IOT-008, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the decisions of the B-U585I-IOT02A bench."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import u5_bench  # noqa: E402

# The values that the board reads through the probe-rs gdb server after the first task runs.
CLOCKS = {
    "RCC_CR": 0x0300_0535,
    "RCC_CFGR1": 0x0000_000F,
    "RCC_PLL1CFGR": 0x0004_100E,
    "RCC_PLL1DIVR": 0x0101_0213,
    "PWR_VOSR": 0x0007_C000,
    "FLASH_ACR": 0x0000_0004,
}
SECURE = {
    "SAU_CTRL": 0,
    "NVIC_ITNS0": 0,
    "NVIC_ITNS1": 0,
    "NVIC_ITNS2": 0,
    "NVIC_ITNS3": 0,
    "SYSCFG_CSLCKR": 0x5,
    "GTZC1_TZSC_CR": 1,
    "GTZC2_TZSC_CR": 1,
    "MPCBB1_CFGLOCKR1": 0xFFF,
    "MPCBB2_CFGLOCKR1": 0xF,
    "MPCBB3_CFGLOCKR1": 0xFFFF_FFFF,
}


# One report of the console task, in the form of the report module of the demonstration.
REPORT = [
    "imu: n 512 sat 0 acc 0.12 -0.03 9.80 gyr 0.00 0.01 0.00",
    "mag: n 498 sat 0 field 21.30 -4.05 -40.20",
    "baro: n 125 sat 0 pa 101325.00 c 24.31",
    "hum: n 5 sat 0 rh 41.20 c 25.10",
    "health: sensors word 0x0000 failures 0 reported 1",
    "blink: periods 12",
]


# The report one second after REPORT: each data-ready part read at its rate.
LATER = [
    "imu: n 616 sat 0 acc 0.12 -0.03 9.80 gyr 0.00 0.01 0.00",
    "mag: n 598 sat 0 field 21.30 -4.05 -40.20",
    "baro: n 150 sat 0 pa 101325.00 c 24.31",
    "hum: n 6 sat 0 rh 41.20 c 25.10",
    "health: sensors word 0x0000 failures 0 reported 1",
    "blink: periods 14",
]


def console(rounds: int = 10, differs: bool = False, report: list[str] | None = None) -> str:
    """Gives a console text with each start line, `rounds` rounds of the float task, and one report
    of the cells."""
    lines = list(u5_bench.TASK_LINES) + [u5_bench.FLOAT_KEPT] * rounds
    if differs:
        lines.append(u5_bench.FLOAT_DIFFERS)
    lines += REPORT if report is None else report
    return "\n".join(lines) + "\n"


def replaced(prefix: str, line: str) -> list[str]:
    """Gives the report with the line that starts with `prefix` replaced by `line`."""
    return [line if old.startswith(prefix) else old for old in REPORT]


class OptionBytes(unittest.TestCase):
    """@relation(DEMO-U5-IOT-002, scope=class, role=Verifies)"""

    def test_the_bench_read_passes(self):
        self.assertEqual(u5_bench.option_bytes_failures(0x9FEF_F8AA), [])

    def test_tzen_0_fails(self):
        self.assertEqual(len(u5_bench.option_bytes_failures(0x1FEF_F8AA)), 1)

    def test_another_rdp_level_fails(self):
        self.assertEqual(len(u5_bench.option_bytes_failures(0x9FEF_F855)), 1)


class Console(unittest.TestCase):
    """@relation(DEMO-U5-IOT-002, DEMO-U5-IOT-005, scope=class, role=Verifies)"""

    def test_each_line_and_each_round_passes(self):
        self.assertEqual(u5_bench.console_failures(console()), [])

    def test_a_missing_line_fails(self):
        text = console().replace("faults: done\n", "")
        self.assertEqual(u5_bench.console_failures(text), ["the console does not show `faults: done`"])

    def test_a_round_that_differs_fails(self):
        self.assertIn(
            "a round of the float task reports a register that differs",
            u5_bench.console_failures(console(differs=True)),
        )

    def test_a_missing_round_fails(self):
        self.assertEqual(len(u5_bench.console_failures(console(rounds=9))), 1)

    def test_the_output_before_the_reset_is_not_counted(self):
        before = "float: round, each register kept\nblink: ten periods\n"
        self.assertEqual(u5_bench.console_failures(before + console()), [])


class Sensors(unittest.TestCase):
    """@relation(DEMO-U5-IOT-008, scope=class, role=Verifies)"""

    def test_a_report_inside_the_ranges_of_the_parts_passes(self):
        self.assertEqual(u5_bench.sensor_failures(console()), [])

    def test_a_part_with_no_sample_fails(self):
        text = console(report=replaced("hum:", "hum: n 0 sat 0 rh 0.00 c 0.00"))
        self.assertEqual(u5_bench.sensor_failures(text), ["the console shows no sample of `hum`"])

    def test_a_missing_report_fails(self):
        text = console(report=[line for line in REPORT if not line.startswith("mag:")])
        self.assertEqual(u5_bench.sensor_failures(text), ["the console shows no line of `mag`"])

    def test_a_pressure_outside_the_range_of_the_part_fails(self):
        text = console(report=replaced("baro:", "baro: n 125 sat 0 pa 25999.00 c 24.31"))
        self.assertEqual(len(u5_bench.sensor_failures(text)), 1)

    def test_a_temperature_outside_the_range_of_the_part_fails(self):
        text = console(report=replaced("hum:", "hum: n 5 sat 0 rh 41.20 c 120.01"))
        self.assertEqual(len(u5_bench.sensor_failures(text)), 1)

    def test_a_rate_above_the_full_scale_fails(self):
        text = console(report=replaced("imu:", "imu: n 512 sat 0 acc 0.12 -0.03 9.80 gyr 34.92 0.00 0.00"))
        self.assertEqual(len(u5_bench.sensor_failures(text)), 1)

    def test_a_value_that_is_not_a_number_fails(self):
        text = console(report=replaced("mag:", "mag: n 498 sat 0 field nan -4.05 -40.20"))
        self.assertEqual(len(u5_bench.sensor_failures(text)), 1)

    def test_a_health_failure_fails(self):
        text = console(report=replaced("health:", "health: sensors word 0x0203 failures 1 reported 1"))
        self.assertEqual(u5_bench.sensor_failures(text), ["the health record of the sensor task shows 0x0203"])

    def test_a_health_record_with_no_report_fails(self):
        text = console(report=replaced("health:", "health: sensors word 0x0000 failures 0 reported 0"))
        self.assertEqual(len(u5_bench.sensor_failures(text)), 1)

    def test_a_blink_count_that_does_not_move_fails(self):
        text = console(report=replaced("blink:", "blink: periods 0"))
        self.assertEqual(u5_bench.sensor_failures(text), ["the blink task counts no period"])

    def test_each_data_ready_part_at_its_rate_passes(self):
        self.assertEqual(u5_bench.rate_failures(console(report=REPORT + LATER)), [])

    def test_a_data_ready_part_at_half_its_rate_fails(self):
        later = [line.replace("n 150 ", "n 137 ") if line.startswith("baro:") else line for line in LATER]
        failures = u5_bench.rate_failures(console(report=REPORT + later))
        self.assertEqual(len(failures), 1)
        self.assertIn("`baro`", failures[0])

    def test_one_report_gives_no_rate(self):
        self.assertEqual(u5_bench.rate_failures(console()), ["the console shows fewer than two reports"])

    def test_the_output_of_the_run_before_the_reset_is_not_read(self):
        before = "\n".join(REPORT + LATER) + "\nimu: n 4417 sat 0 ac\n"
        after = console(report=["health: sensors word 0x0000 failures 0 reported 0", "blink: periods 2"])
        failures = u5_bench.sensor_failures(before + after)
        self.assertIn("the console shows no line of `imu`", failures)
        self.assertEqual(u5_bench.rate_failures(before + after), ["the console shows fewer than two reports"])

    def test_the_last_report_counts(self):
        early = replaced("hum:", "hum: n 0 sat 0 rh 0.00 c 0.00")
        text = console(report=early + REPORT)
        self.assertEqual(u5_bench.sensor_failures(text), [])

    def test_a_line_that_the_read_cuts_is_not_read(self):
        # The read of the console stops at a fixed time, so the text can end inside a line.
        text = console(report=REPORT + LATER) + "baro: n 1"
        self.assertEqual(u5_bench.sensor_failures(text), [])
        self.assertEqual(u5_bench.rate_failures(text), [])


class ControlledPin(unittest.TestCase):
    """@relation(DEMO-U5-IOT-003, scope=class, role=Verifies)"""

    def test_ph6_high_with_the_pull_up_passes(self):
        self.assertEqual(u5_bench.ph6_failures(0xFFFF_DFFF, 0x0000_1000, 0x0000_0040), [])

    def test_ph6_low_fails(self):
        self.assertEqual(len(u5_bench.ph6_failures(0xFFFF_DFFF, 0x0000_1000, 0)), 1)

    def test_ph6_in_analog_mode_fails(self):
        self.assertEqual(len(u5_bench.ph6_failures(0xFFFF_FFFF, 0x0000_1000, 0x40)), 1)


class Clocks(unittest.TestCase):
    """@relation(DEMO-U5-IOT-004, scope=class, role=Verifies)"""

    def test_the_bench_read_passes(self):
        self.assertEqual(u5_bench.clock_failures(CLOCKS), [])

    def test_a_system_clock_of_hsi16_fails(self):
        values = dict(CLOCKS, RCC_CFGR1=0x5)
        self.assertEqual(u5_bench.clock_failures(values), ["the system clock is PLL1: not so"])

    def test_the_prefetch_fails(self):
        values = dict(CLOCKS, FLASH_ACR=0x104)
        self.assertEqual(u5_bench.clock_failures(values), ["4 wait states and no prefetch: not so"])

    def test_the_rate_of_tim2(self):
        rate = u5_bench.rate_of((0.0, 0xFFFF_FF00, 0.05), (20.0, 20_000_000 - 0x100, 20.01))
        self.assertEqual(rate.counts, 20_000_000)
        self.assertLess(abs(rate.error()), 0.01)
        self.assertAlmostEqual(rate.uncertainty_s, 0.03)


class SecureConfiguration(unittest.TestCase):
    """@relation(DEMO-U5-IOT-006, scope=class, role=Verifies)"""

    def test_the_bench_read_passes(self):
        self.assertEqual(u5_bench.secure_failures(SECURE), [])

    def test_a_locked_mpu_fails(self):
        values = dict(SECURE, SYSCFG_CSLCKR=0x7)
        self.assertEqual(len(u5_bench.secure_failures(values)), 1)

    def test_an_interrupt_routed_to_non_secure_fails(self):
        values = dict(SECURE, NVIC_ITNS1=0x10)
        self.assertEqual(len(u5_bench.secure_failures(values)), 1)

    def test_an_unlocked_super_block_fails(self):
        values = dict(SECURE, MPCBB3_CFGLOCKR1=0x7FFF_FFFF)
        self.assertEqual(len(u5_bench.secure_failures(values)), 1)


class Protocol(unittest.TestCase):
    """@relation(DEMO-U5-IOT-003, scope=class, role=Verifies)"""

    def test_a_packet_carries_its_checksum(self):
        self.assertEqual(u5_bench.packet("m50022040,4"), b"$m50022040,4#5a")

    def test_a_whole_packet_is_taken_from_the_buffer(self):
        self.assertEqual(u5_bench.payload(b"+$aaf8ef9f#ff+"), ("aaf8ef9f", b"+"))
        self.assertIsNone(u5_bench.payload(b"+$aaf8"))

    def test_a_run_is_expanded(self):
        self.assertEqual(u5_bench.payload(b"$ffdf*!#00"), ("ffdfffff", b""))
        self.assertEqual(u5_bench.expanded("0*\""), "000000")

    def test_a_read_is_little_endian(self):
        self.assertEqual(u5_bench.word_of("aaf8ef9f"), 0x9FEF_F8AA)
        with self.assertRaises(u5_bench.BenchError):
            u5_bench.word_of("E01")

    def test_the_program_counter_is_register_15(self):
        registers = "00000000" * 15 + "8632000c" + "00000000"
        self.assertEqual(u5_bench.pc_of(registers), 0x0C003286)

    def test_the_safe_state_ranges(self):
        ranges = [u5_bench.parse_range("c003236:c00327a")]
        self.assertTrue(u5_bench.in_ranges(0x0C003240, ranges))
        self.assertFalse(u5_bench.in_ranges(0x0C00327A, ranges))


if __name__ == "__main__":
    unittest.main()
