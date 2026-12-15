// @relation(SPH-ARCH-V7M-012, SPH-SHIM-044, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the coprocessor access that the layer writes at boot (SPH-ARCH-V7M-012), against the
//! CPACR layout of the ARMv7-M Architecture Reference Manual: two bits for each coprocessor n at bits
//! 2n and 2n + 1.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv7m::CPACR_VALUE;

/// @relation(SPH-ARCH-V7M-012, SPH-SHIM-044, scope=function, role=Verifies)
#[test]
fn only_the_floating_point_unit_is_open_to_a_task() {
    for coprocessor in 0..16 {
        let access = (CPACR_VALUE >> (2 * coprocessor)) & 0b11;
        let floating_point = coprocessor == 10 || coprocessor == 11;
        let expected = if floating_point { 0b11 } else { 0b00 };
        assert_eq!(access, expected, "coprocessor {coprocessor}");
    }
}
