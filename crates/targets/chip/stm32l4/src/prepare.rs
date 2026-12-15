// @relation(SPH-CHIP-L4-002, SPH-CHIP-L4-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory preparation of the chip layer (SPH-PORT-095): one dummy access to each 16 KB SRAM
//! instance before any other access to it, the workaround of erratum 2.2.14 of ES0318
//! (SPH-CHIP-L4-002). The SRAM1 instances take a read. The SRAM2 instance takes a write, because a
//! read of an SRAM2 word that no write has set raises a parity error when the option byte enables the
//! parity check. The read of the first instance is above the bootloader record region
//! (SPH-CHIP-L4-003).

use crate::ram::{FIRST_READS, FIRST_WRITE};

/// Reads one word of each SRAM1 instance and writes one word of the SRAM2 instance, then returns.
/// The architecture layer runs it as the first code after a reset, before the first use of a stack
/// (SPH-PORT-095).
// SAFETY: the function is complete assembly. It uses no stack, reads three aligned words of SRAM1 and
// writes one aligned word of SRAM2 that the chip maps, and changes only r0 and r1, which the procedure
// call standard lets a callee change. No Rust value lives in the SRAM yet: the reset code copies the
// kernel data after the start-up RAM test, which writes the SRAM2 word again. An access to the SRAM
// has no side effect but the restore of the state machine of the SRAM that the erratum describes.
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn sophron_prepare_memory() {
    core::arch::naked_asm!(
        "movw r0, #:lower16:{first}",
        "movt r0, #:upper16:{first}",
        "ldr r1, [r0]",
        "movw r0, #:lower16:{second}",
        "movt r0, #:upper16:{second}",
        "ldr r1, [r0]",
        "movw r0, #:lower16:{third}",
        "movt r0, #:upper16:{third}",
        "ldr r1, [r0]",
        "movw r0, #:lower16:{sram2}",
        "movt r0, #:upper16:{sram2}",
        "movs r1, #0",
        "str r1, [r0]",
        "dsb",
        "bx lr",
        first = const FIRST_READS[0],
        second = const FIRST_READS[1],
        third = const FIRST_READS[2],
        sram2 = const FIRST_WRITE,
    )
}
