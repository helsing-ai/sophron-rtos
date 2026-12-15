// @relation(SPH-ARCH-V8M-020, SPH-ARCH-V8M-024, SPH-ARCH-V8M-025, SPH-SHIM-045, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the state that keeps each exception in Secure state and the idle in Sleep mode
//! (SPH-ARCH-V8M-020, SPH-ARCH-V8M-024), and of the decision of the reset entry on the Security
//! field of ID_PFR1 (SPH-ARCH-V8M-025), against the ARMv8-M Architecture Reference Manual: ID_PFR1
//! bits 7 to 4 (D1.2.92), SCR SLEEPONEXIT bit 1, SLEEPDEEP bit 2, SLEEPDEEPS bit 3 (D1.2.212).
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv8m::{
    ID_PFR1_SECURITY, ITNS_VALUE, NVIC_WORDS, SCR_VALUE, has_security_extension,
};

/// Each of the 16 NVIC_ITNS words is written with zero, so each interrupt targets Secure state.
/// @relation(SPH-ARCH-V8M-020, SPH-SHIM-045, scope=function, role=Verifies)
#[test]
fn each_interrupt_targets_secure_state() {
    assert_eq!(NVIC_WORDS, 16);
    assert_eq!(ITNS_VALUE, 0);
}

/// SCR zero: no SLEEPDEEP, no SLEEPDEEPS and no SLEEPONEXIT, so the WFI of the idle enters Sleep mode
/// and the processor does not sleep on a return to the idle.
/// @relation(SPH-ARCH-V8M-024, SPH-SHIM-045, scope=function, role=Verifies)
#[test]
fn the_idle_enters_sleep_mode() {
    for bit in [1, 2, 3] {
        assert_eq!(SCR_VALUE & (1 << bit), 0, "SCR bit {bit}");
    }
}

/// The reset entry stops when the Security field is zero, and continues for each other value. The
/// STM32U585 with TZEN = 1 reads 0x1 in the field; with TZEN = 0 it reads 0x0.
/// @relation(SPH-ARCH-V8M-025, scope=function, role=Verifies)
#[test]
fn the_reset_entry_continues_only_with_the_security_extension() {
    assert_eq!(ID_PFR1_SECURITY, 0xF0, "ID_PFR1 bits 7 to 4");
    assert!(!has_security_extension(0x0000_0200), "TZEN = 0");
    assert!(has_security_extension(0x0000_0210), "TZEN = 1");
    for field in 1..16_u32 {
        assert!(has_security_extension(field << 4), "Security field {field}");
    }
    assert!(
        !has_security_extension(!ID_PFR1_SECURITY),
        "each other bit set"
    );
}
