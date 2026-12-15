// @relation(SPH-PORT-044, SPH-PORT-032, SPH-STK-011, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the DMA task and its clients: the decisions against a model of the engines, and a client
//! that copies through the DMA task on the host port with the real kernel.
#![allow(
    clippy::unwrap_used,
    clippy::unwrap_in_result,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_io::dma::{
    CODE_BAD_REQUEST, CODE_DONE, CODE_ENGINE, CODE_NOT_GRANTED, CODE_UNKNOWN, Copy, DmaError,
    DmaServer, Engine, OP_COPY, RemoteDma, Span, encode_copy,
};
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{DmaGrant, Received, Start, Sys, TaskIndex};
use std::sync::Mutex;
use std::time::Duration;

const DRIVER: TaskIndex = TaskIndex(1);
const CLIENT: TaskIndex = TaskIndex(2);
const OTHER: TaskIndex = TaskIndex(3);

/// Two buffers of the client, and one of the other task.
const GRANTS: [DmaGrant; 3] = [
    DmaGrant {
        index: 0,
        client: CLIENT,
        base: 0x2400_8000,
        size: 0x400,
    },
    DmaGrant {
        index: 1,
        client: CLIENT,
        base: 0x2400_a000,
        size: 0x400,
    },
    DmaGrant {
        index: 2,
        client: OTHER,
        base: 0x2400_c000,
        size: 0x400,
    },
];

static COPIES: Mutex<Vec<Copy>> = Mutex::new(Vec::new());

/// Engines that record each copy, and fail a copy of 13 bytes.
struct ModelEngine;

impl Engine for ModelEngine {
    type Error = ();

    fn copy(&mut self, copy: Copy) -> Result<(), ()> {
        COPIES.lock().unwrap().push(copy);
        if copy.len == 13 {
            return Err(());
        }
        Ok(())
    }
}

/// The decision tests share the log with the host test, so each takes this lock.
static SERIAL: Mutex<()> = Mutex::new(());

fn span(buffer: u8, offset: u32) -> Span {
    Span { buffer, offset }
}

/// @relation(SPH-PORT-044, scope=function, role=Verifies)
#[test]
fn a_copy_between_two_buffers_of_the_client_runs_at_their_addresses() {
    let _serial = SERIAL.lock().unwrap();
    COPIES.lock().unwrap().clear();
    let mut server = DmaServer::new(ModelEngine, &GRANTS);
    let request = encode_copy(0, span(0, 0x10), span(1, 0x20), 64);
    assert_eq!(server.decide(CLIENT, OP_COPY, &request), CODE_DONE);
    assert_eq!(
        *COPIES.lock().unwrap(),
        [Copy {
            stream: 0,
            source: 0x2400_8010,
            destination: 0x2400_a020,
            len: 64
        }]
    );
}

/// @relation(SPH-PORT-044, scope=function, role=Verifies)
#[test]
fn a_buffer_of_another_task_or_a_span_past_the_end_is_refused() {
    let _serial = SERIAL.lock().unwrap();
    COPIES.lock().unwrap().clear();
    let mut server = DmaServer::new(ModelEngine, &GRANTS);
    let cases = [
        (
            CLIENT,
            encode_copy(0, span(2, 0), span(1, 0), 16),
            "a source of another task",
        ),
        (
            CLIENT,
            encode_copy(0, span(0, 0), span(2, 0), 16),
            "a destination of another task",
        ),
        (
            OTHER,
            encode_copy(0, span(0, 0), span(1, 0), 16),
            "buffers of another task",
        ),
        (
            CLIENT,
            encode_copy(0, span(0, 0x3F0), span(1, 0), 0x20),
            "past the end of the source",
        ),
        (
            CLIENT,
            encode_copy(0, span(0, 0), span(1, u32::MAX), 2),
            "an offset that wraps",
        ),
        (
            CLIENT,
            encode_copy(0, span(9, 0), span(1, 0), 16),
            "a buffer that does not exist",
        ),
    ];
    for (sender, request, case) in cases {
        assert_eq!(
            server.decide(sender, OP_COPY, &request),
            CODE_NOT_GRANTED,
            "{case}"
        );
    }
    assert!(COPIES.lock().unwrap().is_empty(), "no transfer started");
}

/// @relation(SPH-PORT-044, scope=function, role=Verifies)
#[test]
fn a_malformed_request_and_an_engine_error_are_reported() {
    let _serial = SERIAL.lock().unwrap();
    let mut server = DmaServer::new(ModelEngine, &GRANTS);
    assert_eq!(server.decide(CLIENT, OP_COPY, &[0; 14]), CODE_BAD_REQUEST);
    assert_eq!(server.decide(CLIENT, 7, &[]), CODE_UNKNOWN);
    let failing = encode_copy(0, span(0, 0), span(1, 0), 13);
    assert_eq!(server.decide(CLIENT, OP_COPY, &failing), CODE_ENGINE);
}

/// The budget, the period budget and the period of each task, in microseconds: the limit of a run.
/// The port charges a stall of the host to the task that runs (SPH-HOST-004), so a short budget lets
/// a loaded host fault a task before it has its result. These tests do not test a budget.
const TASK_BUDGET_US: u32 = 10_000_000;

fn entry(band: Band, priority: u8, send_mask: hs_sophron_task::TaskMask) -> TaskEntry {
    TaskEntry {
        name: [0; 16],
        band,
        priority,
        first_region: 0,
        region_count: 0,
        restart_times: 0,
        restart_window_s: 0,
        budget_us: TASK_BUDGET_US,
        stack_bytes: 64 * 1024,
        send_mask,
        post_mask: 0,
        period_us: TASK_BUDGET_US,
        period_budget_us: TASK_BUDGET_US,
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
        entry(Band::Safety, 0, 0),
        entry(Band::Qm, 1, 0),
        entry(Band::Qm, 2, 1 << 1),
        entry(Band::Qm, 3, 1 << 1),
    ];
    let mut buffer = vec![0u8; 4096];
    let len = encode(&header, &tasks, &[], &[], &mut buffer).expect("table encodes");
    buffer.truncate(len);
    buffer
}

fn idle(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(0, false);
    }
}

/// The limit of a run that ends when its client has its results (SPH-HOST-013). The run ends long
/// before it; the limit bounds only a run that hangs.
const LIMIT: Duration = Duration::from_secs(10);

fn driver(sys: &HostSys, _start: Start) {
    let mut server = DmaServer::new(ModelEngine, &GRANTS);
    loop {
        if let Received::Request(request) = sys.recv(0, true) {
            server.handle(sys, &request);
        }
    }
}

/// The results of the copy between the own buffers and of the copy from a foreign buffer.
type Results = (Result<(), DmaError>, Result<(), DmaError>);

static RESULTS: Mutex<Option<Results>> = Mutex::new(None);

/// Copies between its buffers, then tries to copy from the buffer of another task.
fn client(sys: &HostSys, start: Start) {
    let dma = RemoteDma::new(sys, DRIVER);
    let own = dma.copy(1, span(0, 0), span(1, 0), 32);
    let foreign = dma.copy(1, span(2, 0), span(1, 0), 32);
    *RESULTS.lock().unwrap() = Some((own, foreign));
    idle(sys, start);
}

/// @relation(SPH-PORT-044, SPH-PORT-032, scope=function, role=Verifies)
#[test]
fn a_client_copies_through_the_dma_task_and_only_with_its_buffers() {
    let _serial = SERIAL.lock().unwrap();
    COPIES.lock().unwrap().clear();
    let system = System::new(&table(), vec![idle, driver, client, idle]);
    let report = system.run_until(LIMIT, || {
        RESULTS.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(report.end, RunEnd::Stopped, "the client finished");
    assert_eq!(
        RESULTS.lock().unwrap().take(),
        Some((Ok(()), Err(DmaError::NotGranted)))
    );
    assert_eq!(
        COPIES.lock().unwrap().len(),
        1,
        "only the own copy reached the engine"
    );
}

/// The results of the two copies of the QM client that try to write outside its buffers.
static OUTSIDE: Mutex<Option<Results>> = Mutex::new(None);

/// A QM client that asks the DMA task to write the buffer of another task, and to write past the end
/// of its own buffer.
fn writing_client(sys: &HostSys, start: Start) {
    let dma = RemoteDma::new(sys, DRIVER);
    let foreign = dma.copy(1, span(0, 0), span(2, 0), 32);
    let past_end = dma.copy(1, span(0, 0), span(1, 0x3F0), 0x20);
    *OUTSIDE.lock().unwrap() = Some((foreign, past_end));
    idle(sys, start);
}

/// @relation(SPH-STK-011, SPH-PORT-044, scope=function, role=Verifies)
#[test]
fn a_qm_client_cannot_make_the_dma_task_write_outside_its_buffers() {
    let _serial = SERIAL.lock().unwrap();
    COPIES.lock().unwrap().clear();
    let tables = table();
    let header = hs_sophron_table::Table::parse(&tables).expect("the table");
    assert_eq!(
        header.task(CLIENT.0).expect("the client").band,
        Band::Qm,
        "the client is a QM task"
    );
    let system = System::new(&tables, vec![idle, driver, writing_client, idle]);
    let report = system.run_until(LIMIT, || {
        OUTSIDE.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(report.end, RunEnd::Stopped, "the client finished");
    assert_eq!(
        OUTSIDE.lock().unwrap().take(),
        Some((Err(DmaError::NotGranted), Err(DmaError::NotGranted)))
    );
    assert!(
        COPIES.lock().unwrap().is_empty(),
        "no transfer reached the engine"
    );
}
