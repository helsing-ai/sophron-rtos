// @relation(DEMO-QEMU-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `supervisor` of the QEMU scenario system (DEMO-QEMU-006): it restarts each task that faults,
//! restarts `server` while each client waits for it, reports a fault of `filler10`, makes each
//! system call that only it can make, and ends the run with the safe state.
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
    include!("common.rs");

    use hs_sophron_task::{Received, Start, Sys, Task, TaskIndex, Timer};

    pub struct Supervisor;

    impl Task for Supervisor {
        type Handles = hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            mut handles: hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>,
        ) {
            use_fpu();
            timer.arm(next_round(sys.now_us()).saturating_add(SUPERVISOR_US));
            // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive.
            loop {
                let received = sys.recv(timer.bit() | ids::FAULT_BITS, false);
                one_event(sys, &mut timer, &mut handles, received);
            }
        }
    }

    /// Restarts each task that faulted, and does the work of a round when the timer posts its bit.
    fn one_event<S: Sys>(
        sys: &S,
        timer: &mut Timer<S>,
        handles: &mut hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>,
        received: Received,
    ) {
        let Received::Notified(bits) = received else {
            return;
        };
        if bits & ids::FAULT_BITS != 0 {
            restart_faulted(sys);
        }
        if bits & timer.bit() == 0 {
            return;
        }
        let round = round_of(sys.now_us());
        if round >= LAST_ROUND {
            hs_sophron_task_rt::abort();
        }
        handles
            .cells
            .phase_writer
            .publish(&u32::try_from(round).unwrap_or(0));
        sys.post(ids::POKED, SUPERVISOR_BIT);
        let _ = sys.device_id();
        let _ = sys.task_state(ids::SERVER);
        if round == RESTART_ROUND {
            sys.restart(ids::SERVER);
        }
        if round == FAULT_ROUND {
            sys.report_fault(ids::FILLER10);
        }
        timer.disarm();
        timer.arm(next_round(sys.now_us()).saturating_add(SUPERVISOR_US));
    }

    /// Restarts each task of the fault record.
    fn restart_faulted<S: Sys>(sys: &S) {
        let record = sys.faults();
        for (index, fault) in record.faults.iter().enumerate() {
            let Ok(index) = u8::try_from(index) else {
                continue;
            };
            if fault.is_some() {
                sys.restart(TaskIndex(index));
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
