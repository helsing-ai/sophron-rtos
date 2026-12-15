// @relation(SPH-STK-043, SPH-HOST-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron demonstration system on the host port.
//!
//! `sophron-demo [seconds] [--safety-fault] [--trace <file>]` runs the system for the given time and
//! prints a summary from the diagnostic log. With `--safety-fault`, the monitor faults after 500 ms,
//! and the run ends in the safe state. With `--trace`, it writes the scheduler trace as a Chrome
//! JSON trace for the Perfetto user interface (SPH-DBG-020).
#![allow(
    missing_docs,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "Baseline profile demonstration; generated code has its own documentation"
)]

/// The host start code that the build tool generates from `manifest.toml`: the image table, the
/// cells, the handle constructors and the host entries. The tasks are in the `no_std` library.
#[allow(dead_code, reason = "generated declarations for the whole manifest")]
mod generated {
    use hs_sophron_demo_tasks::declarations::*;
    use hs_sophron_demo_tasks::tasks;
    include!(concat!(env!("OUT_DIR"), "/host_start.rs"));
}
mod report;

use hs_sophron_demo_tasks::tasks;
use hs_sophron_host::{RunEnd, System, SystemHandle};
use std::process::ExitCode;
use std::time::Duration;

/// Raises interrupt 5 every 50 ms from a thread that is not a task thread (SPH-HOST-007).
fn spawn_irq_injector(handle: SystemHandle) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while !handle.ended() {
            std::thread::sleep(Duration::from_millis(50));
            handle.raise_irq(5);
        }
    })
}

fn on_safe_state(reason: hs_sophron_kernel::HaltReason) {
    eprintln!("SAFE STATE commanded: {reason:?}");
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let seconds = arguments
        .iter()
        .find_map(|argument| argument.parse::<u64>().ok())
        .unwrap_or(3);
    let safety_fault = arguments
        .iter()
        .any(|argument| argument == "--safety-fault");
    let trace = hs_sophron_trace::trace_path(&arguments);
    tasks::configure(safety_fault);
    let system = System::new(&generated::SOPHRON_TABLE, generated::host_entries())
        .on_safe_state(on_safe_state);
    let system = hs_sophron_trace::request(system, trace.as_deref());
    let injector = spawn_irq_injector(system.handle());
    let report = system.run_for(Duration::from_secs(seconds));
    injector.join().expect("the injector ends");
    report::print(&report);
    hs_sophron_trace::write(trace.as_deref(), &generated::SOPHRON_TABLE, &report)
        .expect("write the trace");
    if let RunEnd::SafeState(_) = report.end {
        return ExitCode::from(3);
    }
    ExitCode::SUCCESS
}
