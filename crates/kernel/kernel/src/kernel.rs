// @relation(SPH-KRN-001, SPH-KRN-006, SPH-KRN-007, SPH-KRN-010, SPH-KRN-011, SPH-KRN-022, SPH-KRN-050, SPH-KRN-051, SPH-KRN-052, SPH-KRN-053, SPH-STK-012, SPH-STK-020, SPH-KRN-085, SPH-KRN-089, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The kernel state and the step function.

use crate::config::{Config, ConfigError};
use crate::event::{ContractViolation, Event, EventKind, HaltReason, Outcome, Transfer};
use crate::period::PeriodState;
use crate::state::{TaskState, Waits};
use hs_sophron_task::{DeviceId, FaultKind, IrqMask, MAX_TASKS, TaskIndex, TaskMask, irq_bit};

/// The kernel core, with a capacity of `N` tasks. An image uses the default capacity of
/// [`MAX_TASKS`]; a proof uses a small capacity, so that the model checker holds a small state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kernel<const N: usize = MAX_TASKS> {
    pub(crate) config: Config<N>,
    pub(crate) tasks: [TaskState; N],
    pub(crate) waits: Waits<N>,
    pub(crate) transfer: Option<Transfer>,
    pub(crate) masked_irqs: IrqMask,
    pub(crate) running: Option<TaskIndex>,
    pub(crate) last_time_us: u64,
    pub(crate) booted: bool,
    pub(crate) halted: Option<HaltReason>,
    pub(crate) reset: TaskMask,
    /// The period accounting of each task (SPH-KRN-052).
    pub(crate) periods: [PeriodState; N],
    /// Bit `n` set: task `n` reached its period budget and waits for its next period
    /// (SPH-KRN-053).
    pub(crate) throttled: TaskMask,
    /// The device ID that the boot event carried (SPH-KRN-083, SPH-KRN-085).
    pub(crate) device_id: Option<DeviceId>,
}

impl<const N: usize> Kernel<N> {
    /// The kernel before a load: an empty configuration, the boot state of each task, and halted,
    /// so that a boot event without a load commands the safe state (SPH-KRN-089). A kernel image
    /// holds it in static memory, and loads the image table into it in place.
    pub const INITIAL: Kernel<N> = Kernel {
        config: Config::EMPTY,
        tasks: [TaskState::BOOT; N],
        waits: Waits::boot(0),
        transfer: None,
        masked_irqs: IrqMask::MAX,
        running: None,
        last_time_us: 0,
        booted: false,
        halted: Some(HaltReason::NotLoaded),
        reset: 0,
        periods: [PeriodState::BOOT; N],
        throttled: 0,
        device_id: None,
    };

    /// Loads the image table into this kernel in place: it decodes the configuration, validates it
    /// and sets the boot state of SPH-KRN-011 (SPH-KRN-007, SPH-KRN-089). An invalid table halts the
    /// kernel, so that the boot event commands the safe state (SPH-KRN-004). No kernel state and no
    /// configuration is returned by value, so the load puts neither on the stack of the caller.
    pub fn load(&mut self, table: &[u8]) {
        let decoded = self.config.decode(table);
        self.boot_from(decoded);
    }

    /// Loads the configuration value `config` into this kernel in place, as [`Kernel::load`] does
    /// for the image table that decodes to it (SPH-KRN-007).
    pub fn load_config(&mut self, config: &Config<N>) {
        self.config = *config;
        self.boot_from(Ok(()));
    }

    /// Sets the boot state of SPH-KRN-011 after a decode of the configuration that gave `decoded`,
    /// then validates the configuration and sets the wait states of the boot. An error halts the
    /// kernel and empties the configuration (SPH-KRN-004). The state is written in place, so that
    /// no kernel state is built on the stack (SPH-KRN-089). The contract states both directions: an
    /// accepted configuration gives a state that is not halted and obeys the invariant, and a
    /// refused one gives a halted state (SPH-PROC-059).
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::booted(&future(self), crate::spec::accepted(self, &decoded))))]
    fn boot_from(&mut self, decoded: Result<(), ConfigError>) {
        self.reset_run_state();
        self.running = None;
        if let Err(error) = decoded {
            self.config = Config::EMPTY;
            self.halted = Some(HaltReason::Config(error));
            return;
        }
        let validated = self.config.validate();
        if let Err(error) = validated {
            self.config = Config::EMPTY;
            self.halted = Some(HaltReason::Config(error));
            return;
        }
        self.waits = Waits::boot(self.config.task_mask());
        #[cfg(hax)]
        hax_lib::fstar!("lemma_boot_inv v_N self");
    }

    /// Sets each part of the kernel state but the configuration and the running task to its value
    /// in [`Kernel::INITIAL`], with the kernel not halted (SPH-KRN-011). Each part is stored in
    /// place, so that no kernel state is built on the stack (SPH-KRN-089). The stores are in three
    /// functions of a few stores each: the F\* model of one long chain of stores on this record
    /// grows too large to check (SPH-PROC-059).
    fn reset_run_state(&mut self) {
        self.reset_task_states();
        self.reset_masks();
        self.reset_clock();
    }

    /// Sets the task states, the wait states and the period accounting of the boot.
    fn reset_task_states(&mut self) {
        self.tasks = [TaskState::BOOT; N];
        self.waits = Waits::boot(0);
        self.periods = [PeriodState::BOOT; N];
    }

    /// Sets the interrupt masks, the transfer, the restart and throttle masks of the boot, and the
    /// kernel not halted.
    fn reset_masks(&mut self) {
        self.transfer = None;
        self.masked_irqs = IrqMask::MAX;
        self.halted = None;
        self.reset = 0;
        self.throttled = 0;
    }

    /// Sets the time of the last event, the boot flag and the device ID of the boot.
    fn reset_clock(&mut self) {
        self.last_time_us = 0;
        self.booted = false;
        self.device_id = None;
    }

    /// Gives the reason for the halted state, or `None` while the kernel runs.
    pub fn halt_reason(&self) -> Option<HaltReason> {
        self.halted
    }

    /// Gives the number of tasks in the configuration.
    pub fn task_count(&self) -> u8 {
        self.config.task_count
    }

    /// Makes one kernel decision (SPH-KRN-001).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.transfer, &self.masked_irqs, &self.running, &self.last_time_us, &self.booted, &self.reset, &self.periods, &self.throttled, &self.device_id))]
    #[cfg_attr(kani, kani::ensures(|outcome: &Outcome| crate::proofs::invariant::holds(self) && crate::proofs::invariant::obeys(self, outcome, old(self.halted.is_some()))))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |outcome| hax_lib::Prop::from(crate::spec::obeys_safe_state(self, &future(self), &outcome)) & crate::spec::keeps(self, &future(self)) & crate::spec::runs_if(self, &future(self), &outcome)))]
    pub fn step(&mut self, event: Event) -> Outcome {
        if self.halted.is_some() {
            #[cfg(hax)]
            hax_lib::fstar!("lemma_safe_runs v_N self self");
            return Outcome::SAFE;
        }
        let violation = self.find_contract_violation(&event);
        if let Some(violation) = violation {
            #[cfg(hax)]
            #[allow(unused_variables, reason = "only the F* proof reads it")]
            let before = self.clone();
            self.halt(HaltReason::Contract(violation));
            #[cfg(hax)]
            hax_lib::fstar!("lemma_safe_runs v_N ${before} self");
            return Outcome::SAFE;
        }
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        self.reset = 0;
        self.transfer = None;
        #[cfg(hax)]
        hax_lib::fstar!("lemma_inv_same v_N ${before} self");
        self.charge_running(event.time_us);
        let overrun = self.check_budget();
        self.dispatch(event.kind, overrun);
        self.expire_timers(event.time_us);
        if self.halted.is_some() {
            #[cfg(hax)]
            hax_lib::fstar!("lemma_safe_runs v_N ${before} self");
            return Outcome::SAFE;
        }
        self.update_periods(event.time_us);
        self.decide(event.time_us)
    }

    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn halt(&mut self, reason: HaltReason) {
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        if self.halted.is_none() {
            self.halted = Some(reason);
        }
        #[cfg(hax)]
        hax_lib::fstar!("lemma_inv_same v_N ${before} self");
    }

    /// Gives a copy of the state of a task of the configuration, or `None` outside it. A phase
    /// computes the next state from the copy and stores it with [`Kernel::set_task`]: no borrow of
    /// the kernel state leaves the phase, so hax extracts each phase as a function from state to
    /// state (SPH-PROC-059).
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |result| hax_lib::prop::constructors::eq(result, crate::spec::task_of(self, index))))]
    pub(crate) fn task(&self, index: TaskIndex) -> Option<TaskState> {
        let Some(state) = self.task_ref(index) else {
            return None;
        };
        Some(*state)
    }

    /// Stores the state of a task of the configuration. A task outside it changes nothing.
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::task_set(self, &future(self), index, state)))]
    pub(crate) fn set_task(&mut self, index: TaskIndex, state: TaskState) {
        let at = index.as_usize();
        if index.0 >= self.config.task_count || at >= N {
            return;
        }
        // An index store, not `get_mut`, because hax extracts no mutation through a returned
        // `&mut` (HAX0003, SPH-PROC-059). HA-NO-PANIC site allowance: `at` is below N, the length
        // of `tasks`.
        #[allow(clippy::indexing_slicing, reason = "at < N, the length of tasks")]
        {
            self.tasks[at] = state;
        }
    }

    /// Gives the task of the configuration with the lowest set bit of a mask: the task with the
    /// highest priority (SPH-KRN-004), or `None` when the mask holds no task of the configuration.
    ///
    /// The function looks at the bit of each task from task 0, and does not call
    /// `trailing_zeros`, because the F\* library of the hax pin gives no model of `trailing_zeros`
    /// (SPH-PROC-059).
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |result| crate::spec::picks(self, mask, result)))]
    pub(crate) fn highest(&self, mask: TaskMask) -> Option<TaskIndex> {
        let mut found = None;
        if mask == 0 {
            return found;
        }
        for index in 0..self.config.task_count {
            #[cfg(hax)]
            hax_lib::loop_invariant!(|index: u8| crate::spec::picks_below(
                self, mask, found, index
            ));
            // The loop takes no early exit, so that hax extracts it with its invariant; it keeps
            // the first task that it finds.
            let first = found.is_none() && mask & TaskIndex(index).bit() != 0;
            if first {
                found = Some(TaskIndex(index));
            }
        }
        found
    }

    pub(crate) fn task_ref(&self, index: TaskIndex) -> Option<&TaskState> {
        if index.0 >= self.config.task_count {
            return None;
        }
        self.tasks.get(index.as_usize())
    }

    fn find_contract_violation(&self, event: &Event) -> Option<ContractViolation> {
        if let EventKind::Boot { .. } = event.kind {
            if self.booted {
                return Some(ContractViolation::SecondBoot);
            }
            return None;
        }
        if !self.booted {
            return Some(ContractViolation::EventBeforeBoot);
        }
        if event.time_us < self.last_time_us {
            return Some(ContractViolation::TimeWentBack);
        }
        self.find_event_violation(event.kind)
    }

    fn find_event_violation(&self, kind: EventKind) -> Option<ContractViolation> {
        if let EventKind::Syscall { task, .. } = kind {
            return self.check_running(task);
        }
        if let EventKind::Fault { task, .. } = kind {
            return self.check_running(task);
        }
        if let EventKind::Interrupt { irq } = kind {
            let Some(index) = self.config.irq_index(irq) else {
                return Some(ContractViolation::UnknownIrq);
            };
            let masked = self.masked_irqs & bit(index) != 0;
            if masked {
                return Some(ContractViolation::MaskedIrq);
            }
        }
        None
    }

    fn check_running(&self, task: TaskIndex) -> Option<ContractViolation> {
        if self.running == Some(task) {
            return None;
        }
        Some(ContractViolation::WrongTask)
    }

    /// Charges the time since the previous event to the task that ran (SPH-KRN-050).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.last_time_us, &self.tasks, &self.periods))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && self.last_time_us == time_us && crate::proofs::invariant::idle_charged(self, old(self.running), &old(self.periods))))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn charge_running(&mut self, time_us: u64) {
        let elapsed = time_us.saturating_sub(self.last_time_us);
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let start = self.clone();
        self.last_time_us = time_us;
        let Some(running) = self.running else {
            #[cfg(hax)]
            hax_lib::fstar!("lemma_inv_same v_N ${start} self");
            return;
        };
        self.charge_period(running, elapsed);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_inv_same v_N ${start} self");
        let Some(task) = self.task(running) else {
            return;
        };
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        let next = TaskState {
            used_us: task.used_us.saturating_add(elapsed),
            ..task
        };
        self.set_task(running, next);
        #[cfg(hax)]
        hax_lib::fstar!("lemma_set_task_keeps v_N ${before} self ${running} ${next}");
    }

    /// Faults the running task when it used more than its budget (SPH-KRN-051). Gives true when
    /// it did.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running))]
    #[cfg_attr(kani, kani::ensures(|overran: &bool| crate::proofs::invariant::holds(self) && crate::proofs::invariant::idle_kept(self, *overran, old(self.running), &old(self.waits), old(self.halted))))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn check_budget(&mut self) -> bool {
        let Some(running) = self.running else {
            return false;
        };
        let Some(task) = self.task_ref(running) else {
            return false;
        };
        let Some(config) = self.config.task(running) else {
            return false;
        };
        let overran = task.used_us > config.budget_us;
        if overran {
            self.fault_task(running, FaultKind::BudgetOverrun);
        }
        overran
    }

    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.booted, &self.halted, &self.tasks, &self.waits, &self.masked_irqs, &self.running, &self.transfer, &self.reset, &self.device_id))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::booted(self, kind, &old(self.waits), old(self.halted))))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    pub(crate) fn dispatch(&mut self, kind: EventKind, overrun: bool) {
        if let EventKind::Boot { device_id } = kind {
            self.boot(device_id);
            return;
        }
        // An interrupt belongs to its owner, not to the task that ran, so a budget overrun in the
        // same step does not take it away (SPH-KRN-030).
        if let EventKind::Interrupt { irq } = kind {
            self.interrupt(irq);
            return;
        }
        // A system call or a fault comes from the running task, which the overrun has stopped.
        if overrun {
            return;
        }
        if let EventKind::Syscall { task, call } = kind {
            self.syscall(task, call);
            return;
        }
        if let EventKind::Fault { task, kind } = kind {
            self.fault_task(task, kind);
        }
    }

    /// Marks the kernel booted, masks each interrupt (SPH-KRN-011) and keeps the device ID
    /// (SPH-KRN-085).
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::keeps(self, &future(self))))]
    fn boot(&mut self, device_id: Option<DeviceId>) {
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        self.booted = true;
        self.masked_irqs = IrqMask::MAX;
        self.device_id = device_id;
        #[cfg(hax)]
        hax_lib::fstar!("lemma_inv_same v_N ${before} self");
    }

    /// Selects the task to run and builds the outcome (SPH-KRN-010, SPH-KRN-022, SPH-KRN-053).
    /// Task `n` has priority `n` (SPH-KRN-004), so the runnable task with the lowest index that is
    /// not throttled runs.
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.running, &self.tasks))]
    #[cfg_attr(kani, kani::ensures(|outcome: &Outcome| crate::proofs::invariant::holds(self) && crate::proofs::invariant::decided(self, outcome)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |outcome| hax_lib::Prop::from(!outcome.safe_state) & hax_lib::prop::constructors::eq(future(self).halted, self.halted) & crate::spec::keeps(self, &future(self)) & crate::spec::runs_if(self, &future(self), &outcome)))]
    pub(crate) fn decide(&mut self, time_us: u64) -> Outcome {
        let eligible = self.waits.runnable & !self.throttled;
        let selected = self.highest(eligible);
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let before = self.clone();
        self.running = selected;
        #[cfg(hax)]
        hax_lib::fstar!("lemma_decide_run v_N ${before} self ${eligible} ${selected}");
        let mut result = None;
        let mut budget_alarm = None;
        if let Some(index) = selected {
            budget_alarm = earliest(
                self.budget_alarm(index, time_us),
                self.period_budget_alarm(index, time_us),
            );
            if let Some(task) = self.task(index) {
                result = task.result;
                #[cfg(hax)]
                #[allow(unused_variables, reason = "only the F* proof reads it")]
                let chosen = self.clone();
                let next = TaskState {
                    result: None,
                    ..task
                };
                self.set_task(index, next);
                #[cfg(hax)]
                hax_lib::fstar!("lemma_set_task_keeps v_N ${chosen} self ${index} ${next}");
            }
        }
        let task_alarms = earliest(self.next_timer(), self.next_period_start());
        Outcome {
            run: selected,
            result,
            transfer: self.transfer,
            alarm_us: earliest(task_alarms, budget_alarm),
            masked_irqs: self.masked_irqs,
            reset: self.reset,
            safe_state: false,
        }
    }

    /// Gives the first time at which the task would have used more than its budget.
    fn budget_alarm(&self, index: TaskIndex, time_us: u64) -> Option<u64> {
        let Some(task) = self.task_ref(index) else {
            return None;
        };
        let Some(config) = self.config.task(index) else {
            return None;
        };
        let remaining = config.budget_us.saturating_sub(task.used_us);
        Some(time_us.saturating_add(remaining).saturating_add(1))
    }
}

/// Gives the bit of interrupt record `index` in an interrupt mask, or 0 when the index is not below
/// the interrupt capacity (SPH-KRN-087).
pub(crate) fn bit(index: usize) -> IrqMask {
    irq_bit(index)
}

/// Gives the earlier of two optional times.
pub(crate) fn earliest(first: Option<u64>, second: Option<u64>) -> Option<u64> {
    let Some(first) = first else {
        return second;
    };
    let Some(second) = second else {
        return Some(first);
    };
    // A comparison, not `Ord::min`, because the F\* library of the hax pin gives no model of `min`
    // for an integer (SPH-PROC-059).
    if second < first {
        return Some(second);
    }
    Some(first)
}

#[cfg(test)]
mod tests;
