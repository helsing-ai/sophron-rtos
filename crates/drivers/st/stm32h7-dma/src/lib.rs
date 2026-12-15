// @relation(SPH-PORT-030, SPH-PORT-039, SPH-PORT-044, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the DMA1 and DMA2 engines of the STM32H7 family, for memory-to-memory transfers
//! (SPH-PORT-044).
//!
//! The driver is a QM crate.
//!
//! # Use
//!
//! One handle covers DMA1, DMA2 and DMAMUX1 (RM0433 section 15.5 and 17.6). The flags of four streams
//! share one register, and the stream registers are not aligned to the smallest region of the memory
//! protection unit. One task owns the engines.
//!
//! - Implement [`Registers`] for the registers of the engines. A task gives the peripheral handle that
//!   its start code creates, so the driver holds no `unsafe` code (SPH-PORT-042). The host tests give a
//!   model of the device.
//! - Create a [`Dma`] with the registers.
//! - Pick a [`Stream`] with [`Stream::new`]. Streams 0 to 7 belong to DMA1, and streams 8 to 15 to
//!   DMA2.
//! - Call [`Dma::copy`] with the source address, the destination address and a length of at most
//!   [`MAX_BYTES`]. The call waits for the end of the transfer, for at most [`MAX_POLLS`] reads
//!   (SPH-PORT-039).
//!
//! The checks of a request against the buffers of the clients are the work of the DMA task, not of this
//! driver.
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Example
//!
//! A model of the engines that completes each transfer at once.
//!
//! ```rust
//! use hs_sophron_stm32h7_dma::{CR, CR_EN, Dma, Error, FLAG_TCIF, Registers, Stream};
//! use std::collections::BTreeMap;
//!
//! #[derive(Default)]
//! struct Engines {
//!     registers: BTreeMap<u32, u32>,
//! }
//!
//! impl Registers for Engines {
//!     fn read(&mut self, offset: u32) -> u32 {
//!         self.registers.get(&offset).copied().unwrap_or(0)
//!     }
//!     fn write(&mut self, offset: u32, value: u32) {
//!         self.registers.insert(offset, value);
//!         // The stream starts when EN is set. The model completes it at once.
//!         let stream = Stream::new(0);
//!         if let Some(stream) = stream {
//!             if offset == stream.register(CR) && value & CR_EN != 0 {
//!                 let (status, _clear, shift) = stream.flags();
//!                 self.registers.insert(status, FLAG_TCIF << shift);
//!             }
//!         }
//!     }
//! }
//!
//! fn main() -> Result<(), Error> {
//!     let mut dma = Dma::new(Engines::default());
//!     let stream = Stream::new(0).ok_or(Error::Length)?;
//!     dma.copy(stream, 0x2400_0000, 0x3000_0000, 512)?;
//!     // A length of zero is refused before any register write.
//!     assert_eq!(dma.copy(stream, 0, 0, 0), Err(Error::Length));
//!     Ok(())
//! }
//! ```
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-PORT-039 and SPH-PORT-044.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

/// The offset of DMA2 from DMA1.
pub const DMA2: u32 = 0x400;
/// The offset of DMA_LISR, for streams 0 to 3.
pub const LISR: u32 = 0x00;
/// The offset of DMA_HISR, for streams 4 to 7.
pub const HISR: u32 = 0x04;
/// The offset of DMA_LIFCR.
pub const LIFCR: u32 = 0x08;
/// The offset of DMA_HIFCR.
pub const HIFCR: u32 = 0x0C;
/// The offset of the registers of stream 0; each stream has 0x18 bytes.
const STREAM0: u32 = 0x10;
/// The size of the registers of one stream.
const STREAM_BYTES: u32 = 0x18;
/// The offsets of the stream registers from the stream base.
pub const CR: u32 = 0x00;
/// DMA_SxNDTR.
pub const NDTR: u32 = 0x04;
/// DMA_SxPAR: the source of a memory-to-memory transfer.
pub const PAR: u32 = 0x08;
/// DMA_SxM0AR: the destination of a memory-to-memory transfer.
pub const M0AR: u32 = 0x0C;
/// DMA_SxFCR.
pub const FCR: u32 = 0x14;

/// SxCR.EN.
pub const CR_EN: u32 = 1;
/// SxCR.DIR = 10: memory to memory.
pub const CR_MEMORY_TO_MEMORY: u32 = 0b10 << 6;
/// SxCR.PINC: the source address increments.
pub const CR_PINC: u32 = 1 << 9;
/// SxCR.MINC: the destination address increments.
pub const CR_MINC: u32 = 1 << 10;
/// SxFCR: FIFO mode (DMDIS), threshold full (FTH = 11). Direct mode is not allowed for memory to
/// memory (RM0433 section 15.3.14).
pub const FCR_FIFO_FULL: u32 = (1 << 2) | 0b11;

/// The flags of a stream in its 6-bit field: FIFO error, direct mode error, transfer error,
/// half transfer and transfer complete.
pub const FLAG_FEIF: u32 = 1;
/// DMEIF.
pub const FLAG_DMEIF: u32 = 1 << 2;
/// TEIF.
pub const FLAG_TEIF: u32 = 1 << 3;
/// TCIF.
pub const FLAG_TCIF: u32 = 1 << 5;
/// Each flag of a stream.
pub const FLAGS_ALL: u32 = 0b11_1101;

/// The most bytes of one transfer: DMA_SxNDTR counts items of PSIZE, here one byte, in 16 bits.
pub const MAX_BYTES: u32 = 0xFFFF;
/// The number of status reads after which a wait ends (SPH-PORT-039). A copy of 64 KiB takes far
/// fewer status reads than this bound.
pub const MAX_POLLS: u32 = 1_000_000;

/// Word access to the registers of DMA1, DMA2 and DMAMUX1, at offsets from the base of DMA1.
pub trait Registers {
    /// Reads the register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// A stream: DMA1 streams 0 to 7 are 0 to 7, DMA2 streams 0 to 7 are 8 to 15.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stream(u8);

impl Stream {
    /// Gives stream `number`, 0 to 15, or `None` above 15.
    pub fn new(number: u8) -> Option<Stream> {
        if number < 16 {
            return Some(Stream(number));
        }
        None
    }

    /// The offset of the engine of the stream from the base of DMA1.
    fn engine(self) -> u32 {
        if self.0 < 8 {
            return 0;
        }
        DMA2
    }

    /// The stream number in its engine, 0 to 7.
    fn local(self) -> u32 {
        u32::from(self.0 & 7)
    }

    /// The offset of a register of the stream from the base of DMA1.
    pub fn register(self, offset: u32) -> u32 {
        self.engine() + STREAM0 + STREAM_BYTES * self.local() + offset
    }

    /// The offsets of the status and the clear register of the stream, and the shift of its 6-bit
    /// field in them (RM0433 section 15.5.1).
    pub fn flags(self) -> (u32, u32, u32) {
        let local = self.local();
        let (status, clear) = if local < 4 {
            (LISR, LIFCR)
        } else {
            (HISR, HIFCR)
        };
        let shift = [0, 6, 16, 22][usize::try_from(local & 3).unwrap_or(0)];
        (self.engine() + status, self.engine() + clear, shift)
    }
}

/// An error of a transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The length is zero or more than [`MAX_BYTES`].
    Length,
    /// The stream did not stop, or the transfer did not complete, within [`MAX_POLLS`] reads.
    Timeout,
    /// The engine reported a transfer error or a FIFO error.
    Transfer,
}

/// The DMA engines.
pub struct Dma<R: Registers> {
    registers: R,
}

impl<R: Registers> Dma<R> {
    /// Takes the registers of the engines. The clock is the work of the chip layer.
    pub fn new(registers: R) -> Dma<R> {
        Dma { registers }
    }

    /// Gives the registers back.
    pub fn release(self) -> R {
        self.registers
    }

    /// Copies `len` bytes from `source` to `destination` with `stream`, and waits until the copy
    /// completes. The caller checked both spans.
    pub fn copy(
        &mut self,
        stream: Stream,
        source: u32,
        destination: u32,
        len: u32,
    ) -> Result<(), Error> {
        if len == 0 || len > MAX_BYTES {
            return Err(Error::Length);
        }
        self.stop(stream)?;
        let (status, clear, shift) = stream.flags();
        self.registers.write(clear, FLAGS_ALL << shift);
        self.registers.write(stream.register(PAR), source);
        self.registers.write(stream.register(M0AR), destination);
        self.registers.write(stream.register(NDTR), len);
        self.registers.write(stream.register(FCR), FCR_FIFO_FULL);
        let control = CR_MEMORY_TO_MEMORY | CR_PINC | CR_MINC;
        self.registers.write(stream.register(CR), control);
        self.registers.write(stream.register(CR), control | CR_EN);
        self.wait_complete(status, clear, shift)
    }

    /// Clears EN and waits until it reads zero: the configuration needs a stopped stream (RM0433
    /// section 15.3.19).
    fn stop(&mut self, stream: Stream) -> Result<(), Error> {
        let control = stream.register(CR);
        let value = self.registers.read(control);
        self.registers.write(control, value & !CR_EN);
        // HA-ALLOW(HA-BOUNDED-LOOP): at most MAX_POLLS status reads (SPH-PORT-039).
        for _ in 0..MAX_POLLS {
            if self.registers.read(control) & CR_EN == 0 {
                return Ok(());
            }
        }
        Err(Error::Timeout)
    }

    fn wait_complete(&mut self, status: u32, clear: u32, shift: u32) -> Result<(), Error> {
        // HA-ALLOW(HA-BOUNDED-LOOP): at most MAX_POLLS status reads (SPH-PORT-039).
        for _ in 0..MAX_POLLS {
            let flags = (self.registers.read(status) >> shift) & FLAGS_ALL;
            if flags & (FLAG_TEIF | FLAG_FEIF | FLAG_DMEIF) != 0 {
                self.registers.write(clear, FLAGS_ALL << shift);
                return Err(Error::Transfer);
            }
            if flags & FLAG_TCIF != 0 {
                self.registers.write(clear, FLAGS_ALL << shift);
                return Ok(());
            }
        }
        Err(Error::Timeout)
    }
}

/// The handle of the peripheral region that the start code gives the task that owns the engines
/// (SPH-PORT-042).
#[cfg(feature = "task")]
impl Registers for hs_sophron_task_rt::Region {
    fn read(&mut self, offset: u32) -> u32 {
        hs_sophron_task_rt::Region::read(self, offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        hs_sophron_task_rt::Region::write(self, offset, value);
    }
}
