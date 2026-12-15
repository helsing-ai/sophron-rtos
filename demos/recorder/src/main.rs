// @relation(DEMO-HOST-005, DEMO-HOST-007, SPH-STK-043, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron recorder demonstration on the host port (DEMO-HOST-005).
//!
//! `sophron-recorder [--trace <file>]` creates an encrypted volume in `build/recorder-volume.img`,
//! runs the system for four seconds, in which the recorder closes its recording, and prints the
//! account of the run. With
//! `--trace`, it writes the scheduler trace as a Chrome JSON trace for the Perfetto user interface
//! (DEMO-HOST-007).
#![allow(
    missing_docs,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "Baseline profile demonstration; generated code has its own documentation"
)]

/// The host start code that the build tool generates from `manifest.toml`: the image table, the
/// cells, the handle constructors and the host entries. The tasks are in the `no_std` library,
/// except the block driver task, which owns the host volume.
#[allow(dead_code, reason = "generated declarations for the whole manifest")]
mod generated {
    use crate::storage;
    use hs_sophron_demo_recorder_tasks::declarations::*;
    use hs_sophron_demo_recorder_tasks::{tasks, types};
    include!(concat!(env!("OUT_DIR"), "/host_start.rs"));
}
mod storage;
#[cfg(test)]
mod tests;

use hs_sophron_host::{RunReport, System};
use std::process::ExitCode;
use std::time::Duration;

/// The length of a run: the sensor publishes for two seconds, and the recorder closes the recording
/// at its next drain.
const RUN_TIME: Duration = Duration::from_secs(4);

/// Gives the value of the last log record with `label`.
pub fn logged(report: &RunReport, label: &str) -> Option<i64> {
    report
        .logs
        .iter()
        .rev()
        .find(|record| record.label == label)
        .map(|record| record.value)
}

/// Runs the system on a new volume for [`RUN_TIME`].
pub fn run(trace: bool) -> RunReport {
    let path = std::path::Path::new(storage::VOLUME_PATH);
    std::fs::create_dir_all(path.parent().expect("a directory")).expect("create build/");
    let _ = std::fs::remove_file(path);
    let system = System::new(&generated::SOPHRON_TABLE, generated::host_entries());
    let system = if trace { system.with_trace() } else { system };
    system.run_for(RUN_TIME)
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let trace = hs_sophron_trace::trace_path(&arguments);
    let report = run(trace.is_some());
    hs_sophron_trace::write(trace.as_deref(), &generated::SOPHRON_TABLE, &report)
        .expect("write the trace");
    println!("run ended: {:?}", report.end);
    for label in [
        "sensor_published",
        "recorder_formatted",
        "recorder_recorded",
        "recorder_dropped",
        "recorder_closed",
    ] {
        println!(
            "{label:<22} {}",
            logged(&report, label).map_or(String::from("-"), |value| value.to_string())
        );
    }
    if logged(&report, "recorder_closed") != Some(1) {
        println!("the recorder did not close its recording");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
