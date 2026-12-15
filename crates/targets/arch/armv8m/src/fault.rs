// @relation(SPH-ARCH-V8M-005, SPH-SHIM-011, SPH-SHIM-012, SPH-SHIM-033, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The classification of a fault (SPH-ARCH-V8M-005). A stack limit violation is a UsageFault, so it is an
//! illegal instruction fault of the task. A SecureFault cannot come from a task in a system with one
//! security state, so it commands the safe state.

use hs_sophron_task::FaultKind;

/// The fault exceptions of ARMv8-M.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultStatus {
    /// MemManage: the memory protection unit refused an access.
    MemManage,
    /// BusFault: a bus error on an access.
    BusFault,
    /// UsageFault: an undefined instruction, an invalid state, a division by zero, or a stack limit
    /// violation.
    UsageFault,
    /// SecureFault: a violation of the security attribution.
    SecureFault,
    /// HardFault: an escalated fault, or a fault during the entry to another fault.
    HardFault,
}

/// Where the processor executed when the fault occurred, from the EXC_RETURN value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Thread mode on the process stack: a task.
    Task,
    /// Handler mode or the main stack: the kernel or the shim.
    Privileged,
}

/// Gives the kind of a task fault, or `None` for a fault that the shim core shall answer with the
/// safe state (SPH-SHIM-012).
pub fn classify(status: FaultStatus, origin: Origin) -> Option<FaultKind> {
    let in_task = origin == Origin::Task;
    if !in_task {
        return None;
    }
    if status == FaultStatus::MemManage {
        return Some(FaultKind::MemoryAccess);
    }
    if status == FaultStatus::BusFault {
        return Some(FaultKind::MemoryAccess);
    }
    if status == FaultStatus::UsageFault {
        return Some(FaultKind::IllegalInstruction);
    }
    None
}
