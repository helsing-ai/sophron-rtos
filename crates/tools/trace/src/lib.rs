// @relation(SPH-DBG-001, SPH-DBG-012, SPH-DBG-020, SPH-DBG-021, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Converts the scheduler trace of a run to the Chrome JSON trace event format, which the Perfetto
//! user interface opens (SPH-DBG-020).
//!
//! Each task is a thread of one process, named with its name in the image table, and the idle
//! context is one more thread. A run interval is a complete event (`X`). A fault, a restart, an
//! interrupt and a diagnostic log event are instant events (`i`). A send or a post that makes its
//! receiver run is a flow (`s` and `f`) from the sender to the receiver (SPH-DBG-021).
//!
//! The tool presents a trace, and no output of it goes into an image.

use hs_sophron_host::{LogRecord, RunReport, System, TraceKind, TraceRecord};
use hs_sophron_kernel::EventKind;
use hs_sophron_table::Table;
use hs_sophron_task::{Syscall, TaskIndex};
use std::fmt::Write as _;

/// The thread identifier of the idle context. Task identifiers are the task indices.
pub const IDLE_TID: u8 = 32;
/// The process identifier of the system.
const PID: u8 = 1;

/// The image table did not parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableError;

impl std::fmt::Display for TableError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the image table does not parse")
    }
}

impl std::error::Error for TableError {}

/// Gives the trace of a run as a Chrome JSON trace. `table` is the image table of the system, and
/// gives the task names.
///
/// # Errors
///
/// Refuses an image table that does not parse.
pub fn perfetto_json(
    table: &[u8],
    trace: &[TraceRecord],
    logs: &[LogRecord],
) -> Result<String, TableError> {
    let parsed = Table::parse(table).map_err(|_| TableError)?;
    let mut events = Vec::new();
    for index in 0..parsed.header().task_count {
        let name = parsed.task(index).map(|task| task.name).unwrap_or_default();
        events.push(thread_name(index, &task_name(&name, index)));
    }
    events.push(thread_name(IDLE_TID, "idle"));
    write_slices(trace, &mut events);
    write_instants(trace, &mut events);
    write_flows(trace, &mut events);
    for log in logs {
        events.push(format!(
            r#"{{"ph":"i","s":"t","pid":{PID},"tid":{},"ts":{},"name":{},"args":{{"value":{}}}}}"#,
            log.task,
            log.time_us,
            quoted(log.label),
            log.value
        ));
    }
    Ok(format!(
        "{{\"traceEvents\":[\n{}\n]}}\n",
        events.join(",\n")
    ))
}

/// Gives the path that a `--trace <file>` argument names, or `None`.
pub fn trace_path(arguments: &[String]) -> Option<std::path::PathBuf> {
    let position = arguments
        .iter()
        .position(|argument| argument == "--trace")?;
    arguments.get(position + 1).map(std::path::PathBuf::from)
}

/// Requests a trace from `system` when `path` is given.
pub fn request(system: System, path: Option<&std::path::Path>) -> System {
    if path.is_none() {
        return system;
    }
    system.with_trace()
}

/// Writes the trace of `report` to `path` as a Chrome JSON trace, when `path` is given.
///
/// # Errors
///
/// Gives the error of the image table or of the file.
pub fn write(
    path: Option<&std::path::Path>,
    table: &[u8],
    report: &RunReport,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(path) = path else {
        return Ok(());
    };
    let json = perfetto_json(table, &report.trace, &report.logs)?;
    std::fs::write(path, json)?;
    Ok(())
}

fn thread_name(tid: u8, name: &str) -> String {
    format!(
        r#"{{"ph":"M","name":"thread_name","pid":{PID},"tid":{tid},"args":{{"name":{}}}}}"#,
        quoted(name)
    )
}

/// Gives the name of a task from its name field, or its index when the field is empty or not text.
fn task_name(field: &[u8], index: u8) -> String {
    let len = field
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(field.len());
    match std::str::from_utf8(field.get(..len).unwrap_or_default()) {
        Ok(text) if !text.is_empty() => String::from(text),
        _ => format!("task-{index}"),
    }
}

/// Gives a JSON string literal.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            control if u32::from(control) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn tid(run: Option<TaskIndex>) -> u8 {
    run.map_or(IDLE_TID, |task| task.0)
}

/// Gives the time and the selected context of each step, in order.
fn steps(trace: &[TraceRecord]) -> impl Iterator<Item = (u64, EventKind, Option<TaskIndex>)> + '_ {
    trace.iter().filter_map(|record| match record.kind {
        TraceKind::Step { event, run } => Some((record.time_us, event, run)),
        TraceKind::Reset { .. } | TraceKind::Fault { .. } => None,
    })
}

/// Writes one complete event for each interval in which one context runs. The last interval ends
/// at the time of the last record.
fn write_slices(trace: &[TraceRecord], events: &mut Vec<String>) {
    let mut open: Option<(u8, u64)> = None;
    for (time_us, _, run) in steps(trace) {
        let context = tid(run);
        if let Some((current, start)) = open {
            if current == context {
                continue;
            }
            events.push(slice(current, start, time_us));
        }
        open = Some((context, time_us));
    }
    let end = trace.last().map_or(0, |record| record.time_us);
    if let Some((current, start)) = open {
        if end > start {
            events.push(slice(current, start, end));
        }
    }
}

fn slice(tid: u8, start: u64, end: u64) -> String {
    let name = if tid == IDLE_TID { "idle" } else { "run" };
    format!(
        r#"{{"ph":"X","pid":{PID},"tid":{tid},"ts":{start},"dur":{},"name":"{name}"}}"#,
        end.saturating_sub(start)
    )
}

fn instant(tid: u8, time_us: u64, name: &str) -> String {
    format!(
        r#"{{"ph":"i","s":"t","pid":{PID},"tid":{tid},"ts":{time_us},"name":{}}}"#,
        quoted(name)
    )
}

/// Writes an instant event for each fault, each restart, and each interrupt, on the track of the
/// context that the interrupt interrupted.
fn write_instants(trace: &[TraceRecord], events: &mut Vec<String>) {
    let mut running: Option<TaskIndex> = None;
    for record in trace {
        match record.kind {
            TraceKind::Fault { task, kind } => {
                events.push(instant(task.0, record.time_us, &format!("fault: {kind:?}")));
            }
            TraceKind::Reset { task } => events.push(instant(task.0, record.time_us, "restart")),
            TraceKind::Step { event, run } => {
                if let EventKind::Interrupt { irq } = event {
                    events.push(instant(tid(running), record.time_us, &format!("irq {irq}")));
                }
                running = run;
            }
        }
    }
}

/// Writes a flow from each send or post to its receiver, when the step makes the receiver run.
fn write_flows(trace: &[TraceRecord], events: &mut Vec<String>) {
    let mut id: u32 = 0;
    for (time_us, event, run) in steps(trace) {
        let EventKind::Syscall { task, call } = event else {
            continue;
        };
        let (Syscall::Send { to, .. } | Syscall::Post { to, .. }) = call else {
            continue;
        };
        if run != Some(to) {
            continue;
        }
        id += 1;
        events.push(format!(
            r#"{{"ph":"s","pid":{PID},"tid":{},"ts":{time_us},"id":{id},"name":"wake","cat":"ipc"}}"#,
            task.0
        ));
        events.push(format!(
            r#"{{"ph":"f","bp":"e","pid":{PID},"tid":{},"ts":{time_us},"id":{id},"name":"wake","cat":"ipc"}}"#,
            to.0
        ));
    }
}
