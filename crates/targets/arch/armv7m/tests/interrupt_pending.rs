// @relation(SPH-SHIM-071, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the CCR value that the layer writes before the first trap (SPH-SHIM-071), against the CCR
//! layout of the ARMv7-M Architecture Reference Manual, section B3.2.8: USERSETMPEND is bit 1.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv7m::{CCR_DC, CCR_IC, CCR_USERSETMPEND, ccr_value};

const STKALIGN: u32 = 1 << 9;
const DIV_0_TRP: u32 = 1 << 4;

/// Whatever value of CCR earlier code left, the layer writes USERSETMPEND as zero, so that a task
/// cannot write STIR.
/// @relation(SPH-SHIM-071, scope=function, role=Verifies)
#[test]
fn the_value_left_by_earlier_code_gives_no_unprivileged_pend() {
    assert_eq!(CCR_USERSETMPEND, 1 << 1);
    let mut left_values = vec![0, u32::MAX, CCR_USERSETMPEND, 0x0000_0203];
    for bit in 0..32 {
        left_values.push(1 << bit);
        left_values.push(!(1 << bit));
    }
    for left in left_values {
        let written = ccr_value(left);
        assert_eq!(
            written & CCR_USERSETMPEND,
            0,
            "CCR 0x{left:08x} keeps USERSETMPEND"
        );
        assert_eq!(
            written & (STKALIGN | DIV_0_TRP),
            STKALIGN | DIV_0_TRP,
            "CCR 0x{left:08x}"
        );
    }
}

/// The write keeps the caches that the chip layer enabled at reset, and each other bit.
/// @relation(SPH-SHIM-071, scope=function, role=Verifies)
#[test]
fn the_write_changes_no_other_bit() {
    for left in [0, CCR_DC | CCR_IC, u32::MAX, 0x0007_0201] {
        let others = !(CCR_USERSETMPEND | STKALIGN | DIV_0_TRP);
        assert_eq!(ccr_value(left) & others, left & others, "CCR 0x{left:08x}");
    }
}
