// @relation(DEMO-NUCLEO-H7-014, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `supervisor` of the CAN self-test system of the NUCLEO-H753ZI: the restart policy of the
//! manifest, through the supervisor library.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    #[allow(dead_code, reason = "the declarations of the whole system")]
    mod declarations {
        include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
    }
    use declarations::*;
    include!(concat!(env!("OUT_DIR"), "/start_supervisor.rs"));

    use hs_sophron_supervisor::Policy;
    use hs_sophron_task::{Start, Sys, Task, Timer};

    pub struct Supervisor;

    impl Task for Supervisor {
        type Handles = hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            timer: Timer<S>,
            _handles: hs_sophron_task_rt::TaskHandles<SupervisorHandles, SupervisorPeripherals>,
        ) {
            let policy = Policy::from_declarations(
                ids::FAULT_BITS,
                ids::TASK_COUNT,
                &ids::RESTART_TIMES,
                &ids::RESTART_WINDOWS_S,
            );
            hs_sophron_supervisor::run(sys, timer, &policy)
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
