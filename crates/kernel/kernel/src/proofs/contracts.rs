// @relation(SPH-PROC-014, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The harnesses that prove the contract of each step phase and each handler (SPH-PROC-014).
//!
//! Each harness starts from any kernel state that obeys the invariant, and replaces each callee
//! by its proved contract. The model checker thus sees one function body at a time.

use super::{ProofKernel, any_config, any_event, any_fault_kind, any_syscall, any_task_index};
use crate::event::{EventKind, HaltReason};
use crate::state::Outgoing;
use hs_sophron_task::{SyscallReturn, TaskId};

/// Any kernel state on a configuration of [`any_config`]. Each contract assumes the invariant as
/// its precondition, so the state need not come from a sequence of steps.
pub(crate) fn any_kernel() -> ProofKernel {
    let config = any_config();
    let halted: bool = kani::any();
    ProofKernel {
        config,
        tasks: kani::any(),
        waits: kani::any(),
        transfer: kani::any(),
        masked_irqs: kani::any(),
        running: kani::any(),
        last_time_us: kani::any(),
        booted: kani::any(),
        halted: if halted {
            Some(HaltReason::SafetyFault {
                task: any_task_index(),
                kind: any_fault_kind(),
            })
        } else {
            None
        },
        reset: kani::any(),
        periods: kani::any(),
        throttled: kani::any(),
        device_id: kani::any(),
    }
}

/// For any kernel state that obeys the invariant and any arguments, `Kernel::step` keeps the
/// invariant, and its outcome obeys the outcome contract of SPH-PROC-014. Each step phase is
/// replaced by its proved contract.
/// @relation(SPH-KRN-006, SPH-KRN-062, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::step)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::charge_running)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::check_budget)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::dispatch)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::expire_timers)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::update_periods)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::decide)]
fn step_keeps_the_invariant_and_obeys_the_outcome_contract() {
    let mut kernel = any_kernel();
    kernel.step(any_event(kani::any::<u16>().into()));
}

/// For any kernel state that obeys the invariant and any arguments, `charge_running` keeps the
/// invariant, records the time of the event, and without a running task keeps the period use of
/// each task (SPH-KRN-052).
/// @relation(SPH-KRN-050, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::charge_running)]
#[kani::unwind(5)]
fn charge_running_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.charge_running(kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `check_budget` keeps the
/// invariant. Without a running task it finds no overrun, and keeps the wait states and the halt
/// reason.
/// @relation(SPH-KRN-051, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::check_budget)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
fn check_budget_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.check_budget();
}

/// For any kernel state that obeys the invariant and any arguments, `dispatch` keeps the invariant.
/// The boot event marks the kernel booted, masks each interrupt and keeps the device ID of the
/// event (SPH-KRN-085). The dispatch keeps the wait states and the halt reason.
/// @relation(SPH-KRN-011, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::dispatch)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::syscall)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::post)]
fn dispatch_keeps_the_invariant() {
    let mut kernel = any_kernel();
    let choice: u8 = kani::any();
    let kind = if choice == 0 {
        EventKind::Syscall {
            task: any_task_index(),
            call: any_syscall(),
        }
    } else if choice == 1 {
        EventKind::Fault {
            task: any_task_index(),
            kind: any_fault_kind(),
        }
    } else if choice == 2 {
        EventKind::Interrupt { irq: kani::any() }
    } else if choice == 3 {
        EventKind::Alarm
    } else {
        EventKind::Boot {
            device_id: kani::any(),
        }
    };
    kernel.dispatch(kind, kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `decide` keeps the invariant.
/// The outcome does not command the safe state, and runs a task exactly when a task is runnable and
/// not throttled. That task is a runnable task of the configuration, and the kernel records it as
/// running (SPH-KRN-010, SPH-KRN-053).
/// @relation(SPH-KRN-010, SPH-KRN-022, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::decide)]
#[kani::unwind(5)]
fn decide_runs_a_runnable_task() {
    let mut kernel = any_kernel();
    kernel.decide(kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `update_periods` keeps the
/// invariant, and throttles exactly the tasks of the configuration whose period use reaches their
/// period budget (SPH-KRN-053).
/// @relation(SPH-KRN-052, SPH-KRN-053, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::update_periods)]
#[kani::unwind(5)]
fn update_periods_throttles_only_tasks_at_their_period_budget() {
    let mut kernel = any_kernel();
    kernel.update_periods(kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `expire_timers` keeps the
/// invariant, keeps each runnable task runnable and does not change the stopped tasks.
/// @relation(SPH-KRN-021, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::expire_timers)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::expire_timer)]
fn expire_timers_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.expire_timers(kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `expire_timer` keeps the
/// invariant, keeps each runnable task runnable and does not change the stopped tasks.
/// @relation(SPH-KRN-021, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::expire_timer)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::post)]
fn expire_timer_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.expire_timer(any_task_index(), kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `syscall` keeps the invariant.
/// @relation(SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::syscall)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::recv)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::post_call)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::send)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::reply)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::control_call)]
fn syscall_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.syscall(any_task_index(), any_syscall());
}

/// For any kernel state that obeys the invariant and any arguments, `control_call` keeps the
/// invariant.
/// @relation(SPH-KRN-021, SPH-KRN-031, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::control_call)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::privileged_call)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::set_timer)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::unmask_irq)]
fn control_call_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.control_call(any_task_index(), any_syscall());
}

/// For any kernel state that obeys the invariant and any arguments, `set_timer` keeps the
/// invariant.
/// @relation(SPH-KRN-021, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::set_timer)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn set_timer_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.set_timer(any_task_index(), kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `unmask_irq` keeps the
/// invariant.
/// @relation(SPH-KRN-031, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::unmask_irq)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn unmask_irq_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.unmask_irq(any_task_index(), kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `complete` keeps the invariant,
/// makes the task runnable, keeps each runnable task runnable and stops no task.
/// @relation(SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::complete)]
#[kani::unwind(5)]
fn complete_makes_the_task_runnable() {
    let mut kernel = any_kernel();
    let result = SyscallReturn::Notified(kani::any());
    kernel.complete(any_task_index(), result);
}

/// For any kernel state that obeys the invariant and any arguments, `complete_receive` keeps the
/// invariant, makes the task runnable, keeps each runnable task runnable and stops no task.
/// @relation(SPH-KRN-050, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::complete_receive)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn complete_receive_makes_the_task_runnable() {
    let mut kernel = any_kernel();
    let result = SyscallReturn::Notified(kani::any());
    kernel.complete_receive(any_task_index(), result);
}

/// For any kernel state that obeys the invariant and any arguments, `recv` keeps the invariant.
/// @relation(SPH-KRN-024, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::recv)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete_receive)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::deliver_request)]
fn recv_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.recv(any_task_index(), kani::any(), kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `post_call` keeps the
/// invariant.
/// @relation(SPH-KRN-023, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::post_call)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::post)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn post_call_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.post_call(any_task_index(), any_task_index(), kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `post` keeps the invariant,
/// keeps each runnable task runnable and does not change the stopped tasks.
/// @relation(SPH-KRN-023, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::post)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete_receive)]
fn post_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.post(any_task_index(), kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `send` keeps the invariant.
/// @relation(SPH-KRN-040, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::send)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::deliver_request)]
fn send_keeps_the_invariant() {
    let mut kernel = any_kernel();
    let request = Outgoing {
        to: any_task_index(),
        op: kani::any(),
        len: kani::any(),
        reply_capacity: kani::any(),
    };
    kernel.send(any_task_index(), request);
}

/// For any kernel state that obeys the invariant and any arguments, `deliver_request` keeps the
/// invariant, makes the task runnable, keeps each runnable task runnable and stops no task.
/// @relation(SPH-KRN-040, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::deliver_request)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete_receive)]
fn deliver_request_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.deliver_request(any_task_index(), any_task_index());
}

/// For any kernel state that obeys the invariant and any arguments, `reply` keeps the invariant.
/// @relation(SPH-KRN-041, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::reply)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn reply_keeps_the_invariant() {
    let mut kernel = any_kernel();
    let to = TaskId {
        index: any_task_index(),
        generation: kani::any(),
    };
    kernel.reply(any_task_index(), to, kani::any(), kani::any());
}

/// For any kernel state that obeys the invariant and any arguments, `release_clients` keeps the
/// invariant, keeps each runnable task runnable and does not change the stopped tasks.
/// @relation(SPH-KRN-042, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::release_clients)]
#[kani::unwind(5)]
fn release_clients_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.release_clients(any_task_index());
}

/// For any kernel state that obeys the invariant and any arguments, `fault_task` keeps the
/// invariant, and either halts the kernel or leaves the task stopped and not running.
/// @relation(SPH-KRN-061, SPH-KRN-062, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::fault_task)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::stop_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::post)]
fn fault_task_stops_or_halts() {
    let mut kernel = any_kernel();
    kernel.fault_task(any_task_index(), any_fault_kind());
}

/// For any kernel state that obeys the invariant and any arguments, `stop_task` keeps the
/// invariant, leaves the task stopped and not running, and keeps each stopped task stopped.
/// @relation(SPH-KRN-061, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::stop_task)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::release_clients)]
fn stop_task_stops_the_task() {
    let mut kernel = any_kernel();
    let kind: bool = kani::any();
    let kind = if kind { Some(any_fault_kind()) } else { None };
    kernel.stop_task(any_task_index(), kind);
}

/// For any kernel state that obeys the invariant and any arguments, `supervisor_call` keeps the
/// invariant.
/// @relation(SPH-KRN-063, SPH-KRN-064, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::supervisor_call)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::restart)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn supervisor_call_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.supervisor_call(any_task_index(), any_syscall());
}

/// For any kernel state that obeys the invariant and any arguments, `privileged_call` keeps the
/// invariant.
/// @relation(SPH-KRN-080, SPH-KRN-081, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::privileged_call)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::report_fault)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::task_state)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::self_test)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::supervisor_call)]
fn privileged_call_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.privileged_call(any_task_index(), any_syscall());
}

/// For any kernel state that obeys the invariant and any arguments, `report_fault` keeps the
/// invariant.
/// @relation(SPH-KRN-080, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::report_fault)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn report_fault_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.report_fault(any_task_index(), any_task_index());
}

/// For any kernel state that obeys the invariant and any arguments, `task_state` keeps the
/// invariant.
/// @relation(SPH-KRN-081, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::task_state)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn task_state_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.task_state(any_task_index(), any_task_index());
}

/// For any kernel state that obeys the invariant and any caller, `self_test` keeps the invariant.
/// @relation(SPH-SHIM-060, SPH-KRN-070, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::self_test)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn self_test_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.self_test(any_task_index());
}

/// For any kernel state that obeys the invariant and any arguments, `restart` keeps the invariant.
/// @relation(SPH-KRN-063, SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof_for_contract(crate::kernel::Kernel::<3>::restart)]
#[kani::unwind(5)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::fault_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::stop_task)]
#[kani::stub_verified(crate::kernel::Kernel::<3>::complete)]
fn restart_keeps_the_invariant() {
    let mut kernel = any_kernel();
    kernel.restart(any_task_index(), any_task_index());
}

/// The invariant, which each contract requires, holds on some kernel state. Without this, each
/// contract proof could pass on an empty set of states.
/// @relation(SPH-PROC-014, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn the_invariant_is_satisfiable() {
    let kernel = any_kernel();
    kani::cover!(super::invariant::holds(&kernel), "the invariant holds");
}
