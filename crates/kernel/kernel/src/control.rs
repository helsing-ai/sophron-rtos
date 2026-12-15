// @relation(SPH-KRN-020, SPH-KRN-021, SPH-KRN-023, SPH-KRN-024, SPH-KRN-030, SPH-KRN-031, SPH-STK-030, SPH-KRN-083, SPH-KRN-084, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! System-call dispatch, notifications, timers and interrupts.

use crate::kernel::{Kernel, bit, earliest};
use crate::state::{Outgoing, TaskState, Timer};
use hs_sophron_task::{FaultKind, Syscall, SyscallReturn, TaskIndex};

impl<const N: usize> Kernel<N> {
    /// Handles a system call of the running task.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running, &self.transfer, &self.reset))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn syscall(&mut self, task: TaskIndex, call: Syscall) {
        if let Syscall::Recv {
            mask,
            accept_requests,
        } = call
        {
            self.recv(task, mask, accept_requests);
            return;
        }
        if let Syscall::Post { to, bits } = call {
            self.post_call(task, to, bits);
            return;
        }
        if let Syscall::Send {
            to,
            op,
            len,
            reply_capacity,
        } = call
        {
            let request = Outgoing {
                to,
                op,
                len,
                reply_capacity,
            };
            self.send(task, request);
            return;
        }
        if let Syscall::Reply { to, code, len } = call {
            self.reply(task, to, code, len);
            return;
        }
        self.control_call(task, call);
    }

    /// Handles the system calls that do not block.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running, &self.transfer, &self.reset))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn control_call(&mut self, task: TaskIndex, call: Syscall) {
        let time_us = self.last_time_us;
        if let Syscall::SetTimer { deadline_us, bits } = call {
            self.set_timer(task, Some(Timer { deadline_us, bits }));
            return;
        }
        if let Syscall::ClearTimer = call {
            self.set_timer(task, None);
            return;
        }
        if let Syscall::Now = call {
            self.complete(task, SyscallReturn::Now(time_us));
            return;
        }
        // Each task can read the device ID, with no grant (SPH-KRN-083, SPH-KRN-084).
        if let Syscall::DeviceId = call {
            self.complete(task, SyscallReturn::DeviceId(self.device_id));
            return;
        }
        if let Syscall::UnmaskIrq { irq } = call {
            self.unmask_irq(task, irq);
            return;
        }
        if let Syscall::Panic = call {
            self.fault_task(task, FaultKind::Panic);
            return;
        }
        self.privileged_call(task, call);
    }

    /// Completes the current system call of a task: the task becomes runnable with this result.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::completed(self, &old(self.waits), task)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self)) & crate::spec::others_stay_stopped(self, &future(self), task)))]
    pub(crate) fn complete(&mut self, task: TaskIndex, result: SyscallReturn) {
        let Some(state) = self.task(task) else {
            return;
        };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let next = TaskState {
            result: Some(result),
            ..state
        };
        self.set_task(task, next);
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let mid = self.clone();
        self.waits.clear(task, state.outgoing.to);
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let between = self.waits;
        self.waits.runnable |= task.bit();
        #[cfg(hax)]
        hax_lib::fstar!(
            "lemma_set_task_keeps v_N ${before} ${mid} ${task} ${next};
             lemma_task_set_peers v_N ${before} ${mid} ${task} ${next};
             lemma_complete_keeps v_N ${mid} self ${task} ${between}"
        );
    }

    /// Completes a receive: as [`Kernel::complete`], and a new activation starts (SPH-KRN-050).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::completed(self, &old(self.waits), task)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn complete_receive(&mut self, task: TaskIndex, result: SyscallReturn) {
        self.complete(task, result);
        let Some(state) = self.task(task) else {
            return;
        };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let next = TaskState {
            used_us: 0,
            ..state
        };
        self.set_task(task, next);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_set_task_keeps v_N ${before} self ${task} ${next}");
    }

    /// Handles a receive (SPH-KRN-024).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits, &self.transfer))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn recv(&mut self, task: TaskIndex, mask: u32, accept_requests: bool) {
        let Some(state) = self.task(task) else {
            return;
        };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        if let Some(bits) = state.ready(mask) {
            let taken = state.without_pending(mask);
            self.set_task(task, taken);
            #[cfg(hax)]
            hax_lib::fstar!("lemma_set_task_keeps v_N ${before} self ${task} ${taken}");
            self.complete_receive(task, SyscallReturn::Notified(bits));
            return;
        }
        let next = TaskState {
            recv_mask: mask,
            ..state
        };
        self.set_task(task, next);
        #[cfg(hax)]
        hax_lib::fstar!(
            "lemma_set_task_keeps v_N ${before} self ${task} ${next};
             lemma_task_set_peers v_N ${before} self ${task} ${next}"
        );
        let peer = state.outgoing.to;
        if accept_requests {
            if let Some(sender) = self.highest(self.waits.queued_to(task)) {
                #[cfg(hax)]
                hax_lib::fstar!("lemma_queued_deliverable v_N self ${sender} ${task}");
                self.deliver_request(sender, task);
                return;
            }
        }
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let mid = self.clone();
        self.waits.clear(task, peer);
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let between = self.waits;
        self.waits.receiving |= task.bit();
        if accept_requests {
            self.waits.accepting |= task.bit();
        }
        #[cfg(hax)]
        hax_lib::fstar!(
            "lemma_receive_keeps v_N ${mid} self ${task} ${between} ${accept_requests}"
        );
    }

    /// Handles a post system call (SPH-KRN-023).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn post_call(&mut self, task: TaskIndex, to: TaskIndex, bits: u32) {
        let Some(config) = self.config.task(task) else {
            return;
        };
        let permitted = config.post_mask & to.bit() != 0;
        if !permitted {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        }
        self.post(to, bits);
        self.complete(task, SyscallReturn::Done);
    }

    /// Sets notification bits and ends a receive that waits for them. A stopped task takes no
    /// bits.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::progressed(self, &old(self.waits))))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn post(&mut self, to: TaskIndex, bits: u32) {
        let stopped = self.waits.stopped & to.bit() != 0;
        let receiving = self.waits.receiving & to.bit() != 0;
        let Some(state) = self.task(to) else {
            return;
        };
        if stopped {
            return;
        }
        let posted = TaskState {
            pending: state.pending | bits,
            ..state
        };
        let mask = posted.recv_mask;
        let ready = posted.ready(mask);
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let (true, Some(ready)) = (receiving, ready) else {
            self.set_task(to, posted);
            #[cfg(hax)]
            hax_lib::fstar!("lemma_set_task_keeps v_N ${before} self ${to} ${posted}");
            return;
        };
        let taken = posted.without_pending(mask);
        self.set_task(to, taken);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_set_task_keeps v_N ${before} self ${to} ${taken}");
        self.complete_receive(to, SyscallReturn::Notified(ready));
    }

    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn set_timer(&mut self, task: TaskIndex, timer: Option<Timer>) {
        let Some(state) = self.task(task) else {
            return;
        };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let next = TaskState { timer, ..state };
        self.set_task(task, next);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_set_task_keeps v_N ${before} self ${task} ${next}");
        self.complete(task, SyscallReturn::Done);
    }

    /// Posts the bits of each timer whose deadline has come, and disarms it (SPH-KRN-021).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::progressed(self, &old(self.waits))))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn expire_timers(&mut self, time_us: u64) {
        #[cfg(hax)]
        #[allow(
            unused_variables,
            reason = "only the loop invariant of the F* proof reads it"
        )]
        let before = self.clone();
        for index in 0..self.config.task_count {
            #[cfg(hax)]
            hax_lib::loop_invariant!(|_: u8| crate::spec::keeps(&before, self));
            self.expire_timer(TaskIndex(index), time_us);
        }
    }

    /// Posts the bits of the timer of one task when its deadline has come, and disarms it.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::progressed(self, &old(self.waits))))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn expire_timer(&mut self, index: TaskIndex, time_us: u64) {
        let Some(state) = self.task(index) else {
            return;
        };
        let Some(timer) = state.timer else {
            return;
        };
        if timer.deadline_us > time_us {
            return;
        }
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let next = TaskState {
            timer: None,
            ..state
        };
        self.set_task(index, next);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_set_task_keeps v_N ${before} self ${index} ${next}");
        self.post(index, timer.bits);
    }

    /// Gives the earliest armed timer deadline.
    pub(crate) fn next_timer(&self) -> Option<u64> {
        let mut next = None;
        for index in 0..self.config.task_count {
            let Some(state) = self.task_ref(TaskIndex(index)) else {
                continue;
            };
            let Some(timer) = state.timer else {
                continue;
            };
            next = earliest(next, Some(timer.deadline_us));
        }
        next
    }

    /// Delivers an interrupt and masks it (SPH-KRN-030).
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn interrupt(&mut self, irq: u8) {
        let Some(index) = self.config.irq_index(irq) else {
            return;
        };
        let Some(entry) = self.config.irqs.get(index) else {
            return;
        };
        let (owner, bits) = (entry.owner, entry.bits);
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        self.masked_irqs |= bit(index);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_frame_keeps v_N ${before} self");
        self.post(owner, bits);
    }

    /// Unmasks an interrupt for its owner (SPH-KRN-031).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn unmask_irq(&mut self, task: TaskIndex, irq: u8) {
        let Some(index) = self.config.irq_index(irq) else {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        };
        let Some(entry) = self.config.irqs.get(index) else {
            return;
        };
        let is_owner = entry.owner == task;
        if !is_owner {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        }
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        self.masked_irqs &= !bit(index);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_frame_keeps v_N ${before} self");
        self.complete(task, SyscallReturn::Done);
    }

    /// Masks every interrupt that a task owns (SPH-KRN-061).
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::same_state(self, &future(self))))]
    pub(crate) fn mask_owned_irqs(&mut self, task: TaskIndex) {
        // An index loop, so that hax extracts it (SPH-PROC-059).
        #[cfg(hax)]
        #[allow(
            unused_variables,
            reason = "only the loop invariant of the F* proof reads it"
        )]
        let before = self.clone();
        for index in 0..usize::from(self.config.irq_count) {
            #[cfg(hax)]
            hax_lib::loop_invariant!(|_: usize| crate::spec::same_state(&before, self));
            let Some(entry) = self.config.irqs.get(index) else {
                break;
            };
            if entry.owner == task {
                self.masked_irqs |= bit(index);
            }
        }
    }
}
