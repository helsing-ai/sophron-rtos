// @relation(SPH-KRN-052, SPH-KRN-053, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The period budget (SPH-KRN-052, SPH-KRN-053).
//!
//! Each task has a period and a period budget. The kernel core charges the time that a task runs to
//! its period use, as to its activation budget. The periods of a task start at the boot event and
//! follow each other without a gap, so a task that waits does not move its periods. A task whose
//! period use reaches its period budget is throttled: the kernel core does not select it until its
//! next period starts. A throttled task keeps its wait state; the throttle is a separate mask, so it
//! changes no wait state and needs no fault. A restart changes neither the period use nor the start
//! of the period.

use crate::kernel::{Kernel, earliest};
use hs_sophron_task::{TaskIndex, TaskMask};

/// The period accounting of one task. It is outside the task state, so that a restart, which sets
/// the task state to its boot value, does not change it (SPH-KRN-052).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeriodState {
    /// The start of the current period, in microseconds.
    pub start_us: u64,
    /// The processor time that the task used in the current period.
    pub used_us: u64,
}

impl PeriodState {
    /// The state at the boot event: the first period starts at time zero, with nothing used.
    pub const BOOT: PeriodState = PeriodState {
        start_us: 0,
        used_us: 0,
    };
}

/// Gives the start of the period that holds `time_us`, for periods of `period_us` that start at
/// `start_us`. The result is not later than `time_us`, and not earlier than `start_us`.
///
/// The function uses a remainder and a subtraction, not a division and a multiplication, because
/// the F\* library of the hax pin gives no model of `u64::checked_div` and no exact model of
/// `u64::saturating_mul` (SPH-PROC-050).
/// @relation(SPH-KRN-052, SPH-PROC-050, scope=function)
#[cfg_attr(hax, hax_lib::ensures(|result| is_period_start(start_us, period_us, time_us, result)))]
pub fn current_start(start_us: u64, period_us: u64, time_us: u64) -> u64 {
    if period_us == 0 || time_us <= start_us {
        return start_us;
    }
    let elapsed = time_us.saturating_sub(start_us);
    // HA-ARITHMETIC site allowance. An unsigned remainder cannot overflow; it panics only for a
    // divisor of 0, and the guard above returns for a period of 0. F* proves the same, because its
    // model of `%` requires a divisor that is not 0. The F* library of the hax pin has no model of
    // `checked_rem`, so the total form would leave the function without its proof (SPH-PROC-050).
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "an unsigned remainder cannot overflow, and the guard above excludes a period of 0"
    )]
    let into_period = elapsed % period_us;
    time_us.saturating_sub(into_period)
}

/// Tells whether `result` is the start of the period that holds `time_us` (SPH-PROC-050). A period
/// of 0, or a time not later than `start_us`, gives `start_us`. Else the result is a whole number
/// of periods after `start_us`, not later than `time_us`, and less than one period before it.
#[cfg(hax)]
fn is_period_start(start_us: u64, period_us: u64, time_us: u64, result: u64) -> bool {
    if period_us == 0 || time_us <= start_us {
        return result == start_us;
    }
    start_us <= result
        && result <= time_us
        && result.wrapping_sub(start_us) % period_us == 0
        && time_us.wrapping_sub(result) < period_us
}

/// Gives the period accounting at `time_us`: a period that ended starts the current period with
/// nothing used (SPH-KRN-052).
fn next_period(period: PeriodState, period_us: u64, time_us: u64) -> PeriodState {
    let start_us = current_start(period.start_us, period_us, time_us);
    if start_us == period.start_us {
        return period;
    }
    PeriodState {
        start_us,
        used_us: 0,
    }
}

impl<const N: usize> Kernel<N> {
    /// Charges `elapsed` microseconds to the period use of `task` (SPH-KRN-052).
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::same_state(self, &future(self)) & hax_lib::prop::constructors::eq(future(self).halted, self.halted)))]
    pub(crate) fn charge_period(&mut self, task: TaskIndex, elapsed: u64) {
        let Some(period) = self.periods.get(task.as_usize()) else {
            return;
        };
        let period = *period;
        self.set_period(
            task.as_usize(),
            PeriodState {
                used_us: period.used_us.saturating_add(elapsed),
                ..period
            },
        );
    }

    /// Stores the period accounting of the task of `at`. An index outside the capacity changes
    /// nothing.
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| crate::spec::same_state(self, &future(self)) & hax_lib::prop::constructors::eq(future(self).halted, self.halted)))]
    fn set_period(&mut self, at: usize, period: PeriodState) {
        if at >= N {
            return;
        }
        // An index store, not `get_mut`, because hax extracts no mutation through a returned
        // `&mut` (HAX0003, SPH-PROC-059). HA-NO-PANIC site allowance: `at` is below N, the length
        // of `periods`.
        #[allow(clippy::indexing_slicing, reason = "at < N, the length of periods")]
        {
            self.periods[at] = period;
        }
    }

    /// Starts the current period of each task whose period ended, and lifts its throttle. Then
    /// throttles each task that reached its period budget (SPH-KRN-052, SPH-KRN-053).
    #[cfg_attr(kani, kani::requires(crate::proofs::invariant::holds(self)))]
    #[cfg_attr(kani, kani::modifies(&self.periods, &self.throttled))]
    #[cfg_attr(kani, kani::ensures(|_| crate::proofs::invariant::holds(self) && crate::proofs::invariant::periods_updated(self)))]
    #[cfg_attr(hax, hax_lib::impl_fn_decoration(ensures, <const N: usize>, , Kernel<N>, |_| hax_lib::prop::constructors::eq(future(self).halted, self.halted) & crate::spec::keeps(self, &future(self))))]
    pub(crate) fn update_periods(&mut self, time_us: u64) {
        let mut throttled: TaskMask = 0;
        #[cfg(hax)]
        #[allow(
            unused_variables,
            reason = "only the loop invariant of the F* proof reads it"
        )]
        let halted = self.halted;
        #[cfg(hax)]
        #[allow(
            unused_variables,
            reason = "only the loop invariant of the F* proof reads it"
        )]
        let before = self.clone();
        for index in 0..self.config.task_count {
            #[cfg(hax)]
            hax_lib::loop_invariant!(|_: u8| hax_lib::prop::constructors::eq(self.halted, halted)
                & crate::spec::same_state(&before, self));
            let task = TaskIndex(index);
            let Some(config) = self.config.task(task) else {
                continue;
            };
            let (period_us, budget_us) = (config.period_us, config.period_budget_us);
            let Some(period) = self.periods.get(task.as_usize()) else {
                continue;
            };
            let next = next_period(*period, period_us, time_us);
            self.set_period(task.as_usize(), next);
            if next.used_us >= budget_us {
                throttled |= task.bit();
            }
        }
        #[cfg(hax)]
        #[allow(unused_variables, reason = "only the F* proof reads it")]
        let updated = self.clone();
        self.throttled = throttled;
        #[cfg(hax)]
        hax_lib::fstar!(
            "lemma_inv_same v_N ${before} ${updated}; lemma_inv_same v_N ${updated} self"
        );
    }

    /// Gives the time at which the running task reaches its period budget (SPH-KRN-053).
    pub(crate) fn period_budget_alarm(&self, task: TaskIndex, time_us: u64) -> Option<u64> {
        let Some(config) = self.config.task(task) else {
            return None;
        };
        let Some(period) = self.periods.get(task.as_usize()) else {
            return None;
        };
        let remaining = config.period_budget_us.saturating_sub(period.used_us);
        Some(time_us.saturating_add(remaining))
    }

    /// Gives the earliest start of the next period of a throttled task (SPH-KRN-053).
    pub(crate) fn next_period_start(&self) -> Option<u64> {
        let mut next = None;
        for index in 0..self.config.task_count {
            let task = TaskIndex(index);
            if self.throttled & task.bit() == 0 {
                continue;
            }
            let (Some(config), Some(period)) =
                (self.config.task(task), self.periods.get(task.as_usize()))
            else {
                continue;
            };
            next = earliest(next, Some(period.start_us.saturating_add(config.period_us)));
        }
        next
    }
}

#[cfg(test)]
mod tests;
