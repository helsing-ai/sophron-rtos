// @relation(DEMO-U5-IOT-001, DEMO-U5-IOT-007, SPH-SUP-030, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `health` of the B-U585I-IOT02A demonstration: the health task of `hs-sophron-health`, with
//! the policy of each task from the manifest. It takes the health report of the sensor task, makes
//! a failure of it a fault, and publishes the health record to the console task (SPH-SUP-030,
//! DEMO-U5-IOT-007).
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
    include!(concat!(env!("OUT_DIR"), "/start_health.rs"));

    use hs_sophron_health::{Policies, run};
    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The policy of each task, from the manifest (SPH-BLD-050).
    const POLICIES: Policies =
        Policies::from_declarations(ids::HEALTH_FAULT_TASKS, ids::HEALTH_RECORD_TASKS);

    pub struct HealthTask;

    impl Task for HealthTask {
        type Handles = hs_sophron_task_rt::TaskHandles<HealthHandles, HealthPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<HealthHandles, HealthPeripherals>,
        ) {
            let mut cells = handles.cells;
            run(sys, &POLICIES, &mut cells.health_record_writer)
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
