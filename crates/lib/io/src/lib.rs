// @relation(SPH-PORT-031, SPH-PORT-032, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Byte streams, TCP sockets, block devices and DMA transfers between QM tasks (SPH-PORT-031,
//! SPH-PORT-032, SPH-PORT-033, SPH-PORT-036). The output pins and the delay are in the Safety crate
//! `hs-sophron-safe-io`.
//!
//! A driver task owns a peripheral and serves requests for it. A client task holds no address of the
//! peripheral. It sends requests to the driver task through the `Sys` interface of the kernel, and the
//! crate gives the client the standard embedded traits on top of those requests. This is a QM crate: a
//! console is not part of a safety function.
//!
//! # Use
//!
//! Each module pairs a server for the driver task with a remote handle for the client task.
//!
//! | Module  | Driver side                    | Client side                                      |
//! | ------- | ------------------------------ | ------------------------------------------------ |
//! | crate   | [`serve_writes`]               | [`RemoteWriter`] with the `embedded-io` `Write` trait |
//! | [`block`] | [`block::BlockServer`]       | [`block::RemoteBlockDevice`], [`block::BufferedBlockDevice`] |
//! | [`dma`]   | [`dma::DmaServer`]           | [`dma::RemoteDma`]                               |
//! | [`net`]   | the socket requests          | the `embedded-nal` sockets of the module         |
//!
//! The client and the driver agree on the operation codes only. The manifest of the system decides
//! which client may send to which driver. A request that the driver does not serve gets a result code,
//! and the client sees an error.
//!
//! # Example
//!
//! A DMA client and the DMA task agree on the bytes of a copy request. The client names each buffer
//! by its index and never by its address.
//!
//! ```rust
//! use hs_sophron_io::dma::{Span, encode_copy, parse_copy};
//!
//! let source = Span { buffer: 0, offset: 16 };
//! let destination = Span { buffer: 1, offset: 0 };
//! let request = encode_copy(3, source, destination, 512);
//!
//! assert_eq!(parse_copy(&request), Some((3, source, destination, 512)));
//! // A request of the wrong size is refused.
//! assert_eq!(parse_copy(request.get(..14).unwrap_or(&[])), None);
//! ```
//!
//! For a client and a driver task that run together, see `demos/qemu/src/writer.rs` and
//! `demos/qemu/src/hello.rs`.
//!
//! # Requirements
//!
//! SPH-PORT-031, SPH-PORT-032, SPH-PORT-033 and SPH-PORT-036.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod block;
pub mod dma;
pub mod net;

use embedded_io::{ErrorKind, ErrorType, Write};
use hs_sophron_task::{MAX_PAYLOAD, Received, SendOutcome, Sys, TaskIndex};

/// The operation code of a write request. The payload is the bytes to write.
pub const OP_WRITE: u16 = 1;
/// The result code of a write that the driver completed.
pub const CODE_DONE: u16 = 0;
/// The result code of a request that the driver does not serve.
pub const CODE_UNKNOWN: u16 = 1;

/// A writer that sends its bytes to a driver task.
pub struct RemoteWriter<'sys, S: Sys> {
    sys: &'sys S,
    driver: TaskIndex,
}

impl<'sys, S: Sys> RemoteWriter<'sys, S> {
    /// Creates a writer to the driver task `driver`. The manifest shall permit the caller to send to
    /// it.
    pub fn new(sys: &'sys S, driver: TaskIndex) -> RemoteWriter<'sys, S> {
        RemoteWriter { sys, driver }
    }
}

/// The error of a remote write: the driver task failed or refused the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteError;

impl core::fmt::Display for RemoteError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("the driver task did not complete the write")
    }
}

impl core::error::Error for RemoteError {}

impl embedded_io::Error for RemoteError {
    fn kind(&self) -> ErrorKind {
        ErrorKind::Other
    }
}

impl<S: Sys> ErrorType for RemoteWriter<'_, S> {
    type Error = RemoteError;
}

impl<S: Sys> Write for RemoteWriter<'_, S> {
    /// Sends at most [`MAX_PAYLOAD`] bytes in one request, and gives the number of bytes sent.
    fn write(&mut self, buf: &[u8]) -> Result<usize, RemoteError> {
        let count = buf.len().min(MAX_PAYLOAD);
        let Some(chunk) = buf.get(..count) else {
            return Err(RemoteError);
        };
        let outcome = self.sys.send(self.driver, OP_WRITE, chunk, &mut []);
        let done = outcome
            == SendOutcome::Replied {
                code: CODE_DONE,
                len: 0,
            };
        if !done {
            return Err(RemoteError);
        }
        Ok(count)
    }

    /// The driver completes each write before it replies, so there is nothing to flush.
    fn flush(&mut self) -> Result<(), RemoteError> {
        Ok(())
    }
}

/// Serves write requests to `device` for ever: each request with [`OP_WRITE`] writes its payload,
/// and each other request gets [`CODE_UNKNOWN`] (SPH-PORT-031).
pub fn serve_writes<S: Sys, W: Write>(sys: &S, device: &mut W) -> ! {
    // HA-ALLOW(HA-BOUNDED-LOOP): a driver task serves requests for as long as the system runs.
    loop {
        let received = sys.recv(0, true);
        let Received::Request(request) = received else {
            continue;
        };
        let bytes = request.payload.as_slice().unwrap_or(&[]);
        let mut code = CODE_UNKNOWN;
        if request.op == OP_WRITE {
            let written = device.write_all(bytes);
            code = if written.is_ok() {
                CODE_DONE
            } else {
                CODE_UNKNOWN
            };
        }
        let _ = sys.reply(request.sender, code, &[]);
    }
}
