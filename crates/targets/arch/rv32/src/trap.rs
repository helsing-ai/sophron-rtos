// @relation(SPH-ARCH-RV32-002, SPH-ARCH-RV32-004, SPH-ARCH-RV32-009, SPH-ARCH-RV32-010, SPH-SHIM-033, SPH-SHIM-039, SPH-SHIM-040, SPH-SHIM-070, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The trap of each cause of a RISC-V trap (SPH-ARCH-RV32-004, SPH-ARCH-RV32-010).
//!
//! mcause holds the interrupt bit 31 and the cause code. mstatus.MPP holds the mode that the trap was
//! taken from: 0 for user mode, 3 for machine mode. A trap from machine mode is a fault of the kernel
//! (SPH-ARCH-RV32-009).
//!
//! Each trap of the Hazard3 hart is precise, a bus error of a store included, and `ebreak` in user
//! mode is a breakpoint exception of user mode, so each fault of an instruction of a task is a task
//! fault (SPH-SHIM-070).

use hs_sophron_shim_core::Trap;
use hs_sophron_task::FaultKind;

/// mcause bit 31: the trap is an interrupt.
pub const MCAUSE_INTERRUPT: u32 = 1 << 31;
/// The cause code of an external interrupt (machine external interrupt).
pub const CAUSE_EXTERNAL: u32 = 11;
/// The exception codes of the RISC-V privileged architecture.
pub const CAUSE_FETCH_MISALIGNED: u32 = 0;
/// An instruction access fault.
pub const CAUSE_FETCH_ACCESS: u32 = 1;
/// An illegal instruction.
pub const CAUSE_ILLEGAL: u32 = 2;
/// A breakpoint.
pub const CAUSE_BREAKPOINT: u32 = 3;
/// A misaligned load.
pub const CAUSE_LOAD_MISALIGNED: u32 = 4;
/// A load access fault.
pub const CAUSE_LOAD_ACCESS: u32 = 5;
/// A misaligned store or atomic operation.
pub const CAUSE_STORE_MISALIGNED: u32 = 6;
/// A store or atomic operation access fault.
pub const CAUSE_STORE_ACCESS: u32 = 7;
/// An `ecall` from user mode.
pub const CAUSE_ECALL_USER: u32 = 8;

/// mstatus.MPP, bits 11 and 12.
pub const MSTATUS_MPP: u32 = 0b11 << 11;
/// mstatus.MPIE, bit 7.
pub const MSTATUS_MPIE: u32 = 1 << 7;
/// mstatus.MIE, bit 3.
pub const MSTATUS_MIE: u32 = 1 << 3;

/// The mode that a trap was taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// User mode: a task.
    User,
    /// Machine mode: the kernel, the shim core or the idle context.
    Machine,
}

/// Gives the mode of a trap from mstatus: user mode when MPP is 0 (SPH-ARCH-RV32-009).
pub fn mode_of(mstatus: u32) -> Mode {
    if mstatus & MSTATUS_MPP == 0 {
        return Mode::User;
    }
    Mode::Machine
}

/// Gives the kind of a fault of a task from its exception code, or `None` for a code that is not a
/// fault of a task (SPH-ARCH-RV32-004).
pub fn fault_kind(code: u32) -> Option<FaultKind> {
    let access =
        code == CAUSE_FETCH_ACCESS || code == CAUSE_LOAD_ACCESS || code == CAUSE_STORE_ACCESS;
    let misaligned = code == CAUSE_FETCH_MISALIGNED
        || code == CAUSE_LOAD_MISALIGNED
        || code == CAUSE_STORE_MISALIGNED;
    if access || misaligned {
        return Some(FaultKind::MemoryAccess);
    }
    if code == CAUSE_ILLEGAL || code == CAUSE_BREAKPOINT {
        return Some(FaultKind::IllegalInstruction);
    }
    None
}

/// Gives the trap of a synchronous exception: a system call for an `ecall` from user mode, a task
/// fault of its kind from user mode, and a privileged fault from machine mode or for any other code
/// (SPH-ARCH-RV32-002, SPH-ARCH-RV32-004, SPH-ARCH-RV32-009).
pub fn exception_trap(mcause: u32, mstatus: u32) -> Trap {
    if mcause & MCAUSE_INTERRUPT != 0 || mode_of(mstatus) == Mode::Machine {
        return Trap::PrivilegedFault;
    }
    if mcause == CAUSE_ECALL_USER {
        return Trap::Syscall;
    }
    let Some(kind) = fault_kind(mcause) else {
        return Trap::PrivilegedFault;
    };
    Trap::TaskFault(Some(kind))
}

/// Gives the trap of an external interrupt `irq` that the interrupt controller gave. Interrupt
/// `alarm_irq` is the alarm of the chip layer (SPH-ARCH-RV32-010).
pub fn interrupt_trap(irq: u8, alarm_irq: u8) -> Trap {
    if irq == alarm_irq {
        return Trap::Alarm;
    }
    Trap::Interrupt(irq)
}

/// Gives the mstatus value before an `mret` to a task: MPP user mode and MPIE set, so that the task
/// runs unprivileged with interrupts enabled, and each other bit of `mstatus` kept
/// (SPH-ARCH-RV32-003, erratum RP2350-E7).
pub fn return_to_task(mstatus: u32) -> u32 {
    (mstatus & !MSTATUS_MPP) | MSTATUS_MPIE
}

#[cfg(test)]
mod tests;
