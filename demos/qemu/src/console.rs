// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `console` of the QEMU demonstration system: it owns UART0 and serves writes to the other
//! tasks (SPH-PORT-031). The base address of UART0 comes from the board declaration, through the
//! generated start code.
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

    use hs_sophron_cmsdk_uart::Uart;
    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The baud divisor: the 25 MHz peripheral clock of the MPS2 machines at 115 200 baud.
    const DIVISOR: u32 = 217;

    pub struct Console;

    impl Task for Console {
        type Handles = hs_sophron_task_rt::TaskHandles<ConsoleHandles, ConsolePeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ConsoleHandles, ConsolePeripherals>,
        ) {
            let mut uart = Uart::start(handles.peripherals.uart0, DIVISOR);
            hs_sophron_io::serve_writes(sys, &mut uart)
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
