// @relation(SPH-PORT-030, SPH-DRV-LPUART-001, SPH-DRV-LPUART-002, SPH-DRV-LPUART-003, SPH-PORT-039, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the NXP LPUART (SPH-DRV-LPUART-001).
//!
//! The driver implements the `embedded-io` `Write`, `Read` and `ReadReady` traits, with 8 data bits,
//! no parity and one stop bit, which is the reset format of the LPUART. It is a QM crate: a console
//! is not part of a safety function.
//!
//! # Use
//!
//! One driver serves each instance of the design. The base address is a parameter, and the driver
//! holds no address of a board.
//!
//! - Implement [`Registers`] for the registers of the instance. A task gives the peripheral handle
//!   that its start code creates, so the driver holds no `unsafe` code (SPH-PORT-042). The host tests
//!   give a model of the device.
//! - Get a [`Setting`] from the functional clock and the baud rate with [`Setting::for_baud`].
//! - Call [`Uart::start`] with the registers and the setting, and use the [`Uart`] value as an
//!   `embedded_io::Write` and `embedded_io::Read`. Each byte waits until the transmit buffer is empty
//!   or a byte is received, for at most [`MAX_WAIT_READS`] reads of the status register
//!   (SPH-DRV-LPUART-002). A read gives each byte that is received, and stops when none is left.
//! - Call [`Uart::listen`] to enable the receive interrupt, so that the task waits for a byte on the
//!   interrupt of the instance and spends no budget on a wait.
//! - A read reports a receiver overrun, a framing error, noise or a parity error, and clears its flag
//!   (SPH-DRV-LPUART-003).
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Requirements
//!
//! SPH-DRV-LPUART-001, SPH-DRV-LPUART-002, SPH-DRV-LPUART-003.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

use embedded_io::{ErrorKind, ErrorType, Read, ReadReady, Write};

/// The offset of the BAUD register: OSR in bits 28 to 24, SBR in bits 12 to 0.
pub const BAUD: u32 = 0x10;
/// The offset of the STAT register.
pub const STAT: u32 = 0x14;
/// The offset of the CTRL register.
pub const CTRL: u32 = 0x18;
/// The offset of the DATA register.
pub const DATA: u32 = 0x1C;
/// STAT.TDRE: the transmit data register is empty.
pub const STAT_TDRE: u32 = 1 << 23;
/// STAT.RDRF: the receive data register holds a byte.
pub const STAT_RDRF: u32 = 1 << 21;
/// STAT.OR: a receiver overrun. Write 1 to clear.
pub const STAT_OR: u32 = 1 << 19;
/// STAT.NF: noise on the line. Write 1 to clear.
pub const STAT_NF: u32 = 1 << 18;
/// STAT.FE: a framing error. Write 1 to clear.
pub const STAT_FE: u32 = 1 << 17;
/// STAT.PF: a parity error. Write 1 to clear.
pub const STAT_PF: u32 = 1 << 16;
/// CTRL.RIE: the receive interrupt is on.
pub const CTRL_RIE: u32 = 1 << 21;
/// CTRL.TE: the transmitter is on.
pub const CTRL_TE: u32 = 1 << 19;
/// CTRL.RE: the receiver is on.
pub const CTRL_RE: u32 = 1 << 18;
/// The most reads of STAT in one wait for an empty transmit buffer. One byte at 9600 baud lasts about
/// 1 ms, and one read takes at least a cycle of the bus.
pub const MAX_WAIT_READS: u32 = 1_000_000;

/// The smallest and the largest oversampling ratio with no sampling on both edges.
const MIN_RATIO: u32 = 8;
const MAX_RATIO: u32 = 32;
/// The largest baud divider: 13 bits.
const MAX_DIVIDER: u32 = 0x1FFF;

/// Word access to the registers of one instance, at offsets from its base address.
pub trait Registers {
    /// Reads the register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// The baud setting: the oversampling ratio, 8 to 32, and the baud divider, 1 to 8191. The baud rate
/// is the functional clock divided by their product.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    /// The oversampling ratio.
    pub oversampling: u32,
    /// The baud divider.
    pub divider: u32,
}

impl Setting {
    /// Gives the setting with the smallest error for a functional clock and a baud rate, and of
    /// equal errors the one with the largest oversampling, or `None` when no divider fits.
    pub fn for_baud(clock_hz: u32, baud: u32) -> Option<Setting> {
        let mut best: Option<(u64, Setting)> = None;
        for oversampling in MIN_RATIO..=MAX_RATIO {
            let Some(setting) = nearest(clock_hz, baud, oversampling) else {
                continue;
            };
            let error = error_of(clock_hz, baud, &setting);
            let better = best.is_none_or(|(least, _)| error <= least);
            if better {
                best = Some((error, setting));
            }
        }
        best.map(|(_, setting)| setting)
    }

    fn word(&self) -> u32 {
        (self.oversampling.saturating_sub(1) << 24) | self.divider
    }
}

/// Gives the setting of an oversampling ratio with the divider nearest to the baud rate.
fn nearest(clock_hz: u32, baud: u32, oversampling: u32) -> Option<Setting> {
    let step = u64::from(baud).saturating_mul(u64::from(oversampling));
    let half = step.checked_div(2)?;
    let divider = u64::from(clock_hz).saturating_add(half).checked_div(step)?;
    let divider = u32::try_from(divider).ok()?;
    if divider == 0 || divider > MAX_DIVIDER {
        return None;
    }
    Some(Setting {
        oversampling,
        divider,
    })
}

/// The distance in hertz of the clock from the product of the baud rate and the setting.
fn error_of(clock_hz: u32, baud: u32, setting: &Setting) -> u64 {
    let product = u64::from(baud)
        .saturating_mul(u64::from(setting.oversampling))
        .saturating_mul(u64::from(setting.divider));
    product.abs_diff(u64::from(clock_hz))
}

/// The error of an operation (SPH-DRV-LPUART-002, SPH-DRV-LPUART-003).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The transmit buffer was not empty, or no byte was received, after [`MAX_WAIT_READS`] reads of
    /// STAT.
    Timeout,
    /// The receiver lost a byte because the receive data register was full.
    Overrun,
    /// A byte had no valid stop bit.
    Framing,
    /// The receiver saw noise in a byte.
    Noise,
    /// A byte had a wrong parity bit.
    Parity,
}

impl core::fmt::Display for Error {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self, formatter)
    }
}

impl core::error::Error for Error {}

impl embedded_io::Error for Error {
    fn kind(&self) -> ErrorKind {
        if let Error::Timeout = self {
            return ErrorKind::TimedOut;
        }
        ErrorKind::InvalidData
    }
}

/// The receive error flags of STAT, each with its error, in the order that a read reports them.
const RECEIVE_ERRORS: [(u32, Error); 4] = [
    (STAT_OR, Error::Overrun),
    (STAT_FE, Error::Framing),
    (STAT_NF, Error::Noise),
    (STAT_PF, Error::Parity),
];

/// One LPUART instance.
pub struct Uart<R: Registers> {
    registers: R,
}

impl<R: Registers> Uart<R> {
    /// Stops the port, writes the baud setting, and starts the transmitter and the receiver. The
    /// format is the reset format: 8 data bits, no parity, one stop bit.
    pub fn start(mut registers: R, setting: Setting) -> Uart<R> {
        registers.write(CTRL, 0);
        registers.write(BAUD, setting.word());
        registers.write(CTRL, CTRL_TE | CTRL_RE);
        Uart { registers }
    }

    /// Enables the receive interrupt when `enabled` is true, and disables it otherwise.
    pub fn listen(&mut self, enabled: bool) {
        let mut control = CTRL_TE | CTRL_RE;
        if enabled {
            control |= CTRL_RIE;
        }
        self.registers.write(CTRL, control);
    }

    /// Gives the error of a receive error flag in `status`, and clears the flag.
    fn receive_error(&mut self, status: u32) -> Option<Error> {
        for (flag, error) in RECEIVE_ERRORS {
            if status & flag != 0 {
                self.registers.write(STAT, flag);
                return Some(error);
            }
        }
        None
    }

    /// Waits until a byte is received, and gives it, or the receive error that came with it.
    fn receive(&mut self) -> Result<u8, Error> {
        for _ in 0..MAX_WAIT_READS {
            let status = self.registers.read(STAT);
            if let Some(error) = self.receive_error(status) {
                return Err(error);
            }
            if status & STAT_RDRF != 0 {
                let byte = self.registers.read(DATA) & 0xFF;
                return Ok(u8::try_from(byte).unwrap_or(0));
            }
        }
        Err(Error::Timeout)
    }

    /// Tells whether a received byte waits in the receive data register.
    fn received(&mut self) -> bool {
        self.registers.read(STAT) & STAT_RDRF != 0
    }

    /// Gives the register access back.
    pub fn release(self) -> R {
        self.registers
    }

    /// Waits until the transmit buffer is empty.
    fn wait_empty(&mut self) -> Result<(), Error> {
        for _ in 0..MAX_WAIT_READS {
            if self.registers.read(STAT) & STAT_TDRE != 0 {
                return Ok(());
            }
        }
        Err(Error::Timeout)
    }
}

impl<R: Registers> ErrorType for Uart<R> {
    type Error = Error;
}

impl<R: Registers> Write for Uart<R> {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        let mut sent = 0;
        for byte in buf {
            let empty = self.wait_empty();
            if empty.is_err() && sent == 0 {
                return empty.map(|()| 0);
            }
            if empty.is_err() {
                break;
            }
            self.registers.write(DATA, u32::from(*byte));
            sent += 1;
        }
        Ok(sent)
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        self.wait_empty()
    }
}

impl<R: Registers> Read for Uart<R> {
    /// Waits for the first byte, then gives each byte that is received, and stops when none is left
    /// or the buffer is full. A receive error ends the read: it is the error of a read that has no
    /// byte yet, and the next read reports it otherwise.
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let mut count = 0;
        for slot in buf.iter_mut() {
            if count > 0 && !self.received() {
                break;
            }
            let byte = self.receive();
            if byte.is_err() && count == 0 {
                return byte.map(usize::from);
            }
            let Ok(byte) = byte else {
                break;
            };
            *slot = byte;
            count += 1;
        }
        Ok(count)
    }
}

impl<R: Registers> ReadReady for Uart<R> {
    fn read_ready(&mut self) -> Result<bool, Self::Error> {
        Ok(self.received())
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
