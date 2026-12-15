// @relation(SPH-ARCH-V7M-013, SPH-ARCH-V7M-014, SPH-ARCH-V7M-018, SPH-SHIM-045, SPH-ARCH-V7M-021, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the processor state that the layer sets before the first trap (SPH-ARCH-V7M-013).
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv7m::{
    EARLIER_STATE, ICSR_PENDSTCLR, ICSR_PENDSVCLR, NVIC_WORDS, SCR_VALUE, SHCSR_BUSFAULTPENDED,
    SHCSR_MEMFAULTPENDED, SHCSR_SVCALLPENDED, SHCSR_USGFAULTPENDED,
};

/// @relation(SPH-ARCH-V7M-013, SPH-SHIM-045, scope=function, role=Verifies)
#[test]
fn the_interrupt_mask_and_the_systick_timer_are_cleared() {
    assert_eq!(EARLIER_STATE.primask, 0, "the interrupt mask is open");
    assert_eq!(EARLIER_STATE.syst_csr, 0, "the SysTick timer is off");
}

/// @relation(SPH-ARCH-V7M-013, scope=function, role=Verifies)
#[test]
fn each_interrupt_word_is_cleared() {
    assert_eq!(NVIC_WORDS, 8, "ARMv7-M has up to 240 interrupts");
    assert_eq!(EARLIER_STATE.clear, u32::MAX);
}

/// @relation(SPH-ARCH-V7M-018, scope=function, role=Verifies)
#[test]
fn the_priority_masks_are_cleared() {
    assert_eq!(EARLIER_STATE.basepri, 0, "no priority is masked");
    assert_eq!(EARLIER_STATE.faultmask, 0, "the exceptions are not masked");
}

/// SysTick and PendSV keep their pending state in ICSR, which NVIC_ICPR does not clear.
/// @relation(SPH-ARCH-V7M-013, SPH-ARCH-V7M-014, scope=function, role=Verifies)
#[test]
fn a_pending_systick_and_pendsv_are_cleared() {
    assert_eq!(ICSR_PENDSTCLR, 1 << 25, "ICSR.PENDSTCLR, B3.2.4");
    assert_eq!(ICSR_PENDSVCLR, 1 << 27, "ICSR.PENDSVCLR, B3.2.4");
    assert_eq!(
        EARLIER_STATE.icsr,
        ICSR_PENDSTCLR | ICSR_PENDSVCLR,
        "both clear bits, and no bit that sets an exception pending"
    );
}

/// SVCall and the configurable faults keep their pending state in SHCSR, which NVIC_ICPR does not
/// clear (B3.2.13).
/// @relation(SPH-ARCH-V7M-013, SPH-ARCH-V7M-014, scope=function, role=Verifies)
#[test]
fn a_pending_svcall_and_fault_are_cleared() {
    assert_eq!(SHCSR_USGFAULTPENDED, 1 << 12, "USGFAULTPENDED, B3.2.13");
    assert_eq!(SHCSR_MEMFAULTPENDED, 1 << 13, "MEMFAULTPENDED, B3.2.13");
    assert_eq!(SHCSR_BUSFAULTPENDED, 1 << 14, "BUSFAULTPENDED, B3.2.13");
    assert_eq!(SHCSR_SVCALLPENDED, 1 << 15, "SVCALLPENDED, B3.2.13");
    assert_eq!(
        EARLIER_STATE.shcsr_pended,
        SHCSR_USGFAULTPENDED | SHCSR_MEMFAULTPENDED | SHCSR_BUSFAULTPENDED | SHCSR_SVCALLPENDED,
        "each pending bit, and no enable bit"
    );
}

/// SCR zero: no SLEEPONEXIT (bit 1), no SLEEPDEEP (bit 2) and no SEVONPEND (bit 4), so the WFI of the
/// idle enters Sleep mode and keeps the time base running (ARMv7-M Architecture Reference Manual,
/// B3.2.7).
/// @relation(SPH-ARCH-V7M-021, scope=function, role=Verifies)
#[test]
fn the_idle_enters_sleep_mode() {
    for bit in [1, 2, 4] {
        assert_eq!(SCR_VALUE & (1 << bit), 0, "SCR bit {bit}");
    }
}
