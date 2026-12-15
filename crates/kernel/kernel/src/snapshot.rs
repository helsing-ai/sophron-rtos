// @relation(SPH-DBG-060, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The read-only view of the kernel state for the system monitor of a debug build (SPH-DBG-060).
//! It exists with the `monitor` feature only, reads the state, and changes nothing.

use crate::kernel::Kernel;
use hs_sophron_task::{FaultRecord, TaskMask};

/// The wait state of each task and the fault of each stopped task. Bit `n` of a mask stands for
/// task `n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// The tasks that can run.
    pub runnable: TaskMask,
    /// The tasks that wait in a receive.
    pub receiving: TaskMask,
    /// The tasks that wait for a receiver to take their request, or for its reply.
    pub sending: TaskMask,
    /// The tasks that reached their period budget and wait for their next period (SPH-KRN-053).
    pub throttled: TaskMask,
    /// The fault of each stopped task, as the supervisor reads it.
    pub faults: FaultRecord,
}

impl<const N: usize> Kernel<N> {
    /// Gives the wait state of each task and the fault of each stopped task.
    pub fn snapshot(&self) -> Snapshot {
        let mut sending = 0;
        for mask in self.waits.queued.iter().chain(self.waits.serving.iter()) {
            sending |= *mask;
        }
        Snapshot {
            runnable: self.waits.runnable,
            receiving: self.waits.receiving,
            sending,
            throttled: self.throttled,
            faults: self.fault_record(),
        }
    }
}
