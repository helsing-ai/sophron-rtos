// @relation(SPH-PORT-095, SPH-CHIP-H7-049, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory preparation of the chip layer (SPH-PORT-095). The RAM of this chip needs no write
//! before the first stack use, but the DTCM must be enabled: earlier code that starts the image
//! with no reset can leave it disabled (SPH-CHIP-H7-049).

use crate::tcm::{DTCMCR, DTCMCR_VALUE};

/// Writes CM7_DTCMCR with the value of a reset, so that the DTCM, which holds the stack of the
/// reset handler, is enabled before its first access (SPH-CHIP-H7-049).
// SAFETY: the function is complete assembly. It uses no stack, reads no memory, and changes only r0
// and r1, which the procedure call standard lets a callee change. The store is one aligned word to
// a register of the system control space. The barriers complete it before the first DTCM access.
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn sophron_prepare_memory() {
    core::arch::naked_asm!(
        "movw r0, #:lower16:{register}",
        "movt r0, #:upper16:{register}",
        "movs r1, #{value}",
        "str r1, [r0]",
        "dsb",
        "isb",
        "bx lr",
        register = const DTCMCR,
        value = const DTCMCR_VALUE,
    )
}
