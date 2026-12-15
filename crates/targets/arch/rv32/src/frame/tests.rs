// @relation(SPH-ARCH-RV32-002, SPH-ARCH-RV32-003, SPH-ARCH-RV32-007, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;
use crate::trap::{MSTATUS_MPIE, Mode, mode_of};

/// @relation(SPH-ARCH-RV32-007, scope=function, role=Verifies)
#[test]
fn the_first_context_starts_the_entry_with_the_start_kind() {
    let context = SavedContext::first(0x1006_4000, 0x2005_1000, 1);
    assert_eq!(context.mepc, 0x1006_4000);
    assert_eq!(context.gprs[SP], 0x2005_1000);
    assert_eq!(context.gprs[A0], 1, "the start kind is the first argument");
    assert_eq!(context.gprs[RA], FAULTING_RETURN);
    for (index, value) in context.gprs.iter().enumerate() {
        if index != SP && index != A0 && index != RA {
            assert_eq!(*value, 0, "x{}", index + 1);
        }
    }
    assert_eq!(mode_of(context.mstatus), Mode::User);
    assert_ne!(context.mstatus & MSTATUS_MPIE, 0);
}

/// @relation(SPH-ARCH-RV32-002, scope=function, role=Verifies)
#[test]
fn the_call_words_are_a0_to_a7_and_the_result_changes_no_other_register() {
    let mut context = SavedContext::EMPTY;
    for (offset, register) in context.gprs.iter_mut().enumerate() {
        *register = u32::try_from(offset).unwrap_or(0) + 1;
    }
    context.mepc = 0x1006_4100;
    assert_eq!(context.call_words(), [10, 11, 12, 13, 14, 15, 16, 17]);
    context.write_result(&[100, 101, 102, 103, 104, 105, 106, 107]);
    assert_eq!(
        context.call_words(),
        [100, 101, 102, 103, 104, 105, 106, 107]
    );
    assert_eq!(context.gprs[A0 - 1], 9, "x9 is not a result register");
    assert_eq!(
        context.gprs[A0 + 8],
        18,
        "the register after a7 is not a result register"
    );
    assert_eq!(
        context.mepc, 0x1006_4100,
        "the trap entry moved mepc past the ecall, not the result"
    );
}

/// @relation(SPH-ARCH-RV32-003, scope=function, role=Verifies)
#[test]
fn the_layout_places_mepc_and_mstatus_after_the_registers() {
    assert_eq!(core::mem::size_of::<SavedContext>(), 4 * (GPR_WORDS + 2));
    assert_eq!(core::mem::offset_of!(SavedContext, mepc), MEPC_OFFSET);
    assert_eq!(core::mem::offset_of!(SavedContext, mstatus), MSTATUS_OFFSET);
    assert_eq!(
        (MEPC_OFFSET, MSTATUS_OFFSET),
        (124, 128),
        "the offsets of the trap entry"
    );
}
