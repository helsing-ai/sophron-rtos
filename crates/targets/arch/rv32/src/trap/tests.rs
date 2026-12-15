// @relation(SPH-ARCH-RV32-002, SPH-ARCH-RV32-003, SPH-ARCH-RV32-004, SPH-ARCH-RV32-009, SPH-ARCH-RV32-010, SPH-ARCH-RV32-014, SPH-SHIM-070, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::panic,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

const FROM_USER: u32 = 0;
const FROM_MACHINE: u32 = MSTATUS_MPP;

/// @relation(SPH-ARCH-RV32-002, scope=function, role=Verifies)
#[test]
fn an_ecall_from_a_task_is_a_system_call() {
    assert_eq!(exception_trap(CAUSE_ECALL_USER, FROM_USER), Trap::Syscall);
}

/// @relation(SPH-ARCH-RV32-004, scope=function, role=Verifies)
#[test]
fn each_fault_of_a_task_has_its_kind() {
    for code in [0, 1, 4, 5, 6, 7] {
        assert_eq!(
            exception_trap(code, FROM_USER),
            Trap::TaskFault(Some(FaultKind::MemoryAccess)),
            "code {code}"
        );
    }
    for code in [2, 3] {
        assert_eq!(
            exception_trap(code, FROM_USER),
            Trap::TaskFault(Some(FaultKind::IllegalInstruction)),
            "code {code}"
        );
    }
    assert_eq!(
        exception_trap(9, FROM_USER),
        Trap::PrivilegedFault,
        "an ecall from supervisor mode does not exist on the hart"
    );
}

/// @relation(SPH-ARCH-RV32-009, scope=function, role=Verifies)
#[test]
fn each_trap_from_machine_mode_is_a_privileged_fault() {
    for code in [0, 1, 2, 5, 7, CAUSE_ECALL_USER, 11] {
        assert_eq!(
            exception_trap(code, FROM_MACHINE),
            Trap::PrivilegedFault,
            "code {code}"
        );
    }
    assert_eq!(
        exception_trap(MCAUSE_INTERRUPT | CAUSE_EXTERNAL, FROM_USER),
        Trap::PrivilegedFault,
        "an interrupt is not an exception"
    );
}

/// @relation(SPH-ARCH-RV32-010, scope=function, role=Verifies)
#[test]
fn the_alarm_interrupt_is_the_alarm_and_each_other_is_an_interrupt() {
    assert_eq!(interrupt_trap(4, 4), Trap::Alarm);
    assert_eq!(interrupt_trap(28, 4), Trap::Interrupt(28));
}

/// @relation(SPH-ARCH-RV32-003, scope=function, role=Verifies)
#[test]
fn a_return_to_a_task_is_to_user_mode_with_interrupts_enabled() {
    let mstatus = return_to_task(MSTATUS_MPP | MSTATUS_MIE);
    assert_eq!(mode_of(mstatus), Mode::User);
    assert_ne!(mstatus & MSTATUS_MPIE, 0, "erratum RP2350-E7");
    assert_ne!(mstatus & MSTATUS_MIE, 0, "the other bits are kept");
}

/// User mode reaches no CSR of machine mode, and the custom CSRs of the hart are machine CSRs, so
/// the hart gives an illegal instruction exception for an access of a task. The layer reports it as
/// an illegal instruction fault of that task, not as a fault of the kernel.
/// @relation(SPH-ARCH-RV32-014, scope=function, role=Verifies)
#[test]
fn a_csr_access_of_a_task_is_an_illegal_instruction_fault_of_the_task() {
    match exception_trap(CAUSE_ILLEGAL, FROM_USER) {
        Trap::TaskFault(Some(FaultKind::IllegalInstruction)) => {}
        other => panic!("a CSR access of a task gives {other:?}"),
    }
}

/// A breakpoint and each access fault of a task, a store fault included, are task faults: each trap
/// of the Hazard3 hart is precise, so no fault of a task arrives in machine mode (SPH-SHIM-070).
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn a_breakpoint_or_a_store_fault_of_a_task_is_a_task_fault() {
    assert_eq!(
        exception_trap(CAUSE_BREAKPOINT, FROM_USER),
        Trap::TaskFault(Some(FaultKind::IllegalInstruction))
    );
    assert_eq!(
        exception_trap(CAUSE_STORE_ACCESS, FROM_USER),
        Trap::TaskFault(Some(FaultKind::MemoryAccess))
    );
}
