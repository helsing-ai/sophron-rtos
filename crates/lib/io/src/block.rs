// @relation(SPH-PORT-032, SPH-PORT-036, SPH-PORT-051, SPH-PORT-052, SPH-PORT-053, SPH-PORT-057, SPH-LIB-BLK-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A block device between QM tasks (SPH-PORT-036).
//!
//! A block driver task owns a device that implements the split-phase block device interface, and
//! serves its operations to the clients that the manifest names, each on its own range of blocks:
//! [`BlockServer`]. It starts the operation of a request and replies when the operation ends, so the
//! task waits for the interrupt of the device or for its timer, not for the device (SPH-PORT-051).
//! It holds at most one request of each client, and when the device ends an operation it starts the
//! request of the waiting client of the highest priority (SPH-PORT-052). The client holds no device;
//! [`RemoteBlockDevice`] gives it the same interface through requests (SPH-PORT-032), so a file
//! system in the client runs unchanged. The client addresses its range from block zero.
//!
//! A client with a shared block buffer (SPH-BLD-030) names the buffer, a block address and a count
//! in a request, and the driver moves the blocks between the device and the buffer (SPH-PORT-053).
//! A client with no shared buffer moves each block in chunks, because a request carries at most
//! [`MAX_PAYLOAD`] bytes: a write sends the chunks of one block, and the driver writes the block
//! when the last chunk arrives; a read asks for each chunk, and the driver reads the block for the
//! first chunk and keeps it for the others.

use hs_sophron_block_device::{Aligned, BlockDevice, Progress, SplitDevice};
use hs_sophron_task::{
    BlockBufferGrant, BlockClient, Incoming, MAX_PAYLOAD, SendOutcome, SharedMemory, Sys, TaskId,
    TaskIndex,
};

/// Gives the size of the device in bytes. The reply is eight bytes.
pub const OP_SIZE: u16 = 32;
/// Reads one chunk. The payload is the block address and the chunk offset; the reply is the chunk.
pub const OP_READ: u16 = 33;
/// Writes one chunk. The payload is the block address, the chunk offset and the chunk.
pub const OP_WRITE: u16 = 34;
/// Reads blocks into a shared block buffer. The payload is the buffer index, the block address and
/// the count of blocks (SPH-PORT-053).
pub const OP_READ_BUFFER: u16 = 35;
/// Writes blocks from a shared block buffer. The payload is as for [`OP_READ_BUFFER`].
pub const OP_WRITE_BUFFER: u16 = 36;

/// The operation is complete.
pub const CODE_DONE: u16 = 0;
/// The driver does not serve the operation code.
pub const CODE_UNKNOWN: u16 = 1;
/// The sender is not the client of the driver (SPH-PORT-036).
pub const CODE_NOT_CLIENT: u16 = 2;
/// The payload is malformed, or a chunk arrived out of order.
pub const CODE_BAD_REQUEST: u16 = 3;
/// The device reported an error.
pub const CODE_DEVICE: u16 = 4;
/// The block address is outside the range of the client (SPH-PORT-036).
pub const CODE_OUT_OF_RANGE: u16 = 5;

/// The size of the address and offset header of a read or a write request.
const HEADER_BYTES: usize = 6;
/// The number of block bytes in one write request.
const WRITE_CHUNK: usize = MAX_PAYLOAD - HEADER_BYTES;
/// The number of block bytes in one read reply.
const READ_CHUNK: usize = MAX_PAYLOAD;

/// The error of a block operation through a driver task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockError {
    /// The caller is not the client of the driver.
    NotClient,
    /// The driver refused the request as malformed, or replied with a code that is not known.
    BadRequest,
    /// The device of the driver reported an error.
    Device,
    /// The block address is outside the range of the client.
    OutOfRange,
    /// The driver task faulted or restarted before it replied.
    DriverFailed,
}

/// Gives the error of a reply code.
fn result_of(code: u16) -> Result<(), BlockError> {
    match code {
        CODE_DONE => Ok(()),
        CODE_NOT_CLIENT => Err(BlockError::NotClient),
        CODE_DEVICE => Err(BlockError::Device),
        CODE_OUT_OF_RANGE => Err(BlockError::OutOfRange),
        _ => Err(BlockError::BadRequest),
    }
}

/// Writes the header of a read or a write request.
fn header(block_address: u32, offset: usize) -> [u8; HEADER_BYTES] {
    let [a, b, c, d] = block_address.to_le_bytes();
    let [e, f] = u16::try_from(offset).unwrap_or(u16::MAX).to_le_bytes();
    [a, b, c, d, e, f]
}

/// The size of the payload of a buffer request: the buffer index, the block address and the count.
const BUFFER_REQUEST_BYTES: usize = 9;

/// Writes the payload of a buffer request.
fn buffer_request(buffer: u8, block_address: u32, count: u32) -> [u8; BUFFER_REQUEST_BYTES] {
    let [a, b, c, d] = block_address.to_le_bytes();
    let [e, f, g, h] = count.to_le_bytes();
    [buffer, a, b, c, d, e, f, g, h]
}

/// Reads the payload of a buffer request.
fn parse_buffer_request(bytes: &[u8]) -> Option<(u8, u32, u32)> {
    let buffer = *bytes.first()?;
    let address = u32::from_le_bytes(bytes.get(1..5)?.try_into().ok()?);
    let count = u32::from_le_bytes(bytes.get(5..BUFFER_REQUEST_BYTES)?.try_into().ok()?);
    Some((buffer, address, count))
}

/// Reads the header of a read or a write request.
fn parse_header(bytes: &[u8]) -> Option<(u32, usize)> {
    let address = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
    let offset = u16::from_le_bytes(bytes.get(4..HEADER_BYTES)?.try_into().ok()?);
    Some((address, usize::from(offset)))
}

/// The client side: the block device interface through requests to a driver task.
pub struct RemoteBlockDevice<'sys, S: Sys, const SIZE: usize> {
    sys: &'sys S,
    driver: TaskIndex,
}

impl<'sys, S: Sys, const SIZE: usize> RemoteBlockDevice<'sys, S, SIZE> {
    /// Creates a device that sends to the driver task `driver`. The manifest shall permit the
    /// caller to send to the driver, and the driver shall name the caller as its client.
    pub fn new(sys: &'sys S, driver: TaskIndex) -> RemoteBlockDevice<'sys, S, SIZE> {
        RemoteBlockDevice { sys, driver }
    }

    /// Gives the task interface.
    pub fn sys(&self) -> &'sys S {
        self.sys
    }

    fn request(&mut self, op: u16, payload: &[u8], reply: &mut [u8]) -> Result<usize, BlockError> {
        let outcome = self.sys.send(self.driver, op, payload, reply);
        let SendOutcome::Replied { code, len } = outcome else {
            return Err(BlockError::DriverFailed);
        };
        result_of(code)?;
        Ok(len)
    }

    fn write_block(&mut self, block_address: u32, block: &[u8; SIZE]) -> Result<(), BlockError> {
        for (index, chunk) in block.chunks(WRITE_CHUNK).enumerate() {
            let mut payload = [0u8; MAX_PAYLOAD];
            let offset = index * WRITE_CHUNK;
            payload[..HEADER_BYTES].copy_from_slice(&header(block_address, offset));
            let end = HEADER_BYTES + chunk.len();
            payload[HEADER_BYTES..end].copy_from_slice(chunk);
            self.request(OP_WRITE, &payload[..end], &mut [])?;
        }
        Ok(())
    }

    fn read_block(&mut self, block_address: u32, block: &mut [u8; SIZE]) -> Result<(), BlockError> {
        for (index, chunk) in block.chunks_mut(READ_CHUNK).enumerate() {
            let offset = index * READ_CHUNK;
            let len = self.request(OP_READ, &header(block_address, offset), chunk)?;
            if len != chunk.len() {
                return Err(BlockError::BadRequest);
            }
        }
        Ok(())
    }
}

impl<S: Sys, const SIZE: usize> BlockDevice<SIZE> for RemoteBlockDevice<'_, S, SIZE> {
    type Error = BlockError;
    type Align = hs_sophron_block_device::A4;

    fn read(
        &mut self,
        block_address: u32,
        data: &mut [Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), BlockError> {
        let mut address = block_address;
        for block in data {
            self.read_block(address, block)?;
            address = address.checked_add(1).ok_or(BlockError::BadRequest)?;
        }
        Ok(())
    }

    fn write(
        &mut self,
        block_address: u32,
        data: &[Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), BlockError> {
        let mut address = block_address;
        for block in data {
            self.write_block(address, block)?;
            address = address.checked_add(1).ok_or(BlockError::BadRequest)?;
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, BlockError> {
        let mut reply = [0u8; 8];
        let len = self.request(OP_SIZE, &[], &mut reply)?;
        if len != reply.len() {
            return Err(BlockError::BadRequest);
        }
        Ok(u64::from_le_bytes(reply))
    }
}

/// The client side with a shared block buffer: each request moves up to the blocks of the buffer,
/// and carries no block data (SPH-PORT-053).
pub struct BufferedBlockDevice<'sys, S: Sys, B: SharedMemory, const SIZE: usize> {
    sys: &'sys S,
    driver: TaskIndex,
    buffer: B,
}

impl<'sys, S: Sys, B: SharedMemory, const SIZE: usize> BufferedBlockDevice<'sys, S, B, SIZE> {
    /// Creates a device that sends to the driver task `driver` and moves blocks through `buffer`,
    /// which the manifest shares between the caller and the driver.
    pub fn new(
        sys: &'sys S,
        driver: TaskIndex,
        buffer: B,
    ) -> BufferedBlockDevice<'sys, S, B, SIZE> {
        BufferedBlockDevice {
            sys,
            driver,
            buffer,
        }
    }

    /// The number of blocks that the buffer holds.
    fn capacity(&mut self) -> usize {
        self.buffer.bytes().len() / SIZE
    }

    fn request(&mut self, op: u16, address: u32, count: usize) -> Result<(), BlockError> {
        let count = u32::try_from(count).map_err(|_| BlockError::BadRequest)?;
        let payload = buffer_request(self.buffer.index(), address, count);
        let outcome = self.sys.send(self.driver, op, &payload, &mut []);
        let SendOutcome::Replied { code, .. } = outcome else {
            return Err(BlockError::DriverFailed);
        };
        result_of(code)
    }
}

impl<S: Sys, B: SharedMemory, const SIZE: usize> BlockDevice<SIZE>
    for BufferedBlockDevice<'_, S, B, SIZE>
{
    type Error = BlockError;
    type Align = hs_sophron_block_device::A4;

    fn read(
        &mut self,
        block_address: u32,
        data: &mut [Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), BlockError> {
        let capacity = self.capacity().max(1);
        let mut address = block_address;
        for group in data.chunks_mut(capacity) {
            self.request(OP_READ_BUFFER, address, group.len())?;
            let bytes = self.buffer.bytes();
            for (block, source) in group.iter_mut().zip(bytes.chunks_exact(SIZE)) {
                block.copy_from_slice(source);
            }
            let step = u32::try_from(group.len()).map_err(|_| BlockError::BadRequest)?;
            address = address.checked_add(step).ok_or(BlockError::BadRequest)?;
        }
        Ok(())
    }

    fn write(
        &mut self,
        block_address: u32,
        data: &[Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), BlockError> {
        let capacity = self.capacity().max(1);
        let mut address = block_address;
        for group in data.chunks(capacity) {
            let bytes = self.buffer.bytes();
            for (block, target) in group.iter().zip(bytes.chunks_exact_mut(SIZE)) {
                target.copy_from_slice(&**block);
            }
            self.request(OP_WRITE_BUFFER, address, group.len())?;
            let step = u32::try_from(group.len()).map_err(|_| BlockError::BadRequest)?;
            address = address.checked_add(step).ok_or(BlockError::BadRequest)?;
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, BlockError> {
        let mut reply = [0u8; 8];
        let outcome = self.sys.send(self.driver, OP_SIZE, &[], &mut reply);
        let SendOutcome::Replied { code, len } = outcome else {
            return Err(BlockError::DriverFailed);
        };
        result_of(code)?;
        if len != reply.len() {
            return Err(BlockError::BadRequest);
        }
        Ok(u64::from_le_bytes(reply))
    }
}

/// No shared buffer, for a block driver task whose clients move every block in chunks.
pub struct NoBuffer;

impl SharedMemory for NoBuffer {
    fn index(&self) -> u8 {
        u8::MAX
    }

    fn bytes(&mut self) -> &mut [u8] {
        &mut []
    }
}

/// The block that the driver holds between the chunks of one read or one write of a client.
#[derive(Clone, Copy)]
struct Staged<A: hs_sophron_block_device::Alignment, const SIZE: usize> {
    address: Option<u32>,
    block: Aligned<A, [u8; SIZE]>,
    filled: usize,
}

impl<A: hs_sophron_block_device::Alignment, const SIZE: usize> Staged<A, SIZE> {
    const EMPTY: Staged<A, SIZE> = Staged {
        address: None,
        block: Aligned([0; SIZE]),
        filled: 0,
    };
}

/// The work of a request: what the device does, and what the reply gives.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    /// The size of the range of the client.
    Size,
    /// The read of one block of the device, for the first chunk of a chunked read: the device block
    /// and the block address of the client.
    ReadChunk(u32, u32),
    /// The write of the staged block of the client to one block of the device.
    WriteStaged(u32),
    /// The read of `count` blocks into a shared buffer: the buffer, the device block, the count and
    /// the blocks that are done.
    ReadBuffer(u8, u32, u32, u32),
    /// The write of `count` blocks from a shared buffer.
    WriteBuffer(u8, u32, u32, u32),
}

/// A request that the driver holds: the sender, its client slot and its work.
#[derive(Clone, Copy)]
struct Held {
    sender: TaskId,
    slot: usize,
    work: Work,
}

/// The state of one client of the driver.
struct Client<A: hs_sophron_block_device::Alignment, const SIZE: usize> {
    entry: BlockClient,
    reading: Staged<A, SIZE>,
    writing: Staged<A, SIZE>,
    held: Option<Held>,
}

/// The driver side: serves the operations of a split-phase block device to the clients that the
/// manifest names, each on its own range of blocks (SPH-PORT-036). It holds at most one request of
/// each client, serves the waiting client of the highest priority first (SPH-PORT-052), and moves
/// the blocks of a client with a shared buffer directly between the buffer and the device
/// (SPH-PORT-053). It does not wait for the device (SPH-PORT-051).
pub struct BlockServer<
    D: SplitDevice<SIZE>,
    B: SharedMemory,
    const SIZE: usize,
    const CLIENTS: usize,
    const BUFFERS: usize,
> {
    device: D,
    clients: [Client<D::Align, SIZE>; CLIENTS],
    buffers: [(BlockBufferGrant, B); BUFFERS],
    running: Option<Held>,
    wake_after: Option<u32>,
}

impl<
    D: SplitDevice<SIZE>,
    B: SharedMemory,
    const SIZE: usize,
    const CLIENTS: usize,
    const BUFFERS: usize,
> BlockServer<D, B, SIZE, CLIENTS, BUFFERS>
{
    /// Creates a server that owns `device`, serves the clients of `clients`, and holds the shared
    /// buffers of its clients, each with its grant.
    pub fn new(
        device: D,
        clients: [BlockClient; CLIENTS],
        buffers: [(BlockBufferGrant, B); BUFFERS],
    ) -> BlockServer<D, B, SIZE, CLIENTS, BUFFERS> {
        BlockServer {
            device,
            clients: clients.map(|entry| Client {
                entry,
                reading: Staged::EMPTY,
                writing: Staged::EMPTY,
                held: None,
            }),
            buffers,
            running: None,
            wake_after: None,
        }
    }

    /// Tells whether an operation of the device runs: the task then waits for the interrupt of the
    /// device or for its timer, and calls [`BlockServer::poll`] (SPH-PORT-051).
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// The time in microseconds after which the device asked to be asked again, when the last
    /// progress question of the running operation gave one. The task arms its timer for it.
    pub fn wake_after(&self) -> Option<u32> {
        self.wake_after
    }

    /// Serves one request. It replies at once, or holds the request until its operation ends.
    pub fn handle<S: Sys>(&mut self, sys: &S, request: &Incoming) {
        let bytes = request.payload.as_slice().unwrap_or(&[]);
        let mut reply = [0u8; MAX_PAYLOAD];
        let outcome = self.accept(request.sender, request.op, bytes, &mut reply);
        if let Some((code, len)) = outcome {
            let _ = sys.reply(request.sender, code, reply.get(..len).unwrap_or(&[]));
        }
        self.start_next(sys);
        self.poll(sys);
    }

    /// Gives the reply of a request that ends at once, or holds the request and gives `None`.
    fn accept(
        &mut self,
        sender: TaskId,
        op: u16,
        bytes: &[u8],
        reply: &mut [u8],
    ) -> Option<(u16, usize)> {
        let Some(slot) = self.slot_of(sender.index) else {
            return Some((CODE_NOT_CLIENT, 0));
        };
        let Some(client) = self.clients.get(slot) else {
            return Some((CODE_NOT_CLIENT, 0));
        };
        if client.held.is_some() {
            // A client sends one request at a time, so a second request while one is held is a
            // defect of the client.
            return Some((CODE_BAD_REQUEST, 0));
        }
        let work = match op {
            OP_SIZE => Ok(Work::Size),
            OP_READ => self.chunked_read(slot, bytes, reply),
            OP_WRITE => self.chunked_write(slot, bytes),
            OP_READ_BUFFER => self.buffer_work(slot, sender, bytes, true),
            OP_WRITE_BUFFER => self.buffer_work(slot, sender, bytes, false),
            _ => Err((CODE_UNKNOWN, 0)),
        };
        let work = match work {
            Ok(work) => work,
            Err(answer) => return Some(answer),
        };
        if let Some(client) = self.clients.get_mut(slot) {
            client.held = Some(Held { sender, slot, work });
        }
        None
    }

    /// Gives the slot of a client task.
    fn slot_of(&self, task: TaskIndex) -> Option<usize> {
        for (slot, client) in self.clients.iter().enumerate() {
            if client.entry.client == task {
                return Some(slot);
            }
        }
        None
    }

    /// Gives the device block of block `address` of the range of client `slot`, for `count` blocks.
    fn device_block(&self, slot: usize, address: u32, count: u32) -> Option<u32> {
        let entry = self.clients.get(slot)?.entry;
        let end = address.checked_add(count)?;
        if count == 0 || end > entry.blocks {
            return None;
        }
        entry.first_block.checked_add(address)
    }

    /// Gives a chunk of the block that the client holds, or the work of the read of the block for
    /// the first chunk.
    fn chunked_read(
        &mut self,
        slot: usize,
        bytes: &[u8],
        reply: &mut [u8],
    ) -> Result<Work, (u16, usize)> {
        let Some((address, offset)) = parse_header(bytes) else {
            return Err((CODE_BAD_REQUEST, 0));
        };
        let Some(device) = self.device_block(slot, address, 1) else {
            return Err((CODE_OUT_OF_RANGE, 0));
        };
        let Some(client) = self.clients.get_mut(slot) else {
            return Err((CODE_NOT_CLIENT, 0));
        };
        let held = client.reading.address == Some(address) && offset != 0;
        if held {
            return Err(chunk(&client.reading, offset, reply));
        }
        client.reading.address = None;
        if offset != 0 {
            return Err((CODE_BAD_REQUEST, 0));
        }
        Ok(Work::ReadChunk(device, address))
    }

    /// Collects the chunks of one block in order, and gives the work of its write when it is
    /// complete.
    fn chunked_write(&mut self, slot: usize, bytes: &[u8]) -> Result<Work, (u16, usize)> {
        let Some((address, offset)) = parse_header(bytes) else {
            return Err((CODE_BAD_REQUEST, 0));
        };
        let Some(device) = self.device_block(slot, address, 1) else {
            return Err((CODE_OUT_OF_RANGE, 0));
        };
        let Some(client) = self.clients.get_mut(slot) else {
            return Err((CODE_NOT_CLIENT, 0));
        };
        let data = bytes.get(HEADER_BYTES..).unwrap_or(&[]);
        let staged = &mut client.writing;
        let in_order = offset == 0 || (staged.address == Some(address) && offset == staged.filled);
        let end = offset.saturating_add(data.len());
        let Some(target) = staged.block.get_mut(offset..end) else {
            staged.address = None;
            return Err((CODE_BAD_REQUEST, 0));
        };
        if !in_order {
            staged.address = None;
            return Err((CODE_BAD_REQUEST, 0));
        }
        target.copy_from_slice(data);
        staged.address = Some(address);
        staged.filled = end;
        if end < SIZE {
            return Err((CODE_DONE, 0));
        }
        staged.address = None;
        if client.reading.address == Some(address) {
            client.reading.address = None;
        }
        Ok(Work::WriteStaged(device))
    }

    /// Gives the work of a buffer request of client `slot`: the buffer shall be a buffer of the
    /// client, and the blocks shall fit in it and in the range of the client.
    fn buffer_work(
        &mut self,
        slot: usize,
        sender: TaskId,
        bytes: &[u8],
        read: bool,
    ) -> Result<Work, (u16, usize)> {
        let Some((buffer, address, count)) = parse_buffer_request(bytes) else {
            return Err((CODE_BAD_REQUEST, 0));
        };
        let mut granted = false;
        for (grant, _) in &self.buffers {
            let fits =
                grant.index == buffer && grant.client == sender.index && count <= grant.blocks;
            granted |= fits;
        }
        if !granted {
            return Err((CODE_BAD_REQUEST, 0));
        }
        let Some(device) = self.device_block(slot, address, count) else {
            return Err((CODE_OUT_OF_RANGE, 0));
        };
        if let Some(client) = self.clients.get_mut(slot) {
            // A write can change the block that the driver holds for a chunked read.
            if !read {
                client.reading.address = None;
            }
        }
        if read {
            return Ok(Work::ReadBuffer(buffer, device, count, 0));
        }
        Ok(Work::WriteBuffer(buffer, device, count, 0))
    }

    /// Starts the held request of the waiting client of the highest priority, when no operation
    /// runs (SPH-PORT-052). A request that the device refuses gets its reply here.
    fn start_next<S: Sys>(&mut self, sys: &S) {
        if self.running.is_some() {
            return;
        }
        let mut chosen: Option<usize> = None;
        for (slot, client) in self.clients.iter().enumerate() {
            let Some(_) = client.held else {
                continue;
            };
            let higher = chosen
                .and_then(|best| self.clients.get(best))
                .is_none_or(|best| client.entry.priority < best.entry.priority);
            if higher {
                chosen = Some(slot);
            }
        }
        let Some(slot) = chosen else {
            return;
        };
        let Some(held) = self
            .clients
            .get_mut(slot)
            .and_then(|client| client.held.take())
        else {
            return;
        };
        if self.start(held) {
            self.running = Some(held);
            return;
        }
        let _ = sys.reply(held.sender, CODE_DEVICE, &[]);
    }

    /// Starts the device operation of a request, or of its next block. Gives false when the device
    /// refuses it.
    fn start(&mut self, held: Held) -> bool {
        match held.work {
            Work::Size => self.device.start_size().is_ok(),
            Work::ReadChunk(device, _) => self.device.start_read(device).is_ok(),
            Work::WriteStaged(device) => {
                let Some(client) = self.clients.get(held.slot) else {
                    return false;
                };
                self.device
                    .start_write(device, &client.writing.block)
                    .is_ok()
            }
            Work::ReadBuffer(_, device, _, done) => {
                let Some(block) = device.checked_add(done) else {
                    return false;
                };
                self.device.start_read(block).is_ok()
            }
            Work::WriteBuffer(buffer, device, _, done) => {
                self.start_buffer_write(buffer, device, done)
            }
        }
    }

    /// Starts the write of block `done` of a buffer write: the block goes from the buffer to the
    /// device.
    fn start_buffer_write(&mut self, buffer: u8, device: u32, done: u32) -> bool {
        let Some(block) = device.checked_add(done) else {
            return false;
        };
        let mut staged: Aligned<D::Align, [u8; SIZE]> = Aligned([0; SIZE]);
        let Some(bytes) = self.buffer_block(buffer, done) else {
            return false;
        };
        staged.copy_from_slice(bytes);
        self.device.start_write(block, &staged).is_ok()
    }

    /// Gives the bytes of block `index` of shared buffer `buffer`.
    fn buffer_block(&mut self, buffer: u8, index: u32) -> Option<&mut [u8]> {
        let start = usize::try_from(index).ok()?.checked_mul(SIZE)?;
        let end = start.checked_add(SIZE)?;
        for (grant, memory) in &mut self.buffers {
            if grant.index == buffer {
                return memory.bytes().get_mut(start..end);
            }
        }
        None
    }

    /// Asks the device for the progress of the operation that runs. When the operation of the
    /// last block of a request ended, it replies to the request, and starts the request of the next
    /// waiting client. The device runs one step at each question, so the task calls it at each
    /// interrupt of the device and at each expiry of its timer.
    pub fn poll<S: Sys>(&mut self, sys: &S) {
        let before = self.running.map(|held| held.work);
        self.step(sys);
        // An operation that the step started has not answered a progress question, so the task
        // does not know whether to wait for its interrupt or for its timer: ask it one time.
        let started = self.running.is_some() && self.running.map(|held| held.work) != before;
        if started {
            self.step(sys);
        }
    }

    /// One progress question to the device, and the reply and the next start when it ended.
    fn step<S: Sys>(&mut self, sys: &S) {
        self.wake_after = None;
        let Some(held) = self.running else {
            self.start_next(sys);
            return;
        };
        let result = match self.device.progress() {
            Progress::Done(result) => result,
            Progress::Wait(microseconds) => {
                self.wake_after = Some(microseconds);
                return;
            }
            Progress::Busy | Progress::Idle => return,
        };
        self.running = None;
        if result.is_err() {
            let _ = sys.reply(held.sender, CODE_DEVICE, &[]);
            self.start_next(sys);
            return;
        }
        if let Some(next) = self.next_block(held) {
            if self.start(next) {
                self.running = Some(next);
                return;
            }
            let _ = sys.reply(held.sender, CODE_DEVICE, &[]);
            self.start_next(sys);
            return;
        }
        let mut reply = [0u8; MAX_PAYLOAD];
        let (code, len) = self.finish(held, &mut reply);
        let _ = sys.reply(held.sender, code, reply.get(..len).unwrap_or(&[]));
        self.start_next(sys);
    }

    /// Takes the block of a buffer read that ended into the buffer, and gives the request of its
    /// next block, or `None` when the request is complete.
    fn next_block(&mut self, held: Held) -> Option<Held> {
        let (work, done, count) = match held.work {
            Work::ReadBuffer(buffer, device, count, done) => {
                let mut block: Aligned<D::Align, [u8; SIZE]> = Aligned([0; SIZE]);
                self.device.take_read(&mut block);
                if let Some(target) = self.buffer_block(buffer, done) {
                    target.copy_from_slice(&*block);
                }
                let next = done.saturating_add(1);
                (Work::ReadBuffer(buffer, device, count, next), next, count)
            }
            Work::WriteBuffer(buffer, device, count, done) => {
                let next = done.saturating_add(1);
                (Work::WriteBuffer(buffer, device, count, next), next, count)
            }
            _ => return None,
        };
        if done >= count {
            return None;
        }
        Some(Held { work, ..held })
    }

    /// Gives the reply of a request whose last operation ended.
    fn finish(&mut self, held: Held, reply: &mut [u8]) -> (u16, usize) {
        match held.work {
            Work::Size => {
                let blocks = self
                    .clients
                    .get(held.slot)
                    .map_or(0, |client| client.entry.blocks);
                let bytes = u64::from(blocks).saturating_mul(SIZE as u64);
                let device = self.device.take_size();
                if let Some(target) = reply.get_mut(..8) {
                    target.copy_from_slice(&bytes.min(device).to_le_bytes());
                }
                (CODE_DONE, 8)
            }
            Work::ReadChunk(_, address) => {
                let Some(client) = self.clients.get_mut(held.slot) else {
                    return (CODE_NOT_CLIENT, 0);
                };
                self.device.take_read(&mut client.reading.block);
                client.reading.address = Some(address);
                chunk(&client.reading, 0, reply)
            }
            _ => (CODE_DONE, 0),
        }
    }
}

/// Gives the chunk at `offset` of a block that the driver holds for a client.
fn chunk<A: hs_sophron_block_device::Alignment, const SIZE: usize>(
    staged: &Staged<A, SIZE>,
    offset: usize,
    reply: &mut [u8],
) -> (u16, usize) {
    let end = offset.saturating_add(READ_CHUNK).min(SIZE);
    let (Some(source), Some(target)) = (
        staged.block.get(offset..end),
        reply.get_mut(..end.saturating_sub(offset)),
    ) else {
        return (CODE_BAD_REQUEST, 0);
    };
    target.copy_from_slice(source);
    (CODE_DONE, source.len())
}
