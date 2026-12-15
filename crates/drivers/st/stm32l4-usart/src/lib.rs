// @relation(SPH-PORT-030, SPH-PORT-042, SPH-DRV-STM32L4-030, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the USART of the STM32L4 family for a byte stream that a task polls
//! (SPH-DRV-STM32L4-030): reception through a DMA channel in circular mode, the counts of the
//! reception errors, and a bounded blocking write.
//!
//! The driver is a QM crate at support level 0: the host tests check it against a model, and no run
//! on a part is recorded.
//!
//! The USART has no receive FIFO (RM0394, section 39.4, table 213), and USART_RDR holds one byte. A
//! task that polls each millisecond cannot read each byte of a fast line from USART_RDR, so a DMA
//! channel moves each byte to a circular buffer in RAM, and the task takes the new bytes at each
//! poll (SPH-DRV-STM32L4-031).
//!
//! # Use
//!
//! One driver serves each USART of the design. The base addresses are parameters, and the driver
//! holds no address of a board.
//!
//! - Implement [`Registers`] for the registers of the USART and for the registers of the DMA
//!   controller, and [`Buffer`] for the buffer. A task gives the handles that its start code
//!   creates (SPH-PORT-042, SPH-BLD-018), so the driver holds no `unsafe` code. The host tests give
//!   a model.
//! - The task owns the DMA controller whole, and the controller serves no other task
//!   (SPH-PORT-045).
//! - Call [`Usart::start`] with a [`Config`]. It refuses a configuration that the registers cannot
//!   hold or that the receiver does not tolerate, and then writes no register
//!   (SPH-DRV-STM32L4-034).
//! - Call [`Usart::drain`] in the period of the task. It gives the received bytes, and counts each
//!   framing error, noise error and overrun that it clears (SPH-DRV-STM32L4-035), and each late
//!   drain (SPH-DRV-STM32L4-036). [`Usart::counts`] gives the counts.
//! - Call [`Usart::write`] for a short command. It refuses more than [`MAX_WRITE`] bytes, and waits
//!   at most [`Usart::polls_per_byte`] reads for each byte (SPH-DRV-STM32L4-037,
//!   SPH-DRV-STM32L4-038).
//! - Call [`Usart::health`] in the period of the task. It states whether each configuration
//!   register equals the value of the start (SPH-DRV-STM32L4-039).
//!
//! # Rules
//!
//! - 8 data bits, one stop bit, no parity, oversampling by 16, the majority of three samples
//!   (SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-032).
//! - A byte with a framing or a noise error does not reach the buffer: USART_CR3.DDRE = 0 keeps
//!   RXNE at 0 for it, and the DMA moves the next correct bytes (RM0394, section 39.8.3). The
//!   checksum of the protocol above finds the frame that lost the byte. It also finds a byte that a
//!   glitch in the stop bit corrupts with no flag (ES0318, section 2.17.3).
//! - A drain sees a flag, not the number of events: two errors between two drains count as one.
//! - The driver enables no interrupt of the USART or of the channel.
//!
//! # Example
//!
//! A model in which the channel has written three bytes.
//!
//! ```rust
//! use hs_sophron_stm32l4_usart::{Buffer, Config, Registers, Usart};
//!
//! struct Usart1;
//! impl Registers for Usart1 {
//!     fn read(&mut self, _offset: u32) -> u32 {
//!         0
//!     }
//!     fn write(&mut self, _offset: u32, _value: u32) {}
//! }
//!
//! /// DMA1, with DMA_CNDTR5 at 256 - 3: the channel has written three bytes.
//! struct Dma1;
//! impl Registers for Dma1 {
//!     fn read(&mut self, offset: u32) -> u32 {
//!         if offset == 0x0C + 4 * 0x14 {
//!             return 253;
//!         }
//!         0
//!     }
//!     fn write(&mut self, _offset: u32, _value: u32) {}
//! }
//!
//! struct Ram([u8; 256]);
//! impl Buffer for Ram {
//!     fn address(&self) -> u32 {
//!         0x2000_8000
//!     }
//!     fn capacity(&self) -> usize {
//!         256
//!     }
//!     fn read(&mut self, index: usize) -> u8 {
//!         self.0.get(index).copied().unwrap_or(0)
//!     }
//! }
//!
//! let mut ram = Ram([0; 256]);
//! ram.0[..3].copy_from_slice(&[0xAA, 0x55, 0x60]);
//! let config = Config {
//!     kernel_clock_hz: 80_000_000,
//!     cpu_clock_hz: 80_000_000,
//!     baud: 460_800,
//!     usart_base: 0x4001_3800,
//!     channel: 5,
//!     request: 0b0010,
//! };
//! let mut usart = Usart::start(Usart1, Dma1, ram, config, 0).expect("the configuration fits");
//! assert_eq!(usart.divider(), 174);
//! let mut bytes = [0u8; 8];
//! let count = usart.drain(1_000, &mut bytes);
//! assert_eq!(&bytes[..count], &[0xAA, 0x55, 0x60]);
//! ```
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle and [`Buffer`] for the DMA buffer
//!   handle of the `hs-sophron-task-rt` crate (SPH-PORT-042, SPH-BLD-018).
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-PORT-039, SPH-DRV-STM32L4-030 to SPH-DRV-STM32L4-040.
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

pub mod baud;
pub mod cursor;
pub mod driver;
pub mod regs;

pub use baud::{BaudRate, baud_rate};
pub use driver::{
    Buffer, Config, ConfigError, Counts, Health, MAX_BUFFER, MAX_WRITE, MIN_BUFFER, Registers,
    TX_POLLS_PER_DIVIDER, Usart, WriteError,
};

#[cfg(feature = "task")]
mod task {
    //! The access through the peripheral and DMA buffer handles that the start code of a Sophron
    //! task gives (SPH-PORT-042, SPH-BLD-018).

    use crate::{Buffer, Registers};
    use hs_sophron_task_rt::{DmaBuffer, Region};

    impl Registers for Region {
        fn read(&mut self, offset: u32) -> u32 {
            Region::read(self, offset)
        }

        fn write(&mut self, offset: u32, value: u32) {
            Region::write(self, offset, value);
        }
    }

    impl Buffer for DmaBuffer {
        fn address(&self) -> u32 {
            DmaBuffer::address(self)
        }

        fn capacity(&self) -> usize {
            self.len()
        }

        /// Reads the word that holds the byte with a volatile read, so that each read sees the last
        /// write of the DMA channel, and gives the byte of the little-endian word. The build tool
        /// gives each DMA buffer the size of a region of the memory protection unit, a multiple of
        /// 32 bytes (SPH-BLD-018), so each byte is in a whole word of the buffer. A byte in a last
        /// word that the buffer does not hold whole would read as 0.
        fn read(&mut self, index: usize) -> u8 {
            let Some(lane) = index.checked_rem(4) else {
                return 0;
            };
            let Some(word_offset) = index.checked_sub(lane) else {
                return 0;
            };
            let Some(word) = self.read_word(word_offset) else {
                return 0;
            };
            let [b0, b1, b2, b3] = word.to_le_bytes();
            let bytes = [b0, b1, b2, b3];
            let Some(byte) = bytes.get(lane) else {
                return 0;
            };
            *byte
        }
    }
}
