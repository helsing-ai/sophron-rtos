// @relation(SPH-LIB-RTT-001, SPH-LIB-RTT-002, SPH-LIB-RTT-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A console that a debugger reads through the debug port: one SEGGER RTT up-buffer in the data
//! region of the task that writes.
//!
//! A task calls [`take`] one time, and writes through the `embedded-io` `Write` of the [`Rtt`] that it
//! gets. A debugger finds the control block `_SEGGER_RTT` by its identifier, or by the symbol in the
//! executable, and reads the bytes between the read offset and the write offset. The memory protection
//! unit does not filter the debug port, so the buffer needs no grant (SPH-LIB-RTT-001).
//!
//! A write puts the bytes that fit, drops the others, and reports each byte as written. It never
//! waits for a debugger, and it never fails (SPH-LIB-RTT-002).
//!
//! The symbol `_SEGGER_RTT` covers the control block and the storage of the up-buffer, so a bench
//! recipe reads both in one read of the symbol (SPH-LIB-RTT-003).
//!
//! # Example
//!
//! ```rust
//! use embedded_io::Write;
//!
//! let mut console = hs_sophron_rtt::take().unwrap_or_else(|| unreachable!("the first take"));
//! console.write_all(b"console: RTT up-buffer in task data\n").unwrap_or_else(|_| unreachable!());
//! assert!(hs_sophron_rtt::take().is_none());
//! ```
//!
//! # Requirements
//!
//! SPH-LIB-RTT-001, SPH-LIB-RTT-002 and SPH-LIB-RTT-003.
#![cfg_attr(not(test), no_std)]

use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, AtomicU32, Ordering, fence};
use embedded_io::{ErrorType, Write};

/// The size of the up-buffer in bytes. A debugger that does not read sees the first
/// `BUFFER_BYTES - 1` bytes, because a full ring keeps one byte free.
pub const BUFFER_BYTES: usize = 2048;

/// The identifier that a debugger searches for: `SEGGER RTT` and zero bytes, 16 bytes in all.
pub const ID: [u8; 16] = *b"SEGGER RTT\0\0\0\0\0\0";

/// The flags of the up-buffer: mode 1 of the SEGGER RTT protocol, "no block, trim". A write puts the
/// bytes that fit and drops the rest.
const FLAGS_NO_BLOCK_TRIM: u32 = 1;

/// The name of the up-buffer, which a debugger shows.
static NAME: &[u8] = b"Terminal\0";

/// The descriptor of one buffer, in the layout of the SEGGER RTT protocol. On a 32-bit target each
/// field is one 32-bit word.
#[repr(C)]
pub struct Descriptor {
    name: AtomicPtr<u8>,
    storage: AtomicPtr<u8>,
    size: AtomicU32,
    write: AtomicU32,
    read: AtomicU32,
    flags: AtomicU32,
}

/// The control block with one up-buffer and no down-buffer, followed by the storage of the
/// up-buffer.
#[repr(C)]
pub struct ControlBlock<const N: usize> {
    id: [AtomicU8; 16],
    max_up: AtomicU32,
    max_down: AtomicU32,
    up: Descriptor,
    storage: [AtomicU8; N],
}

impl<const N: usize> ControlBlock<N> {
    /// Gives a control block with each byte zero. A debugger does not find it until
    /// [`take`] starts it.
    #[allow(
        clippy::new_without_default,
        reason = "a static needs a const constructor"
    )]
    pub const fn new() -> ControlBlock<N> {
        ControlBlock {
            id: [const { AtomicU8::new(0) }; 16],
            max_up: AtomicU32::new(0),
            max_down: AtomicU32::new(0),
            up: Descriptor {
                name: AtomicPtr::new(core::ptr::null_mut()),
                storage: AtomicPtr::new(core::ptr::null_mut()),
                size: AtomicU32::new(0),
                write: AtomicU32::new(0),
                read: AtomicU32::new(0),
                flags: AtomicU32::new(0),
            },
            storage: [const { AtomicU8::new(0) }; N],
        }
    }

    /// Writes each field of the control block, then the identifier, so that a debugger never finds
    /// a block that is not complete (SPH-LIB-RTT-003).
    fn start(&self) {
        self.max_up.store(1, Ordering::Relaxed);
        self.max_down.store(0, Ordering::Relaxed);
        self.up
            .name
            .store(NAME.as_ptr().cast_mut(), Ordering::Relaxed);
        self.up.storage.store(
            self.storage.as_ptr().cast::<u8>().cast_mut(),
            Ordering::Relaxed,
        );
        // The size is a constant of the crate, far below 2^32.
        self.up.size.store(N as u32, Ordering::Relaxed);
        self.up.write.store(0, Ordering::Relaxed);
        self.up.read.store(0, Ordering::Relaxed);
        self.up.flags.store(FLAGS_NO_BLOCK_TRIM, Ordering::Relaxed);
        // A barrier, not only a compiler fence: the debugger is another observer of the memory.
        fence(Ordering::Release);
        for (byte, value) in self.id.iter().zip(ID) {
            byte.store(value, Ordering::Relaxed);
        }
    }

    /// Gives the writer of the up-buffer.
    fn writer(&self) -> Rtt<'_> {
        Rtt {
            descriptor: &self.up,
            storage: &self.storage,
        }
    }
}

/// The control block of the task. The symbol is the name that a debugger and a bench recipe look
/// for.
// SAFETY: no other symbol of the executable has this name: this crate holds the only RTT control
// block of a task executable (SPH-LIB-RTT-003).
#[unsafe(no_mangle)]
static _SEGGER_RTT: ControlBlock<BUFFER_BYTES> = ControlBlock::new();

/// Set by the first [`take`]: the up-buffer has one writer.
static TAKEN: AtomicBool = AtomicBool::new(false);

/// Starts the control block and gives the writer of the up-buffer on the first call, and `None` on
/// each later call. The task data is set again at each start of the task, so a restarted task
/// starts the block again.
pub fn take() -> Option<Rtt<'static>> {
    if TAKEN.swap(true, Ordering::Relaxed) {
        return None;
    }
    _SEGGER_RTT.start();
    Some(_SEGGER_RTT.writer())
}

/// The writer of an up-buffer.
pub struct Rtt<'a> {
    descriptor: &'a Descriptor,
    storage: &'a [AtomicU8],
}

impl ErrorType for Rtt<'_> {
    type Error = core::convert::Infallible;
}

impl Write for Rtt<'_> {
    /// Puts the bytes that fit, drops the others, and reports each byte as written
    /// (SPH-LIB-RTT-002).
    fn write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
        let write = self.descriptor.write.load(Ordering::Relaxed) as usize;
        let read = self.descriptor.read.load(Ordering::Relaxed) as usize;
        let next = put(self.storage, write, read, bytes);
        // The bytes reach the memory before the debugger sees the new write offset.
        fence(Ordering::Release);
        // The offset is below the size of the buffer, which fits in 32 bits.
        self.descriptor.write.store(next as u32, Ordering::Relaxed);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Copies the bytes that fit into the ring `storage` from the write offset `write`, and gives the new
/// write offset. The ring keeps one byte free, so the write offset equals the read offset only when
/// the ring is empty. When an offset is not smaller than the size of the ring, the ring takes no byte.
fn put(storage: &[AtomicU8], write: usize, read: usize, bytes: &[u8]) -> usize {
    let size = storage.len();
    let offsets_valid = write < size && read < size;
    if !offsets_valid {
        return write;
    }
    let free = if read > write {
        read - write - 1
    } else {
        size - write + read - 1
    };
    let mut next = write;
    for value in bytes.iter().take(free) {
        if let Some(byte) = storage.get(next) {
            byte.store(*value, Ordering::Relaxed);
        }
        next = (next + 1) % size;
    }
    next
}

#[cfg(test)]
mod tests;
