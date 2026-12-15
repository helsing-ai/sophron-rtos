// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `faults` of the QEMU demonstration system: it commits one fault in each start, so that the
//! check recipe sees each kind of task fault on the target (SPH-ARCH-V7M-004, SPH-ARCH-V7M-005, SPH-ARCH-V7M-008,
//! SPH-KRN-051). The supervisor writes the number of restarts of the task into the `restarts` cell,
//! which tells the task which fault comes next. The faults in order:
//!
//! 0. a write outside the regions of the task: a memory access fault;
//! 1. a push below the base of its stack: a memory access fault on ARMv7-M, where the stack is at
//!    the base of the data region, and a stack limit fault on ARMv8-M;
//! 2. a loop that uses more than its budget: a budget overrun;
//! 3. an undefined instruction: an illegal instruction fault.
//!
//! In its fifth start it writes that it is done, and waits.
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

    pub struct Faults;

    impl Task for Faults {
        type Handles = hs_sophron_task_rt::TaskHandles<FaultsHandles, FaultsPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<FaultsHandles, FaultsPeripherals>,
        ) {
            let restarts = handles
                .cells
                .restarts_reader
                .read()
                .map_or(0, |(count, _)| count);
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            if restarts == 0 {
                let _ = console.write_all(b"faults: write outside the regions\n");
                write_outside();
            }
            if restarts == 1 {
                let _ = console.write_all(b"faults: push below the stack\n");
                overflow_stack(0);
            }
            if restarts == 2 {
                let _ = console.write_all(b"faults: run past the budget\n");
                spin();
            }
            if restarts == 3 {
                let _ = console.write_all(b"faults: undefined instruction\n");
                undefined();
            }
            let _ = console.write_all(b"faults: done\n");
            // HA-ALLOW(HA-BOUNDED-LOOP): the task waits for ever after the last case.
            loop {
                let _ = sys.recv(0, false);
            }
        }
    }

    /// The reset vector of each board. No task region of any family starts below 0x40000, and the
    /// default memory map is disabled for unprivileged code, so the memory protection unit refuses a
    /// write there on each board.
    const OUTSIDE_EACH_TASK: usize = 0x4;

    fn write_outside() {
        let target: *mut u32 = core::ptr::with_exposed_provenance_mut(OUTSIDE_EACH_TASK);
        // SAFETY: none; the write is the fault under test. The memory protection unit refuses it, so
        // it never reaches the memory.
        unsafe { target.write_volatile(0xDEAD_BEEF) }
    }

    /// Recurses with a frame that the compiler cannot remove, until the stack overflows.
    #[inline(never)]
    #[allow(
        unconditional_recursion,
        reason = "the recursion is the fault under test: it ends at the stack fault"
    )]
    fn overflow_stack(depth: u32) -> u32 {
        let frame = core::hint::black_box([depth; 32]);
        overflow_stack(depth.wrapping_add(1)).wrapping_add(frame[0])
    }

    /// Never ends: the alarm at the end of the budget preempts it, and the kernel core faults the
    /// task for the overrun.
    fn spin() {
        // HA-ALLOW(HA-BOUNDED-LOOP): the loop is the fault under test.
        loop {
            core::hint::spin_loop();
        }
    }

    fn undefined() {
        // SAFETY: none; the permanently undefined instruction is the fault under test.
        unsafe { core::arch::asm!("udf #0", options(noreturn)) }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
