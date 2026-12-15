// @relation(SPH-KRN-011, SPH-KRN-050, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The state of the tasks: the wait state of every task as task masks, and the values of each task.

use hs_sophron_task::{FaultKind, SyscallReturn, TaskIndex, TaskMask};

/// An armed timer (SPH-KRN-021).
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timer {
    /// The absolute deadline in microseconds.
    pub deadline_us: u64,
    /// The bits to post at the deadline.
    pub bits: u32,
}

/// The request of a task that sends (SPH-KRN-040). The payload stays in the outbox of the task.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// The receiver.
    pub to: TaskIndex,
    /// The operation code.
    pub op: u16,
    /// The number of payload bytes in the outbox.
    pub len: u16,
    /// The number of bytes that the inbox of the task holds for the reply.
    pub reply_capacity: u16,
}

impl Outgoing {
    const NONE: Outgoing = Outgoing {
        to: TaskIndex(0),
        op: 0,
        len: 0,
        reply_capacity: 0,
    };
}

/// The wait state of every task. Bit `n` of a mask stands for task `n`. Each task of the
/// configuration is in exactly one of these: `runnable`, `receiving`, `stopped`, one `queued`
/// mask, or one `serving` mask. A task outside the configuration is in none of them.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waits<const N: usize> {
    /// The tasks that can run.
    pub runnable: TaskMask,
    /// The tasks that wait in a receive.
    pub receiving: TaskMask,
    /// The receiving tasks whose receive accepts requests.
    pub accepting: TaskMask,
    /// The tasks that faulted and wait for a restart (SPH-KRN-061).
    pub stopped: TaskMask,
    /// `queued[r]`: the tasks that wait for task `r` to take their request.
    pub queued: [TaskMask; N],
    /// `serving[r]`: the tasks whose request task `r` took, and that wait for its reply.
    pub serving: [TaskMask; N],
}

impl<const N: usize> Waits<N> {
    /// The boot state of SPH-KRN-011: each task in `tasks` is runnable.
    pub const fn boot(tasks: TaskMask) -> Waits<N> {
        Waits {
            runnable: tasks,
            receiving: 0,
            accepting: 0,
            stopped: 0,
            queued: [0; N],
            serving: [0; N],
        }
    }

    /// Removes a task from each wait state. `peer` is the receiver of the last request of the
    /// task: the only `queued` and `serving` masks that can hold the task.
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Waits<N>, |_| crate::spec::cleared(self, &future(self), task, peer)))]
    pub fn clear(&mut self, task: TaskIndex, peer: TaskIndex) {
        let keep = !task.bit();
        self.runnable &= keep;
        self.receiving &= keep;
        self.accepting &= keep;
        self.stopped &= keep;
        let at = peer.as_usize();
        if at >= N {
            return;
        }
        // An index store, not `get_mut`, because hax extracts no mutation through a returned
        // `&mut` (HAX0003, SPH-PROC-059). HA-NO-PANIC site allowance: `at` is below N, the length
        // of both arrays.
        #[allow(clippy::indexing_slicing, reason = "at < N, the length of both arrays")]
        {
            self.queued[at] &= keep;
            self.serving[at] &= keep;
        }
    }

    /// Adds `task` to the mask of `receiver` in `masks`. A receiver outside the capacity changes no
    /// mask.
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Waits<N>, |_| crate::spec::added(masks, &future(masks), receiver, task)))]
    pub fn add(masks: &mut [TaskMask; N], receiver: TaskIndex, task: TaskIndex) {
        let at = receiver.as_usize();
        if at >= N {
            #[cfg(hax)]
            hax_lib::fstar!("lemma_added_same v_N masks ${receiver} ${task}");
            return;
        }
        #[cfg(hax)]
        hax_lib::fstar!("lemma_added_update v_N masks ${receiver} ${task}");
        // An index store, not `get_mut` (HAX0003, SPH-PROC-059). HA-NO-PANIC site allowance: `at`
        // is below N, the length of the array.
        #[allow(clippy::indexing_slicing, reason = "at < N, the length of the array")]
        {
            masks[at] |= task.bit();
        }
    }

    /// Gives the tasks that wait for task `receiver` to take their request.
    pub fn queued_to(&self, receiver: TaskIndex) -> TaskMask {
        let Some(mask) = self.queued.get(receiver.as_usize()) else {
            return 0;
        };
        *mask
    }

    /// Gives the tasks that wait for the reply of task `server`.
    pub fn served_by(&self, server: TaskIndex) -> TaskMask {
        let Some(mask) = self.serving.get(server.as_usize()) else {
            return 0;
        };
        *mask
    }
}

/// The values of one task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskState {
    /// The pending notification bits.
    pub pending: u32,
    /// The notification mask of the receive that the task waits in.
    pub recv_mask: u32,
    /// The armed timer, or `None`.
    pub timer: Option<Timer>,
    /// The processor time used in the current activation (SPH-KRN-050).
    pub used_us: u64,
    /// The restart generation.
    pub generation: u16,
    /// The result to give to the task when it next runs, or `None` to resume it.
    pub result: Option<SyscallReturn>,
    /// The kind of the last fault, cleared by a restart.
    pub fault: Option<FaultKind>,
    /// The request of the task while it sends or waits for a reply.
    pub outgoing: Outgoing,
}

impl TaskState {
    /// The boot state of SPH-KRN-011.
    pub const BOOT: TaskState = TaskState {
        pending: 0,
        recv_mask: 0,
        timer: None,
        used_us: 0,
        generation: 0,
        result: None,
        fault: None,
        outgoing: Outgoing::NONE,
    };

    /// Gives the bits that end a receive with `mask` now, or `None`.
    pub fn ready(&self, mask: u32) -> Option<u32> {
        let ready = self.pending & mask;
        if ready == 0 {
            return None;
        }
        Some(ready)
    }

    /// Gives the state after a receive with `mask` takes its bits: the pending bits of the mask are
    /// cleared.
    pub fn without_pending(self, mask: u32) -> TaskState {
        TaskState {
            pending: self.pending & !mask,
            ..self
        }
    }
}
