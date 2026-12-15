// @relation(SPH-ARCH-V7M-004, SPH-SHIM-011, SPH-SHIM-012, SPH-SHIM-033, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The classification of a fault from the fault status registers (SPH-ARCH-V7M-004).

use hs_sophron_task::FaultKind;

/// The fault exceptions of ARMv7-M.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultStatus {
    /// MemManage: the memory protection unit refused an access.
    MemManage,
    /// BusFault: a bus error on an access.
    BusFault,
    /// UsageFault: an undefined instruction, an invalid state or a division by zero.
    UsageFault,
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
