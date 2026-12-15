// @relation(SPH-PORT-032, SPH-PORT-036, SPH-PORT-051, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of a client that uses a block device through a block driver task, on the host port with
//! the real kernel. The driver task serves a device in memory, so the tests reach no file.
#![allow(
    clippy::unwrap_used,
    clippy::unwrap_in_result,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_block_device::{A4, Aligned, BlockDevice, Blocking, Progress, SplitDevice, Started};
use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_io::block::{BlockError, BlockServer, NoBuffer, RemoteBlockDevice};
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{BlockClient, Received, Start, Sys, TaskIndex};
use std::sync::Mutex;
use std::time::Duration;

const SIZE: usize = 512;
const BLOCKS: usize = 16;
const DRIVER: TaskIndex = TaskIndex(1);
const CLIENT: TaskIndex = TaskIndex(2);
/// The limit of a run that ends when its client has its result (SPH-HOST-013). The run ends long
/// before it; the limit bounds only a run that hangs.
const LIMIT: Duration = Duration::from_secs(10);

/// A device of 16 blocks in memory, outside the driver task so that a test can read it.
static DISK: Mutex<[[u8; SIZE]; BLOCKS]> = Mutex::new([[0; SIZE]; BLOCKS]);

struct MemoryDisk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OutOfRange;

impl BlockDevice<SIZE> for MemoryDisk {
    type Error = OutOfRange;
    type Align = A4;

    fn read(
        &mut self,
        block_address: u32,
        data: &mut [Aligned<A4, [u8; SIZE]>],
    ) -> Result<(), OutOfRange> {
        let disk = DISK.lock().unwrap();
        for (offset, block) in data.iter_mut().enumerate() {
            let index = usize::try_from(block_address).unwrap() + offset;
            **block = *disk.get(index).ok_or(OutOfRange)?;
        }
        Ok(())
    }

    fn write(
        &mut self,
        block_address: u32,
        data: &[Aligned<A4, [u8; SIZE]>],
    ) -> Result<(), OutOfRange> {
        let mut disk = DISK.lock().unwrap();
        for (offset, block) in data.iter().enumerate() {
            let index = usize::try_from(block_address).unwrap() + offset;
            *disk.get_mut(index).ok_or(OutOfRange)? = **block;
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, OutOfRange> {
        Ok(u64::try_from(BLOCKS * SIZE).unwrap())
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

/// The supervisor, the driver task, the client and a second task. Both may send to the driver.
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

/// The one client of the driver of the first tests: the whole device.
const WHOLE: [BlockClient; 1] = [BlockClient {
    client: CLIENT,
    first_block: 0,
    blocks: 16,
    priority: 2,
}];

fn driver(sys: &HostSys, _start: Start) {
    let mut server: BlockServer<Blocking<MemoryDisk, SIZE>, NoBuffer, SIZE, 1, 0> =
        BlockServer::new(Blocking::new(MemoryDisk), WHOLE, []);
    loop {
        if let Received::Request(request) = sys.recv(0, true) {
            server.handle(sys, &request);
        }
    }
}

/// A device whose operation ends at the second progress question after its start, as a device that
/// a driver task polls with its timer.
struct SlowDisk {
    inner: Blocking<MemoryDisk, SIZE>,
    left: u32,
}

impl SplitDevice<SIZE> for SlowDisk {
    type Error = OutOfRange;
    type Align = A4;

    fn start_read(&mut self, address: u32) -> Result<(), Started> {
        self.left = 2;
        self.inner.start_read(address)
    }

    fn start_write(&mut self, address: u32, data: &Aligned<A4, [u8; SIZE]>) -> Result<(), Started> {
        self.left = 2;
        self.inner.start_write(address, data)
    }

    fn progress(&mut self) -> Progress<OutOfRange> {
        if self.left > 0 {
            self.left -= 1;
            return Progress::Wait(1_000);
        }
        self.inner.progress()
    }

    fn start_size(&mut self) -> Result<(), Started> {
        self.left = 2;
        self.inner.start_size()
    }

    fn take_read(&mut self, data: &mut Aligned<A4, [u8; SIZE]>) {
        self.inner.take_read(data);
    }

    fn take_size(&self) -> u64 {
        self.inner.take_size()
    }
}

/// The driver of the slow device: it asks for progress at each expiry of its timer, and serves
/// requests between (SPH-PORT-051).
fn slow_driver(sys: &HostSys, _start: Start) {
    let device = SlowDisk {
        inner: Blocking::new(MemoryDisk),
        left: 0,
    };
    let mut server: BlockServer<SlowDisk, NoBuffer, SIZE, 1, 0> =
        BlockServer::new(device, WHOLE, []);
    let mut timer = hs_sophron_task::Timer::from_start_code(sys.clone(), 1);
    loop {
        if let Some(microseconds) = server.wake_after() {
            timer.arm(sys.now_us() + u64::from(microseconds));
        }
        match sys.recv(timer.bit(), true) {
            Received::Request(request) => server.handle(sys, &request),
            Received::Notified(_) => {
                SLOW_POLLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                server.poll(sys);
            }
        }
    }
}

static SLOW_POLLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// What the client observed.
#[derive(Debug, Default, PartialEq, Eq)]
struct Observed {
    size: Option<u64>,
    read_back: Vec<[u8; SIZE]>,
    out_of_range: Option<BlockError>,
}

static OBSERVED: Mutex<Option<Observed>> = Mutex::new(None);
static FOREIGN: Mutex<Option<Result<u64, BlockError>>> = Mutex::new(None);

fn pattern(block: u8) -> [u8; SIZE] {
    core::array::from_fn(|index| {
        block
            .wrapping_mul(31)
            .wrapping_add(u8::try_from(index % 251).unwrap())
    })
}

/// Writes two blocks in one call, and reads them back with a block before and after.
fn client(sys: &HostSys, start: Start) {
    let observed = exercise(sys);
    *OBSERVED.lock().unwrap() = Some(observed);
    idle(sys, start);
}

/// The client of the slow driver, with its own result, so that it runs beside the other tests.
fn slow_client(sys: &HostSys, start: Start) {
    let observed = exercise(sys);
    *SLOW_OBSERVED.lock().unwrap() = Some(observed);
    idle(sys, start);
}

static SLOW_OBSERVED: Mutex<Option<Observed>> = Mutex::new(None);

/// Writes two blocks in one call, and reads them back with a block before and after.
fn exercise(sys: &HostSys) -> Observed {
    let mut observed = Observed::default();
    {
        let mut device: RemoteBlockDevice<'_, HostSys, SIZE> = RemoteBlockDevice::new(sys, DRIVER);
        observed.size = device.size().ok();
        let blocks = [Aligned(pattern(5)), Aligned(pattern(6))];
        device.write(5, &blocks).expect("write");
        let mut read = [Aligned([0u8; SIZE]); 4];
        device.read(4, &mut read).expect("read");
        observed.read_back = read.iter().map(|block| **block).collect();
        let mut past = [Aligned([0u8; SIZE])];
        observed.out_of_range = device.read(16, &mut past).err();
    }
    observed
}

/// A task that is not the client of the driver.
fn foreign(sys: &HostSys, _start: Start) {
    let result = RemoteBlockDevice::<'_, HostSys, SIZE>::new(sys, DRIVER).size();
    *FOREIGN.lock().unwrap() = Some(result);
    idle(sys, Start::Boot);
}

/// The result of the task that is not the client, beside a client. Each test has its own result,
/// so that a test in the same process cannot end on the result of another test.
static FOREIGN_BESIDE_CLIENT: Mutex<Option<Result<u64, BlockError>>> = Mutex::new(None);

/// A task that is not the client of the driver, in the system of the client test.
fn foreign_beside_client(sys: &HostSys, _start: Start) {
    let result = RemoteBlockDevice::<'_, HostSys, SIZE>::new(sys, DRIVER).size();
    *FOREIGN_BESIDE_CLIENT.lock().unwrap() = Some(result);
    idle(sys, Start::Boot);
}

/// @relation(SPH-PORT-032, SPH-PORT-036, scope=function, role=Verifies)
#[test]
fn client_reads_and_writes_blocks_through_the_driver_task() {
    let system = System::new(&table(), vec![idle, driver, client, foreign_beside_client]);
    let report = system.run_until(LIMIT, || {
        OBSERVED.try_lock().is_ok_and(|value| value.is_some())
            && FOREIGN_BESIDE_CLIENT
                .try_lock()
                .is_ok_and(|value| value.is_some())
    });
    assert_eq!(report.end, RunEnd::Stopped, "both tasks finished");
    assert_eq!(
        *FOREIGN_BESIDE_CLIENT.lock().unwrap(),
        Some(Err(BlockError::NotClient)),
        "the driver refuses the other task while it serves its client"
    );
    let observed = OBSERVED
        .lock()
        .unwrap()
        .take()
        .expect("the client finished");
    assert_eq!(observed.size, Some(u64::try_from(BLOCKS * SIZE).unwrap()));
    assert_eq!(
        observed.read_back,
        [[0; SIZE], pattern(5), pattern(6), [0; SIZE]]
    );
    assert_eq!(observed.out_of_range, Some(BlockError::OutOfRange));
    let disk = DISK.lock().unwrap();
    assert_eq!(
        disk[5],
        pattern(5),
        "the bytes reach the device of the driver"
    );
    assert_eq!(disk[6], pattern(6));
}

/// @relation(SPH-PORT-036, scope=function, role=Verifies)
#[test]
fn driver_refuses_each_task_but_its_client() {
    let system = System::new(&table(), vec![idle, driver, idle, foreign]);
    let report = system.run_until(LIMIT, || {
        FOREIGN.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(report.end, RunEnd::Stopped, "the other task finished");
    assert_eq!(*FOREIGN.lock().unwrap(), Some(Err(BlockError::NotClient)));
}

static INTERLEAVED: Mutex<Option<Vec<u16>>> = Mutex::new(None);

/// Reads the first chunk of block 1, then asks for the second chunk of block 2. The driver holds
/// block 1, and refuses to give its bytes as a chunk of block 2.
fn interleaving_client(sys: &HostSys, _start: Start) {
    use hs_sophron_io::block::{OP_READ, OP_WRITE};
    let mut codes = Vec::new();
    let mut chunk = [0u8; 128];
    for (op, payload) in [
        (OP_READ, [1u8, 0, 0, 0, 0, 0]),
        (OP_READ, [2u8, 0, 0, 0, 128, 0]),
        (OP_WRITE, [3u8, 0, 0, 0, 128, 0]),
    ] {
        if let hs_sophron_task::SendOutcome::Replied { code, .. } =
            sys.send(DRIVER, op, &payload, &mut chunk)
        {
            codes.push(code);
        }
    }
    *INTERLEAVED.lock().unwrap() = Some(codes);
    idle(sys, Start::Boot);
}

/// @relation(SPH-PORT-036, scope=function, role=Verifies)
#[test]
fn a_chunk_of_a_block_that_the_driver_does_not_hold_is_refused() {
    use hs_sophron_io::block::{CODE_BAD_REQUEST, CODE_DONE};
    let system = System::new(&table(), vec![idle, driver, interleaving_client, idle]);
    let report = system.run_until(LIMIT, || {
        INTERLEAVED.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(report.end, RunEnd::Stopped, "the client finished");
    assert_eq!(
        INTERLEAVED.lock().unwrap().take(),
        Some(vec![CODE_DONE, CODE_BAD_REQUEST, CODE_BAD_REQUEST]),
        "a later chunk of a different block, and a write chunk out of order, are refused"
    );
}

/// @relation(SPH-PORT-051, scope=function, role=Verifies)
#[test]
fn a_driver_replies_when_its_device_ends_the_operation() {
    let system = System::new(&table(), vec![idle, slow_driver, slow_client, idle]);
    let report = system.run_until(LIMIT, || {
        SLOW_OBSERVED.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(report.end, RunEnd::Stopped, "the client finished");
    let observed = SLOW_OBSERVED
        .lock()
        .unwrap()
        .take()
        .expect("the client finished");
    assert_eq!(
        observed.read_back,
        [[0; SIZE], pattern(5), pattern(6), [0; SIZE]]
    );
    assert!(
        SLOW_POLLS.load(std::sync::atomic::Ordering::SeqCst) >= 2 * 4,
        "the driver waited for its timer, not for the device"
    );
}
