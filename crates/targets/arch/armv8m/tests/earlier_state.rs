// @relation(SPH-ARCH-V8M-014, SPH-SHIM-045, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the processor state that the layer sets before the first trap (SPH-ARCH-V8M-014): the
//! values do not depend on what earlier code left.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv8m::{
    EARLIER_STATE, ICSR_PENDSTCLR, ICSR_PENDSVCLR, NVIC_WORDS, SHCSR_BUSFAULTPENDED,
    SHCSR_MEMFAULTPENDED, SHCSR_SVCALLPENDED, SHCSR_USGFAULTPENDED,
};

/// @relation(SPH-ARCH-V8M-014, SPH-SHIM-045, scope=function, role=Verifies)
#[test]
fn the_stack_limits_and_the_interrupt_mask_are_cleared() {
    assert_eq!(EARLIER_STATE.msplim, 0, "a limit of zero checks nothing");
    assert_eq!(EARLIER_STATE.psplim, 0);
    assert_eq!(EARLIER_STATE.primask, 0, "the interrupt mask is open");
}

/// Each of the 16 NVIC words is cleared, so that no interrupt of the boot ROM stays enabled or
/// pending, on a core with any number of interrupts up to 480.
/// @relation(SPH-ARCH-V8M-014, scope=function, role=Verifies)
#[test]
fn each_interrupt_word_is_cleared() {
    assert_eq!(NVIC_WORDS, 16);
    assert_eq!(EARLIER_STATE.clear, u32::MAX);
}

/// @relation(SPH-ARCH-V8M-014, scope=function, role=Verifies)
#[test]
fn the_priority_masks_and_the_systick_timer_are_cleared() {
    assert_eq!(EARLIER_STATE.basepri, 0, "no priority is masked");
    assert_eq!(EARLIER_STATE.faultmask, 0, "the exceptions are not masked");
    assert_eq!(EARLIER_STATE.syst_csr, 0, "the SysTick timer is off");
}

/// SysTick and PendSV keep their pending state in ICSR, and SVCall and the configurable faults in
/// SHCSR, which NVIC_ICPR does not clear (Armv8-M Architecture Reference Manual, D1.2.135, D1.2.219).
/// @relation(SPH-ARCH-V8M-014, scope=function, role=Verifies)
#[test]
fn a_pending_system_exception_is_cleared() {
    assert_eq!(ICSR_PENDSTCLR, 1 << 25, "ICSR.PENDSTCLR");
    assert_eq!(ICSR_PENDSVCLR, 1 << 27, "ICSR.PENDSVCLR");
    assert_eq!(EARLIER_STATE.icsr, ICSR_PENDSTCLR | ICSR_PENDSVCLR);
    assert_eq!(SHCSR_USGFAULTPENDED, 1 << 12, "SHCSR.USGFAULTPENDED");
    assert_eq!(SHCSR_MEMFAULTPENDED, 1 << 13, "SHCSR.MEMFAULTPENDED");
    assert_eq!(SHCSR_BUSFAULTPENDED, 1 << 14, "SHCSR.BUSFAULTPENDED");
    assert_eq!(SHCSR_SVCALLPENDED, 1 << 15, "SHCSR.SVCALLPENDED");
    assert_eq!(
        EARLIER_STATE.shcsr_pended,
        SHCSR_USGFAULTPENDED | SHCSR_MEMFAULTPENDED | SHCSR_BUSFAULTPENDED | SHCSR_SVCALLPENDED
    );
}
