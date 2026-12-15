// @relation(SPH-PORT-032, SPH-PORT-044, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Transfers by a DMA task between QM tasks (SPH-PORT-044).
//!
//! A DMA task owns the DMA engines, and starts a transfer for a client only between buffers that the
//! system gives to that client: [`DmaServer`]. The client names a buffer by its index and never by
//! its address; [`RemoteDma`] sends the request. The table of the buffers of each client comes from
//! the start code of the DMA task (SPH-BLD-019).

use hs_sophron_task::{DmaGrant, Incoming, SendOutcome, Sys, TaskIndex};

/// Copies between two buffers of the client. The payload is the stream, the source buffer, its
/// offset, the destination buffer, its offset and the length: one byte, one byte, a u32, one byte, a
/// u32 and a u32, little-endian.
pub const OP_COPY: u16 = 64;

/// The copy completed.
pub const CODE_DONE: u16 = 0;
/// The DMA task does not serve the operation code.
pub const CODE_UNKNOWN: u16 = 1;
/// A buffer is not a buffer of the sender, or a span leaves its buffer (SPH-PORT-044).
pub const CODE_NOT_GRANTED: u16 = 2;
/// The payload is malformed.
pub const CODE_BAD_REQUEST: u16 = 3;
/// The engine reported an error.
pub const CODE_ENGINE: u16 = 4;

/// The size of a copy request.
const COPY_BYTES: usize = 15;

/// A copy between two buffers of one client, as the DMA task gives it to the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copy {
    /// The stream.
    pub stream: u8,
    /// The address of the first source byte.
    pub source: u32,
    /// The address of the first destination byte.
    pub destination: u32,
    /// The number of bytes.
    pub len: u32,
}

/// The engines that a DMA task drives.
pub trait Engine {
    /// The error of a transfer.
    type Error;
    /// Copies with the stream, and waits until the copy completes.
    fn copy(&mut self, copy: Copy) -> Result<(), Self::Error>;
}

/// A span of a buffer: the index of the buffer, an offset and a length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// The index of the buffer in the manifest.
    pub buffer: u8,
    /// The offset of the first byte in the buffer.
    pub offset: u32,
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

/// Reads a copy request: the stream, the source span, the destination span and the length.
pub fn parse_copy(payload: &[u8]) -> Option<(u8, Span, Span, u32)> {
    if payload.len() != COPY_BYTES {
        return None;
    }
    let stream = *payload.first()?;
    let source = Span {
        buffer: *payload.get(1)?,
        offset: word(payload, 2)?,
    };
    let destination = Span {
        buffer: *payload.get(6)?,
        offset: word(payload, 7)?,
    };
    Some((stream, source, destination, word(payload, 11)?))
}

/// Writes a copy request.
pub fn encode_copy(stream: u8, source: Span, destination: Span, len: u32) -> [u8; COPY_BYTES] {
    let mut bytes = [0u8; COPY_BYTES];
    bytes[0] = stream;
    bytes[1] = source.buffer;
    bytes[2..6].copy_from_slice(&source.offset.to_le_bytes());
    bytes[6] = destination.buffer;
    bytes[7..11].copy_from_slice(&destination.offset.to_le_bytes());
    bytes[11..15].copy_from_slice(&len.to_le_bytes());
    bytes
}

/// The driver side: starts each transfer of a client only between buffers of that client.
pub struct DmaServer<'grants, E: Engine> {
    engine: E,
    grants: &'grants [DmaGrant],
}

impl<'grants, E: Engine> DmaServer<'grants, E> {
    /// Creates a server that drives `engine` for the buffers of `grants`.
    pub fn new(engine: E, grants: &'grants [DmaGrant]) -> DmaServer<'grants, E> {
        DmaServer { engine, grants }
    }

    /// Gives the engine back.
    pub fn release(self) -> E {
        self.engine
    }

    /// Gives the address of `len` bytes from `span` in a buffer of `client`, when the system gives
    /// the buffer to that client and the bytes lie in it.
    fn address(&self, client: TaskIndex, span: Span, len: u32) -> Option<u32> {
        for grant in self.grants {
            let mine = grant.index == span.buffer && grant.client == client;
            if !mine {
                continue;
            }
            let end = span.offset.checked_add(len)?;
            if end > grant.size {
                return None;
            }
            return grant.base.checked_add(span.offset);
        }
        None
    }

    /// Decides one request, and starts the transfer when the request is valid.
    pub fn decide(&mut self, sender: TaskIndex, op: u16, payload: &[u8]) -> u16 {
        if op != OP_COPY {
            return CODE_UNKNOWN;
        }
        let Some((stream, source, destination, len)) = parse_copy(payload) else {
            return CODE_BAD_REQUEST;
        };
        let source = self.address(sender, source, len);
        let destination = self.address(sender, destination, len);
        let (Some(source), Some(destination)) = (source, destination) else {
            return CODE_NOT_GRANTED;
        };
        let copy = Copy {
            stream,
            source,
            destination,
            len,
        };
        if self.engine.copy(copy).is_err() {
            return CODE_ENGINE;
        }
        CODE_DONE
    }

    /// Serves one request, and replies to it.
    pub fn handle<S: Sys>(&mut self, sys: &S, request: &Incoming) {
        let payload = request.payload.as_slice().unwrap_or(&[]);
        let code = self.decide(request.sender.index, request.op, payload);
        let _ = sys.reply(request.sender, code, &[]);
    }
}

/// The error of a copy through a DMA task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaError {
    /// A buffer is not a buffer of the caller, or a span leaves its buffer.
    NotGranted,
    /// The engine reported an error.
    Engine,
    /// The DMA task refused the request, or replied with a code that is not known.
    BadRequest,
    /// The DMA task faulted or restarted before it replied.
    DriverFailed,
}

/// The client side: copies through requests to a DMA task.
pub struct RemoteDma<'sys, S: Sys> {
    sys: &'sys S,
    driver: TaskIndex,
}

impl<'sys, S: Sys> RemoteDma<'sys, S> {
    /// Creates the client of the DMA task `driver`. The manifest shall permit the caller to send to
    /// it.
    pub fn new(sys: &'sys S, driver: TaskIndex) -> RemoteDma<'sys, S> {
        RemoteDma { sys, driver }
    }

    /// Copies `len` bytes from `source` to `destination` with `stream`, and waits for the reply.
    pub fn copy(
        &self,
        stream: u8,
        source: Span,
        destination: Span,
        len: u32,
    ) -> Result<(), DmaError> {
        let request = encode_copy(stream, source, destination, len);
        let outcome = self.sys.send(self.driver, OP_COPY, &request, &mut []);
        let SendOutcome::Replied { code, .. } = outcome else {
            return Err(DmaError::DriverFailed);
        };
        if code == CODE_DONE {
            return Ok(());
        }
        if code == CODE_NOT_GRANTED {
            return Err(DmaError::NotGranted);
        }
        if code == CODE_ENGINE {
            return Err(DmaError::Engine);
        }
        Err(DmaError::BadRequest)
    }
}
