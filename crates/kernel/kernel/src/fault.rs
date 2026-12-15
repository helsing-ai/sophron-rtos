// @relation(SPH-KRN-060, SPH-KRN-061, SPH-KRN-062, SPH-KRN-063, SPH-KRN-064, SPH-KRN-070, SPH-KRN-080, SPH-KRN-081, SPH-STK-021, SPH-STK-022, SPH-STK-052, SPH-SHIM-060, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Faults, restart and the supervisor calls.

use crate::event::HaltReason;
use crate::kernel::Kernel;
use crate::state::TaskState;
use hs_sophron_table::{Band, GRANT_FAULT_REPORT, GRANT_SELF_TEST, GRANT_TASK_STATE};
use hs_sophron_task::{
    FAULT_PART_TASKS, FAULT_PARTS, FaultKind, FaultPart, Syscall, SyscallReturn, TaskIndex,
    TaskStatus,
};

impl<const N: usize> Kernel<N> {
    /// Faults a task with the policy of its band (SPH-KRN-061, SPH-KRN-062).
    // The instruction-count recipe marks a fault entry by the address of this function
    // (SPH-PERF-001), so its scenario system keeps it out of line.
    #[cfg_attr(feature = "perf", inline(never))]
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && (self.halted.is_some() || crate::proofs::invariant::stopped(self, &old(self.waits), task))))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn fault_task(&mut self, task: TaskIndex, kind: FaultKind) {
        let Some(config) = self.config.task(task) else {
            return;
        };
        let is_safety = config.band == Band::Safety;
        if is_safety {
            self.halt(HaltReason::SafetyFault { task, kind });
            return;
        }
        self.stop_task(task, Some(kind));
        let supervisor = self.config.supervisor;
        let fault_bits = self.config.fault_bits;
        self.post(supervisor, fault_bits);
    }

    /// Stops a task: it can no longer act (SPH-KRN-061).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.tasks, &self.waits, &self.masked_irqs, &self.running))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::stopped(self, &old(self.waits), task)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self)) & crate::spec::stopped_if(self, &future(self), task)))]
    pub(crate) fn stop_task(&mut self, task: TaskIndex, kind: Option<FaultKind>) {
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        if !self.stop_move(task, kind) {
            return;
        }
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let moved = self.clone();
        self.mask_owned_irqs(task);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_inv_same v_N ${moved} self");
        self.release_clients(task);
    }

    /// Moves a task of the configuration to the stopped state, and gives true; gives false for a
    /// task outside the configuration, and changes nothing. The task state drops its timer and its
    /// result, and records the fault (SPH-KRN-061).
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |moved| crate::spec::keeps(self, &future(self)) & crate::spec::stop_moved(self, &future(self), task, moved)))]
    fn stop_move(&mut self, task: TaskIndex, kind: Option<FaultKind>) -> bool {
        let Some(state) = self.task(task) else {
            #[cfg(hax)]
            hax_lib::fstar!(
                "lemma_inv_parts v_N self; Hs_sophron_kernel.Config.lemma_count_ok v_N self.f_config"
            );
            return false;
        };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let next = TaskState {
            timer: None,
            result: None,
            fault: kind,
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
        self.waits.stopped |= task.bit();
        // A stopped task does not run. The kernel invariant, which the release of the clients
        // requires, states this.
        self.running = without(self.running, task);
        #[cfg(hax)]
        hax_lib::fstar!(
            "lemma_set_task_keeps v_N ${before} ${mid} ${task} ${next};
             lemma_task_set_peers v_N ${before} ${mid} ${task} ${next};
             lemma_inv_parts v_N ${before};
             Hs_sophron_kernel.Config.lemma_count_ok v_N ${before}.f_config;
             lemma_stop_keeps v_N ${mid} self ${task} ${between};
             lemma_stopped_bit v_N ${between} ${task}"
        );
        true
    }

    /// Handles the calls that the image table grants to named tasks, and passes each other call to
    /// [`Kernel::supervisor_call`] (SPH-KRN-080, SPH-KRN-081, SPH-SHIM-060).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running, &self.transfer, &self.reset))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn privileged_call(&mut self, task: TaskIndex, call: Syscall) {
        if let Syscall::ReportFault { task: target } = call {
            self.report_fault(task, target);
            return;
        }
        if let Syscall::TaskState { task: target } = call {
            self.task_state(task, target);
            return;
        }
        if let Syscall::SelfTest = call {
            self.self_test(task);
            return;
        }
        self.supervisor_call(task, call);
    }

    /// Tells whether the image table grants `grant` to a task.
    fn granted(&self, task: TaskIndex, grant: u8) -> bool {
        let Some(config) = self.config.task(task) else {
            return false;
        };
        config.grants & grant != 0
    }

    /// Faults `target` for a task with the fault report (SPH-KRN-080). A stopped target is not
    /// faulted again.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn report_fault(&mut self, task: TaskIndex, target: TaskIndex) {
        let granted = self.granted(task, GRANT_FAULT_REPORT);
        let known = self.config.task(target).is_some();
        let valid = granted && known && target != task;
        if !valid {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        }
        let stopped = self.waits.stopped & target.bit() != 0;
        if !stopped {
            self.fault_task(target, FaultKind::Reported);
        }
        if self.halted.is_some() {
            return;
        }
        self.complete(task, SyscallReturn::Done);
    }

    /// Gives a task with the task state query whether `target` is stopped, and its generation
    /// (SPH-KRN-081).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn task_state(&mut self, task: TaskIndex, target: TaskIndex) {
        let granted = self.granted(task, GRANT_TASK_STATE);
        let known = self.config.task(target).is_some();
        let (true, true, Some(state)) = (granted, known, self.task_ref(target)) else {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        };
        let status = TaskStatus {
            stopped: self.waits.stopped & target.bit() != 0,
            generation: state.generation,
        };
        self.complete(task, SyscallReturn::TaskState(status));
    }

    /// Completes a self-test call of a task with the grant, so that the shim core runs the next step
    /// of the self-test list of the target; faults a task without it (SPH-SHIM-060, SPH-KRN-070).
    /// The kernel core holds no step: the time of the step is time of the running caller, so it
    /// counts against its budget.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn self_test(&mut self, task: TaskIndex) {
        if !self.granted(task, GRANT_SELF_TEST) {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        }
        self.complete(task, SyscallReturn::SelfTestGranted);
    }

    /// Handles the calls reserved for the supervisor (SPH-KRN-063, SPH-KRN-064).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running, &self.transfer, &self.reset))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn supervisor_call(&mut self, task: TaskIndex, call: Syscall) {
        let is_supervisor = task == self.config.supervisor;
        if !is_supervisor {
            self.fault_task(task, FaultKind::SyscallViolation);
            return;
        }
        if let Syscall::Restart { task: target } = call {
            self.restart(task, target);
            return;
        }
        if let Syscall::Faults { part } = call {
            // A part past the task capacity names no task, so the call is a defect of the caller.
            if part >= FAULT_PARTS {
                self.fault_task(task, FaultKind::SyscallViolation);
                return;
            }
            let faults = self.fault_part(part);
            self.complete(task, SyscallReturn::Faults(faults));
            return;
        }
        self.fault_task(task, FaultKind::SyscallViolation);
    }

    /// Restarts a QM task or an unclaimed task (SPH-KRN-063).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running, &self.transfer, &self.reset))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn restart(&mut self, supervisor: TaskIndex, target: TaskIndex) {
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let origin = self.clone();
        let Some(config) = self.config.task(target) else {
            self.fault_task(supervisor, FaultKind::SyscallViolation);
            return;
        };
        let is_safety = config.band == Band::Safety;
        if is_safety {
            self.fault_task(supervisor, FaultKind::SyscallViolation);
            return;
        }
        self.stop_task(target, None);
        let Some(state) = self.task(target) else {
            return;
        };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let next = TaskState {
            generation: state.generation.wrapping_add(1),
            ..TaskState::BOOT
        };
        self.set_task(target, next);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_task_set_others v_N ${before} self ${target} ${next}");
        self.waits.stopped &= !target.bit();
        self.waits.runnable |= target.bit();
        #[cfg(hax)]
        hax_lib::fstar!("lemma_restart_keeps v_N ${origin} ${before} self ${target}");
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let restarted = self.clone();
        self.reset |= target.bit();
        #[cfg(hax)]
        hax_lib::fstar!("lemma_frame_keeps v_N ${restarted} self");
        self.complete(supervisor, SyscallReturn::Done);
    }

    /// Gives part `part` of the fault record (SPH-KRN-064). The loop runs over the tasks of the
    /// configuration, not over the 32 tasks of a part, so its bound is the task capacity of the
    /// kernel.
    pub(crate) fn fault_part(&self, part: u8) -> FaultPart {
        let mut kinds = [None; FAULT_PART_TASKS];
        let first = usize::from(part).saturating_mul(FAULT_PART_TASKS);
        // An index loop over the tasks of the kernel, not `iter_mut`, because hax extracts no
        // mutation through an iterator of `&mut` (HAX0003, SPH-PROC-059). A slot of a task past
        // the capacity stays `None`. The guard compares before it subtracts, so the subtraction
        // cannot wrap. HA-NO-PANIC site allowance: the guard checks the slot against
        // FAULT_PART_TASKS, the length of `kinds`.
        #[allow(
            clippy::indexing_slicing,
            reason = "hax extracts the index loop; offset < FAULT_PART_TASKS, checked before the store"
        )]
        for index in 0..N {
            if index >= first && index.wrapping_sub(first) < FAULT_PART_TASKS {
                kinds[index.wrapping_sub(first)] = self.stopped_fault(index);
            }
        }
        FaultPart { kinds }
    }

    /// Gives the fault of the task of `index` when it is stopped, and `None` for a task that runs
    /// or an index outside the capacity.
    fn stopped_fault(&self, index: usize) -> Option<FaultKind> {
        let (Ok(task), Some(state)) = (u8::try_from(index), self.tasks.get(index)) else {
            return None;
        };
        if self.waits.stopped & TaskIndex(task).bit() == 0 {
            return None;
        }
        state.fault
    }

    /// Gives the whole fault record, for the snapshot of the system monitor (SPH-DBG-060).
    #[cfg(feature = "monitor")]
    pub(crate) fn fault_record(&self) -> hs_sophron_task::FaultRecord {
        let mut record = hs_sophron_task::FaultRecord::CLEAR;
        // An index loop, not `iter_mut` (HAX0003, SPH-PROC-059). HA-NO-PANIC site allowance:
        // `index` is below MAX_TASKS, the length of `faults`.
        #[allow(
            clippy::needless_range_loop,
            clippy::indexing_slicing,
            reason = "hax extracts the index loop; index < MAX_TASKS, the loop bound"
        )]
        for index in 0..hs_sophron_task::MAX_TASKS {
            record.faults[index] = self.stopped_fault(index);
        }
        record
    }
}

/// Gives `running`, or `None` when it is `task`: a stopped task does not run.
#[cfg_attr(hax, hax_lib::ensures(|result| crate::spec::running_without(running, task, result)))]
fn without(running: Option<TaskIndex>, task: TaskIndex) -> Option<TaskIndex> {
    let Some(current) = running else {
        return None;
    };
    if current == task {
        return None;
    }
    Some(current)
}
