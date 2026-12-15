// @relation(SPH-PORT-030, SPH-PORT-042, SPH-DRV-STM32L4-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the bxCAN controller of the STM32L41x to STM32L46x (SPH-DRV-STM32L4-001): classic CAN
//! data frames with 29-bit identifiers, through the three transmit mailboxes and receive FIFO 0.
//!
//! These parts of RM0394 have one bxCAN, CAN1, with 14 filter banks in its own register block. On
//! a part with a second bxCAN, CAN2 has no filter banks of its own: CAN1 holds the banks of both,
//! and CAN_FMR.CAN2SB splits them. This driver writes the filter banks at the base that it gets, so
//! it does not serve such a part.
//!
//! The driver is a QM crate at support level 0: host tests only. The source of each fact is RM0394
//! Rev 5, chapter 45 (pages 1499 to 1541), and ES0318 Rev 11, section 2.21. [`regs`] names each
//! register and bit, [`timing`] computes the bit timing, [`frame`] encodes the frames and the
//! filter, and [`driver`] runs the controller.
//!
//! # Use
//!
//! One task owns the controller and its pins. The base address is a parameter, and the driver holds
//! no address of a board (SPH-PORT-030).
//!
//! - Implement [`Registers`] for the registers of the controller, at offsets from its base. The
//!   `task` feature implements it for the peripheral handle that the start code gives a task
//!   (SPH-PORT-042), so the driver holds no `unsafe` code. The host tests give a model of the
//!   controller.
//! - Compute the bit timing with [`BitTiming::compute`] from the kernel clock, PCLK1, which the
//!   chip layer gives.
//! - Call [`Bxcan::start`] with a [`Config`]. The value holds no register access: each operation
//!   takes the registers.
//! - When the board has a transceiver with a silent pin, release the transceiver from silent mode
//!   only when [`Bxcan::is_normal`] gives true.
//! - Call [`Bxcan::receive`] until it gives `None`, [`Bxcan::transmit`] and [`Bxcan::health`] in
//!   the period of the task, or when the FIFO 0 interrupt of [`Config::wake_on_receive`] comes.
//!
//! # Rules
//!
//! - `start` refuses a configuration that the registers cannot hold before any register access. It
//!   writes the configuration only in initialisation mode, reads each value back, and leaves
//!   initialisation mode only when each value is equal.
//! - CAN_MCR has ABOM = 1, TXFP = 1, RFLM = 1, NART = 0, AWUM = 0, TTCM = 0 and DBF = 0. CAN_IER is
//!   0, or FMPIE0 alone when [`Config::wake_on_receive`] asks for the FIFO 0 interrupt. CAN_BTR has
//!   SILM = 0 and LBKM = 0.
//! - Filter bank 0 is the only active bank: 32-bit scale, mask mode, FIFO 0, IDE = 1 and RTR = 0
//!   must match. The hardware discards each standard frame and each remote frame.
//! - A bus-off does not stop the driver: the hardware leaves the bus-off state by itself after 128
//!   occurrences of 11 consecutive recessive bits. [`Bxcan::recover`] refuses while the controller
//!   is in normal mode, so it cannot stop that recovery.
//! - Each wait for a status ends after [`MAX_POLLS`] reads with [`Error::Timeout`] (SPH-PORT-039).
//!   [`max_reads`] gives the most register reads of each operation.
//! - When `start` or `recover` ends with an error after its first register write, CAN_MCR.INRQ is 1
//!   and the controller is off the bus.
//!
//! # Polling and overrun
//!
//! FIFO 0 holds three frames. With RFLM = 1 a fourth frame is lost, and [`Health::overrun`] reports
//! it. A data frame with a 29-bit identifier takes 67 to 131 bit times with the intermission and no
//! stuff bit. The owner takes at most three frames that pass the filter in each poll period with no
//! loss. So the filter sets which frames take a stage, and the poll period must be shorter than the
//! time that three frames which pass the filter can follow each other on the bus. At 1 Mbit/s the
//! fourth frame of a run ends 3 × 67 = 201 µs after the end of the first when each frame holds no
//! data, and 3 × 131 = 393 µs after it when each frame holds eight bytes. A transfer of three
//! eight-byte frames and a last frame of one byte gives 131 + 131 + 75 = 337 µs.
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-PORT-039, SPH-DRV-STM32L4-001 to SPH-DRV-STM32L4-023.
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

pub mod driver;
pub mod frame;
pub mod regs;
pub mod timing;

pub use driver::{
    Bxcan, Config, Error, FIFO_DEPTH, Health, MAX_POLLS, Operation, Registers, max_reads,
};
pub use frame::{Filter, Frame, MAX_DATA, MAX_ID};
pub use timing::{BitTiming, MIN_BIT_RATE};

#[cfg(feature = "task")]
impl Registers for hs_sophron_task_rt::Region {
    fn read(&mut self, offset: u32) -> u32 {
        hs_sophron_task_rt::Region::read(self, offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        hs_sophron_task_rt::Region::write(self, offset, value);
    }
}
