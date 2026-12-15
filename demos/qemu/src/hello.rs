// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `hello` of the QEMU demonstration system: it reads the time through a system call, writes
//! two lines through the console task, and ends, which the supervisor answers with a restart.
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
    include!(concat!(env!("OUT_DIR"), "/start_hello.rs"));

    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// Writes through the console task. The task holds no address of the board, so its executable
    /// is the same on each board of the family (SPH-STK-046, SPH-PORT-032).
    ///
    /// @relation(SPH-STK-046, scope=function)
    pub struct Hello;

    impl Task for Hello {
        type Handles = hs_sophron_task_rt::TaskHandles<HelloHandles, HelloPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            _handles: hs_sophron_task_rt::TaskHandles<HelloHandles, HelloPeripherals>,
        ) {
            let now = sys.now_us();
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            let _ = console.write_all(b"hello: unprivileged task, no board address\n");
            if now < 1_000_000 {
                let _ = console.write_all(b"hello: the time call returned\n");
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
