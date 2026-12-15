// @relation(DEMO-QEMU-007, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `record` of the QEMU demonstration system: it owns the read-only task memory area
//! `product_record` of the board (SPH-PORT-111). It reads the area, then writes it. The region of
//! the area gives no write access, so the memory protection unit refuses the write and the task
//! faults (DEMO-QEMU-007). The manifest states no restart, so the task runs one time.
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
    include!(concat!(env!("OUT_DIR"), "/start_record.rs"));

    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{Start, Sys, Task, Timer};

    pub struct Record;

    impl Task for Record {
        type Handles = hs_sophron_task_rt::TaskHandles<RecordHandles, RecordPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<RecordHandles, RecordPeripherals>,
        ) {
            let mut record = handles.peripherals.product_record;
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            let _ = console.write_all(b"record: read the product record\n");
            let word = core::hint::black_box(record.read(0));
            let _ = console.write_all(b"record: write the product record\n");
            record.write(0, !word);
            // The check recipe fails when this line comes: the write did not fault the task.
            let _ = console.write_all(b"record: the write did not fault\n");
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
