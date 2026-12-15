// @relation(SPH-LIB-BLK-001, SPH-LIB-BLK-002, SPH-LIB-BLK-003, SPH-LIB-BLK-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Blocking and split-phase block device interfaces for embedded storage.
//!
//! The crate defines how a storage stack talks to a medium (SPH-LIB-BLK-001). [`BlockDevice`] is the
//! blocking interface: each operation returns when it is complete. It has the shape of the async trait
//! of the `block-device-driver` crate, so a storage crate moves between the two by the removal of
//! `async` and `.await`, and nothing else.
//!
//! # Use
//!
//! - Implement [`BlockDevice`] for a medium that a call can wait for, such as a RAM disk or a host file.
//! - Implement [`SplitDevice`] for a driver that must not wait for its device (SPH-LIB-BLK-003). A start
//!   sets up one operation, and [`SplitDevice::progress`] gives a [`Progress`] value without a wait.
//! - Wrap a blocking device in [`Blocking`] to give it the split-phase interface.
//! - Take the block buffer type from the device: it is an `Aligned` array whose alignment is the
//!   associated type `Align`, so that the device can transfer by DMA (SPH-LIB-BLK-002).
//!
//! The crate is `no_std`, holds no `unsafe` code and does not allocate.
//!
//! # Example
//!
//! A device in memory, read through the blocking interface and then through the split-phase wrapper.
//!
//! ```rust
//! use hs_sophron_block_device::{
//!     A4, Aligned, BlockDevice, Blocking, Progress, SplitDevice, block_bytes,
//! };
//!
//! struct Ram {
//!     blocks: [[u8; 4]; 8],
//! }
//!
//! impl BlockDevice<4> for Ram {
//!     type Error = ();
//!     type Align = A4;
//!
//!     fn read(&mut self, address: u32, data: &mut [Aligned<A4, [u8; 4]>]) -> Result<(), ()> {
//!         let first = usize::try_from(address).map_err(|_| ())?;
//!         for (offset, block) in data.iter_mut().enumerate() {
//!             let source = self.blocks.get(first + offset).ok_or(())?;
//!             **block = *source;
//!         }
//!         Ok(())
//!     }
//!
//!     fn write(&mut self, address: u32, data: &[Aligned<A4, [u8; 4]>]) -> Result<(), ()> {
//!         let first = usize::try_from(address).map_err(|_| ())?;
//!         for (offset, block) in data.iter().enumerate() {
//!             *self.blocks.get_mut(first + offset).ok_or(())? = **block;
//!         }
//!         Ok(())
//!     }
//!
//!     fn size(&mut self) -> Result<u64, ()> {
//!         Ok(32)
//!     }
//! }
//!
//! fn main() -> Result<(), ()> {
//!     let mut ram = Ram { blocks: [[0; 4]; 8] };
//!     ram.write(2, &[Aligned([1, 2, 3, 4])])?;
//!
//!     let mut block = [Aligned([0u8; 4])];
//!     ram.read(2, &mut block)?;
//!     assert_eq!(block_bytes(&block[0]), &[1, 2, 3, 4]);
//!
//!     // The wrapper ends each operation at its start.
//!     let mut split = Blocking::new(ram);
//!     assert!(split.start_read(2).is_ok());
//!     assert_eq!(split.progress(), Progress::Done(Ok(())));
//!     let mut copy = Aligned([0u8; 4]);
//!     split.take_read(&mut copy);
//!     assert_eq!(*copy, [1, 2, 3, 4]);
//!     assert_eq!(split.progress(), Progress::Idle);
//!     Ok(())
//! }
//! ```
//!
//! # Requirements
//!
//! SPH-LIB-BLK-001, SPH-LIB-BLK-002, SPH-LIB-BLK-003 and SPH-LIB-BLK-005.
#![no_std]
#![forbid(unsafe_code)]

pub use aligned::{A1, A2, A4, A8, A16, Aligned, Alignment};

/// A device of blocks of `SIZE` bytes. Block addresses start at zero, in units of blocks.
pub trait BlockDevice<const SIZE: usize> {
    /// The error type of the device.
    type Error: core::fmt::Debug;

    /// The alignment of the block buffers, so that the device can transfer by DMA (SPH-LIB-BLK-002).
    type Align: Alignment;

    /// Reads `data.len()` blocks, starting at `block_address`.
    ///
    /// # Errors
    ///
    /// Gives the error of the device.
    fn read(
        &mut self,
        block_address: u32,
        data: &mut [Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), Self::Error>;

    /// Writes `data.len()` blocks, starting at `block_address`.
    ///
    /// # Errors
    ///
    /// Gives the error of the device.
    fn write(
        &mut self,
        block_address: u32,
        data: &[Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), Self::Error>;

    /// Gives the size of the device in bytes.
    ///
    /// # Errors
    ///
    /// Gives the error of the device.
    fn size(&mut self) -> Result<u64, Self::Error>;
}

impl<T: BlockDevice<SIZE>, const SIZE: usize> BlockDevice<SIZE> for &mut T {
    type Error = T::Error;
    type Align = T::Align;

    fn read(
        &mut self,
        block_address: u32,
        data: &mut [Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), Self::Error> {
        (**self).read(block_address, data)
    }

    fn write(
        &mut self,
        block_address: u32,
        data: &[Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), Self::Error> {
        (**self).write(block_address, data)
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        (**self).size()
    }
}

/// Gives the bytes of one block (SPH-LIB-BLK-002). The conversion is safe: an aligned block holds its
/// bytes as an array.
pub fn block_bytes<A: Alignment, const SIZE: usize>(block: &Aligned<A, [u8; SIZE]>) -> &[u8; SIZE] {
    block
}

/// Gives the bytes of one block, for a change.
pub fn block_bytes_mut<A: Alignment, const SIZE: usize>(
    block: &mut Aligned<A, [u8; SIZE]>,
) -> &mut [u8; SIZE] {
    block
}

/// The progress of the operation that a split-phase device started (SPH-LIB-BLK-003).
#[derive(Debug, PartialEq, Eq)]
pub enum Progress<E> {
    /// No operation is started, or its end was reported.
    Idle,
    /// The operation runs; the device reports its next step by its interrupt.
    Busy,
    /// The operation runs, and the device has no interrupt for its next step: ask again after this
    /// number of microseconds.
    Wait(u32),
    /// The operation ended with this result. The device reports the end one time, and is then idle.
    Done(Result<(), E>),
}

/// The refusal of a start: an operation runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Started;

/// A device of blocks of `SIZE` bytes that starts one operation at a time and reports its end later,
/// with no wait (SPH-LIB-BLK-003).
pub trait SplitDevice<const SIZE: usize> {
    /// The error type of the device.
    type Error: core::fmt::Debug;

    /// The alignment of the block buffers (SPH-LIB-BLK-002).
    type Align: Alignment;

    /// Starts the read of the block at `block_address`.
    ///
    /// # Errors
    ///
    /// Gives [`Started`] when an operation runs.
    fn start_read(&mut self, block_address: u32) -> Result<(), Started>;

    /// Starts the write of `data` to the block at `block_address`.
    ///
    /// # Errors
    ///
    /// Gives [`Started`] when an operation runs.
    fn start_write(
        &mut self,
        block_address: u32,
        data: &Aligned<Self::Align, [u8; SIZE]>,
    ) -> Result<(), Started>;

    /// Starts the question of the size of the device.
    ///
    /// # Errors
    ///
    /// Gives [`Started`] when an operation runs.
    fn start_size(&mut self) -> Result<(), Started>;

    /// Gives the progress of the started operation, with no wait for the device.
    fn progress(&mut self) -> Progress<Self::Error>;

    /// Copies the block of the last read into `data` when the last operation was a read that ended
    /// without an error. In each other case, it sets each byte of `data` to zero, so that the buffer
    /// of the device gives no block of an earlier operation (SPH-LIB-BLK-005).
    fn take_read(&mut self, data: &mut Aligned<Self::Align, [u8; SIZE]>);

    /// Gives the size in bytes that the last size question that ended without an error found.
    fn take_size(&self) -> u64;
}

/// A blocking device as a split-phase device: each operation ends at its start (SPH-LIB-BLK-003).
pub struct Blocking<D: BlockDevice<SIZE>, const SIZE: usize> {
    device: D,
    /// The result of the operation whose end the device has not reported.
    held: Option<Result<(), D::Error>>,
    block: Aligned<D::Align, [u8; SIZE]>,
    /// True when the last operation was a read that ended without an error (SPH-LIB-BLK-005).
    read_done: bool,
    size: u64,
}

impl<D: BlockDevice<SIZE>, const SIZE: usize> Blocking<D, SIZE> {
    /// Wraps a blocking device.
    pub fn new(device: D) -> Blocking<D, SIZE> {
        Blocking {
            device,
            held: None,
            block: Aligned([0; SIZE]),
            read_done: false,
            size: 0,
        }
    }

    /// Gives the device back.
    pub fn release(self) -> D {
        self.device
    }
}

impl<D: BlockDevice<SIZE>, const SIZE: usize> SplitDevice<SIZE> for Blocking<D, SIZE> {
    type Error = D::Error;
    type Align = D::Align;

    fn start_read(&mut self, block_address: u32) -> Result<(), Started> {
        if self.held.is_some() {
            return Err(Started);
        }
        let result = self
            .device
            .read(block_address, core::slice::from_mut(&mut self.block));
        self.read_done = result.is_ok();
        self.held = Some(result);
        Ok(())
    }

    fn start_write(
        &mut self,
        block_address: u32,
        data: &Aligned<D::Align, [u8; SIZE]>,
    ) -> Result<(), Started> {
        if self.held.is_some() {
            return Err(Started);
        }
        self.read_done = false;
        let result = self
            .device
            .write(block_address, core::slice::from_ref(data));
        self.held = Some(result);
        Ok(())
    }

    fn progress(&mut self) -> Progress<D::Error> {
        let Some(result) = self.held.take() else {
            return Progress::Idle;
        };
        Progress::Done(result)
    }

    fn start_size(&mut self) -> Result<(), Started> {
        if self.held.is_some() {
            return Err(Started);
        }
        self.read_done = false;
        let result = self.device.size();
        let held = match result {
            Ok(size) => {
                self.size = size;
                Ok(())
            }
            Err(error) => Err(error),
        };
        self.held = Some(held);
        Ok(())
    }

    /// Gives the block of the last read, or zeros when the last operation was not a read that
    /// ended without an error.
    ///
    /// @relation(SPH-LIB-BLK-005, scope=function)
    fn take_read(&mut self, data: &mut Aligned<D::Align, [u8; SIZE]>) {
        if !self.read_done {
            **data = [0; SIZE];
            return;
        }
        **data = *self.block;
    }

    fn take_size(&self) -> u64 {
        self.size
    }
}
