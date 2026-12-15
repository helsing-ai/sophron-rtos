// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `supervisor` of the QEMU demonstration system: the restart policy of the manifest. It also
//! writes the number of restarts of the `faults` task into the `restarts` cell, so that the task
//! knows which fault comes next.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    #[allow(
        dead_code,
        reason = "the declarations of the whole system; each task uses part"
    )]
    mod declarations {
        include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
    }
    use declarations::*;
    include!(concat!(env!("OUT_DIR"), "/start_supervisor.rs"));

    #[cfg(not(feature = "safety-fault"))]
    use hs_sophron_supervisor::{History, Policy, deadline_us, decide, seconds_now};
    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The supervisor of the system.
    pub struct Supervisor;

    impl Task for Supervisor {
        type Handles = hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>,
        ) {
            run_supervisor(sys, start, timer, handles)
        }
    }

    /// With the `safety-fault` feature, the supervisor, a safety task, faults at its start with
    /// the panic system call, as a panic of the task does, and the kernel commands the safe state
    /// (SPH-CHIP-MPS2-002, SPH-CHIP-AN524-002).
    #[cfg(feature = "safety-fault")]
    fn run_supervisor<S: Sys>(
        _sys: &S,
        _start: Start,
        _timer: Timer<S>,
        _handles: hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>,
    ) {
        hs_sophron_task_rt::abort()
    }

    /// The restart loop of `hs_sophron_supervisor::run`, with the decision of the same `decide`,
    /// and the restart count of the `faults` task published after each decision.
    #[cfg(not(feature = "safety-fault"))]
    fn run_supervisor<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        mut handles: hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>,
    ) {
        let policy = Policy::from_declarations(
            ids::FAULT_BITS,
            ids::TASK_COUNT,
            &ids::RESTART_TIMES,
            &ids::RESTART_WINDOWS_S,
        );
        let mut history = History::EMPTY;
        // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive for a fault report or the timer.
        loop {
            let _ = sys.recv(policy.fault_bits | timer.bit(), false);
            let record = sys.faults();
            let decision = decide(&record, &history, &policy, seconds_now(sys));
            history = decision.history;
            handles
                .cells
                .restarts_writer
                .publish(&history.total(ids::FAULTS));
            restart_each(sys, policy.task_count, decision.restart);
            if let Some(next) = decision.next {
                timer.arm(deadline_us(next));
            }
        }
    }

    /// Restarts each task whose bit is in `restart`.
    #[cfg(not(feature = "safety-fault"))]
    fn restart_each<S: Sys>(sys: &S, task_count: u8, restart: u32) {
        for index in 0..task_count {
            let task = hs_sophron_task::TaskIndex(index);
            if restart & task.bit() != 0 {
                sys.restart(task);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
