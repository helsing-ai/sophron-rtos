// @relation(SPH-PORT-030, SPH-PORT-042, SPH-DRV-STM32L4-060, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the ADC of the STM32L41x to STM32L46x for a task that polls: the power-up, the
//! calibration and one run of single conversions of the internal reference and of two external
//! channels (RM0394, chapter 16; SPH-DRV-STM32L4-060).
//!
//! The STM32L41x to STM32L46x of RM0394 have one ADC. On a part with more ADCs, ADC_CCR is common
//! to them and takes a write only while each of them is disabled, which this driver does not check,
//! so the driver does not serve such a part.
//!
//! The driver is a QM crate at support level 0: the host tests check it against a model, and no run
//! on a part is recorded.
//!
//! The driver reaches the ADC through [`Registers`] and the time through [`Clock`], so it holds no
//! `unsafe` code and the host tests give a model of both. It reads no system memory: the owner
//! gives the factory calibration of VREFINT, and the driver refuses a value that no 12-bit
//! conversion can give.
//!
//! # What the chip layer gives
//!
//! - RCC_AHB2ENR.ADCEN is 1, because a register access is not supported while the clock of the ADC
//!   interface is off (RM0394, section 6.4.16).
//! - The ADC is in its reset state: RCC_AHB2RSTR.ADCRST was set and cleared.
//! - The AHB clock is at most 80 MHz and at least 0.56 MHz, so that the ADC clock, HCLK/4, is
//!   between 0.14 MHz and 20 MHz (DS11453, table 66).
//! - The pins of the channels are in analog mode (RM0394, section 8.3.13).
//!
//! The driver selects the synchronous clock mode ADC_CCR.CKMODE = 0b11 (HCLK/4). RCC_CCIPR.ADCSEL
//! does not matter in this mode (RM0394, section 16.4.3).
//!
//! # Use
//!
//! - Implement [`Registers`] for the registers of the ADC block. The `task` feature implements it
//!   for the peripheral handle that the start code gives a task (SPH-PORT-042). Implement [`Clock`]
//!   for the monotonic time of the task.
//! - Call [`Adc::new`] with the factory calibration of VREFINT and two channels, then
//!   [`Adc::power_up`] one time.
//! - Call [`Adc::run`] in the period of the task. Each wait ends after a bounded time
//!   (SPH-PORT-039).
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-PORT-039, SPH-DRV-STM32L4-060 to SPH-DRV-STM32L4-078.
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

mod driver;
pub mod regs;

pub use driver::{
    Adc, CALIBRATION_TIMEOUT_US, Config, Error, FLAG_TIMEOUT_US, POST_CALIBRATION_US,
    REGULATOR_STARTUP_US, Run, VREFINT_BUFFER_US, Wait,
};

/// Word access to the registers of the ADC, at offsets from the base address of the ADC block.
pub trait Registers {
    /// Reads the register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

#[cfg(feature = "task")]
impl Registers for hs_sophron_task_rt::Region {
    fn read(&mut self, offset: u32) -> u32 {
        hs_sophron_task_rt::Region::read(self, offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        hs_sophron_task_rt::Region::write(self, offset, value);
    }
}

/// A monotonic time in µs. Each call can take time, and the time must advance: the bounded waits
/// of the driver end only when it does. A clock that counts whole microseconds is enough: each
/// fixed wait of the driver lasts at least its time at each phase of such a clock.
pub trait Clock {
    /// Reads the time in µs.
    fn now_us(&mut self) -> u64;
}
