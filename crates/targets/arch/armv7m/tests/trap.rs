// @relation(SPH-ARCH-V7M-004, SPH-ARCH-V7M-010, SPH-SHIM-033, SPH-SHIM-040, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the trap of each exception number.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv7m::{EntryStatus, trap_for};
use hs_sophron_shim_core::Trap;
use hs_sophron_task::FaultKind;

const ALARM: u8 = 10;

/// @relation(SPH-ARCH-V7M-010, SPH-SHIM-040, scope=function, role=Verifies)
#[test]
fn supervisor_call_is_a_system_call() {
    assert_eq!(trap_for(11, EntryStatus::NONE, ALARM), Trap::Syscall);
}

/// @relation(SPH-ARCH-V7M-010, SPH-SHIM-040, scope=function, role=Verifies)
#[test]
fn alarm_interrupt_is_the_alarm_and_others_are_interrupts() {
    assert_eq!(trap_for(16 + 10, EntryStatus::NONE, ALARM), Trap::Alarm);
    assert_eq!(trap_for(16, EntryStatus::NONE, ALARM), Trap::Interrupt(0));
    assert_eq!(
        trap_for(16 + 31, EntryStatus::NONE, ALARM),
        Trap::Interrupt(31)
    );
}

/// @relation(SPH-ARCH-V7M-004, SPH-SHIM-033, scope=function, role=Verifies)
#[test]
fn faults_from_a_task_have_their_kind() {
    assert_eq!(
        trap_for(4, EntryStatus::NONE, ALARM),
        Trap::TaskFault(Some(FaultKind::MemoryAccess))
    );
    assert_eq!(
        trap_for(5, EntryStatus::NONE, ALARM),
        Trap::TaskFault(Some(FaultKind::MemoryAccess))
    );
    assert_eq!(
        trap_for(6, EntryStatus::NONE, ALARM),
        Trap::TaskFault(Some(FaultKind::IllegalInstruction))
    );
}

/// @relation(SPH-ARCH-V7M-004, SPH-SHIM-033, scope=function, role=Verifies)
#[test]
fn other_exceptions_are_privileged_faults() {
    for exception in [0, 1, 3, 7, 13, 14, 15] {
        assert_eq!(
            trap_for(exception, EntryStatus::NONE, ALARM),
            Trap::PrivilegedFault
        );
    }
    assert_eq!(
        trap_for(16 + 256, EntryStatus::NONE, ALARM),
        Trap::PrivilegedFault
    );
}
