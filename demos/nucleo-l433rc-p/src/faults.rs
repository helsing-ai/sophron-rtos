// @relation(DEMO-NUCLEO-L4-001, DEMO-NUCLEO-L4-002, DEMO-NUCLEO-L4-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `faults` of the NUCLEO-L433RC-P demonstration: in each start it writes a start line, waits
//! 1 s on the clock, and writes outside its regions, which the memory protection unit refuses. The
//! supervisor restarts it. Each restart follows a wait on the alarm after the kernel idled, so the
//! restarts on the console show that the alarm fires after the idle context waited in WFI
//! (DEMO-NUCLEO-L4-005).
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
    include!(concat!(env!("OUT_DIR"), "/start_faults.rs"));

    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The wait before the fault.
    const WAIT_US: u32 = 1_000_000;
    /// The reset vector of the board. No task region starts below 0x08010000, and the default memory
    /// map is disabled for unprivileged code, so the memory protection unit refuses a write there.
    const OUTSIDE_EACH_TASK: usize = 0x4;

    pub struct Faults;

    impl Task for Faults {
        type Handles = hs_sophron_task_rt::TaskHandles<FaultsHandles, FaultsPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            _handles: hs_sophron_task_rt::TaskHandles<FaultsHandles, FaultsPeripherals>,
        ) {
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            let _ = console.write_all(b"faults: start, a write outside the regions after 1 s\n");
            timer.delay_us(WAIT_US);
            write_outside();
        }
    }

    fn write_outside() {
        let target: *mut u32 = core::ptr::with_exposed_provenance_mut(OUTSIDE_EACH_TASK);
        // SAFETY: none; the write is the fault under test. The memory protection unit refuses it, so
        // it never reaches the memory.
        unsafe { target.write_volatile(0xDEAD_BEEF) }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
