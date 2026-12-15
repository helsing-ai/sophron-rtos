// @relation(SPH-PORT-095, SPH-CHIP-U5-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory preparation of the chip layer (SPH-PORT-095): the clock of each SRAM that holds the
//! kernel data or the task data. A reset sets the clocks, but earlier code that starts the image
//! with no reset can leave one off (SPH-CHIP-U5-002).

use crate::ram::{AHB1ENR_SRAM1EN, AHB2ENR1_OFFSET, AHB2ENR1_SRAM2EN_SRAM3EN, RCC_AHB1ENR};

/// Sets SRAM1EN in RCC_AHB1ENR, and SRAM2EN and SRAM3EN in RCC_AHB2ENR1, and keeps each other bit
/// of the two registers, before the first access to the SRAM (SPH-CHIP-U5-002).
// SAFETY: the function is complete assembly. It uses no stack, reads no memory but the two RCC
// registers, and changes only r0 and r1, which the procedure call standard lets a callee change. Each
// access is one aligned word of a register of the reset and clock control. The barriers complete
// the stores before the first SRAM access.
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn sophron_prepare_memory() {
    core::arch::naked_asm!(
        "movw r0, #:lower16:{ahb1enr}",
        "movt r0, #:upper16:{ahb1enr}",
        "ldr r1, [r0]",
        "orr r1, r1, #{sram1}",
        "str r1, [r0]",
        "ldr r1, [r0, #{ahb2enr1}]",
        "orr r1, r1, #{sram2_sram3}",
        "str r1, [r0, #{ahb2enr1}]",
        "dsb",
        "isb",
        "bx lr",
        ahb1enr = const RCC_AHB1ENR,
        sram1 = const AHB1ENR_SRAM1EN,
        ahb2enr1 = const AHB2ENR1_OFFSET,
        sram2_sram3 = const AHB2ENR1_SRAM2EN_SRAM3EN,
    )
}
