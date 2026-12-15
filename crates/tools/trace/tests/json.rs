// @relation(SPH-DBG-020, SPH-DBG-021, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the conversion of a scheduler trace to the Chrome JSON trace format.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_host::{LogRecord, TraceKind, TraceRecord};
use hs_sophron_kernel::EventKind;
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{FaultKind, Syscall, TaskIndex};
use hs_sophron_trace::{IDLE_TID, perfetto_json};
use serde_json::Value;

fn named(name: &str, band: Band, priority: u8) -> TaskEntry {
    let mut field = [0u8; 16];
    field[..name.len()].copy_from_slice(name.as_bytes());
    TaskEntry {
        name: field,
        band,
        priority,
        first_region: 0,
        region_count: 0,
        restart_times: 1,
        restart_window_s: 0,
        budget_us: 1_000,
        stack_bytes: 4096,
        send_mask: 0,
        post_mask: 0,
        period_us: 1_000_000,
        period_budget_us: 1_000_000,
        grants: 0,
    }
}

fn table() -> Vec<u8> {
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 0,
        mpu_flags: 0,
        supervisor: 0,
        fault_bits: 1 << 31,
        debug_image: false,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let tasks = [
        named("supervisor", Band::Safety, 0),
        named("sensor", Band::Safety, 1),
        named("client \"q\"", Band::Qm, 2),
    ];
    let mut buffer = vec![0u8; 4096];
    let len = encode(&header, &tasks, &[], &[], &mut buffer).expect("table encodes");
    buffer.truncate(len);
    buffer
}

fn step(time_us: u64, event: EventKind, run: Option<u8>) -> TraceRecord {
    TraceRecord {
        time_us,
        kind: TraceKind::Step {
            event,
            run: run.map(TaskIndex),
        },
    }
}

/// A run: boot into the client, the client sends to the sensor, the sensor replies, the client
/// overruns and restarts, and an interrupt arrives while the system idles.
fn trace() -> Vec<TraceRecord> {
    let send = Syscall::Send {
        to: TaskIndex(1),
        op: 1,
        len: 0,
        reply_capacity: 0,
    };
    let recv = Syscall::Recv {
        mask: 0,
        accept_requests: true,
    };
    vec![
        step(0, EventKind::Boot { device_id: None }, Some(2)),
        step(
            100,
            EventKind::Syscall {
                task: TaskIndex(2),
                call: send,
            },
            Some(1),
        ),
        step(
            150,
            EventKind::Syscall {
                task: TaskIndex(1),
                call: recv,
            },
            Some(2),
        ),
        TraceRecord {
            time_us: 1_200,
            kind: TraceKind::Fault {
                task: TaskIndex(2),
                kind: FaultKind::BudgetOverrun,
            },
        },
        step(
            1_200,
            EventKind::Fault {
                task: TaskIndex(2),
                kind: FaultKind::BudgetOverrun,
            },
            Some(0),
        ),
        TraceRecord {
            time_us: 1_300,
            kind: TraceKind::Reset { task: TaskIndex(2) },
        },
        step(
            1_300,
            EventKind::Syscall {
                task: TaskIndex(0),
                call: recv,
            },
            None,
        ),
        step(2_000, EventKind::Interrupt { irq: 5 }, None),
    ]
}

fn logs() -> Vec<LogRecord> {
    vec![LogRecord {
        time_us: 120,
        task: 1,
        label: "sensor_value",
        value: -42,
    }]
}

fn events() -> Vec<Value> {
    let json = perfetto_json(&table(), &trace(), &logs()).expect("the table parses");
    let value: Value = serde_json::from_str(&json).expect("the output is JSON");
    value["traceEvents"]
        .as_array()
        .expect("an event array")
        .clone()
}

fn with_phase<'a>(events: &'a [Value], phase: &str) -> Vec<&'a Value> {
    events.iter().filter(|event| event["ph"] == phase).collect()
}

/// @relation(SPH-DBG-020, scope=function, role=Verifies)
#[test]
fn each_task_and_the_idle_context_have_a_named_track() {
    let events = events();
    let names: Vec<(u64, String)> = with_phase(&events, "M")
        .iter()
        .filter(|event| event["name"] == "thread_name")
        .map(|event| {
            (
                event["tid"].as_u64().unwrap(),
                event["args"]["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert!(names.contains(&(0, String::from("supervisor"))));
    assert!(names.contains(&(1, String::from("sensor"))));
    assert!(
        names.contains(&(2, String::from("client \"q\""))),
        "a name is escaped"
    );
    assert!(names.contains(&(u64::from(IDLE_TID), String::from("idle"))));
}

/// @relation(SPH-DBG-020, scope=function, role=Verifies)
#[test]
fn each_run_interval_is_one_slice_on_the_track_of_its_task() {
    let events = events();
    let slices: Vec<(u64, u64, u64)> = with_phase(&events, "X")
        .iter()
        .map(|event| {
            (
                event["tid"].as_u64().unwrap(),
                event["ts"].as_u64().unwrap(),
                event["dur"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        slices,
        [
            (2, 0, 100),
            (1, 100, 50),
            (2, 150, 1_050),
            (0, 1_200, 100),
            (u64::from(IDLE_TID), 1_300, 700),
        ]
    );
}

/// @relation(SPH-DBG-020, scope=function, role=Verifies)
#[test]
fn faults_restarts_interrupts_and_logs_are_instant_events() {
    let events = events();
    let instants: Vec<(u64, u64, String)> = with_phase(&events, "i")
        .iter()
        .map(|event| {
            (
                event["tid"].as_u64().unwrap(),
                event["ts"].as_u64().unwrap(),
                event["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert!(
        instants.contains(&(2, 1_200, String::from("fault: BudgetOverrun"))),
        "{instants:?}"
    );
    assert!(
        instants.contains(&(2, 1_300, String::from("restart"))),
        "{instants:?}"
    );
    assert!(
        instants.contains(&(u64::from(IDLE_TID), 2_000, String::from("irq 5"))),
        "{instants:?}"
    );
    let log = with_phase(&events, "i")
        .into_iter()
        .find(|event| event["name"] == "sensor_value")
        .expect("the log event");
    assert_eq!(
        (log["tid"].as_u64(), log["ts"].as_u64()),
        (Some(1), Some(120))
    );
    assert_eq!(log["args"]["value"].as_i64(), Some(-42));
}

/// @relation(SPH-DBG-021, scope=function, role=Verifies)
#[test]
fn a_send_is_a_flow_to_the_task_that_takes_it() {
    let events = events();
    let starts = with_phase(&events, "s");
    let finishes = with_phase(&events, "f");
    assert_eq!(starts.len(), 1, "{starts:?}");
    assert_eq!(finishes.len(), 1, "{finishes:?}");
    assert_eq!(starts[0]["id"], finishes[0]["id"]);
    assert_eq!(
        (starts[0]["tid"].as_u64(), starts[0]["ts"].as_u64()),
        (Some(2), Some(100))
    );
    assert_eq!(
        (finishes[0]["tid"].as_u64(), finishes[0]["ts"].as_u64()),
        (Some(1), Some(100))
    );
}

/// @relation(SPH-DBG-020, scope=function, role=Verifies)
#[test]
fn a_table_that_does_not_parse_is_refused() {
    assert!(perfetto_json(&[0u8; 8], &trace(), &logs()).is_err());
}
