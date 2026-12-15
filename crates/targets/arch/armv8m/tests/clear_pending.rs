// @relation(SPH-ARCH-V8M-021, SPH-SHIM-056, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the write that clears the pending state of one interrupt (SPH-ARCH-V8M-021).
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv8m::clear_pending_write;

/// @relation(SPH-ARCH-V8M-021, SPH-SHIM-056, scope=function, role=Verifies)
#[test]
fn the_write_sets_only_the_bit_of_the_interrupt_in_its_word() {
    let first = clear_pending_write(0);
    assert_eq!((first.offset, first.value), (0, 1));
    let last_of_word = clear_pending_write(31);
    assert_eq!((last_of_word.offset, last_of_word.value), (0, 1 << 31));
    let next_word = clear_pending_write(32);
    assert_eq!((next_word.offset, next_word.value), (4, 1));
    let line = clear_pending_write(28);
    assert_eq!((line.offset, line.value), (0, 1 << 28));
}

/// Every interrupt number gives one bit, in the word of NVIC_ICPR that holds it.
/// @relation(SPH-ARCH-V8M-021, SPH-SHIM-056, scope=function, role=Verifies)
#[test]
fn each_interrupt_number_gives_one_bit_in_its_own_word() {
    for irq in 0..=u8::MAX {
        let write = clear_pending_write(irq);
        assert_eq!(write.value.count_ones(), 1, "interrupt {irq}");
        assert_eq!(write.offset, u32::from(irq / 32) * 4, "interrupt {irq}");
        assert_eq!(write.value, 1 << (irq % 32), "interrupt {irq}");
    }
}
