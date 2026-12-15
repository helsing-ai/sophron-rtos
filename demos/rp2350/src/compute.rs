// @relation(DEMO-RP2350-007, SPH-MC-011, SPH-MC-013, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `compute` of the RP2350 demonstration, on core 1 (DEMO-RP2350-007): in each period it pushes
//! the next entry into the `results` ring in SRAM8, and rings the doorbell of core 0. An entry holds a
//! sequence number in its low half and the complement of the sequence number in its high half, so
//! that the server on core 0 can check each entry it reads.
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
    include!(concat!(env!("OUT_DIR"), "/start_compute.rs"));

    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The period of the entries in microseconds.
    const PERIOD_US: u64 = 100_000;
    /// DOORBELL_OUT_SET at the start of the window of the doorbell registers.
    const DOORBELL_OUT_SET: u32 = 0x00;
    /// The doorbell bit that the compute task rings.
    const RESULT_BELL: u32 = 1;

    /// Gives the entry of sequence number `sequence`.
    fn entry(sequence: u16) -> u32 {
        (u32::from(!sequence) << 16) | u32::from(sequence)
    }

    pub struct Compute;

    impl Task for Compute {
        type Handles = hs_sophron_task_rt::TaskHandles<ComputeHandles, ComputePeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ComputeHandles, ComputePeripherals>,
        ) {
            let mut ring = handles.cells.results_writer;
            let mut bell = handles.peripherals.bell_to_core0;
            let mut sequence: u16 = 0;
            let mut next = sys.now_us();
            // HA-ALLOW(HA-BOUNDED-LOOP): the task produces for as long as the system runs.
            loop {
                ring.push(&entry(sequence));
                bell.write(DOORBELL_OUT_SET, RESULT_BELL);
                sequence = sequence.wrapping_add(1);
                next = next.saturating_add(PERIOD_US);
                timer.arm(next);
                let _ = sys.recv(timer.bit(), false);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
