// @relation(SPH-PORT-030, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the Arm CMSDK APB UART, as a transmitter (SPH-PORT-030).
//!
//! The driver implements the `embedded-io` `Write` trait. It is a QM crate: a console is not part of a
//! safety function.
//!
//! # Use
//!
//! One driver serves each instance of the design. The base address is a parameter, and the driver holds
//! no address of a board.
//!
//! - Implement [`Registers`] for the registers of the instance. A task gives the peripheral handle that
//!   its start code creates, so the driver holds no `unsafe` code (SPH-PORT-042). The host tests give a
//!   model of the device.
//! - Call [`Uart::start`] with the registers and the baud rate divisor. The divisor is at least 16.
//! - Use the [`Uart`] value as an `embedded_io::Write`. Each byte waits until the one-byte transmit
//!   buffer is free.
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Example
//!
//! A model of the device that records each byte of the data register.
//!
//! ```rust
//! use embedded_io::Write;
//! use hs_sophron_cmsdk_uart::{DATA, Registers, Uart};
//!
//! #[derive(Default)]
//! struct Model {
//!     sent: Vec<u8>,
//! }
//!
//! impl Registers for Model {
//!     fn read(&mut self, _offset: u32) -> u32 {
//!         // The transmit buffer is never full.
//!         0
//!     }
//!     fn write(&mut self, offset: u32, value: u32) {
//!         if offset == DATA {
//!             self.sent.push(u8::try_from(value & 0xFF).unwrap_or(0));
//!         }
//!     }
//! }
//!
//! fn main() -> Result<(), core::convert::Infallible> {
//!     let mut uart = Uart::start(Model::default(), 217);
//!     uart.write_all(b"hello")?;
//!     uart.flush()?;
//!     assert_eq!(uart.release().sent, b"hello");
//!     Ok(())
//! }
//! ```
//!
//! For the driver in a task, see `demos/qemu/src/console.rs`.
//!
//! # Requirements
//!
//! SPH-PORT-030.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

use embedded_io::{ErrorType, Write};

/// The offset of the DATA register.
pub const DATA: u32 = 0x00;
/// The offset of the STATE register: bit 0 is TX buffer full.
pub const STATE: u32 = 0x04;
/// The offset of the CTRL register: bit 0 is TX enable.
pub const CTRL: u32 = 0x08;
/// The offset of the BAUDDIV register.
pub const BAUDDIV: u32 = 0x10;
/// STATE.TXFULL.
const STATE_TX_FULL: u32 = 1;
/// CTRL.TX_EN.
const CTRL_TX_ENABLE: u32 = 1;

/// Word access to the registers of one instance, at offsets from its base address.
pub trait Registers {
    /// Reads the register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// One UART instance.
pub struct Uart<R: Registers> {
    registers: R,
}

impl<R: Registers> Uart<R> {
    /// Sets the baud divisor and enables the transmitter. The divisor is the peripheral clock
    /// divided by the baud rate, at least 16.
    pub fn start(mut registers: R, divisor: u32) -> Uart<R> {
        registers.write(BAUDDIV, divisor.max(16));
        registers.write(CTRL, CTRL_TX_ENABLE);
        Uart { registers }
    }

    /// Gives the register access back.
    pub fn release(self) -> R {
        self.registers
    }

    fn put(&mut self, byte: u8) {
        // HA-ALLOW(HA-BOUNDED-LOOP): the transmitter empties its one-byte buffer at the baud rate.
        while self.registers.read(STATE) & STATE_TX_FULL != 0 {}
        self.registers.write(DATA, u32::from(byte));
    }
}

impl<R: Registers> ErrorType for Uart<R> {
    type Error = core::convert::Infallible;
}

impl<R: Registers> Write for Uart<R> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        for byte in buf {
            self.put(*byte);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        // HA-ALLOW(HA-BOUNDED-LOOP): the transmitter empties its one-byte buffer at the baud rate.
        while self.registers.read(STATE) & STATE_TX_FULL != 0 {}
        Ok(())
    }
}

/// The handle of the peripheral region that the start code gives the task that owns the instance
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
