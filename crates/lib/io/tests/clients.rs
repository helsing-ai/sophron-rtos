// @relation(SPH-PORT-036, SPH-PORT-052, SPH-PORT-053, SPH-LIB-BLK-004, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of a block driver task with several clients, each on its own range, one of them with a
//! shared block buffer, on the host port with the real kernel. The device is in memory.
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

use hs_sophron_block_device::{A4, Aligned, BlockDevice, Progress, SplitDevice, Started};
use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_io::block::{
    BlockError, BlockServer, BufferedBlockDevice, CODE_BAD_REQUEST, CODE_DEVICE, CODE_DONE,
    CODE_OUT_OF_RANGE, CODE_UNKNOWN, OP_READ, OP_READ_BUFFER, OP_SIZE, OP_WRITE, RemoteBlockDevice,
};
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{
    BlockBufferGrant, BlockClient, MAX_PAYLOAD, Received, SendOutcome, SharedMemory, Start, Sys,
    TaskIndex,
};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const SIZE: usize = 512;
const BLOCKS: usize = 32;
const DRIVER: TaskIndex = TaskIndex(1);
const HIGH: TaskIndex = TaskIndex(2);
const LOW: TaskIndex = TaskIndex(3);
const BUFFER_BLOCKS: usize = 4;

/// The tests share the device, so they run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

/// The device, outside the driver task so that a test can read it.
static DISK: Mutex<[[u8; SIZE]; BLOCKS]> = Mutex::new([[0; SIZE]; BLOCKS]);
/// The order in which the device started operations: the device block of each.
static STARTS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// The device block whose read fails, when a test sets one.
static FAIL_READ: Mutex<Option<u32>> = Mutex::new(None);
/// The device block whose read does not end until a test sets [`ASKED`], or `None`.
static HOLD_READ: Mutex<Option<u32>> = Mutex::new(None);
/// Set when the client that the held read waits for has asked.
static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The shared block buffer of client `HIGH`. On the host port all tasks are threads of one process,
/// so the buffer is a static that both tasks reach through their handles.
static SHARED: Mutex<[u8; SIZE * BUFFER_BLOCKS]> = Mutex::new([0; SIZE * BUFFER_BLOCKS]);

/// The handle of the shared buffer of a task.
struct SharedBuffer;

impl SharedMemory for SharedBuffer {
    fn index(&self) -> u8 {
        0
    }

    fn bytes(&mut self) -> &mut [u8] {
        let mut guard = SHARED.lock().unwrap();
        let pointer = guard.as_mut_ptr();
        drop(guard);
        // SAFETY: the test tasks use the buffer one at a time: the client between its requests,
        // the driver while it holds a request of the client.
        unsafe { std::slice::from_raw_parts_mut(pointer, SIZE * BUFFER_BLOCKS) }
    }
}

/// A device whose operations end at the third progress question, so that requests of several
/// clients wait while one runs. A read of the block of [`FAIL_READ`] fails. The device keeps the
/// block of its last read that succeeded after a failed read, a write and a size question, which
/// SPH-LIB-BLK-005 does not permit: so the tests of SPH-LIB-BLK-004 show that the server alone gives
/// no block of another client.
struct SlowDisk {
    left: u32,
    pending: Option<(bool, u32, [u8; SIZE])>,
    read: [u8; SIZE],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OutOfRange;

impl SlowDisk {
    /// Tells whether the pending operation is the read of [`HOLD_READ`], and [`ASKED`] is not set.
    fn holds_read(&self) -> bool {
        let Some((true, address, _)) = self.pending else {
            return false;
        };
        let held = *HOLD_READ.lock().unwrap() == Some(address);
        held && !ASKED.load(Ordering::SeqCst)
    }
}

impl SplitDevice<SIZE> for SlowDisk {
    type Error = OutOfRange;
    type Align = A4;

    fn start_read(&mut self, address: u32) -> Result<(), Started> {
        STARTS.lock().unwrap().push(address);
        self.left = 2;
        self.pending = Some((true, address, [0; SIZE]));
        Ok(())
    }

    fn start_write(&mut self, address: u32, data: &Aligned<A4, [u8; SIZE]>) -> Result<(), Started> {
        STARTS.lock().unwrap().push(address);
        self.left = 2;
        self.pending = Some((false, address, **data));
        Ok(())
    }

    fn start_size(&mut self) -> Result<(), Started> {
        self.left = 0;
        self.pending = None;
        Ok(())
    }

    fn progress(&mut self) -> Progress<OutOfRange> {
        if self.left > 0 {
            self.left -= 1;
            return Progress::Wait(500);
        }
        if self.holds_read() {
            return Progress::Wait(500);
        }
        let Some((read, address, data)) = self.pending.take() else {
            return Progress::Done(Ok(()));
        };
        if read && *FAIL_READ.lock().unwrap() == Some(address) {
            return Progress::Done(Err(OutOfRange));
        }
        let mut disk = DISK.lock().unwrap();
        let Some(block) = disk.get_mut(usize::try_from(address).unwrap()) else {
            return Progress::Done(Err(OutOfRange));
        };
        if read {
            self.read = *block;
        } else {
            *block = data;
        }
        Progress::Done(Ok(()))
    }

    fn take_read(&mut self, data: &mut Aligned<A4, [u8; SIZE]>) {
        **data = self.read;
    }

    fn take_size(&self) -> u64 {
        u64::try_from(BLOCKS * SIZE).unwrap()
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

/// The supervisor, the driver, a client of high priority, a client of low priority and a stranger.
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
        entry(Band::Qm, 4, 1 << 1),
    ];
    let mut buffer = vec![0u8; 4096];
    let len = encode(&header, &tasks, &[], &[], &mut buffer).expect("table encodes");
    buffer.truncate(len);
    buffer
}

/// Client `HIGH` holds blocks 0 to 15 and the shared buffer; client `LOW` holds blocks 16 to 31.
const CLIENTS: [BlockClient; 2] = [
    BlockClient {
        client: LOW,
        first_block: 16,
        blocks: 16,
        priority: 3,
    },
    BlockClient {
        client: HIGH,
        first_block: 0,
        blocks: 16,
        priority: 2,
    },
];

fn idle(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(0, false);
    }
}

/// The limit of a run that ends when each client has finished (SPH-HOST-013). The run ends long
/// before it; the limit bounds only a run that hangs.
const LIMIT: Duration = Duration::from_secs(10);

/// The number of clients of a test that have made each of their requests.
static FINISHED: AtomicU32 = AtomicU32::new(0);

/// Ends a client after its last request. A run ends when each of its clients has finished, so that
/// the test sees each reply, an unexpected one included.
fn finish(sys: &HostSys, start: Start) {
    FINISHED.fetch_add(1, Ordering::SeqCst);
    idle(sys, start);
}

/// Runs `system` until `clients` clients have finished.
fn run_until_finished(system: System, clients: u32) {
    let report = system.run_until(LIMIT, || FINISHED.load(Ordering::SeqCst) == clients);
    assert_eq!(report.end, RunEnd::Stopped, "each client finished");
}

fn driver(sys: &HostSys, _start: Start) {
    let device = SlowDisk {
        left: 0,
        pending: None,
        read: [0; SIZE],
    };
    let grant = BlockBufferGrant {
        index: 0,
        client: HIGH,
        blocks: u32::try_from(BUFFER_BLOCKS).unwrap(),
    };
    let mut server: BlockServer<SlowDisk, SharedBuffer, SIZE, 2, 1> =
        BlockServer::new(device, CLIENTS, [(grant, SharedBuffer)]);
    let mut timer = hs_sophron_task::Timer::from_start_code(sys.clone(), 1);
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

fn pattern(block: u8) -> [u8; SIZE] {
    core::array::from_fn(|index| {
        block
            .wrapping_mul(31)
            .wrapping_add(u8::try_from(index % 251).unwrap())
    })
}

#[derive(Debug, Default)]
struct Seen {
    size: Option<u64>,
    read_back: Vec<[u8; SIZE]>,
    past_end: Option<BlockError>,
}

static HIGH_SEEN: Mutex<Option<Seen>> = Mutex::new(None);
static LOW_SEEN: Mutex<Option<Seen>> = Mutex::new(None);
static STRANGER: Mutex<Option<Result<u64, BlockError>>> = Mutex::new(None);

/// The client with the shared buffer: writes six blocks, more than the buffer holds, and reads
/// them back.
fn high(sys: &HostSys, start: Start) {
    let mut seen = Seen::default();
    {
        let mut device: BufferedBlockDevice<'_, HostSys, SharedBuffer, SIZE> =
            BufferedBlockDevice::new(sys, DRIVER, SharedBuffer);
        seen.size = device.size().ok();
        let blocks: Vec<_> = (0..6).map(|block| Aligned(pattern(block))).collect();
        device.write(2, &blocks).expect("write");
        let mut read = vec![Aligned([0u8; SIZE]); 6];
        device.read(2, &mut read).expect("read");
        seen.read_back = read.iter().map(|block| **block).collect();
        let mut past = [Aligned([0u8; SIZE])];
        seen.past_end = device.read(16, &mut past).err();
    }
    *HIGH_SEEN.lock().unwrap() = Some(seen);
    finish(sys, start);
}

/// The client with no shared buffer: writes two blocks from block 0 of its range.
fn low(sys: &HostSys, start: Start) {
    let mut seen = Seen::default();
    {
        let mut device: RemoteBlockDevice<'_, HostSys, SIZE> = RemoteBlockDevice::new(sys, DRIVER);
        seen.size = device.size().ok();
        let blocks = [Aligned(pattern(100)), Aligned(pattern(101))];
        device.write(0, &blocks).expect("write");
        let mut read = [Aligned([0u8; SIZE]); 2];
        device.read(0, &mut read).expect("read");
        seen.read_back = read.iter().map(|block| **block).collect();
    }
    *LOW_SEEN.lock().unwrap() = Some(seen);
    finish(sys, start);
}

fn stranger(sys: &HostSys, start: Start) {
    let result = RemoteBlockDevice::<'_, HostSys, SIZE>::new(sys, DRIVER).size();
    *STRANGER.lock().unwrap() = Some(result);
    finish(sys, start);
}

/// @relation(SPH-PORT-036, SPH-PORT-053, scope=function, role=Verifies)
#[test]
fn each_client_reaches_only_its_range_and_the_buffered_client_moves_blocks_through_its_buffer() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    FINISHED.store(0, Ordering::SeqCst);
    let system = System::new(&table(), vec![idle, driver, high, low, stranger]);
    run_until_finished(system, 3);
    let high = HIGH_SEEN
        .lock()
        .unwrap()
        .take()
        .expect("the high client finished");
    let low = LOW_SEEN
        .lock()
        .unwrap()
        .take()
        .expect("the low client finished");
    assert_eq!(high.size, Some(16 * 512), "the size of its range");
    assert_eq!(low.size, Some(16 * 512));
    let written: Vec<_> = (0..6).map(pattern).collect();
    assert_eq!(
        high.read_back, written,
        "six blocks through a buffer of four"
    );
    assert_eq!(high.past_end, Some(BlockError::OutOfRange));
    assert_eq!(low.read_back, [pattern(100), pattern(101)]);
    assert_device_blocks();
    assert_eq!(*STRANGER.lock().unwrap(), Some(Err(BlockError::NotClient)));
}

/// Each client's blocks land in its own range of the device.
fn assert_device_blocks() {
    let disk = DISK.lock().unwrap();
    assert_eq!(
        disk[2],
        pattern(0),
        "block 2 of the high range is device block 2"
    );
    assert_eq!(
        disk[16],
        pattern(100),
        "block 0 of the low range is device block 16"
    );
    assert_eq!(disk[17], pattern(101));
}

/// @relation(SPH-PORT-052, scope=function, role=Verifies)
#[test]
fn the_waiting_client_of_the_highest_priority_is_served_first() {
    // Start the low client, which reads twice: its second request waits behind nothing. The high
    // client asks while the low client's first read runs, and its read starts before the low
    // client's second read. The device holds the first read until the high client asks, so the
    // order does not depend on how fast the host runs each thread.
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    STARTS.lock().unwrap().clear();
    ASKED.store(false, Ordering::SeqCst);
    *HOLD_READ.lock().unwrap() = Some(16 + 5);
    fn low_twice(sys: &HostSys, start: Start) {
        let mut device: RemoteBlockDevice<'_, HostSys, SIZE> = RemoteBlockDevice::new(sys, DRIVER);
        let mut block = [Aligned([0u8; SIZE])];
        device.read(5, &mut block).expect("first read");
        device.read(6, &mut block).expect("second read");
        finish(sys, start);
    }
    fn high_once(sys: &HostSys, start: Start) {
        let mut timer = hs_sophron_task::Timer::from_start_code(sys.clone(), 1);
        while STARTS.lock().unwrap().is_empty() {
            timer.delay_us(100);
        }
        let mut device: RemoteBlockDevice<'_, HostSys, SIZE> = RemoteBlockDevice::new(sys, DRIVER);
        let mut block = [Aligned([0u8; SIZE])];
        // The high client has a higher priority than the low client, so the low client sends its
        // second request only after this request reaches the driver.
        ASKED.store(true, Ordering::SeqCst);
        device.read(9, &mut block).expect("read");
        finish(sys, start);
    }
    FINISHED.store(0, Ordering::SeqCst);
    let system = System::new(&table(), vec![idle, driver, high_once, low_twice, idle]);
    let report = system.run_until(LIMIT, || FINISHED.load(Ordering::SeqCst) == 2);
    *HOLD_READ.lock().unwrap() = None;
    assert_eq!(report.end, RunEnd::Stopped, "each client finished");
    let starts = STARTS.lock().unwrap().clone();
    assert_eq!(
        starts,
        [16 + 5, 9, 16 + 6],
        "the high client's read starts as soon as the low client's first read ends"
    );
}

/// One reply that a client got: the code and the reply bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reply {
    code: u16,
    bytes: Vec<u8>,
}

/// The replies of the clients of a test, in the order of the steps.
static REPLIES: Mutex<Vec<Reply>> = Mutex::new(Vec::new());
/// The step that the clients of a test are at: each client waits for its step, so that the order of
/// the requests of two clients is fixed.
static STEP: AtomicU32 = AtomicU32::new(0);

/// Sends one request, and records the reply.
fn ask(sys: &HostSys, op: u16, payload: &[u8]) -> Reply {
    let mut reply = [0u8; MAX_PAYLOAD];
    let SendOutcome::Replied { code, len } = sys.send(DRIVER, op, payload, &mut reply) else {
        panic!("the driver replies");
    };
    let reply = Reply {
        code,
        bytes: reply[..len].to_vec(),
    };
    REPLIES.lock().unwrap().push(reply.clone());
    reply
}

/// The payload of a chunked read or write: the block address and the chunk offset.
fn chunk_header(address: u32, offset: u16) -> Vec<u8> {
    let mut bytes = address.to_le_bytes().to_vec();
    bytes.extend(offset.to_le_bytes());
    bytes
}

/// The payload of a buffer request: the buffer, the block address and the count.
fn buffer_payload(address: u32, count: u32) -> Vec<u8> {
    let mut bytes = vec![0];
    bytes.extend(address.to_le_bytes());
    bytes.extend(count.to_le_bytes());
    bytes
}

/// Waits until the clients are at step `step`.
fn wait_for(sys: &HostSys, step: u32) {
    let mut timer = hs_sophron_task::Timer::from_start_code(sys.clone(), 1);
    for _ in 0..10_000 {
        if STEP.load(Ordering::SeqCst) >= step {
            return;
        }
        timer.delay_us(100);
    }
    panic!("step {step} did not come");
}

/// Ends the step of a client.
fn next_step() {
    STEP.fetch_add(1, Ordering::SeqCst);
}

/// Runs the system with the clients `high` and `low` until both have finished, and gives the
/// replies. A test with one client gives [`finish`] as the other.
fn run_clients(high: fn(&HostSys, Start), low: fn(&HostSys, Start)) -> Vec<Reply> {
    REPLIES.lock().unwrap().clear();
    STEP.store(0, Ordering::SeqCst);
    FINISHED.store(0, Ordering::SeqCst);
    let system = System::new(&table(), vec![idle, driver, high, low, idle]);
    run_until_finished(system, 2);
    *FAIL_READ.lock().unwrap() = None;
    REPLIES.lock().unwrap().clone()
}

/// Tells whether `bytes` holds a chunk of `block` of [`READ_CHUNK`] bytes or more.
fn holds_part_of(bytes: &[u8], block: &[u8; SIZE]) -> bool {
    bytes
        .windows(MAX_PAYLOAD)
        .any(|window| block.windows(MAX_PAYLOAD).any(|part| part == window))
}

/// The low client reads its block 3, so that the device holds that block.
fn low_reads_its_block_3(sys: &HostSys, start: Start) {
    let reply = ask(sys, OP_READ, &chunk_header(3, 0));
    assert_eq!(reply.code, CODE_DONE);
    next_step();
    finish(sys, start);
}

/// @relation(SPH-LIB-BLK-004, scope=function, role=Verifies)
#[test]
fn a_failed_read_gives_no_block_of_another_client() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    DISK.lock().unwrap()[16 + 3] = pattern(103);
    *FAIL_READ.lock().unwrap() = Some(7);
    fn high(sys: &HostSys, start: Start) {
        wait_for(sys, 1);
        ask(sys, OP_READ, &chunk_header(7, 0));
        ask(sys, OP_READ, &chunk_header(7, 128));
        finish(sys, start);
    }
    let replies = run_clients(high, low_reads_its_block_3);
    assert_eq!(replies.len(), 3, "{replies:?}");
    assert_eq!(
        &replies[0].bytes[..],
        &pattern(103)[..128],
        "the low client's own chunk"
    );
    assert_eq!(
        replies[1],
        Reply {
            code: CODE_DEVICE,
            bytes: Vec::new()
        },
        "the failed read gives the error and no byte"
    );
    assert_eq!(
        replies[2],
        Reply {
            code: CODE_BAD_REQUEST,
            bytes: Vec::new()
        },
        "the driver holds no block for a later chunk of the failed read"
    );
}

/// @relation(SPH-LIB-BLK-004, scope=function, role=Verifies)
#[test]
fn a_buffer_read_that_fails_midway_gives_no_block_of_another_client() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    {
        let mut disk = DISK.lock().unwrap();
        disk[16 + 3] = pattern(103);
        disk[8] = pattern(8);
    }
    *SHARED.lock().unwrap() = [0xEE; SIZE * BUFFER_BLOCKS];
    *FAIL_READ.lock().unwrap() = Some(9);
    fn high(sys: &HostSys, start: Start) {
        wait_for(sys, 1);
        ask(sys, OP_READ_BUFFER, &buffer_payload(8, 3));
        finish(sys, start);
    }
    let replies = run_clients(high, low_reads_its_block_3);
    assert_eq!(
        replies[1],
        Reply {
            code: CODE_DEVICE,
            bytes: Vec::new()
        }
    );
    let shared = *SHARED.lock().unwrap();
    assert_eq!(
        &shared[..SIZE],
        &pattern(8)[..],
        "the block before the failure"
    );
    assert!(
        shared[SIZE..].iter().all(|byte| *byte == 0xEE),
        "the failed block and the block after it keep the bytes of the client"
    );
    assert!(!holds_part_of(&shared, &pattern(103)));
}

/// @relation(SPH-LIB-BLK-004, scope=function, role=Verifies)
#[test]
fn a_chunked_read_gives_only_the_block_of_the_client() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    {
        let mut disk = DISK.lock().unwrap();
        disk[16 + 2] = pattern(102);
        disk[4] = pattern(4);
    }
    fn low(sys: &HostSys, start: Start) {
        ask(sys, OP_READ, &chunk_header(2, 0));
        next_step();
        wait_for(sys, 2);
        for offset in [128, 256, 384] {
            ask(sys, OP_READ, &chunk_header(2, offset));
        }
        next_step();
        finish(sys, start);
    }
    fn high(sys: &HostSys, start: Start) {
        wait_for(sys, 1);
        ask(sys, OP_READ, &chunk_header(4, 0));
        next_step();
        wait_for(sys, 3);
        ask(sys, OP_READ, &chunk_header(2, 128));
        finish(sys, start);
    }
    let replies = run_clients(high, low);
    assert_eq!(replies.len(), 6, "{replies:?}");
    assert_eq!(
        &replies[1].bytes[..],
        &pattern(4)[..128],
        "the high client's chunk"
    );
    let mut low_block = replies[0].bytes.clone();
    for reply in &replies[2..5] {
        assert_eq!(reply.code, CODE_DONE);
        low_block.extend(&reply.bytes);
    }
    assert_eq!(
        low_block,
        pattern(102).to_vec(),
        "each chunk is of the block of the low client, also after a read of the high client"
    );
    assert_eq!(
        replies[5],
        Reply {
            code: CODE_BAD_REQUEST,
            bytes: Vec::new()
        },
        "the high client gets no chunk of the block that the low client holds"
    );
}

/// @relation(SPH-LIB-BLK-004, scope=function, role=Verifies)
#[test]
fn each_reply_is_no_longer_than_its_data() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *FAIL_READ.lock().unwrap() = Some(16 + 5);
    fn low(sys: &HostSys, start: Start) {
        ask(sys, OP_SIZE, &[]);
        for offset in [0, 128, 256, 384] {
            ask(sys, OP_READ, &chunk_header(0, offset));
        }
        let mut write = chunk_header(1, 0);
        write.extend([0x11; 64]);
        ask(sys, OP_WRITE, &write);
        ask(sys, OP_READ, &chunk_header(16, 0));
        ask(sys, OP_READ, &chunk_header(5, 0));
        ask(sys, 99, &[]);
        ask(sys, OP_READ, &[1, 2]);
        finish(sys, start);
    }
    let replies = run_clients(finish, low);
    let shape: Vec<(u16, usize)> = replies
        .iter()
        .map(|reply| (reply.code, reply.bytes.len()))
        .collect();
    assert_eq!(
        shape,
        [
            (CODE_DONE, 8),
            (CODE_DONE, 128),
            (CODE_DONE, 128),
            (CODE_DONE, 128),
            (CODE_DONE, 128),
            (CODE_DONE, 0),
            (CODE_OUT_OF_RANGE, 0),
            (CODE_DEVICE, 0),
            (CODE_UNKNOWN, 0),
            (CODE_BAD_REQUEST, 0),
        ],
        "the size, four chunks of one block, a chunk written, a block outside the range, a failed \
         read, an unknown operation and a malformed request"
    );
}
