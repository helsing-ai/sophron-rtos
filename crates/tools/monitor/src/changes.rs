// @relation(SPH-DBG-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The changes between two reads of the status block, for the report of the monitor task
//! (SPH-DBG-063).

use crate::status::{FAULT_KINDS, State, Status, TaskStatus};
use hs_sophron_task::MAX_TASKS;

/// What changed for one task between two reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    /// The task index.
    pub task: usize,
    /// The state at the second read.
    pub state: State,
    /// The number of new faults of each kind.
    pub new_faults: [u32; FAULT_KINDS],
    /// The number of new restarts.
    pub new_restarts: u32,
    /// The number of new throttles.
    pub new_throttles: u32,
    /// True when the task left the throttled state.
    pub released: bool,
}

impl Change {
    /// Tells whether the task faulted between the two reads.
    pub fn faulted(&self) -> bool {
        let mut any = false;
        for count in self.new_faults {
            any = any || count != 0;
        }
        any
    }
}

/// Gives, for each of the first `task_count` task slots, the change between `before` and
/// `after`, or `None` when the task did not fault, restart, enter the throttled state or leave it.
/// A change between ready and waiting is normal operation, and is not a change.
pub fn changes(before: &Status, after: &Status, task_count: usize) -> [Option<Change>; MAX_TASKS] {
    let mut found = [None; MAX_TASKS];
    for (task, slot) in found.iter_mut().enumerate().take(task_count) {
        let (Some(old), Some(new)) = (before.tasks.get(task), after.tasks.get(task)) else {
            continue;
        };
        *slot = change_of(task, old, new);
    }
    found
}

fn change_of(task: usize, old: &TaskStatus, new: &TaskStatus) -> Option<Change> {
    let mut new_faults = [0u32; FAULT_KINDS];
    for (slot, (before, after)) in new_faults
        .iter_mut()
        .zip(old.faults.iter().zip(new.faults.iter()))
    {
        *slot = after.wrapping_sub(*before);
    }
    let throttled = State::Throttled as u32;
    let change = Change {
        task,
        state: State::from_word(new.state).unwrap_or(State::Unknown),
        new_faults,
        new_restarts: new.restarts.wrapping_sub(old.restarts),
        new_throttles: new.throttles.wrapping_sub(old.throttles),
        released: old.state == throttled && new.state != throttled,
    };
    let counted = change.new_restarts != 0 || change.new_throttles != 0;
    if change.faulted() || counted || change.released {
        return Some(change);
    }
    None
}

#[cfg(test)]
mod tests;
