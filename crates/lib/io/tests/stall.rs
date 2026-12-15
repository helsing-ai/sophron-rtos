// @relation(SPH-PORT-057, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of a block driver task whose device stalls, on the host port with the real kernel. The
//! device ends a stalled operation with an error after a bounded number of progress questions, as a
//! driver with a bounded wait does. The client then gets an error reply in bounded time, and the
//! driver task serves the next request.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_block_device::{A4, Aligned, BlockDevice, Progress, SplitDevice, Started};
use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_io::block::{BlockError, BlockServer, NoBuffer, RemoteBlockDevice};
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{BlockClient, Received, Start, Sys, TaskIndex, Timer};
use std::sync::Mutex;
use std::time::Duration;

const SIZE: usize = 512;
const BLOCKS: u32 = 8;
const DRIVER: TaskIndex = TaskIndex(1);
const CLIENT: TaskIndex = TaskIndex(2);
/// The block whose read stalls in the device.
const STALLED_BLOCK: u32 = 3;
/// The progress questions after which the driver ends a stalled operation, each 1 ms apart.
const BOUND: u32 = 5;
/// The longest wait of the client for the reply to the stalled read. The bound of the driver is
/// 5 ms; the margin covers a loaded host.
const REPLY_WITHIN_US: u64 = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiskError {
    /// The device gave no answer within the bound of the driver.
    Stalled,
}

/// A device of eight blocks of zeros whose read of [`STALLED_BLOCK`] never ends by itself.
struct StallingDisk {
    /// The progress questions of the running operation, or `None` when no operation runs.
    polls: Option<u32>,
    stalls: bool,
}

impl SplitDevice<SIZE> for StallingDisk {
    type Error = DiskError;
    type Align = A4;

    fn start_read(&mut self, address: u32) -> Result<(), Started> {
        self.polls = Some(0);
        self.stalls = address == STALLED_BLOCK;
        Ok(())
    }

    fn start_write(
        &mut self,
        _address: u32,
        _data: &Aligned<A4, [u8; SIZE]>,
    ) -> Result<(), Started> {
        self.polls = Some(0);
        self.stalls = false;
        Ok(())
    }

    fn start_size(&mut self) -> Result<(), Started> {
        self.polls = Some(0);
        self.stalls = false;
        Ok(())
    }

    /// Ends a stalled operation with an error after [`BOUND`] questions, and each other operation
    /// at the first question.
    fn progress(&mut self) -> Progress<DiskError> {
        let Some(polls) = self.polls else {
            return Progress::Idle;
        };
        if !self.stalls {
            self.polls = None;
            return Progress::Done(Ok(()));
        }
        if polls < BOUND {
            self.polls = Some(polls + 1);
            return Progress::Wait(1_000);
        }
        self.polls = None;
        Progress::Done(Err(DiskError::Stalled))
    }

    fn take_read(&mut self, data: &mut Aligned<A4, [u8; SIZE]>) {
        **data = [0; SIZE];
    }

    fn take_size(&self) -> u64 {
        u64::from(BLOCKS) * SIZE as u64
    }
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

/// The supervisor, the driver task and its client.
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

const CLIENTS: [BlockClient; 1] = [BlockClient {
    client: CLIENT,
    first_block: 0,
    blocks: BLOCKS,
    priority: 2,
}];

/// The driver task: it asks the device for progress at each expiry of its timer.
fn driver(sys: &HostSys, _start: Start) {
    let device = StallingDisk {
        polls: None,
        stalls: false,
    };
    let mut server: BlockServer<StallingDisk, NoBuffer, SIZE, 1, 0> =
        BlockServer::new(device, CLIENTS, []);
    let mut timer = Timer::from_start_code(sys.clone(), 1);
    loop {
        if let Some(microseconds) = server.wake_after() {
            timer.arm(sys.now_us() + u64::from(microseconds));
        }
        match sys.recv(timer.bit(), true) {
            Received::Request(request) => server.handle(sys, &request),
            Received::Notified(_) => server.poll(sys),
        }
    }
}

/// What the client observed: the result of the stalled read and its wait, and the result of the
/// next read.
#[derive(Debug)]
struct Observed {
    stalled: Result<(), BlockError>,
    waited_us: u64,
    next: Result<(), BlockError>,
}

static OBSERVED: Mutex<Option<Observed>> = Mutex::new(None);

fn client(sys: &HostSys, start: Start) {
    let mut device: RemoteBlockDevice<'_, HostSys, SIZE> = RemoteBlockDevice::new(sys, DRIVER);
    let mut block = [Aligned([0xAAu8; SIZE])];
    let before = sys.now_us();
    let stalled = device.read(STALLED_BLOCK, &mut block);
    let waited_us = sys.now_us() - before;
    let next = device.read(0, &mut block);
    *OBSERVED.lock().unwrap() = Some(Observed {
        stalled,
        waited_us,
        next,
    });
    idle(sys, start);
}

/// @relation(SPH-PORT-057, scope=function, role=Verifies)
#[test]
fn a_client_of_a_stalled_device_gets_an_error_reply_in_bounded_time() {
    let system = System::new(&table(), vec![idle, driver, client]);
    // The run ends when the client has both replies (SPH-HOST-013); the limit bounds only a run that
    // hangs.
    let report = system.run_until(Duration::from_secs(10), || {
        OBSERVED.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(
        report.end,
        RunEnd::Stopped,
        "the client got a reply to each read"
    );
    let observed = OBSERVED
        .lock()
        .unwrap()
        .take()
        .expect("the client got a reply to each read");
    match observed.stalled {
        Err(BlockError::Device) => {}
        other => panic!("the stalled read gave {other:?}"),
    }
    assert!(
        observed.waited_us < REPLY_WITHIN_US,
        "the client waited {} us for the reply",
        observed.waited_us
    );
    match observed.next {
        Ok(()) => {}
        other => panic!("the read after the stall gave {other:?}"),
    }
}
