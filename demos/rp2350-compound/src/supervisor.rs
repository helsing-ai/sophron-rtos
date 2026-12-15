// @relation(DEMO-RP2350-008, SPH-KRN-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `supervisor` of the compound demonstration, on core 0: the restart policy of the manifest,
//! and the restart of a QM task on the request of the command server (DEMO-RP2350-008). The kernel
//! restarts only on a call of the supervisor (SPH-KRN-063). The supervisor accepts a request only
//! from the server, and only for a QM task, so a forged command of core 1 that passed the check of
//! the server still cannot restart a safety task.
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

    use hs_sophron_supervisor::{History, Policy, deadline_us, decide, seconds_now};
    use hs_sophron_task::{Incoming, Received, Start, Sys, Task, TaskIndex, Timer};

    /// The operation of a restart request, and its payload: the task index.
    const OP_RESTART: u16 = 1;
    const CODE_DONE: u16 = 0;
    const CODE_REFUSED: u16 = 1;

    /// Restarts the task of a request from the server when it is a QM task, and replies.
    fn serve<S: Sys>(sys: &S, request: &Incoming) {
        let from_server = request.sender.index == ids::SERVER;
        let task = request
            .payload
            .as_slice()
            .and_then(|bytes| bytes.first().copied());
        let qm = task
            .is_some_and(|task| task < ids::TASK_COUNT && ids::SAFETY_TASKS & (1_u32 << task) == 0);
        let code = if from_server && request.op == OP_RESTART && qm {
            sys.restart(TaskIndex(task.unwrap_or(0)));
            CODE_DONE
        } else {
            CODE_REFUSED
        };
        let _ = sys.reply(request.sender, code, &[]);
    }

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

    /// The body of [`Supervisor`].
    fn run_supervisor<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        _handles: hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>,
    ) {
        let policy = Policy::from_declarations(
            ids::FAULT_BITS,
            ids::TASK_COUNT,
            &ids::RESTART_TIMES,
            &ids::RESTART_WINDOWS_S,
        );
        let mut history = History::EMPTY;
        // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits for a fault report, the timer or a request.
        loop {
            let received = sys.recv(policy.fault_bits | timer.bit(), true);
            if let Received::Request(request) = received {
                serve(sys, &request);
                continue;
            }
            let record = sys.faults();
            let decision = decide(&record, &history, &policy, seconds_now(sys));
            history = decision.history;
            restart_each(sys, policy.task_count, decision.restart);
            if let Some(next) = decision.next {
                timer.arm(deadline_us(next));
            }
        }
    }

    /// Restarts each task whose bit is in `restart`.
    fn restart_each<S: Sys>(sys: &S, task_count: u8, restart: u32) {
        for index in 0..task_count {
            let task = TaskIndex(index);
            if restart & task.bit() != 0 {
                sys.restart(task);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
