// @relation(SPH-ARCH-V8M-005, SPH-ARCH-V8M-011, SPH-SHIM-033, SPH-SHIM-040, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the trap of each exception number, and of the origin of an exception.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv8m::{
    EXCEPTION_BUSFAULT, EXCEPTION_IRQ0, EXCEPTION_MEMMANAGE, EXCEPTION_SVCALL,
    EXCEPTION_USAGEFAULT, EntryStatus, Origin, is_fault, origin_of, trap_for,
};
use hs_sophron_shim_core::Trap;
use hs_sophron_task::FaultKind;

const ALARM: u8 = 10;

/// @relation(SPH-ARCH-V8M-011, SPH-SHIM-040, scope=function, role=Verifies)
#[test]
fn supervisor_call_is_a_system_call() {
    assert_eq!(
        trap_for(EXCEPTION_SVCALL, EntryStatus::NONE, ALARM),
        Trap::Syscall
    );
}

/// @relation(SPH-ARCH-V8M-011, SPH-SHIM-040, scope=function, role=Verifies)
#[test]
fn alarm_interrupt_is_the_alarm_and_others_are_interrupts() {
    assert_eq!(
        trap_for(EXCEPTION_IRQ0 + 10, EntryStatus::NONE, ALARM),
        Trap::Alarm
    );
    assert_eq!(
        trap_for(EXCEPTION_IRQ0, EntryStatus::NONE, ALARM),
        Trap::Interrupt(0)
    );
    assert_eq!(
        trap_for(EXCEPTION_IRQ0 + 255, EntryStatus::NONE, ALARM),
        Trap::Interrupt(255)
    );
}

/// @relation(SPH-ARCH-V8M-005, SPH-SHIM-033, scope=function, role=Verifies)
#[test]
fn faults_from_a_task_have_their_kind() {
    assert_eq!(
        trap_for(EXCEPTION_MEMMANAGE, EntryStatus::NONE, ALARM),
        Trap::TaskFault(Some(FaultKind::MemoryAccess))
    );
    assert_eq!(
        trap_for(EXCEPTION_BUSFAULT, EntryStatus::NONE, ALARM),
        Trap::TaskFault(Some(FaultKind::MemoryAccess))
    );
    assert_eq!(
        trap_for(EXCEPTION_USAGEFAULT, EntryStatus::NONE, ALARM),
        Trap::TaskFault(Some(FaultKind::IllegalInstruction)),
        "a stack limit violation is a UsageFault"
    );
}

/// @relation(SPH-ARCH-V8M-005, SPH-SHIM-033, scope=function, role=Verifies)
#[test]
fn only_memmanage_busfault_and_usagefault_are_faults_of_a_task() {
    for exception in [
        EXCEPTION_MEMMANAGE,
        EXCEPTION_BUSFAULT,
        EXCEPTION_USAGEFAULT,
    ] {
        assert!(is_fault(exception), "exception {exception}");
    }
    for exception in [0, 1, 2, 3, 7, EXCEPTION_SVCALL, 14, 15, EXCEPTION_IRQ0] {
        assert!(!is_fault(exception), "exception {exception}");
    }
}

/// @relation(SPH-ARCH-V8M-005, SPH-SHIM-033, scope=function, role=Verifies)
#[test]
fn other_exceptions_are_privileged_faults() {
    for exception in [0, 1, 3, 7, 12, 14, 15] {
        assert_eq!(
            trap_for(exception, EntryStatus::NONE, ALARM),
            Trap::PrivilegedFault,
            "exception {exception}"
        );
    }
    assert_eq!(
        trap_for(EXCEPTION_IRQ0 + 256, EntryStatus::NONE, ALARM),
        Trap::PrivilegedFault,
        "an interrupt number above 255"
    );
}

/// @relation(SPH-ARCH-V8M-005, SPH-SHIM-033, scope=function, role=Verifies)
#[test]
fn only_thread_mode_on_the_process_stack_is_a_task() {
    assert_eq!(origin_of(0xFFFF_FF7D), Origin::Task, "thread, PSP");
    assert_eq!(
        origin_of(0xFFFF_FF79),
        Origin::Privileged,
        "thread, MSP: the stack decides"
    );
    assert_eq!(
        origin_of(0xFFFF_FF75),
        Origin::Privileged,
        "handler, SPSel set: the mode decides"
    );
    assert_eq!(origin_of(0xFFFF_FF71), Origin::Privileged, "handler, MSP");
}
