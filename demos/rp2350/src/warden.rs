// @relation(DEMO-RP2350-007, SPH-MC-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `warden` of the RP2350 demonstration: the supervisor of core 1, with the restart policy of
//! the tasks of core 1 (SPH-MC-004, DEMO-RP2350-007).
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
    include!(concat!(env!("OUT_DIR"), "/start_warden.rs"));

    use hs_sophron_supervisor::Policy;
    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The supervisor loop of the library, with the policy of the tasks of core 1.
    pub struct Warden;

    impl Task for Warden {
        type Handles = hs_sophron_task_rt::TaskHandles<WardenHandles, WardenPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            timer: Timer<S>,
            _handles: hs_sophron_task_rt::TaskHandles<WardenHandles, WardenPeripherals>,
        ) {
            let policy = Policy::from_declarations(
                core1::ids::FAULT_BITS,
                core1::ids::TASK_COUNT,
                &core1::ids::RESTART_TIMES,
                &core1::ids::RESTART_WINDOWS_S,
            );
            hs_sophron_supervisor::run(sys, timer, &policy)
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
