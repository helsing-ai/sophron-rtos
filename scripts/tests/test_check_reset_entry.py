# @relation(SPH-ARCH-V7M-017, SPH-ARCH-V7M-019, SPH-ARCH-V7M-014, SPH-ARCH-V8M-022, SPH-ARCH-V8M-023, SPH-ARCH-V8M-025, SPH-ARCH-V8M-015, SPH-ARCH-RV32-016, SPH-PORT-095, SPH-CHIP-S32K3-023, SPH-CHIP-S32K3-030, SPH-CHIP-H7-049, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the reset path check of a linked kernel image.

Each test runs the script with a fake `rust-nm` and a fake `rust-objdump` on the path, which print
the symbols, the vector table and the reset entry that the test gives. The script then needs no
image. Run them with `python3 -m unittest discover -s scripts/tests`.
"""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-reset-entry.sh"

SYMBOLS = """00404aec T _ZN22hs_sophron_arch_armv7m6target11reset_entry17h0E
00404e0c T sophron_prepare_memory
00401c78 T sophron_reset
"""

# The section .vectors: the initial stack pointer, then the reset vector 0x00404aed.
VECTORS = """kernel:\tfile format elf32-littlearm
Contents of section .vectors:
 400800 00000220 ed4a4000 f54a4000 f54a4000  ... .J@..J@..J@.
"""

GOOD_ENTRY = """
00404aec <reset_entry>:
  404aec:      \tcpsid\ti
  404aee:      \tmovw\tr0, #0x0
  404af2:      \tmovt\tr0, #0x2002
  404af8:      \tmsr\tmsp, r0
  404afc:      \tmovs\tr0, #0x0
  404afe:      \tmsr\tcontrol, r0
  404b02:      \tisb\tsy
  404b06:      \tbl\t0x404e0c <sophron_prepare_memory> @ imm = #0x302
  404b0a:      \tb.w\t0x401c78 <sophron_reset> @ imm = #-0x2e96
"""

# An ARMv7-M reset entry that loads MSP with a value other than word 0 of the vector table.
WRONG_STACK_ENTRY = GOOD_ENTRY.replace("movt\tr0, #0x2002", "movt\tr0, #0x2001")

# An ARMv7-M reset entry that runs the preparation on the stack that earlier code left.
UNLOADED_ENTRY = """
00404aec <reset_entry>:
  404aec:      \tcpsid\ti
  404aee:      \tbl\t0x404e0c <sophron_prepare_memory> @ imm = #0x31c
  404af2:      \tb.w\t0x401c78 <sophron_reset> @ imm = #-0x2e7c
"""

# An ARMv7-M reset entry that calls the memory preparation with the interrupts unmasked, so an
# interrupt that earlier code left enabled can push onto the stack of the RAM test.
UNMASKED_ENTRY = """
00404aec <reset_entry>:
  404aec:      \tbl\t0x404e0c <sophron_prepare_memory> @ imm = #0x31c
  404af0:      \tb.w\t0x401c78 <sophron_reset> @ imm = #-0x2e7c
"""


# The memory preparation of the STM32H7: CM7_DTCMCR written with EN and RMW.
H7_PREPARATION = """
00404e0c <sophron_prepare_memory>:
  404e0c:      \tmovw\tr0, #0xef94
  404e10:      \tmovt\tr0, #0xe000
  404e14:      \tmovs\tr1, #0x3
  404e16:      \tstr\tr1, [r0]
  404e18:      \tdsb\tsy
  404e1c:      \tisb\tsy
  404e20:      \tbx\tlr

"""

# A memory preparation of the STM32H7 that only returns, so the DTCM stays as earlier code left it.
H7_EMPTY_PREPARATION = """
00404e0c <sophron_prepare_memory>:
  404e0c:      \tbx\tlr

"""
# The memory preparation of the S32K3: the DTCM in words, then the ITCM in doublewords from its own
# start, with a store of two registers.
S32K3_PREPARATION = """
00404e0c <sophron_prepare_memory>:
  404e0c:      \tmovw\tr0, #0x0
  404e10:      \tmovt\tr0, #0x2000
  404e14:      \tmovw\tr1, #0x0
  404e18:      \tmovt\tr1, #0x2002
  404e1c:      \tmovs\tr2, #0x0
  404e1e:      \tstr\tr2, [r0], #4
  404e22:      \tcmp\tr0, r1
  404e24:      \tblo\t0x404e1e <sophron_prepare_memory+0x12> @ imm = #-0xa
  404e26:      \tmovw\tr0, #0x0
  404e2a:      \tmovt\tr0, #0x0
  404e2e:      \tmovw\tr1, #0x0
  404e32:      \tmovt\tr1, #0x1
  404e36:      \tmovs\tr3, #0x0
  404e38:      \tstm\tr0!, {r2, r3}
  404e3a:      \tcmp\tr0, r1
  404e3c:      \tblo\t0x404e38 <sophron_prepare_memory+0x2c> @ imm = #-0x8
  404e3e:      \tdsb\tsy
  404e42:      \tisb\tsy
  404e46:      \tbx\tlr

"""

# An S32K3 preparation whose ITCM loop does not load its start, so it starts at the DTCM end in r0 and
# exits after one store.
S32K3_NO_ITCM_START = S32K3_PREPARATION.replace(
    "  404e26:      \tmovw\tr0, #0x0\n  404e2a:      \tmovt\tr0, #0x0\n", ""
)

# An S32K3 preparation that writes the ITCM with STRD, which does not initialise its ECC code.
S32K3_STRD = S32K3_PREPARATION.replace("stm\tr0!, {r2, r3}", "strd\tr2, r3, [r0], #8")

# The start of other code on ARMv7-M, with the interrupt state of a reset: the device interrupts
# cleared in a call, the priority masks cleared, then PRIMASK, then the hand-off.
START_CODE = """
00404f40 <_ZN107_$LT$hs_sophron_arch_armv7m..target..ArmV7mProcessor$u20$as$u20$hs_sophron_shim_core..target..Processor$GT$10start_code17h0E>:
  404f40:      \tbl\t0x404f80 <_ZN22hs_sophron_arch_armv7m6target16clear_interrupts17h0E> @ imm = #0x3c
  404f44:      \tmovs\tr2, #0x0
  404f46:      \tmsr\tbasepri, r2
  404f4a:      \tmsr\tfaultmask, r2
  404f4e:      \tcpsie\ti
  404f50:      \tmsr\tmsp, r0
  404f54:      \tisb\tsy
  404f58:      \tbx\tr1

"""

# The start of other code that keeps the mask of the reset entry, so a ROM bootloader gets no interrupt.
MASKED_START_CODE = START_CODE.replace("  404f4e:      \tcpsie\ti\n", "")

# The start of other code that unmasks with the device interrupts of earlier code still enabled.
UNCLEARED_INTERRUPTS_START_CODE = "\n".join(
    line for line in START_CODE.split("\n") if "clear_interrupts" not in line
)

# The start of other code that writes BASEPRI with a value that masks, not with zero.
MASKING_START_CODE = START_CODE.replace(
    "  404f46:      \tmsr\tbasepri, r2\n",
    "  404f45:      \tmovs\tr3, #0xf0\n  404f46:      \tmsr\tbasepri, r3\n",
)

# The start of other code that unmasks with the priority masks of earlier code still set.
UNCLEARED_START_CODE = START_CODE.replace("  404f46:      \tmsr\tbasepri, r2\n", "")

# A reset entry that goes to the reset handler first, so the handler uses an unprepared stack.
SKIPPING_ENTRY = """
00404aec <reset_entry>:
  404aec:      \tb.w\t0x401c78 <sophron_reset> @ imm = #-0x2e7c
  404af0:      \tbl\t0x404e0c <sophron_prepare_memory> @ imm = #0x31c
"""

# A reset entry that pushes to the stack before it calls the memory preparation.
STACKING_ENTRY = """
00404aec <reset_entry>:
  404aec:      \tpush\t{r7, lr}
  404aee:      \tbl\t0x404e0c <sophron_prepare_memory> @ imm = #0x31c
  404af2:      \tb.w\t0x401c78 <sophron_reset> @ imm = #-0x2e7c
"""


# The symbols of a kernel image of the ARMv8-M layer.
V8_SYMBOLS = SYMBOLS.replace("hs_sophron_arch_armv7m", "hs_sophron_arch_armv8m")

# The check of the Security Extension in an ARMv8-M reset entry: ID_PFR1 read, the Security field
# tested, and a loop that the entry stays in when the field is zero.
V8_SECURITY_CHECK = (
    "  404ae0:      \tmovw\tr0, #0xed44\n"
    "  404ae2:      \tmovt\tr0, #0xe000\n"
    "  404ae4:      \tldr\tr0, [r0]\n"
    "  404ae6:      \ttst.w\tr0, #0xf0\n"
    "  404ae8:      \tbne\t0x404aea <reset_entry+0x14> @ imm = #0x0\n"
    "  404ae9:      \tb\t0x404ae9 <reset_entry+0x12> @ imm = #-0x4\n"
)

# An ARMv8-M reset entry: the mask, the Security check, MSPLIM, the stack top, CONTROL, then the
# preparation.
V8_ENTRY = GOOD_ENTRY.replace(
    "  404aee:      \tmovw\tr0, #0x0\n",
    V8_SECURITY_CHECK
    + "  404aea:      \tmovs\tr0, #0x0\n  404aec:      \tmsr\tmsplim, r0\n  404aee:      \tmovw\tr0, #0x0\n",
)

# An ARMv8-M reset entry that keeps the stack limit that earlier code left.
V8_LIMITED_ENTRY = GOOD_ENTRY.replace(
    "  404aee:      \tmovw\tr0, #0x0\n", V8_SECURITY_CHECK + "  404aee:      \tmovw\tr0, #0x0\n"
)

# An ARMv8-M reset entry with no check of the Security Extension.
V8_UNCHECKED_ENTRY = V8_ENTRY.replace(V8_SECURITY_CHECK, "")

# An ARMv8-M reset entry that writes MSPLIM before it checks the Security Extension.
V8_LATE_CHECK_ENTRY = GOOD_ENTRY.replace(
    "  404aee:      \tmovw\tr0, #0x0\n",
    "  404aea:      \tmovs\tr0, #0x0\n  404aec:      \tmsr\tmsplim, r0\n"
    + V8_SECURITY_CHECK
    + "  404aee:      \tmovw\tr0, #0x0\n",
)

# An ARMv8-M reset entry whose check continues when the Security field is zero.
V8_INVERTED_CHECK_ENTRY = V8_ENTRY.replace("\tbne\t0x404aea", "\tbeq\t0x404aea")

# An ARMv8-M start of other code: the clears, the priority masks and MSPLIM, then PRIMASK and the
# hand-off.
V8_START_CODE = START_CODE.replace(
    "  404f4e:      \tcpsie\ti\n",
    "  404f4c:      \tmsr\tmsplim, r2\n  404f4e:      \tcpsie\ti\n",
).replace("hs_sophron_arch_armv7m", "hs_sophron_arch_armv8m")


class CheckResetEntryTest(unittest.TestCase):
    def run_script(
        self,
        entry: str,
        vectors: str = VECTORS,
        symbols: str = SYMBOLS,
        chip: str | None = None,
        kernel: str = "kernel",
    ) -> subprocess.CompletedProcess:
        with tempfile.TemporaryDirectory() as root:
            bin_dir = Path(root)
            (bin_dir / "symbols").write_text(symbols)
            (bin_dir / "vectors").write_text(vectors)
            (bin_dir / "entry").write_text(entry)
            (bin_dir / "rust-nm").write_text(f'#!/usr/bin/env bash\ncat "{bin_dir}/symbols"\n')
            (bin_dir / "rust-objdump").write_text(
                "#!/usr/bin/env bash\n"
                f'if [[ " $* " == *" -j .vectors "* ]]; then cat "{bin_dir}/vectors"; '
                f'else cat "{bin_dir}/entry"; fi\n'
            )
            for name in ("rust-nm", "rust-objdump"):
                (bin_dir / name).chmod(0o755)
            env = dict(os.environ, PATH=f"{bin_dir}:{os.environ['PATH']}")
            return subprocess.run(
                ["bash", str(SCRIPT)]
                + (["--chip", chip] if chip else [])
                + [str(bin_dir / kernel)],
                capture_output=True,
                text=True,
                env=env,
                check=False,
            )

    def test_a_reset_entry_that_prepares_the_memory_first_passes(self) -> None:
        result = self.run_script(GOOD_ENTRY)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("memory preparation -> sophron_reset", result.stdout)

    def test_a_reset_entry_that_skips_the_memory_preparation_fails(self) -> None:
        result = self.run_script(SKIPPING_ENTRY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("goes to sophron_reset first", result.stderr)

    def test_a_reset_entry_that_uses_the_stack_before_the_preparation_fails(self) -> None:
        result = self.run_script(STACKING_ENTRY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("uses the stack before the memory preparation", result.stderr)

    def test_a_reset_vector_that_is_not_the_reset_entry_fails(self) -> None:
        vectors = VECTORS.replace("ed4a4000", "791c4000")
        result = self.run_script(GOOD_ENTRY, vectors)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("is not the reset entry", result.stderr)

    def test_an_armv7m_reset_entry_that_does_not_mask_the_interrupts_first_fails(self) -> None:
        result = self.run_script(UNMASKED_ENTRY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not mask the interrupts first", result.stderr)

    def test_an_stm32h7_preparation_that_enables_the_dtcm_passes(self) -> None:
        result = self.run_script(GOOD_ENTRY + H7_PREPARATION + START_CODE, chip="stm32h7")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("the preparation enables the DTCM", result.stdout)

    def test_an_stm32h7_preparation_that_leaves_the_dtcm_fails(self) -> None:
        result = self.run_script(GOOD_ENTRY + H7_EMPTY_PREPARATION + START_CODE, chip="stm32h7")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("CM7_DTCMCR", result.stderr)

    def test_an_s32k3_preparation_that_writes_both_tcms_passes(self) -> None:
        result = self.run_script(GOOD_ENTRY + S32K3_PREPARATION, kernel="kernel-frdm-a-s32k358")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("0x00000000..0x00010000 with doubleword stores", result.stdout)

    def test_an_s32k3_itcm_loop_that_keeps_the_dtcm_end_in_r0_fails(self) -> None:
        result = self.run_script(GOOD_ENTRY + S32K3_NO_ITCM_START, kernel="kernel-frdm-a-s32k358")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("the ITCM start is not 0x00000000", result.stderr)

    def test_an_s32k3_itcm_end_with_a_low_half_fails(self) -> None:
        moved = S32K3_PREPARATION.replace("404e2e:      \tmovw\tr1, #0x0", "404e2e:      \tmovw\tr1, #0x8000")
        result = self.run_script(GOOD_ENTRY + moved, kernel="kernel-frdm-a-s32k358")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("the ITCM end is not 0x00010000", result.stderr)

    def test_an_s32k3_preparation_that_writes_the_itcm_with_strd_fails(self) -> None:
        result = self.run_script(GOOD_ENTRY + S32K3_STRD, kernel="kernel-frdm-a-s32k358")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not write the ITCM in doublewords", result.stderr)

    def test_a_start_of_other_code_that_unmasks_the_interrupts_passes(self) -> None:
        result = self.run_script(GOOD_ENTRY + START_CODE)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("the start of other code unmasks the interrupts", result.stdout)

    def test_a_start_of_other_code_that_leaves_the_priority_masks_fails(self) -> None:
        result = self.run_script(GOOD_ENTRY + UNCLEARED_START_CODE)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unmasks before it clears BASEPRI and FAULTMASK", result.stderr)

    def test_an_armv7m_reset_entry_that_keeps_the_stack_of_earlier_code_fails(self) -> None:
        result = self.run_script(UNLOADED_ENTRY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not write CONTROL with zero", result.stderr)

    def test_a_start_of_other_code_that_writes_a_masking_basepri_fails(self) -> None:
        result = self.run_script(GOOD_ENTRY + MASKING_START_CODE)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unmasks before it clears BASEPRI and FAULTMASK", result.stderr)

    def test_an_stm32h7_image_is_checked_without_its_crate_symbols(self) -> None:
        # The caller states the chip, so the check runs when inlining removed each chip symbol.
        result = self.run_script(GOOD_ENTRY + H7_EMPTY_PREPARATION + START_CODE, chip="stm32h7")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("CM7_DTCMCR", result.stderr)

    def test_an_armv7m_reset_entry_with_another_stack_top_fails(self) -> None:
        result = self.run_script(WRONG_STACK_ENTRY)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not load MSP with word 0 of the vector table", result.stderr)

    def test_a_start_of_other_code_that_does_not_clear_the_interrupts_fails(self) -> None:
        result = self.run_script(GOOD_ENTRY + UNCLEARED_INTERRUPTS_START_CODE)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unmasks before it clears the device interrupts", result.stderr)

    def test_a_zero_that_a_call_clobbers_does_not_count(self) -> None:
        # r2 is set to zero, then `bl clear_interrupts` may change it, then BASEPRI takes r2.
        clobbered = START_CODE.replace(
            "  404f40:      \tbl\t0x404f80",
            "  404f3e:      \tmovs\tr2, #0x0\n  404f40:      \tbl\t0x404f80",
        ).replace("  404f44:      \tmovs\tr2, #0x0\n", "")
        result = self.run_script(GOOD_ENTRY + clobbered)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unmasks before it clears BASEPRI and FAULTMASK", result.stderr)

    def test_an_image_that_links_the_stm32h7_layer_without_the_chip_option_fails(self) -> None:
        symbols = SYMBOLS + "00404f00 T _ZN25hs_sophron_chip_stm32h7x36target5reset17h0E\n"
        result = self.run_script(GOOD_ENTRY + H7_PREPARATION + START_CODE, symbols=symbols)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not state --chip stm32h7", result.stderr)

    def test_an_armv8m_reset_entry_that_clears_the_stack_limit_passes(self) -> None:
        result = self.run_script(V8_ENTRY + V8_START_CODE, symbols=V8_SYMBOLS)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("the start of other code unmasks the interrupts", result.stdout)

    def test_an_armv8m_reset_entry_that_keeps_the_stack_limit_fails(self) -> None:
        result = self.run_script(V8_LIMITED_ENTRY, symbols=V8_SYMBOLS)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not write MSPLIM with zero", result.stderr)

    def test_an_armv8m_reset_entry_without_the_security_check_fails(self) -> None:
        result = self.run_script(V8_UNCHECKED_ENTRY + V8_START_CODE, symbols=V8_SYMBOLS)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not check the Security Extension", result.stderr)

    def test_an_armv8m_reset_entry_that_writes_before_the_security_check_fails(self) -> None:
        result = self.run_script(V8_LATE_CHECK_ENTRY + V8_START_CODE, symbols=V8_SYMBOLS)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not check the Security Extension", result.stderr)

    def test_an_armv8m_reset_entry_that_continues_without_the_extension_fails(self) -> None:
        result = self.run_script(V8_INVERTED_CHECK_ENTRY + V8_START_CODE, symbols=V8_SYMBOLS)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not check the Security Extension", result.stderr)

    def test_an_armv8m_reset_entry_that_does_not_mask_first_fails(self) -> None:
        result = self.run_script(UNLOADED_ENTRY.replace("\tcpsid\ti\n", "\tnop\n"), symbols=V8_SYMBOLS)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not mask the interrupts first", result.stderr)

    def test_an_image_with_no_start_of_other_code_passes(self) -> None:
        # A release build has no path to the ROM bootloader, so it holds no hand-off.
        result = self.run_script(GOOD_ENTRY + H7_PREPARATION, chip="stm32h7")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_write_of_msp_that_is_not_a_recognised_hand_off_fails(self) -> None:
        # The barrier is missing, so the pattern does not see a hand-off, and the write is unchecked.
        unknown = START_CODE.replace("  404f54:      \tisb\tsy\n", "")
        result = self.run_script(GOOD_ENTRY + unknown)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("neither a stack switch of the kernel nor a hand-off", result.stderr)

    def test_a_start_of_other_code_that_keeps_the_mask_fails(self) -> None:
        result = self.run_script(GOOD_ENTRY + MASKED_START_CODE)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("the start of other code keeps the interrupts masked", result.stderr)


if __name__ == "__main__":
    unittest.main()
