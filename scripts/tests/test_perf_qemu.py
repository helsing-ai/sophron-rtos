# @relation(SPH-PERF-001, SPH-PERF-002, SPH-PERF-003, SPH-PERF-006, SPH-PERF-007, SPH-PERF-010, SPH-PERF-011, DEMO-QEMU-006, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the parts of scripts/perf_qemu.py that need no emulator: the naming of each kernel path,
the reading of the plugin report and the report. Run them with
`python3 -m unittest discover -s scripts/tests`.
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from perf_qemu import (  # noqa: E402
    REQUIRED, classify, crate_of, function_counts, missing_paths, parse_plugin, report_text, same_reports,
    stack_use,
)

CODE = [(0x40000, 0x2000, "client"), (0x42000, 0x2000, "server"), (0x44000, 0x2000, "supervisor")]


def window(**fields) -> dict:
    """Gives a window of the plugin with the fields of a system call of `client` that returns."""
    found = {"index": 1, "before": 0x40010, "after": 0x40012, "exception": 11, "r4": 6, "r5": 0,
             "marked": False, "alarm": False, "insns": 100}
    found.update(fields)
    return found


def machines(count: int, stack: int = 400, section: int = 1000) -> dict:
    """Gives the figures of one machine with one kernel path."""
    return {"mps2-an386": {
        "paths": {"alarm": {"instructions": count, "task": "kernel", "address": "0x0",
                            "functions": [("Kernel::step", count // 2)]}},
        "stacks": {"kernel": {"used": stack}},
        "executables": {"kernel": {"sections": {".text": section}, "crates": {"core": 10}}},
    }}


class Classify(unittest.TestCase):
    """The name of the kernel path of each entry (SPH-PERF-001)."""

    def test_a_system_call_that_resumes_its_caller_returns_to_the_caller(self) -> None:
        self.assertEqual(classify(window(), CODE, "supervisor"), "system call Now, returns to the caller")

    def test_a_system_call_that_resumes_another_task_switches(self) -> None:
        self.assertEqual(classify(window(r4=2, after=0x42004), CODE, "supervisor"),
                         "system call Send, switches to another task")

    def test_the_first_entry_is_the_boot(self) -> None:
        self.assertEqual(classify(window(index=0), CODE, "supervisor"), "boot")

    def test_each_fault_exception_is_a_task_fault_of_its_kind(self) -> None:
        self.assertEqual(classify(window(exception=4), CODE, "supervisor"), "task fault, memory access")
        self.assertEqual(classify(window(exception=6), CODE, "supervisor"), "task fault, illegal instruction")

    def test_a_system_call_that_faults_its_caller_is_a_system_call_violation(self) -> None:
        self.assertEqual(classify(window(r4=1, marked=True), CODE, "supervisor"),
                         "task fault, system call violation")
        self.assertEqual(classify(window(r4=8), CODE, "supervisor"), "task fault, panic")
        self.assertEqual(classify(window(r4=11, marked=True), CODE, "supervisor"), "task fault, reported")

    def test_a_restart_of_the_supervisor_is_the_restart_path(self) -> None:
        self.assertEqual(classify(window(r4=9, marked=True), CODE, "supervisor"), "supervisor restart of a task")

    def test_an_alarm_that_faults_the_running_task_is_a_budget_overrun(self) -> None:
        self.assertEqual(classify(window(exception=26, alarm=True), CODE, "supervisor"), "alarm")
        self.assertEqual(classify(window(exception=26, alarm=True, marked=True), CODE, "supervisor"),
                         "task fault, budget overrun")

    def test_each_other_interrupt_wakes_a_task(self) -> None:
        self.assertEqual(classify(window(exception=17), CODE, "supervisor"), "interrupt that wakes a task")


class Plugin(unittest.TestCase):
    """The reading of the plugin report and the count of each function (SPH-PERF-003, SPH-PERF-007)."""

    def test_each_line_kind_of_the_plugin_is_read(self) -> None:
        text = ("window 0 before=0x00000010 after=0x00040000 exception=11 r4=0x0 r5=0x0 marked=0 insns=500\n"
                "stack 0x20000000-0x20001000 low=0x20000800\n"
                "profile 0 0x00000100 3\nprofile 0 0x00000104 4\n")
        windows, stacks, profiles = parse_plugin(text)
        self.assertEqual(windows[0]["insns"], 500)
        self.assertEqual(stacks[(0x2000_0000, 0x2000_1000)], 0x2000_0800)
        self.assertEqual(profiles[0], {0x100: 3, 0x104: 4})

    def test_the_instructions_of_one_function_are_summed_largest_first(self) -> None:
        functions = [(0x100, 8, "first"), (0x200, 8, "second")]
        counts = function_counts({0x100: 3, 0x104: 4, 0x200: 9}, functions)
        self.assertEqual(counts, [("second", 9), ("first", 7)])


class Report(unittest.TestCase):
    """The report (SPH-PERF-006, SPH-PERF-010)."""

    def test_the_report_gives_the_largest_stack_use_of_each_stack(self) -> None:
        run = machines(1000)
        run["mps2-an386"]["paths"]["supervisor restart of a task"] = {
            "instructions": 10, "task": "supervisor", "address": "0x0", "functions": [], "zeroed": []}
        text = report_text(run, "QEMU")
        self.assertIn("| kernel | 400 |", text)
        self.assertIn("not a time", text)


class Runs(unittest.TestCase):
    """Two equal runs, each named path driven, the stack use, and the crate of each symbol."""

    def test_two_runs_must_give_the_same_report(self) -> None:
        self.assertTrue(same_reports("window 1 insns=5\n", "window 1 insns=5\n"))
        self.assertFalse(same_reports("window 1 insns=5\n", "window 1 insns=6\n"))

    def test_a_run_that_holds_no_entry_of_a_named_path_is_reported(self) -> None:
        driven = {path: {} for path in REQUIRED if path != "alarm"}
        self.assertEqual(missing_paths(driven), ["alarm"])
        self.assertEqual(missing_paths({path: {} for path in REQUIRED}), [])

    def test_the_stack_use_is_the_top_less_the_lowest_stack_pointer(self) -> None:
        self.assertEqual(stack_use(0x2000_1000, 0x2000_0c00), 0x400)

    def test_each_symbol_counts_for_its_crate(self) -> None:
        self.assertEqual(crate_of("hs_sophron_kernel::kernel::Kernel::step"), "hs_sophron_kernel")
        self.assertEqual(crate_of("<hs_sophron_arch_armv7m::target::ArmV7m as Arch>::select"), "hs_sophron_arch_armv7m")
        self.assertEqual(crate_of("memcpy"), "(no crate)")


if __name__ == "__main__":
    unittest.main()
