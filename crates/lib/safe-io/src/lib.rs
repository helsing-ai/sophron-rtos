// @relation(SPH-PORT-032, SPH-PORT-040, SPH-PORT-016, SPH-PORT-081, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Safety pin path between tasks (SPH-PORT-040, SPH-PORT-081), and the `embedded-hal` delay
//! over the timer handle of a task (SPH-PORT-016).
//!
//! A chip select of a sensor bus can carry a safety function. A safety task sends only to a safety
//! task, so the GPIO driver task of such a chip select, its client side and the SPI device that uses
//! it are Safety code. The crate depends only on the task interface and on `embedded-hal`, which the
//! pre-existing software register lists.
//!
//! # Use
//!
//! | Module    | Driver side            | Client side                                                  |
//! | --------- | ---------------------- | ------------------------------------------------------------ |
//! | [`gpio`]  | [`gpio::GpioServer`]   | [`gpio::RemotePin`], and [`gpio::RemoteSpiDevice`] for a chip select |
//! | [`delay`] | none                   | [`delay::TimerDelay`] as an `embedded-hal` delay             |
//!
//! The client and the driver agree on the operation codes only. The manifest of the system decides
//! which client may send to which driver, and the start code gives the driver its pin grants.
//!
//! # Example
//!
//! A GPIO driver task decides a request without a kernel: the client of the grant drives its pin, and
//! each other task is refused.
//!
//! ```rust
//! use hs_sophron_safe_io::gpio::{CODE_DONE, CODE_NOT_GRANTED, GpioServer, OP_SET_LOW, Port};
//! use hs_sophron_task::{OutputType, PinGrant, Start, TaskIndex};
//!
//! struct Pins {
//!     levels: u16,
//! }
//!
//! impl Port for Pins {
//!     fn pin_count(&self) -> u8 {
//!         16
//!     }
//!     fn configure_output(&mut self, pin: u8, high: bool, _output: OutputType) {
//!         self.set(pin, high);
//!     }
//!     fn set(&mut self, pin: u8, high: bool) {
//!         self.levels &= !(1 << pin);
//!         if high {
//!             self.levels |= 1 << pin;
//!         }
//!     }
//! }
//!
//! let grants = [PinGrant {
//!     port: 0,
//!     pin: 9,
//!     client: Some(TaskIndex(2)),
//!     initial_high: true,
//!     output: OutputType::PushPull,
//! }];
//! let mut server = GpioServer::new([Pins { levels: 0 }], &grants, Start::Boot);
//! assert_eq!(server.decide(TaskIndex(2), OP_SET_LOW, &[0, 9]), CODE_DONE);
//! assert_eq!(server.decide(TaskIndex(3), OP_SET_LOW, &[0, 9]), CODE_NOT_GRANTED);
//! let [pins] = server.release();
//! assert_eq!(pins.levels, 0);
//! ```
//!
//! # Requirements
//!
//! SPH-PORT-016, SPH-PORT-032, SPH-PORT-040 and SPH-PORT-081 to SPH-PORT-083.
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

pub mod delay;
pub mod gpio;

#[cfg(kani)]
mod proofs;
