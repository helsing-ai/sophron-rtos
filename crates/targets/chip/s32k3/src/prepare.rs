// @relation(SPH-CHIP-S32K3-023, SPH-CHIP-S32K3-030, SPH-PORT-095, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory preparation of the chip layer for CM7_0 (SPH-PORT-095). It is the one part of the chip
//! layer that holds instructions of one architecture, because it runs before any stack exists
//! (SPH-PORT-065).

use crate::memory::{DTCM_END, DTCM_START, DTCM_WRITE_BYTES, ITCM_END, ITCM_START};

/// Writes zero to each word of the DTCM with 32-bit writes, before the reset handler of the kernel
/// image writes its stack or copies the kernel data (SPH-CHIP-S32K3-023). It then writes zero to
/// each doubleword of the ITCM with 64-bit writes, before the reset handler enables the error
/// interrupts of the ERM (SPH-CHIP-S32K3-030). A store of two registers is a 64-bit write; STRD is
/// not one on the ITCM (S32K3 reference manual, section 3.5). The architecture layer calls it first
/// after a reset.
// SAFETY: the function is complete assembly. It uses no stack, reads no memory, and changes only r0
// to r3, which the procedure call standard lets a callee change. Each store is one aligned word in
// the DTCM or one aligned doubleword in the ITCM. Nothing in the DTCM holds a value before the reset
// handler runs, and no code or data of the image is in the ITCM.
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn sophron_prepare_memory() {
    core::arch::naked_asm!(
        "movw r0, #:lower16:{start}",
        "movt r0, #:upper16:{start}",
        "movw r1, #:lower16:{end}",
        "movt r1, #:upper16:{end}",
        "movs r2, #0",
        "2:",
        "str r2, [r0], #{step}",
        "cmp r0, r1",
        "blo 2b",
        "movw r0, #:lower16:{itcm_start}",
        "movt r0, #:upper16:{itcm_start}",
        "movw r1, #:lower16:{itcm_end}",
        "movt r1, #:upper16:{itcm_end}",
        "movs r3, #0",
        "3:",
        "stmia r0!, {{r2, r3}}",
        "cmp r0, r1",
        "blo 3b",
        "dsb",
        "isb",
        "bx lr",
        start = const DTCM_START,
        end = const DTCM_END,
        step = const DTCM_WRITE_BYTES,
        itcm_start = const ITCM_START,
        itcm_end = const ITCM_END,
    )
}
