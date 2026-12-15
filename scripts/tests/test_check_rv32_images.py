# @relation(SPH-ARCH-RV32-001, SPH-ARCH-RV32-011, SPH-ARCH-RV32-012, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the check of the linked images of an RV32 hart.

Each test gives the check the text that `rust-objdump` and `rust-readobj` print for the kernel of
core 1 of the RP2350 hybrid demonstration, or that text with one defect. The check then needs no
image. Run them with `python3 -m unittest discover -s scripts/tests`.
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from check_rv32_images import (  # noqa: E402
    CheckError,
    check_earlier_state,
    check_idle,
    check_instruction_set,
    functions,
)

ARCH = "rv32i2p1_m2p0_a2p1_c2p0_zmmul1p0_zaamo1p0_zalrsc1p0_zca1p0"
EF_RISCV_RVC = 0x1
TRAP_ENTRY = 0x10084970
IDLE_TOP = 0x20042BA8
RAM = (0x20040000, 0x20050000)

IDLE = """
10084954 <_ZN20hs_sophron_arch_rv326target10start_idle17ha427f22c769e0367E>:
10084954:      \tmv\tsp, a0
10084956:      \tcsrw\tmscratch, a1
1008495a:      \tli\tt0, 0x3
1008495c:      \tslli\tt0, t0, 0xb
1008495e:      \tcsrs\tmstatus, t0
10084962:      \tecall
10084966:      \tcsrsi\tmstatus, 0x8
1008496a:      \twfi
1008496e:      \tj\t0x1008496a <_ZN20hs_sophron_arch_rv326target10start_idle17ha427f22c769e0367E+0x16>
"""

RESET = """
1008256a <sophron_reset>:
1008256a:      \taddi\tsp, sp, -0x10
1008256c:      \tsw\tra, 0xc(sp)
1008256e:      \tauipc\tra, 0x0
10082572:      \tjalr\t-0x9c(ra) <_ZN26kernel_rp2350_pizero_core15image24initialise_kernel_memory17h0E>
10082576:      \tauipc\tra, 0x3
1008257a:      \tjalr\t-0x6ca(ra) <_ZN20hs_sophron_arch_rv326target9configure17hdb266cd194f1b501E>
1008257e:      \tlui\ta0, 0x20043
10082586:      \tlui\ta1, 0x20050
1008258e:      \tauipc\tra, 0x3
10082592:      \tjalr\t-0x778(ra) <_ZN20hs_sophron_arch_rv326target5start17he1bcf8be10f1c6b5E>
"""

CONFIGURE = """
10084eac <_ZN20hs_sophron_arch_rv326target9configure17hdb266cd194f1b501E>:
10084eac:      \tli\ta2, 0x0
10084eae:      \tcsrci\tmstatus, 0x8
10084eb2:      \tcsrw\tmie, zero

10084eb6 <.Lpcrel_hi2>:
10084eb6:      \tauipc\ta0, 0x0
10084eba:      \taddi\ta0, a0, -0x546
10084ebe:      \tcsrw\tmtvec, a0
10084ec2:      \tcsrw\tpmpcfg0, zero
10084ec6:      \tcsrw\tpmpcfg1, zero
10084eca:      \tli\ta0, 0x1
10084ecc:      \tli\ta3, 0x2
10084ece:      \tli\ta1, 0x3
10084ed0:      \tcsrw\t0xbe0, a2
10084ed4:      \tlui\ta2, 0x11110
10084ed8:      \tcsrw\t0xbe0, a0
10084edc:      \tcsrw\t0xbe0, a3
10084ee4:      \tcsrw\t0xbe0, a1
10084ee8:      \tcsrw\t0xbe3, a2
10084f60:      \tlui\ta2, 0x2000
10084f64:      \taddi\ta3, a3, -0x100
10084f68:      \tcsrc\tpmpcfg1, a3
10084f72:      \tcsrw\tpmpaddr5, a2
10084f7a:      \tslli\ta1, a1, 0xb
10084f7c:      \tcsrs\tpmpcfg1, a1
10084fac:      \tslli\ta0, a0, 0xb
10084fae:      \tcsrs\tmie, a0
10084fb2:      \tret
"""


def table(text: str) -> dict:
    return functions(text)


class InstructionSet(unittest.TestCase):
    """@relation(SPH-ARCH-RV32-001, scope=class, role=Verifies)"""

    def test_an_rv32imac_image_with_soft_float_and_no_zcmp_passes(self) -> None:
        check_instruction_set(ARCH, EF_RISCV_RVC, ["addi", "c.lw", "fence", "csrw", "ecall"])

    def test_an_image_with_a_zcmp_instruction_fails(self) -> None:
        with self.assertRaisesRegex(CheckError, "Zcmp instruction `cm.popret`"):
            check_instruction_set(ARCH, EF_RISCV_RVC, ["addi", "cm.popret"])

    def test_an_image_with_a_floating_point_instruction_fails(self) -> None:
        with self.assertRaisesRegex(CheckError, "floating-point instruction `flw`"):
            check_instruction_set(ARCH, EF_RISCV_RVC, ["flw"])
        with self.assertRaisesRegex(CheckError, "floating-point instruction `c.fsd`"):
            check_instruction_set(ARCH, EF_RISCV_RVC, ["c.fsd"])

    def test_an_image_for_the_hard_float_abi_fails(self) -> None:
        with self.assertRaisesRegex(CheckError, "float ABI"):
            check_instruction_set(ARCH, EF_RISCV_RVC | 0x2, [])

    def test_an_image_with_another_extension_fails(self) -> None:
        with self.assertRaisesRegex(CheckError, r"\['f'\]"):
            check_instruction_set(ARCH + "_f2p2", EF_RISCV_RVC, [])
        with self.assertRaisesRegex(CheckError, r"\['zcmp'\]"):
            check_instruction_set(ARCH + "_zcmp1p0", EF_RISCV_RVC, [])

    def test_an_image_without_the_compressed_or_atomic_extension_fails(self) -> None:
        with self.assertRaisesRegex(CheckError, r"lacks the extensions \['a', 'c'\]"):
            check_instruction_set("rv32i2p1_m2p0", 0, [])

    def test_an_image_for_a_64_bit_hart_fails(self) -> None:
        with self.assertRaisesRegex(CheckError, "not of a 32-bit hart"):
            check_instruction_set("rv64i2p1_m2p0_a2p1_c2p0", EF_RISCV_RVC, [])


class Idle(unittest.TestCase):
    """@relation(SPH-ARCH-RV32-011, scope=class, role=Verifies)"""

    def test_the_idle_context_waits_with_wfi_in_machine_mode_with_interrupts_enabled(self) -> None:
        check_idle(table(IDLE), IDLE_TOP, RAM)

    def test_an_idle_context_that_leaves_interrupts_disabled_fails(self) -> None:
        text = IDLE.replace("csrsi\tmstatus, 0x8", "csrci\tmstatus, 0x8")
        with self.assertRaisesRegex(CheckError, "does not enable interrupts"):
            check_idle(table(text), IDLE_TOP, RAM)

    def test_an_idle_context_in_user_mode_fails(self) -> None:
        text = IDLE.replace("li\tt0, 0x3", "li\tt0, 0x0")
        with self.assertRaisesRegex(CheckError, "machine mode"):
            check_idle(table(text), IDLE_TOP, RAM)

    def test_an_idle_context_that_does_not_loop_on_wfi_fails(self) -> None:
        text = IDLE.replace("j\t0x1008496a", "j\t0x10084966")
        with self.assertRaisesRegex(CheckError, "not a jump back"):
            check_idle(table(text), IDLE_TOP, RAM)
        with self.assertRaisesRegex(CheckError, "no `wfi`"):
            check_idle(table(IDLE.replace("\twfi", "\tnop")), IDLE_TOP, RAM)

    def test_an_idle_stack_outside_the_kernel_ram_fails(self) -> None:
        with self.assertRaisesRegex(CheckError, "outside the kernel RAM"):
            check_idle(table(IDLE), 0x20000100, RAM)


class EarlierState(unittest.TestCase):
    """@relation(SPH-ARCH-RV32-012, scope=class, role=Verifies)"""

    def test_configure_replaces_the_vector_the_enables_and_the_regions_before_the_first_trap(self) -> None:
        check_earlier_state(table(RESET + CONFIGURE), TRAP_ENTRY)

    def test_a_reset_handler_that_starts_before_configure_fails(self) -> None:
        configure = "<_ZN20hs_sophron_arch_rv326target9configure17hdb266cd194f1b501E>"
        start = "<_ZN20hs_sophron_arch_rv326target5start17he1bcf8be10f1c6b5E>"
        text = RESET.replace(configure, "<swap>").replace(start, configure).replace("<swap>", start)
        with self.assertRaisesRegex(CheckError, "before `start`"):
            check_earlier_state(table(text + CONFIGURE), TRAP_ENTRY)

    def test_a_vector_that_is_not_the_trap_entry_fails(self) -> None:
        with self.assertRaisesRegex(CheckError, "csrw mtvec"):
            check_earlier_state(table(RESET + CONFIGURE), TRAP_ENTRY + 4)

    def test_a_configure_that_keeps_mie_fails(self) -> None:
        text = CONFIGURE.replace("\tcsrw\tmie, zero\n", "\tnop\n")
        with self.assertRaisesRegex(CheckError, "csrw mie"):
            check_earlier_state(table(RESET + text), TRAP_ENTRY)

    def test_a_configure_that_keeps_the_regions_fails(self) -> None:
        text = CONFIGURE.replace("\tcsrw\tpmpcfg1, zero\n", "\tnop\n")
        with self.assertRaisesRegex(CheckError, "csrw pmpcfg1"):
            check_earlier_state(table(RESET + text), TRAP_ENTRY)

    def test_a_configure_that_skips_an_enable_window_fails(self) -> None:
        text = CONFIGURE.replace("\tcsrw\t0xbe0, a1\n", "\tnop\n")
        with self.assertRaisesRegex(CheckError, r"enable windows \[0, 1, 2\]"):
            check_earlier_state(table(RESET + text), TRAP_ENTRY)

    def test_a_configure_that_enables_a_line_fails(self) -> None:
        text = CONFIGURE.replace("\tli\ta3, 0x2\n", "\tlui\ta3, 0x10\n")
        with self.assertRaisesRegex(CheckError, "enables a line"):
            check_earlier_state(table(RESET + text), TRAP_ENTRY)


if __name__ == "__main__":
    unittest.main()
