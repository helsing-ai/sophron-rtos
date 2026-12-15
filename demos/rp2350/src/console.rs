// @relation(DEMO-RP2350-002, DEMO-S32K3-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `console`: it serves writes to the other tasks into an RTT up-buffer in its own data region
//! (SPH-LIB-RTT-001). A debugger reads the buffer through the debug port; the memory protection unit
//! does not filter the access port of the debugger. The task owns no peripheral and holds no address
//! of the board, so the RP2350 and the S32K3 demonstrations build it from this one source.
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
    include!(concat!(env!("OUT_DIR"), "/start_console.rs"));

    use hs_sophron_task::{Start, Sys, Task, Timer};

    pub struct Console;

    impl Task for Console {
        type Handles = hs_sophron_task_rt::TaskHandles<ConsoleHandles, ConsolePeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            _handles: hs_sophron_task_rt::TaskHandles<ConsoleHandles, ConsolePeripherals>,
        ) {
            // The entry runs one time for each start, so the first take gives the writer.
            let Some(mut rtt) = hs_sophron_rtt::take() else {
                return;
            };
            let _ =
                embedded_io::Write::write_all(&mut rtt, b"console: RTT up-buffer in task data\n");
            hs_sophron_io::serve_writes(sys, &mut rtt)
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
