// @relation(SPH-PORT-030, SPH-DRV-PL022-001, SPH-DRV-PL022-002, SPH-DRV-PL022-003, SPH-PORT-039, SPH-PORT-057, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the Arm PrimeCell PL022 synchronous serial port as the SPI controller
//! (SPH-DRV-PL022-001), for 8-bit words in the Motorola SPI frame format.
//!
//! The driver implements the `embedded-hal` `SpiBus` trait. It is a QM crate. The PL022 is on the
//! RP2350 and on other chips, so the driver holds no address of a chip or a board (SPH-PORT-030).
//!
//! # Use
//!
//! - Implement [`Registers`] for the registers of the instance. A task gives the peripheral handle
//!   that its start code creates, so the driver holds no `unsafe` code (SPH-PORT-042). The host tests
//!   give a model of the device.
//! - Call [`Spi::start`] with the registers, the clock mode and a [`Clock`] divider. The peripheral
//!   clock and the pins are the work of the chip layer.
//! - Use the [`Spi`] value as an `embedded_hal::spi::SpiBus`.
//! - Each wait for a status ends after [`MAX_POLLS`] reads with [`Error::Timeout`]
//!   (SPH-DRV-PL022-002).
//! - The chip select is not part of the bus. An `SpiDevice` frames each transaction with it.
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Example
//!
//! A model of the registers that returns each byte that the driver sends, as a loopback wire does.
//!
//! ```rust
//! use embedded_hal::spi::{MODE_0, SpiBus};
//! use hs_sophron_pl022_spi::{Clock, Registers, SR, SR_RNE, SR_TFE, SR_TNF, DR, Spi};
//!
//! #[derive(Default)]
//! struct Loopback {
//!     last: u32,
//! }
//!
//! impl Registers for Loopback {
//!     fn read(&mut self, offset: u32) -> u32 {
//!         if offset == SR {
//!             return SR_TNF | SR_RNE | SR_TFE;
//!         }
//!         if offset == DR {
//!             return self.last;
//!         }
//!         0
//!     }
//!     fn write(&mut self, offset: u32, value: u32) {
//!         if offset == DR {
//!             self.last = value;
//!         }
//!     }
//! }
//!
//! fn main() -> Result<(), hs_sophron_pl022_spi::Error> {
//!     let clock = Clock::new(2, 0).expect("a valid divider");
//!     let mut spi = Spi::start(Loopback::default(), MODE_0, clock);
//!     let mut received = [0u8; 3];
//!     spi.transfer(&mut received, &[1, 2, 3])?;
//!     assert_eq!(received, [1, 2, 3]);
//!     spi.flush()?;
//!     Ok(())
//! }
//! ```
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-DRV-PL022-001, SPH-DRV-PL022-002 and SPH-PORT-039.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

use embedded_hal::spi::{ErrorKind, ErrorType, Mode, Phase, Polarity, SpiBus};

/// The offset of SSPCR0: the clock rate, the phase, the polarity, the frame format, the data size.
pub const CR0: u32 = 0x000;
/// The offset of SSPCR1: the enable and the controller mode.
pub const CR1: u32 = 0x004;
/// The offset of SSPDR: the transmit and receive FIFOs.
pub const DR: u32 = 0x008;
/// The offset of SSPSR: the status.
pub const SR: u32 = 0x00c;
/// The offset of SSPCPSR: the clock prescale divisor.
pub const CPSR: u32 = 0x010;
/// The offset of SSPICR: the interrupt clear register.
pub const ICR: u32 = 0x020;
/// The offset of SSPRIS: the raw interrupt status.
pub const RIS: u32 = 0x018;

/// SSPCR0.DSS for 8-bit words.
const CR0_DSS_8: u32 = 0b0111;
/// SSPCR0.SPO: the clock idles high.
const CR0_SPO: u32 = 1 << 6;
/// SSPCR0.SPH: data is captured on the second clock transition.
const CR0_SPH: u32 = 1 << 7;
/// SSPCR1.SSE: the port is enabled. SSPCR1.MS is clear, so the port is the controller.
pub const CR1_SSE: u32 = 1 << 1;
/// The depth of the transmit FIFO and of the receive FIFO, in frames.
pub const FIFO_DEPTH: usize = 8;
/// SSPSR.TFE: the transmit FIFO is empty.
pub const SR_TFE: u32 = 1;
/// SSPSR.TNF: the transmit FIFO is not full.
pub const SR_TNF: u32 = 1 << 1;
/// SSPSR.RNE: the receive FIFO is not empty.
pub const SR_RNE: u32 = 1 << 2;
/// SSPSR.BSY: a frame is in transfer, or the transmit FIFO is not empty.
pub const SR_BSY: u32 = 1 << 4;
/// SSPRIS.RORRIS: the receive FIFO overran.
pub const RIS_ROR: u32 = 1;
/// SSPICR: clear the receive overrun and the receive timeout.
const ICR_ALL: u32 = 0b11;

/// The number of status reads after which a wait ends with [`Error::Timeout`] (SPH-DRV-PL022-002).
/// One byte at the slowest rate of the port, a divider of 254 × 256 from a peripheral clock of
/// 12 MHz, takes 43 ms; the bound covers it at a processor clock of 150 MHz.
pub const MAX_POLLS: u32 = 2_000_000;

/// Word access to the registers of one instance, at offsets from its base address.
pub trait Registers {
    /// Reads the register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// The divider of the bus clock from the peripheral clock: the bit rate is the peripheral clock
/// divided by `prescale × (1 + rate)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    prescale: u8,
    rate: u8,
}

impl Clock {
    /// Gives the divider, or `None` when `prescale` is not an even value from 2 to 254, the range
    /// of SSPCPSR.
    pub const fn new(prescale: u8, rate: u8) -> Option<Clock> {
        if prescale < 2 || !prescale.is_multiple_of(2) {
            return None;
        }
        Some(Clock { prescale, rate })
    }

    /// Gives the slowest divider whose bit rate from `peripheral_hz` is not above `max_hz`, or
    /// `None` when no divider of the port is that slow.
    pub fn at_most(peripheral_hz: u32, max_hz: u32) -> Option<Clock> {
        let mut prescale: u32 = 2;
        // HA-ALLOW(HA-BOUNDED-LOOP): at most 127 passes, one for each even prescale.
        while prescale <= 254 {
            let rate = Self::rate_for(peripheral_hz, max_hz, prescale);
            if let Some(rate) = rate {
                let prescale = u8::try_from(prescale).ok()?;
                return Clock::new(prescale, rate);
            }
            prescale = prescale.saturating_add(2);
        }
        None
    }

    /// Gives the smallest rate from 0 to 255 at which `prescale` gives a bit rate of at most
    /// `max_hz`, or `None` when 255 is not slow enough.
    fn rate_for(peripheral_hz: u32, max_hz: u32, prescale: u32) -> Option<u8> {
        let max_hz = max_hz.max(1);
        let divisor = peripheral_hz.div_ceil(max_hz);
        let steps = divisor.div_ceil(prescale).saturating_sub(1);
        u8::try_from(steps).ok()
    }

    /// The bit rate from a peripheral clock of `peripheral_hz`.
    pub fn bit_rate(&self, peripheral_hz: u32) -> u32 {
        let divisor =
            u32::from(self.prescale).saturating_mul(u32::from(self.rate).saturating_add(1));
        peripheral_hz.checked_div(divisor).unwrap_or(0)
    }
}

/// An error of the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The receive FIFO overran.
    Overrun,
    /// A status did not arrive within [`MAX_POLLS`] reads (SPH-DRV-PL022-002).
    Timeout,
}

impl embedded_hal::spi::Error for Error {
    fn kind(&self) -> ErrorKind {
        if let Error::Overrun = self {
            return ErrorKind::Overrun;
        }
        ErrorKind::Other
    }
}

/// Gives SSPCR0 for a clock mode and a clock rate: 8-bit words in the Motorola SPI frame format.
pub fn cr0(mode: Mode, clock: Clock) -> u32 {
    let mut value = (u32::from(clock.rate) << 8) | CR0_DSS_8;
    if let Polarity::IdleHigh = mode.polarity {
        value |= CR0_SPO;
    }
    if let Phase::CaptureOnSecondTransition = mode.phase {
        value |= CR0_SPH;
    }
    value
}

/// Writes `byte` to slot `index` of `incoming`, when it holds that slot.
fn store(incoming: &mut [u8], index: usize, byte: u8) {
    if let Some(slot) = incoming.get_mut(index) {
        *slot = byte;
    }
}

/// One instance as the bus controller.
pub struct Spi<R: Registers> {
    registers: R,
    mode: Mode,
}

impl<R: Registers> Spi<R> {
    /// Configures the instance as the controller with the clock mode and the clock divider, and
    /// enables it. The peripheral clock and the pins are the work of the chip layer.
    pub fn start(mut registers: R, mode: Mode, clock: Clock) -> Spi<R> {
        registers.write(CR1, 0);
        registers.write(CPSR, u32::from(clock.prescale));
        registers.write(CR0, cr0(mode, clock));
        registers.write(ICR, ICR_ALL);
        registers.write(CR1, CR1_SSE);
        let mut spi = Spi { registers, mode };
        spi.drain();
        spi
    }

    /// Changes the clock divider, for example from the identification rate of a card to its data
    /// rate. The port is disabled while the divider changes; the clock mode stays.
    pub fn set_clock(&mut self, clock: Clock) {
        self.registers.write(CR1, 0);
        self.registers.write(CPSR, u32::from(clock.prescale));
        self.registers.write(CR0, cr0(self.mode, clock));
        self.registers.write(CR1, CR1_SSE);
    }

    /// Gives the register access back.
    pub fn release(self) -> R {
        self.registers
    }

    /// Reads each byte that is in the receive FIFO, with a bound of its depth of 8.
    fn drain(&mut self) {
        for _ in 0..8 {
            if self.registers.read(SR) & SR_RNE == 0 {
                return;
            }
            let _ = self.registers.read(DR);
        }
    }

    /// Waits until each bit of `mask` has the value of `expected` in SSPSR, or for an overrun.
    fn wait_for(&mut self, mask: u32, expected: u32) -> Result<(), Error> {
        // HA-ALLOW(HA-BOUNDED-LOOP): at most MAX_POLLS status reads (SPH-DRV-PL022-002).
        for _ in 0..MAX_POLLS {
            if self.registers.read(RIS) & RIS_ROR != 0 {
                self.registers.write(ICR, ICR_ALL);
                return Err(Error::Overrun);
            }
            if self.registers.read(SR) & mask == expected {
                return Ok(());
            }
        }
        Err(Error::Timeout)
    }

    /// Moves `length` bytes: byte `i` of `outgoing` goes out, or 0xFF past its end, and the byte
    /// that arrives for it goes to byte `i` of `incoming`, when `incoming` holds it. Up to
    /// [`FIFO_DEPTH`] bytes are in flight, so the bus does not wait for the processor between bytes
    /// (SPH-DRV-PL022-003). A wait that moves nothing is bounded (SPH-DRV-PL022-002).
    fn burst(&mut self, length: usize, outgoing: &[u8], incoming: &mut [u8]) -> Result<(), Error> {
        let mut sent = 0usize;
        let mut received = 0usize;
        let mut polls = 0u32;
        // HA-ALLOW(HA-BOUNDED-LOOP): each pass moves a byte or counts a poll; MAX_POLLS bounds the
        // passes that move nothing (SPH-DRV-PL022-002).
        while received < length {
            if self.registers.read(RIS) & RIS_ROR != 0 {
                self.registers.write(ICR, ICR_ALL);
                return Err(Error::Overrun);
            }
            let status = self.registers.read(SR);
            let room = sent.saturating_sub(received) < FIFO_DEPTH;
            let send = status & SR_TNF != 0 && sent < length && room;
            if send {
                let byte = outgoing.get(sent).copied().unwrap_or(0xff);
                self.registers.write(DR, u32::from(byte));
                sent = sent.saturating_add(1);
            }
            let take = status & SR_RNE != 0 && received < sent;
            if take {
                let byte = u8::try_from(self.registers.read(DR) & 0xff).unwrap_or(0);
                store(incoming, received, byte);
                received = received.saturating_add(1);
            }
            polls = if send || take {
                0
            } else {
                polls.saturating_add(1)
            };
            if polls >= MAX_POLLS {
                return Err(Error::Timeout);
            }
        }
        Ok(())
    }
}

impl<R: Registers> ErrorType for Spi<R> {
    type Error = Error;
}

impl<R: Registers> SpiBus for Spi<R> {
    fn read(&mut self, words: &mut [u8]) -> Result<(), Error> {
        let length = words.len();
        self.burst(length, &[], words)
    }

    fn write(&mut self, words: &[u8]) -> Result<(), Error> {
        self.burst(words.len(), words, &mut [])
    }

    fn transfer(&mut self, read: &mut [u8], write: &[u8]) -> Result<(), Error> {
        let length = read.len().max(write.len());
        self.burst(length, write, read)
    }

    /// Moves the words in chunks of the FIFO depth: each chunk is copied out before its answers
    /// overwrite it.
    fn transfer_in_place(&mut self, words: &mut [u8]) -> Result<(), Error> {
        for chunk in words.chunks_mut(FIFO_DEPTH) {
            let mut outgoing = [0xffu8; FIFO_DEPTH];
            for (slot, byte) in outgoing.iter_mut().zip(chunk.iter()) {
                *slot = *byte;
            }
            let length = chunk.len();
            self.burst(length, &outgoing, chunk)?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.wait_for(SR_TFE | SR_BSY, SR_TFE)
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
