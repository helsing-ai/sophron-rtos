// @relation(SPH-DRV-STM32H7-058, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of a GPIO port of the STM32H7 family, behind the port interface of the GPIO driver task
//! (SPH-DRV-STM32H7-058, SPH-PORT-040).
//!
//! # Use
//!
//! - Implement [`Registers`] for the registers of the port. A task gives the peripheral handle that
//!   its start code creates, and the host tests give a model of the registers.
//! - Create a [`GpioPort`] with the registers, and give it to the `GpioServer` of the
//!   `hs-sophron-safe-io` crate.
//!
//! To make a pin an output, the driver writes the level first, then the output type, then the mode,
//! so the pin never drives the other level. A level change writes GPIOx_BSRR only, which changes no
//! other pin (RM0433, section 11.4.7). A pin number of 16 or more names no pin of the port, so the
//! driver writes no register for it: bit 16 of GPIOx_BSRR would set pin 0 low.
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]

use hs_sophron_safe_io::gpio::Port;
use hs_sophron_task::OutputType;

/// The offset of GPIOx_MODER: two bits of mode for each pin.
pub const MODER: u32 = 0x00;
/// The offset of GPIOx_OTYPER: one bit of output type for each pin, 1 for open drain.
pub const OTYPER: u32 = 0x04;
/// The offset of GPIOx_BSRR: bits 0 to 15 set a pin high, bits 16 to 31 set it low.
pub const BSRR: u32 = 0x18;

/// The general-purpose output mode of a pin in GPIOx_MODER.
const MODE_OUTPUT: u32 = 0b01;
/// The number of pins of a port.
const PINS: u8 = 16;

/// The word registers of one GPIO port.
pub trait Registers {
    /// Reads the word register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the word register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// A GPIO port of the STM32H7.
pub struct GpioPort<R: Registers> {
    registers: R,
}

impl<R: Registers> GpioPort<R> {
    /// Takes the registers of the port.
    pub fn new(registers: R) -> GpioPort<R> {
        GpioPort { registers }
    }

    /// Gives the registers back.
    pub fn release(self) -> R {
        self.registers
    }
}

/// Gives the GPIOx_BSRR word that drives `pin` to the level `high`.
fn level_word(pin: u8, high: bool) -> u32 {
    let shift = if high {
        u32::from(pin)
    } else {
        u32::from(pin).saturating_add(16)
    };
    1_u32.checked_shl(shift).unwrap_or(0)
}

impl<R: Registers> Port for GpioPort<R> {
    fn pin_count(&self) -> u8 {
        PINS
    }

    fn configure_output(&mut self, pin: u8, high: bool, output: OutputType) {
        if pin >= PINS {
            return;
        }
        self.set(pin, high);
        let bit = 1_u32.checked_shl(u32::from(pin)).unwrap_or(0);
        let open_drain = if output == OutputType::OpenDrain {
            bit
        } else {
            0
        };
        let otyper = self.registers.read(OTYPER) & !bit;
        self.registers.write(OTYPER, otyper | open_drain);
        let shift = u32::from(pin).saturating_mul(2);
        let field = 0b11_u32.checked_shl(shift).unwrap_or(0);
        let mode = MODE_OUTPUT.checked_shl(shift).unwrap_or(0);
        let moder = self.registers.read(MODER) & !field;
        self.registers.write(MODER, moder | mode);
    }

    fn set(&mut self, pin: u8, high: bool) {
        if pin >= PINS {
            return;
        }
        self.registers.write(BSRR, level_word(pin, high));
    }
}

#[cfg(feature = "task")]
mod task {
    //! The register access through the peripheral handle that the start code gives a task
    //! (SPH-PORT-042).

    use crate::Registers;
    use hs_sophron_task_rt::Region;

    impl Registers for Region {
        fn read(&mut self, offset: u32) -> u32 {
            Region::read(self, offset)
        }

        fn write(&mut self, offset: u32, value: u32) {
            Region::write(self, offset, value);
        }
    }
}
