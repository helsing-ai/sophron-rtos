// @relation(SPH-KRN-024, SPH-KRN-040, SPH-KRN-041, SPH-KRN-042, SPH-STK-031, SPH-STK-013, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Request and reply between tasks. The payloads stay in the task buffers; the kernel decides each
//! transfer and its length (SPH-KRN-002, SPH-KRN-005).

use crate::event::Transfer;
use crate::kernel::Kernel;
use crate::state::{Outgoing, TaskState, Waits};
use hs_sophron_task::{FaultKind, MAX_PAYLOAD, Request, SyscallReturn, TaskId, TaskIndex};

/// Tells whether a length fits in one payload.
fn fits(len: u16) -> bool {
    usize::from(len) <= MAX_PAYLOAD
}

impl<const N: usize> Kernel<N> {
    /// Handles a send (SPH-KRN-040).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running, &self.transfer))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn send(&mut self, task: TaskIndex, request: Outgoing) {
        let Some(config) = self.config.task(task) else {
            return;
        };
        let to = request.to;
        let permitted = config.send_mask & to.bit() != 0;
        let valid = permitted && fits(request.len) && fits(request.reply_capacity);
        if !valid {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        }
        let receiver_stopped = self.waits.stopped & to.bit() != 0;
        if receiver_stopped {
            self.complete(task, SyscallReturn::ReceiverFailed);
            return;
        }
        let Some(sender) = self.task(task) else {
            return;
        };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let next = TaskState {
            outgoing: request,
            ..sender
        };
        self.set_task(task, next);
        self.waits.clear(task, sender.outgoing.to);
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let between = self.waits;
        Waits::add(&mut self.waits.queued, to, task);
        #[cfg(hax)]
        hax_lib::fstar!(
            "lemma_inv_parts v_N ${before};
             Hs_sophron_kernel.Config.lemma_count_ok v_N ${before}.f_config;
             Hs_sophron_kernel.Config.lemma_sends_ok v_N ${before}.f_config ${task}._0 ${to}._0;
             lemma_send_keeps v_N ${before} self ${task} ${next} ${between};
             lemma_sent_deliverable v_N self ${task} ${to}"
        );
        let takes_requests = self.waits.accepting & to.bit() != 0;
        if takes_requests {
            self.deliver_request(task, to);
        }
    }

    /// Moves a request from a waiting sender to the receiver: the sender waits for the reply, the
    /// receiver gets the request, and the outcome transfers the payload.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self) && crate::proofs::invariant::deliverable(self, sender, receiver)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits, &self.transfer))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::completed(self, &old(self.waits), receiver)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(requires, <const N: usize>, , Kernel<N>, crate::spec::deliverable_if(self, sender, receiver)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn deliver_request(&mut self, sender: TaskIndex, receiver: TaskIndex) {
        let Some(sender_state) = self.task(sender) else {
            return;
        };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let outgoing = sender_state.outgoing;
        let request = Request {
            sender: TaskId {
                index: sender,
                generation: sender_state.generation,
            },
            op: outgoing.op,
            len: outgoing.len,
        };
        self.waits.clear(sender, receiver);
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let between = self.waits;
        Waits::add(&mut self.waits.serving, receiver, sender);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_serve_keeps v_N ${before} self ${sender} ${receiver} ${between}");
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let served = self.clone();
        self.transfer = Some(Transfer {
            from: sender,
            to: receiver,
            len: outgoing.len,
        });
        #[cfg(hax)]
        hax_lib::fstar!("lemma_frame_keeps v_N ${served} self");
        self.complete_receive(receiver, SyscallReturn::Request(request));
    }

    /// Handles a reply (SPH-KRN-041).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running, &self.transfer))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn reply(&mut self, task: TaskIndex, to: TaskId, code: u16, len: u16) {
        if !fits(len) {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        }
        let Some(sender) = self.task_ref(to.index) else {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        };
        let waits_for_caller = self.waits.served_by(task) & to.index.bit() != 0;
        let same_instance = sender.generation == to.generation;
        let deliver = waits_for_caller && same_instance;
        if !deliver {
            self.complete(task, SyscallReturn::ReplyDiscarded);
            return;
        }
        // A comparison, not `Ord::min`, because the F\* library of the hax pin gives no model of
        // `min` for an integer (SPH-PROC-059).
        let capacity = sender.outgoing.reply_capacity;
        let cut = if len > capacity { capacity } else { len };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        self.transfer = Some(Transfer {
            from: task,
            to: to.index,
            len: cut,
        });
        #[cfg(hax)]
        hax_lib::fstar!("lemma_frame_keeps v_N ${before} self");
        self.complete(to.index, SyscallReturn::Reply { code, len: cut });
        self.complete(task, SyscallReturn::Done);
    }

    /// Releases each task that waits to send to `failed` or for its reply (SPH-KRN-042).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::progressed(self, &old(self.waits))))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self)) & crate::spec::stays_stopped_if(self, &future(self), failed)))]
    pub(crate) fn release_clients(&mut self, failed: TaskIndex) {
        let clients = self.waits.queued_to(failed) | self.waits.served_by(failed);
        #[cfg(hax)]
        #[allow(
            unused_variables,
            reason = "only the loop invariant of the F* proof reads it"
        )]
        let before = self.clone();
        #[cfg(hax)]
        hax_lib::fstar!("lemma_stopped_not_client v_N self ${failed}");
        for index in 0..self.config.task_count {
            #[cfg(hax)]
            hax_lib::loop_invariant!(|_: u8| crate::spec::keeps(&before, self)
                & crate::spec::stays_stopped_if(&before, self, failed)
                & hax_lib::implies(
                    crate::spec::inv(&before)
                        & hax_lib::Prop::from(crate::spec::is_stopped(&before, failed)),
                    hax_lib::Prop::from(!hs_sophron_task::task_has_bit(clients, failed.0)),
                ));
            let index = TaskIndex(index);
            let waits = clients & index.bit() != 0;
            if waits {
                self.complete(index, SyscallReturn::ReceiverFailed);
            }
        }
    }
}
