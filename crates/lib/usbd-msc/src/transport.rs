// @relation(SPH-LIB-MSC-001, SPH-LIB-MSC-002, SPH-LIB-MSC-003, SPH-LIB-MSC-010, SPH-LIB-MSC-011, SPH-LIB-MSC-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Bulk-Only Transport (USB Mass Storage Class Bulk-Only Transport 1.0): the command block
//! wrapper, the data stage and the command status wrapper of each command, as a state machine over
//! packets. It touches no endpoint and no medium.

use crate::BLOCK;
use crate::scsi::{self, Sense};

/// The signature of a command block wrapper.
const CBW_SIGNATURE: u32 = 0x4342_5355;
/// The signature of a command status wrapper.
const CSW_SIGNATURE: u32 = 0x5342_5355;
/// The length of a command block wrapper.
const CBW_LEN: usize = 31;
/// The length of a command status wrapper.
pub const CSW_LEN: usize = 13;
/// The status of a command status wrapper.
const PASSED: u8 = 0;
const FAILED: u8 = 1;
const PHASE_ERROR: u8 = 2;

/// A block that the transport asks its caller to read or to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockRequest {
    /// Read block `address` of the medium, and give it with [`Transport::read_done`].
    Read(u32),
    /// Write [`Transport::block`] to block `address` of the medium, and tell the result with
    /// [`Transport::write_done`].
    Write(u32),
}

/// The state of the transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Waits for a command block wrapper.
    Command,
    /// Sends the bytes of `data` from `sent`, then the status.
    SendData { len: usize, sent: usize },
    /// A block read is asked: `next` is the next block, `left` the blocks after it.
    Reading { next: u32, left: u32 },
    /// Sends the block that the caller read, from `sent`, then the next block or the status.
    SendBlock { next: u32, left: u32, sent: usize },
    /// Receives the bytes of the next block of a write.
    ReceiveBlock {
        next: u32,
        left: u32,
        received: usize,
    },
    /// A block write is asked.
    Writing { next: u32, left: u32 },
    /// Receives and drops the data stage that the host sends and the command does not take.
    Discard { left: usize },
    /// Sends the status, after a stall of the IN endpoint when `stall` is set.
    Status { stall: bool },
    /// The command block wrapper was invalid: both endpoints stay stalled until a reset
    /// (SPH-LIB-MSC-002).
    Stalled,
}

/// The transport of one logical unit of `blocks` blocks.
pub struct Transport {
    blocks: u32,
    vendor: [u8; 8],
    product: [u8; 16],
    state: State,
    tag: u32,
    expected: u32,
    host_sends: bool,
    moved: u32,
    status: u8,
    sense: Sense,
    data: [u8; 36],
    block: [u8; BLOCK],
    request: Option<BlockRequest>,
}

impl Transport {
    /// Creates the transport of a medium of `blocks` blocks of [`BLOCK`] bytes.
    pub fn new(blocks: u32, vendor: [u8; 8], product: [u8; 16]) -> Transport {
        Transport {
            blocks,
            vendor,
            product,
            state: State::Command,
            tag: 0,
            expected: 0,
            host_sends: false,
            moved: 0,
            status: PASSED,
            sense: scsi::NO_SENSE,
            data: [0; 36],
            block: [0; BLOCK],
            request: None,
        }
    }

    /// Ends each command, and clears the stall of an invalid wrapper: the Bulk-Only Mass Storage
    /// Reset (SPH-LIB-MSC-001).
    pub fn reset(&mut self) {
        self.state = State::Command;
        self.request = None;
    }

    /// Tells whether both endpoints shall stay stalled (SPH-LIB-MSC-002).
    pub fn stalled(&self) -> bool {
        self.state == State::Stalled
    }

    /// The block that the transport asks its caller to read or to write, when one is asked
    /// (SPH-LIB-MSC-012).
    pub fn request(&self) -> Option<BlockRequest> {
        self.request
    }

    /// The block buffer: the block to write for [`BlockRequest::Write`].
    pub fn block(&self) -> &[u8; BLOCK] {
        &self.block
    }

    /// Gives the block that the caller read, or `None` when the read failed.
    pub fn read_done(&mut self, block: Option<&[u8; BLOCK]>) {
        let State::Reading { next, left } = self.state else {
            return;
        };
        self.request = None;
        let Some(block) = block else {
            self.fail(scsi::MEDIUM_ERROR);
            return;
        };
        self.block = *block;
        self.state = State::SendBlock {
            next,
            left,
            sent: 0,
        };
    }

    /// Tells the result of the write that the transport asked.
    pub fn write_done(&mut self, ok: bool) {
        let State::Writing { next, left } = self.state else {
            return;
        };
        self.request = None;
        if !ok {
            // The host already sent the failed block, so only the `left` blocks after it remain
            // on the bulk OUT endpoint; `self.moved` keeps only blocks written to the medium so
            // the CSW residue reports the failed and unreceived blocks (SPH-LIB-MSC-003).
            self.status = FAILED;
            self.sense = scsi::MEDIUM_ERROR;
            let discard = (left as usize).saturating_mul(BLOCK);
            self.state = if discard == 0 {
                State::Status { stall: false }
            } else {
                State::Discard { left: discard }
            };
            return;
        }
        self.moved = self.moved.saturating_add(BLOCK as u32);
        if left == 0 {
            self.state = State::Status { stall: false };
            return;
        }
        self.state = State::ReceiveBlock {
            next: next.saturating_add(1),
            left: left - 1,
            received: 0,
        };
    }

    /// Takes the bytes of one bulk OUT packet. Gives false when the transport does not take a
    /// packet now, so that the class leaves it in the endpoint.
    pub fn take_out(&mut self, packet: &[u8]) -> bool {
        match self.state {
            State::Command => {
                self.command(packet);
                true
            }
            State::ReceiveBlock {
                next,
                left,
                received,
            } => {
                let end = received.saturating_add(packet.len()).min(BLOCK);
                let take = end.saturating_sub(received);
                if let (Some(target), Some(source)) =
                    (self.block.get_mut(received..end), packet.get(..take))
                {
                    crate::copy_bytes(target, source);
                }
                if end == BLOCK {
                    self.request = Some(BlockRequest::Write(next));
                    self.state = State::Writing { next, left };
                } else {
                    self.state = State::ReceiveBlock {
                        next,
                        left,
                        received: end,
                    };
                }
                true
            }
            State::Discard { left } => {
                let rest = left.saturating_sub(packet.len());
                self.state = if rest == 0 {
                    State::Status { stall: false }
                } else {
                    State::Discard { left: rest }
                };
                true
            }
            _ => false,
        }
    }

    /// Gives the bytes of the next bulk IN packet into `packet`, at most `packet.len()`: data, then
    /// the status. Gives `None` when the transport has nothing to send now, and `Some(0)` for no
    /// packet but a stall of the IN endpoint, after which the caller asks again.
    pub fn next_in(&mut self, packet: &mut [u8]) -> Option<InPacket> {
        match self.state {
            State::SendData { len, sent } => {
                let end = sent.saturating_add(packet.len()).min(len);
                let count = end.saturating_sub(sent);
                if let (Some(target), Some(source)) =
                    (packet.get_mut(..count), self.data.get(sent..end))
                {
                    crate::copy_bytes(target, source);
                }
                self.moved = self.moved.saturating_add(count as u32);
                if end == len {
                    let short = (len as u32) < self.expected;
                    self.state = State::Status { stall: short };
                } else {
                    self.state = State::SendData { len, sent: end };
                }
                Some(InPacket::Data(count))
            }
            State::SendBlock { next, left, sent } => {
                let end = sent.saturating_add(packet.len()).min(BLOCK);
                let count = end.saturating_sub(sent);
                if let (Some(target), Some(source)) =
                    (packet.get_mut(..count), self.block.get(sent..end))
                {
                    crate::copy_bytes(target, source);
                }
                self.moved = self.moved.saturating_add(count as u32);
                self.state = if end < BLOCK {
                    State::SendBlock {
                        next,
                        left,
                        sent: end,
                    }
                } else if left == 0 {
                    State::Status { stall: false }
                } else {
                    let following = next.saturating_add(1);
                    self.request = Some(BlockRequest::Read(following));
                    State::Reading {
                        next: following,
                        left: left - 1,
                    }
                };
                Some(InPacket::Data(count))
            }
            State::Status { stall: true } => {
                self.state = State::Status { stall: false };
                Some(InPacket::Stall)
            }
            State::Status { stall: false } => {
                let csw = self.status_wrapper();
                if let Some(target) = packet.get_mut(..CSW_LEN) {
                    crate::copy_bytes(target, &csw);
                }
                self.state = State::Command;
                Some(InPacket::Data(CSW_LEN))
            }
            _ => None,
        }
    }

    /// Reads a command block wrapper and starts its command. An invalid wrapper stalls the transport
    /// until a reset (SPH-LIB-MSC-002).
    fn command(&mut self, packet: &[u8]) {
        let signature = packet
            .get(0..4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes);
        if packet.len() != CBW_LEN || signature != Some(CBW_SIGNATURE) {
            self.state = State::Stalled;
            return;
        }
        let word = |at: usize| {
            let mut bytes = [0u8; 4];
            if let Some(source) = packet.get(at..at + 4) {
                crate::copy_bytes(&mut bytes, source);
            }
            u32::from_le_bytes(bytes)
        };
        self.tag = word(4);
        self.expected = word(8);
        self.host_sends = packet.get(12).copied().unwrap_or(0) & 0x80 == 0;
        self.moved = 0;
        self.status = PASSED;
        let length = usize::from(packet.get(14).copied().unwrap_or(0) & 0x1F).min(16);
        let mut cdb = [0u8; 16];
        if let Some(source) = packet.get(15..15 + length) {
            crate::copy_bytes(&mut cdb[..length], source);
        }
        self.execute(&cdb);
    }

    /// Starts one SCSI command (SPH-LIB-MSC-010).
    fn execute(&mut self, cdb: &[u8; 16]) {
        let opcode = cdb[0];
        match opcode {
            scsi::TEST_UNIT_READY | scsi::PREVENT_ALLOW_MEDIUM_REMOVAL | scsi::START_STOP_UNIT => {
                self.no_data();
            }
            scsi::INQUIRY => {
                let data = scsi::inquiry(&self.vendor, &self.product);
                self.send(&data, usize::from(cdb[4]));
            }
            scsi::REQUEST_SENSE => {
                let data = scsi::request_sense(self.sense);
                self.sense = scsi::NO_SENSE;
                self.send(&data, usize::from(cdb[4]));
            }
            scsi::MODE_SENSE_6 => self.send(&scsi::mode_sense(), usize::from(cdb[4])),
            scsi::READ_CAPACITY_10 => self.send(&scsi::read_capacity(self.blocks), 8),
            scsi::READ_FORMAT_CAPACITIES => {
                let allocation = usize::from(u16::from_be_bytes([cdb[7], cdb[8]]));
                self.send(&scsi::read_format_capacities(self.blocks), allocation);
            }
            scsi::READ_10 | scsi::WRITE_10 | scsi::VERIFY_10 => self.block_command(opcode, cdb),
            _ => self.fail(scsi::INVALID_COMMAND),
        }
    }

    /// A command with no data stage. A host that sends or expects data gets phase error
    /// (SPH-LIB-MSC-003).
    fn no_data(&mut self) {
        if self.expected != 0 {
            self.status = PHASE_ERROR;
        }
        self.end_with_status();
    }

    /// Sends at most `allocation` bytes of `data`, and no more than the host expects.
    fn send(&mut self, data: &[u8], allocation: usize) {
        if self.host_sends && self.expected != 0 {
            self.status = PHASE_ERROR;
            self.end_with_status();
            return;
        }
        let len = data
            .len()
            .min(allocation)
            .min(self.expected as usize)
            .min(self.data.len());
        if let (Some(target), Some(source)) = (self.data.get_mut(..len), data.get(..len)) {
            crate::copy_bytes(target, source);
        }
        if len == 0 {
            self.end_with_status();
            return;
        }
        self.state = State::SendData { len, sent: 0 };
    }

    /// Starts a READ (10), a WRITE (10) or a VERIFY (10), after a check that its blocks are inside
    /// the medium and that the host moves its data the right way (SPH-LIB-MSC-003, SPH-LIB-MSC-011).
    fn block_command(&mut self, opcode: u8, cdb: &[u8; 16]) {
        let (address, count) = scsi::block_range(cdb);
        if !scsi::inside(address, count, self.blocks) {
            self.fail(scsi::OUT_OF_RANGE);
            return;
        }
        if opcode == scsi::VERIFY_10 || count == 0 {
            self.end_with_status();
            return;
        }
        let bytes = u64::from(count).saturating_mul(BLOCK as u64);
        let write = opcode == scsi::WRITE_10;
        let mismatch = write != self.host_sends || u64::from(self.expected) != bytes;
        if mismatch {
            self.status = PHASE_ERROR;
            self.end_with_status();
            return;
        }
        if write {
            self.state = State::ReceiveBlock {
                next: address,
                left: count - 1,
                received: 0,
            };
            return;
        }
        self.request = Some(BlockRequest::Read(address));
        self.state = State::Reading {
            next: address,
            left: count - 1,
        };
    }

    /// The command status wrapper of the command that ended (SPH-LIB-MSC-003).
    fn status_wrapper(&self) -> [u8; CSW_LEN] {
        let mut csw = [0u8; CSW_LEN];
        crate::copy_bytes(&mut csw[0..4], &CSW_SIGNATURE.to_le_bytes());
        crate::copy_bytes(&mut csw[4..8], &self.tag.to_le_bytes());
        crate::copy_bytes(
            &mut csw[8..12],
            &self.expected.saturating_sub(self.moved).to_le_bytes(),
        );
        csw[12] = self.status;
        csw
    }

    /// Ends the command with command failed and `sense`. Data that the host still expects to read
    /// is replaced by a stall of the IN endpoint; data that it still sends is dropped.
    fn fail(&mut self, sense: Sense) {
        self.status = FAILED;
        self.sense = sense;
        self.end_with_status();
    }

    /// Goes to the status of the command, through the rest of the data stage of the host.
    fn end_with_status(&mut self) {
        let left = self.expected.saturating_sub(self.moved) as usize;
        self.state = if left == 0 {
            State::Status { stall: false }
        } else if self.host_sends {
            State::Discard { left }
        } else {
            State::Status { stall: true }
        };
    }
}

/// What [`Transport::next_in`] gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InPacket {
    /// Send this many bytes of the packet.
    Data(usize),
    /// Stall the IN endpoint; the host clears it and reads the status.
    Stall,
}
