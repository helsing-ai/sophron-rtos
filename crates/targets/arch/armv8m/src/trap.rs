// @relation(SPH-ARCH-V8M-005, SPH-ARCH-V8M-011, SPH-SHIM-033, SPH-SHIM-040, SPH-SHIM-070, SPH-ARCH-V8M-026, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The trap of each exception number (SPH-ARCH-V8M-011).
//!
//! The trap entry gives the exception number from IPSR. The fault entry passes a fault to the trap
//! entry only when it was taken from an unprivileged task, so the origin of each fault here is a
//! task. A SecureFault never reaches the trap entry; the fault entry halts on it.
//!
//! Two faults of an instruction of a task do not arrive as a fault of thread mode (SPH-SHIM-070). A
//! breakpoint with no debugger attached is a DebugMonitor exception, which the fault entry passes to
//! the trap entry when it was taken from an unprivileged task, as it passes each other fault. An
//! imprecise BusFault of a store can become pending after the processor entered the trap entry. The
//! trap entry masks it with PRIMASK and completes each memory access with a DSB before it stores
//! anything. Each trap exit completes each access of the trap path with a DSB before it unmasks the
//! faults, so a BusFault of the trap path is taken in handler mode and halts. A BusFault that is
//! pending after the DSB of the entry therefore comes from an access of the context that the trap
//! interrupted. The idle context makes no access to memory that can fail, and a fault of no task
//! commands the safe state in the shim core (SPH-SHIM-012).
//!
//! The read of CFSR comes after the first stores of the trap path, because it uses a typed register
//! (SPH-SHIM-057). A store of the trap path that fails and completes before that read is reported as
//! a fault of the interrupted task. Such a store is to kernel memory, which the default memory map
//! grants, so only a fault of the hardware causes it. A BusFault that arrives after the stacking and
//! before the entry masks the faults is taken in handler mode and halts. Neither case lets a task
//! choose the safe state, but both are limits of the attribution.

use crate::fault::{FaultStatus, Origin, classify};
use hs_sophron_shim_core::Trap;
use hs_sophron_task::FaultKind;

/// The exception number of the non-maskable interrupt.
pub const EXCEPTION_NMI: u32 = 2;
/// The exception number of MemManage.
pub const EXCEPTION_MEMMANAGE: u32 = 4;
/// The exception number of BusFault.
pub const EXCEPTION_BUSFAULT: u32 = 5;
/// The exception number of UsageFault.
pub const EXCEPTION_USAGEFAULT: u32 = 6;
/// The exception number of the supervisor call.
pub const EXCEPTION_SVCALL: u32 = 11;
/// The exception number of the DebugMonitor.
pub const EXCEPTION_DEBUGMONITOR: u32 = 12;
/// The exception number of device interrupt 0.
pub const EXCEPTION_IRQ0: u32 = 16;

/// DFSR.BKPT: the debug event was a breakpoint instruction.
pub const DFSR_BKPT: u32 = 1 << 1;
/// The debug events of DFSR: HALTED, BKPT, DWTTRAP, VCATCH and EXTERNAL, bits 0 to 4.
pub const DFSR_EVENTS: u32 = 0b1_1111;
/// CFSR.IMPRECISERR, bit 2 of BFSR: a BusFault of a data access that the processor reports after
/// the instruction that caused it.
pub const CFSR_IMPRECISERR: u32 = 1 << 10;

/// The fault state that the trap entry reads before it stores anything (SPH-SHIM-070).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryStatus {
    /// True when CFSR.IMPRECISERR was set: an imprecise BusFault is pending.
    pub imprecise: bool,
    /// The value of DFSR: the debug events since the layer last cleared it.
    pub dfsr: u32,
}

impl EntryStatus {
    /// No imprecise BusFault and no debug event.
    pub const NONE: EntryStatus = EntryStatus {
        imprecise: false,
        dfsr: 0,
    };

    /// Gives the status from the values of CFSR and DFSR.
    pub fn from_registers(cfsr: u32, dfsr: u32) -> EntryStatus {
        EntryStatus {
            imprecise: cfsr & CFSR_IMPRECISERR != 0,
            dfsr,
        }
    }
}

/// Gives the trap of an exception number with the fault state of the entry. Interrupt `alarm_irq`
/// is the alarm of the chip layer. An exception number that is not a trap, and a debug event that a
/// debugger raised, give a privileged fault, so the shim core enters the safe state. Each other trap
/// with an imprecise BusFault pending is a memory access fault of the task that ran, which replaces
/// the trap (SPH-SHIM-070), except the non-maskable interrupt, which then gives a privileged fault.
pub fn trap_for(exception: u32, status: EntryStatus, alarm_irq: u8) -> Trap {
    let trap = exception_trap(exception, status.dfsr, alarm_irq);
    if trap == Trap::PrivilegedFault {
        return trap;
    }
    // A memory access fault in place of the non-maskable interrupt would lose the report of the
    // interrupt, so both together command the safe state.
    if status.imprecise && trap == Trap::Nmi {
        return Trap::PrivilegedFault;
    }
    if status.imprecise {
        return Trap::TaskFault(Some(FaultKind::MemoryAccess));
    }
    trap
}

/// Gives the interrupt that the layer sets pending again after the trap of `exception`, when
/// `imprecise` replaced the trap with a task fault, so that the owner of the interrupt keeps its
/// event (SPH-SHIM-070). A trap that is not a device interrupt gives `None`.
pub fn repend_after(exception: u32, imprecise: bool) -> Option<u8> {
    if !imprecise {
        return None;
    }
    let Some(irq) = exception.checked_sub(EXCEPTION_IRQ0) else {
        return None;
    };
    u8::try_from(irq).ok()
}

/// Gives the trap of an exception number alone, with the debug events `dfsr` for the DebugMonitor.
fn exception_trap(exception: u32, dfsr: u32, alarm_irq: u8) -> Trap {
    if exception == EXCEPTION_SVCALL {
        return Trap::Syscall;
    }
    // The NMI entry passes the interrupt only when it was taken from a task in thread mode
    // (SPH-ARCH-V8M-026).
    if exception == EXCEPTION_NMI {
        return Trap::Nmi;
    }
    if exception == EXCEPTION_DEBUGMONITOR {
        return debug_trap(dfsr);
    }
    if let Some(status) = fault_status(exception) {
        return Trap::TaskFault(classify(status, Origin::Task));
    }
    let Some(irq) = exception.checked_sub(EXCEPTION_IRQ0) else {
        return Trap::PrivilegedFault;
    };
    let Ok(irq) = u8::try_from(irq) else {
        return Trap::PrivilegedFault;
    };
    if irq == alarm_irq {
        return Trap::Alarm;
    }
    Trap::Interrupt(irq)
}

/// Gives the trap of a DebugMonitor exception that the fault entry passed from a task: an illegal
/// instruction fault for a breakpoint instruction and no other event, and a privileged fault for
/// each other event, which only a debugger raises (SPH-SHIM-070).
fn debug_trap(dfsr: u32) -> Trap {
    if dfsr & DFSR_EVENTS == DFSR_BKPT {
        return Trap::TaskFault(Some(FaultKind::IllegalInstruction));
    }
    Trap::PrivilegedFault
}

/// Tells whether an exception number is a configurable fault.
pub fn is_fault(exception: u32) -> bool {
    fault_status(exception).is_some()
}

fn fault_status(exception: u32) -> Option<FaultStatus> {
    if exception == EXCEPTION_MEMMANAGE {
        return Some(FaultStatus::MemManage);
    }
    if exception == EXCEPTION_BUSFAULT {
        return Some(FaultStatus::BusFault);
    }
    if exception == EXCEPTION_USAGEFAULT {
        return Some(FaultStatus::UsageFault);
    }
    None
}
