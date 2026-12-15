// @relation(DEMO-QEMU-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `server` of the QEMU scenario system (DEMO-QEMU-006): in each round it takes the queued
//! request of each client and replies with 128 bytes. In the fault round it writes outside its
//! regions when it takes the first request, so each client waits for it when it faults.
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
    include!(concat!(env!("OUT_DIR"), "/start_server.rs"));
    include!("common.rs");

    use hs_sophron_task::{Received, Start, Sys, Task, Timer};

    /// The reset vector of each board. No task region starts below it, so the memory protection unit
    /// refuses a write there.
    const OUTSIDE_EACH_TASK: usize = 0x4;

    pub struct Server;

    impl Task for Server {
        type Handles = hs_sophron_task_rt::TaskHandles<ServerHandles, ServerPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            _handles: hs_sophron_task_rt::TaskHandles<ServerHandles, ServerPeripherals>,
        ) {
            use_fpu();
            let clients = u32::from(ids::TASK_COUNT).saturating_sub(2);
            // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive.
            loop {
                let round = wait_for_round(sys, &mut timer, SERVER_US);
                serve_round(sys, round, clients);
            }
        }
    }

    /// Serves the queued request of each client.
    fn serve_round<S: Sys>(sys: &S, round: u64, clients: u32) {
        for _ in 0..clients {
            serve_one(sys, round);
        }
    }

    /// Takes one queued request and replies with 128 bytes. In the fault round the task writes
    /// outside its regions first, with each client waiting for it.
    fn serve_one<S: Sys>(sys: &S, round: u64) {
        let Received::Request(request) = sys.recv(0, true) else {
            return;
        };
        if round == FAULT_ROUND {
            write_outside();
        }
        let _ = sys.reply(request.sender, 0, &REQUEST);
    }

    fn write_outside() {
        let target: *mut u32 = core::ptr::with_exposed_provenance_mut(OUTSIDE_EACH_TASK);
        // SAFETY: none; the write is the fault of the scenario. The memory protection unit refuses
        // it, so it never reaches the memory.
        unsafe { target.write_volatile(0) }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
