// @relation(SPH-SHIM-070, SPH-ARCH-V8M-026, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the faults that an instruction of a task causes and that the processor does not report
//! as a fault of thread mode (SPH-SHIM-070): a breakpoint, which the DebugMonitor takes, and an
//! imprecise BusFault, which the trap entry finds pending. Each bit position is from the
//! ARMv8-M Architecture Reference Manual, sections D1.2.10 and D1.2.11: DFSR.BKPT is bit 1, and BFSR.IMPRECISERR is bit 10 of CFSR.
#![allow(
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_arch_armv8m::{
    CFSR_IMPRECISERR, DFSR_BKPT, DFSR_EVENTS, EXCEPTION_DEBUGMONITOR, EXCEPTION_IRQ0,
    EXCEPTION_SVCALL, EntryStatus, demcr_value, repend_after, trap_for,
};
use hs_sophron_shim_core::Trap;
use hs_sophron_task::FaultKind;

const ALARM: u8 = 10;
const MON_EN: u32 = 1 << 16;
const MON_PEND: u32 = 1 << 17;
const MON_STEP: u32 = 1 << 18;
const MON_REQ: u32 = 1 << 19;

fn debug_event(dfsr: u32) -> EntryStatus {
    EntryStatus {
        imprecise: false,
        dfsr,
    }
}

const IMPRECISE: EntryStatus = EntryStatus {
    imprecise: true,
    dfsr: 0,
};

/// A breakpoint instruction of a task, and no other debug event, is an illegal instruction fault of
/// the task.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn a_breakpoint_of_a_task_is_an_illegal_instruction() {
    assert_eq!(DFSR_BKPT, 1 << 1);
    let trap = trap_for(EXCEPTION_DEBUGMONITOR, debug_event(DFSR_BKPT), ALARM);
    match trap {
        Trap::TaskFault(Some(FaultKind::IllegalInstruction)) => {}
        other => panic!("a breakpoint gives {other:?}"),
    }
}

/// Each other debug event, alone or with a breakpoint, comes from a debugger, not from an
/// instruction of the task, so it commands the safe state. A DebugMonitor with no recorded event
/// also does.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn each_other_debug_event_is_a_privileged_fault() {
    assert_eq!(DFSR_EVENTS, 0b1_1111);
    for dfsr in 0..=DFSR_EVENTS {
        if dfsr == DFSR_BKPT {
            continue;
        }
        let trap = trap_for(EXCEPTION_DEBUGMONITOR, debug_event(dfsr), ALARM);
        match trap {
            Trap::PrivilegedFault => {}
            other => panic!("DFSR 0x{dfsr:x} gives {other:?}"),
        }
    }
}

/// A DFSR bit above the events of the architecture does not change the classification.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn reserved_dfsr_bits_do_not_change_the_classification() {
    let trap = trap_for(
        EXCEPTION_DEBUGMONITOR,
        debug_event(DFSR_BKPT | 1 << 31),
        ALARM,
    );
    assert_eq!(trap, Trap::TaskFault(Some(FaultKind::IllegalInstruction)));
}

/// An imprecise BusFault that is pending at the entry of a trap is a memory access fault of the task
/// that ran: a system call, the alarm, an interrupt and each fault of the task.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn a_pending_imprecise_bus_fault_is_a_memory_access_fault_of_the_task() {
    assert_eq!(CFSR_IMPRECISERR, 1 << 10);
    for exception in [
        EXCEPTION_SVCALL,
        EXCEPTION_IRQ0,
        EXCEPTION_IRQ0 + u32::from(ALARM),
        EXCEPTION_IRQ0 + 200,
        4,
        5,
        6,
    ] {
        let trap = trap_for(exception, IMPRECISE, ALARM);
        match trap {
            Trap::TaskFault(Some(FaultKind::MemoryAccess)) => {}
            other => panic!("exception {exception} gives {other:?}"),
        }
    }
}

/// A breakpoint and an imprecise BusFault of one task give one fault of that task.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn a_breakpoint_after_an_imprecise_bus_fault_is_one_task_fault() {
    let status = EntryStatus {
        imprecise: true,
        dfsr: DFSR_BKPT,
    };
    assert_eq!(
        trap_for(EXCEPTION_DEBUGMONITOR, status, ALARM),
        Trap::TaskFault(Some(FaultKind::MemoryAccess))
    );
}

/// A debug event that a debugger raised commands the safe state, also with an imprecise BusFault
/// pending.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn a_debugger_event_with_an_imprecise_bus_fault_is_a_privileged_fault() {
    let status = EntryStatus {
        imprecise: true,
        dfsr: DFSR_BKPT | 1,
    };
    assert_eq!(
        trap_for(EXCEPTION_DEBUGMONITOR, status, ALARM),
        Trap::PrivilegedFault
    );
}

/// An exception number that is not a trap stays a privileged fault, also with an imprecise
/// BusFault pending.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn an_unknown_exception_stays_a_privileged_fault() {
    for exception in [0, 1, 3, 7, 13, 14, 15, EXCEPTION_IRQ0 + 256] {
        for status in [IMPRECISE, debug_event(0), debug_event(DFSR_BKPT)] {
            assert_eq!(
                trap_for(exception, status, ALARM),
                Trap::PrivilegedFault,
                "exception {exception}"
            );
        }
    }
}

/// With no imprecise BusFault pending, each trap keeps the trap of its exception number.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn with_nothing_pending_each_trap_is_unchanged() {
    let none = EntryStatus::NONE;
    assert_eq!(trap_for(EXCEPTION_SVCALL, none, ALARM), Trap::Syscall);
    assert_eq!(
        trap_for(EXCEPTION_IRQ0 + u32::from(ALARM), none, ALARM),
        Trap::Alarm
    );
    assert_eq!(
        trap_for(EXCEPTION_IRQ0 + 3, none, ALARM),
        Trap::Interrupt(3)
    );
}

/// The interrupt of a trap that the imprecise BusFault replaced is pending again, so that its owner
/// does not lose it. Nothing else is pended.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn the_interrupt_of_a_replaced_trap_is_pended_again() {
    assert_eq!(repend_after(EXCEPTION_IRQ0 + 7, true), Some(7));
    assert_eq!(repend_after(EXCEPTION_IRQ0 + 239, true), Some(239));
    assert_eq!(repend_after(EXCEPTION_IRQ0 + 7, false), None);
    for exception in [
        EXCEPTION_SVCALL,
        4,
        5,
        6,
        EXCEPTION_DEBUGMONITOR,
        EXCEPTION_IRQ0 + 256,
    ] {
        assert_eq!(repend_after(exception, true), None, "exception {exception}");
    }
}

/// The DebugMonitor is enabled with no pending request, no step and no semaphore, whatever DEMCR
/// held, and the trace enable and the vector catch bits stay as they were.
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn the_debug_monitor_is_enabled_without_a_step_or_a_pending_request() {
    const SDME: u32 = 1 << 20;
    for left in [
        0,
        u32::MAX,
        MON_PEND | MON_STEP | MON_REQ,
        1 << 24,
        0x0000_07F1,
    ] {
        let left = left | SDME;
        let written = demcr_value(left).expect("SDME reads 1, so the monitor is enabled");
        assert_eq!(written & MON_EN, MON_EN, "DEMCR 0x{left:08x}");
        assert_eq!(
            written & (MON_PEND | MON_STEP | MON_REQ),
            0,
            "DEMCR 0x{left:08x}"
        );
        let others = !(MON_EN | MON_PEND | MON_STEP | MON_REQ);
        assert_eq!(written & others, left & others, "DEMCR 0x{left:08x}");
    }
}

/// In Secure state, the DebugMonitor is a Secure exception only when DEMCR.SDME reads 1. Otherwise
/// the layer leaves DEMCR as it is, and a breakpoint escalates to HardFault, which halts (SPH-AC-073).
/// @relation(SPH-SHIM-070, scope=function, role=Verifies)
#[test]
fn without_secure_debug_the_monitor_stays_disabled() {
    const SDME: u32 = 1 << 20;
    for left in [0, !SDME, MON_EN] {
        assert_eq!(demcr_value(left), None, "DEMCR 0x{left:08x}");
    }
    let written = demcr_value(SDME).expect("SDME reads 1");
    assert_eq!(written, SDME | MON_EN);
}

/// The non-maskable interrupt that the NMI entry passes from a task is the NMI trap, and an
/// imprecise BusFault pending at its entry makes it a privileged fault, so that the report of the
/// interrupt is not lost (SPH-ARCH-V8M-026).
/// @relation(SPH-ARCH-V8M-026, scope=function, role=Verifies)
#[test]
fn the_non_maskable_interrupt_of_a_task_is_its_own_trap() {
    assert_eq!(trap_for(2, debug_event(0), ALARM), Trap::Nmi);
    assert_eq!(trap_for(2, IMPRECISE, ALARM), Trap::PrivilegedFault);
}
