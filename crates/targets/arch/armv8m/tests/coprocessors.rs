// @relation(SPH-ARCH-V8M-013, SPH-ARCH-V8M-018, SPH-SHIM-044, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the coprocessor access that each variant writes at boot (SPH-ARCH-V8M-013,
//! SPH-ARCH-V8M-018), against the CPACR and NSACR layouts of the ARMv8-M Architecture Reference
//! Manual: two bits for each coprocessor n at bits 2n and 2n + 1 of CPACR, and one bit for each
//! coprocessor n at bit n of NSACR.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv8m::{CPACR_HARD_FLOAT, CPACR_SOFT_FLOAT, NSACR_VALUE};

/// @relation(SPH-ARCH-V8M-013, SPH-SHIM-044, scope=function, role=Verifies)
#[test]
fn no_coprocessor_is_open_to_a_task_of_the_soft_float_variant() {
    for coprocessor in 0..16 {
        let access = (CPACR_SOFT_FLOAT >> (2 * coprocessor)) & 0b11;
        assert_eq!(
            access & 0b10,
            0,
            "coprocessor {coprocessor} is open to unprivileged code"
        );
    }
}

/// The RP2350 boot ROM leaves coprocessor 7 open to unprivileged code; the value of the layer
/// closes it, and the floating-point unit (CP10 and CP11) stays closed in the soft-float variant.
/// @relation(SPH-ARCH-V8M-013, scope=function, role=Verifies)
#[test]
fn the_value_left_by_the_boot_rom_is_replaced() {
    let left_by_boot_rom = 0x0000_c000_u32;
    assert_ne!(CPACR_SOFT_FLOAT, left_by_boot_rom);
    assert_eq!(
        CPACR_SOFT_FLOAT, 0,
        "each coprocessor and the FPU give a fault"
    );
}

/// The hard-float variant opens CP10 and CP11, the floating-point unit, with full access, and
/// keeps each other coprocessor closed.
/// @relation(SPH-ARCH-V8M-018, SPH-SHIM-044, scope=function, role=Verifies)
#[test]
fn only_the_floating_point_unit_is_open_to_a_task_of_the_hard_float_variant() {
    for coprocessor in 0..16 {
        let access = (CPACR_HARD_FLOAT >> (2 * coprocessor)) & 0b11;
        let floating_point = coprocessor == 10 || coprocessor == 11;
        let expected = if floating_point { 0b11 } else { 0b00 };
        assert_eq!(access, expected, "coprocessor {coprocessor}");
    }
}

/// NSACR denies each coprocessor to the Non-secure state, which runs no code, in each variant.
/// @relation(SPH-ARCH-V8M-013, SPH-ARCH-V8M-018, scope=function, role=Verifies)
#[test]
fn no_coprocessor_is_open_to_the_non_secure_state() {
    assert_eq!(NSACR_VALUE, 0);
}
