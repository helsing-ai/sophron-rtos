# @relation(SPH-PORT-097, SPH-SHIM-057, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the register access check of a linked kernel image.

Each test runs the script with a fake `rust-objdump` on the path, which prints the disassembly that
the test gives. The script then needs no image. Run them with
`python3 -m unittest discover -s scripts/tests`.
"""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-register-access.sh"

# The register functions of a debug kernel: a method that the compiler did not inline goes to an
# access function, and each access function is one load or store.
ACCESS = """
08006222 <hs_sophron_register::access::load_u32::h9a9a9cad1c0219c3>:
 8006222:      \tpush\t{r7, lr}
 8006224:      \tmov\tr7, sp
 8006226:      \tldr\tr0, [r0]
 8006228:      \tpop\t{r7, pc}

0800622a <hs_sophron_register::access::store_u32::hd0cbf297e2bb5736>:
 800622a:      \tpush\t{r7, lr}
 800622c:      \tmov\tr7, sp
 800622e:      \tstr\tr1, [r0]
 8006230:      \tpop\t{r7, pc}
"""

METHOD = """
08003718 <hs_sophron_register::register::Register$LT$W$GT$::write::hfaad0e6716c06b49 (.llvm.16502955313308846146)>:
 8003718:      \tpush\t{r7, lr}
 800371a:      \tmov\tr7, sp
 800371c:      \tpop.w\t{r7, lr}
 8003720:      \tb.w\t0x800622a <hs_sophron_register::access::store_u32::hd0cbf297e2bb5736> @ imm = #0x2b06
"""

# A function of the chip layer that calls the panic handler is not a register access.
CHIP = """
08005034 <hs_sophron_chip_stm32h7x3::target::wait_for::h0123456789abcdef>:
 8005034:      \tbl\t0x8006222 <hs_sophron_register::access::load_u32::h9a9a9cad1c0219c3> @ imm = #0x11ea
 8005038:      \tbl\t0x8006052 <core::panicking::panic_nounwind_fmt> @ imm = #0xf26
"""

# The pointer check of a debug build in a volatile store.
CHECKED_STORE = """
0800622a <hs_sophron_register::access::store_u32::hd0cbf297e2bb5736>:
 800622a:      \tpush\t{r7, lr}
 800622c:      \tmov\tr7, sp
 800622e:      \tbl\t0x8006300 <core::ptr::write_volatile::precondition_check::h1111111111111111> @ imm = #0xd2
 8006232:      \tstr\tr1, [r0]
 8006234:      \tpop\t{r7, pc}
"""


class CheckRegisterAccessTest(unittest.TestCase):
    def run_script(self, disassembly: str) -> subprocess.CompletedProcess:
        with tempfile.TemporaryDirectory() as root:
            bin_dir = Path(root)
            (bin_dir / "disassembly").write_text(disassembly)
            objdump = bin_dir / "rust-objdump"
            objdump.write_text(f'#!/usr/bin/env bash\ncat "{bin_dir}/disassembly"\n')
            objdump.chmod(0o755)
            env = dict(os.environ, PATH=f"{bin_dir}:{os.environ['PATH']}")
            return subprocess.run(
                ["bash", str(SCRIPT), str(bin_dir / "kernel-nucleo-h753zi")],
                capture_output=True,
                text=True,
                env=env,
                check=False,
            )

    def test_accesses_that_call_no_other_code_pass(self) -> None:
        result = self.run_script(METHOD + ACCESS + CHIP)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("each register access calls no other code", result.stdout)

    def test_an_access_with_the_pointer_check_of_a_debug_build_fails(self) -> None:
        result = self.run_script(METHOD + ACCESS.split("\n0800622a")[0] + CHECKED_STORE)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(
            "hs_sophron_register::access::store_u32 calls core::ptr::write_volatile::precondition_check",
            result.stdout,
        )

    def test_an_access_that_calls_another_access_fails(self) -> None:
        calling = ACCESS.replace(
            "\tstr\tr1, [r0]",
            "\tbl\t0x8006222 <hs_sophron_register::access::load_u32::h9a9a9cad1c0219c3>",
        )
        result = self.run_script(calling)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("store_u32 calls hs_sophron_register::access::load_u32", result.stdout)

    def test_a_method_that_calls_code_outside_the_access_functions_fails(self) -> None:
        panicking = METHOD.replace(
            "0x800622a <hs_sophron_register::access::store_u32::hd0cbf297e2bb5736>",
            "0x8006052 <core::panicking::panic_nounwind_fmt>",
        )
        result = self.run_script(panicking + ACCESS)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(
            "hs_sophron_register::register::Register$LT$W$GT$::write calls core::panicking::panic_nounwind_fmt",
            result.stdout,
        )

    def test_an_indirect_branch_in_the_register_crate_fails(self) -> None:
        indirect = ACCESS.replace("\tldr\tr0, [r0]", "\tblx\tr3")
        result = self.run_script(indirect)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("an indirect branch in hs_sophron_register::access::load_u32", result.stdout)

    def test_an_image_with_no_access_function_fails(self) -> None:
        result = self.run_script(CHIP)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("no function of hs_sophron_register::access", result.stdout)


if __name__ == "__main__":
    unittest.main()
