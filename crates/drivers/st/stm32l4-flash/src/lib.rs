// @relation(SPH-PORT-030, SPH-PORT-039, SPH-DRV-STM32L4-050, SPH-DRV-STM32L4-051, SPH-DRV-STM32L4-052, SPH-DRV-STM32L4-053, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Program and erase of the main flash of the STM32L4 in a granted range of pages (RM0394, sections
//! 3.3.5 to 3.3.7 and 3.7).
//!
//! The driver is a QM crate at support level 0: the host tests check it against a model, and no run
//! on a part is recorded.
//!
//! The driver reaches the flash interface and the flash memory through [`Bus`], so it holds no
//! `unsafe` code and the host tests give a model of both. The owner gives the range of pages that
//! it owns, as a [`Grant`]; the driver refuses each address outside it before the first register
//! access.
//!
//! # Use
//!
//! The flash interface holds the wait states of the whole chip, so a chip layer gives it only to a
//! safety task (SPH-PORT-105). That task owns the flash interface and the pages of its grant as two
//! regions.
//!
//! - Implement [`Bus`] for the flash interface, the pages and a monotonic clock. The `task` feature
//!   gives `TaskBus`, which joins the two peripheral handles of the task and a `Clock`
//!   (SPH-PORT-042).
//! - Call [`Flash::new`] with the bus, the grant and the number of pages of the part, from the
//!   chip layer.
//! - Call [`Flash::erase`], [`Flash::program`] and [`Flash::read`]. A page erase can take 24.47 ms,
//!   and the task waits for it.
//!
//! # Rules
//!
//! - Before each operation the driver checks that FLASH_SR.BSY is 0, clears each error flag of
//!   FLASH_SR, and unlocks FLASH_CR when it is locked (section 3.3.5). After it, the driver clears
//!   FLASH_CR.PG or FLASH_CR.PER and locks FLASH_CR again.
//! - A program writes one aligned double word as two 32-bit writes (section 3.3.7). An erase erases
//!   one page of 2 KB (section 3.3.6).
//! - Each wait for FLASH_SR.BSY ends after two times the longest time of DS11453, table 53, and the
//!   driver then reports a timeout, with no further write to the flash interface. An error flag
//!   after the operation is a failure (section 3.7.5).
//! - After an erase that ends, failed or not, the driver resets the data cache, because an erase
//!   does not update it (section 3.3.5). After an erase that times out, the driver resets the
//!   cache at the next read, program or erase that finds BSY at 0.
//!
//! A read of a double word with two ECC errors raises an NMI (section 3.3.2). The driver does not
//! handle it: the chip layer reports it (SPH-PORT-108).
//!
//! # Features
//!
//! - `task`: gives `TaskBus`, the [`Bus`] of the peripheral handles of the `hs-sophron-task-rt`
//!   crate (SPH-PORT-042).
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-PORT-039, SPH-DRV-STM32L4-050 to SPH-DRV-STM32L4-053.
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

/// The base address of the main flash memory.
pub const FLASH_BASE: u32 = 0x0800_0000;
/// The size of one page, in bytes (section 3.3.1).
pub const PAGE_BYTES: u32 = 2048;
/// The most pages of a part: FLASH_CR.PNB has 8 bits (section 3.7.6), and the parts of RM0394
/// with 512 KB of flash have 256 pages of 2 KB.
pub const MAX_PAGES: u16 = 256;
/// The size of the unit of programming, in bytes (section 3.3.7).
pub const DOUBLE_WORD_BYTES: u32 = 8;

/// The offset of FLASH_ACR (section 3.7.1).
pub const ACR: u32 = 0x00;
/// The offset of FLASH_KEYR (section 3.7.3).
pub const KEYR: u32 = 0x08;
/// The offset of FLASH_SR (section 3.7.5).
pub const SR: u32 = 0x10;
/// The offset of FLASH_CR (section 3.7.6).
pub const CR: u32 = 0x14;

/// The first key of the unlock sequence (section 3.7.3).
pub const KEY1: u32 = 0x4567_0123;
/// The second key of the unlock sequence (section 3.7.3).
pub const KEY2: u32 = 0xCDEF_89AB;

/// FLASH_ACR.DCEN: the data cache is enabled.
pub const ACR_DCEN: u32 = 1 << 10;
/// FLASH_ACR.DCRST: reset of the data cache, written only while DCEN is 0.
pub const ACR_DCRST: u32 = 1 << 12;

/// FLASH_SR.EOP.
pub const SR_EOP: u32 = 1 << 0;
/// FLASH_SR.OPERR.
pub const SR_OPERR: u32 = 1 << 1;
/// FLASH_SR.PROGERR.
pub const SR_PROGERR: u32 = 1 << 3;
/// FLASH_SR.WRPERR.
pub const SR_WRPERR: u32 = 1 << 4;
/// FLASH_SR.PGAERR.
pub const SR_PGAERR: u32 = 1 << 5;
/// FLASH_SR.SIZERR.
pub const SR_SIZERR: u32 = 1 << 6;
/// FLASH_SR.PGSERR.
pub const SR_PGSERR: u32 = 1 << 7;
/// FLASH_SR.MISERR.
pub const SR_MISERR: u32 = 1 << 8;
/// FLASH_SR.FASTERR.
pub const SR_FASTERR: u32 = 1 << 9;
/// FLASH_SR.BSY.
pub const SR_BSY: u32 = 1 << 16;
/// The error flags of a program or an erase (section 3.3.7, "Programming errors").
pub const SR_ERRORS: u32 =
    SR_PROGERR | SR_WRPERR | SR_PGAERR | SR_SIZERR | SR_PGSERR | SR_MISERR | SR_FASTERR;
/// The flags that the driver clears before an operation: the errors, OPERR and EOP.
pub const SR_CLEAR: u32 = SR_ERRORS | SR_OPERR | SR_EOP;

/// FLASH_CR.PG.
pub const CR_PG: u32 = 1 << 0;
/// FLASH_CR.PER.
pub const CR_PER: u32 = 1 << 1;
/// The shift of FLASH_CR.PNB, bits 10:3.
pub const CR_PNB_SHIFT: u32 = 3;
/// The mask of FLASH_CR.PNB after the shift.
pub const CR_PNB_MASK: u32 = 0xFF;
/// FLASH_CR.STRT.
pub const CR_STRT: u32 = 1 << 16;
/// FLASH_CR.LOCK.
pub const CR_LOCK: u32 = 1 << 31;

/// The longest wait for the end of a page erase, in µs: two times the 24.47 ms of DS11453, table
/// 53.
pub const ERASE_TIMEOUT_US: u64 = 48_940;
/// The longest wait for the end of a double word program, in µs: two times the 90.76 µs of DS11453,
/// table 53, rounded up.
pub const PROGRAM_TIMEOUT_US: u64 = 182;
/// The longest wait for BSY to be 0 before an operation, in µs: the longest operation.
pub const IDLE_TIMEOUT_US: u64 = ERASE_TIMEOUT_US;

/// The access of the driver to the flash interface and the flash memory.
pub trait Bus {
    /// Reads the register of the flash interface at `offset`.
    fn read_register(&mut self, offset: u32) -> u32;
    /// Writes the register of the flash interface at `offset`.
    fn write_register(&mut self, offset: u32, value: u32);
    /// Writes one 32-bit word of the flash memory at `address`. Gives false when the bus did not
    /// take the write, for example for an address outside the memory that it reaches.
    fn write_word(&mut self, address: u32, value: u32) -> bool;
    /// Reads one 32-bit word of the flash memory at `address`.
    fn read_word(&mut self, address: u32) -> u32;
    /// Reads a monotonic time in µs.
    fn now_us(&mut self) -> u64;
}

/// The range of pages that the owner of the driver owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    /// The first page.
    pub first_page: u16,
    /// The number of pages.
    pub pages: u16,
}

impl Grant {
    /// The first address of the grant. A page number of 16 bits times 2 KB stays below 2²⁸, so the
    /// address does not overflow; the saturating arithmetic gives the end of the address space if
    /// it did.
    pub fn base(self) -> u32 {
        let offset = u32::from(self.first_page).saturating_mul(PAGE_BYTES);
        FLASH_BASE.saturating_add(offset)
    }

    /// The size of the grant, in bytes.
    pub fn size(self) -> u32 {
        u32::from(self.pages).saturating_mul(PAGE_BYTES)
    }

    /// The page after the last page of the grant.
    fn end_page(self) -> u32 {
        u32::from(self.first_page).saturating_add(u32::from(self.pages))
    }

    /// True when `page` is in the grant.
    pub fn holds_page(self, page: u16) -> bool {
        page >= self.first_page && u32::from(page) < self.end_page()
    }

    /// True when the double word at `address` is aligned and in the grant.
    pub fn holds_double_word(self, address: u32) -> bool {
        let aligned = address.is_multiple_of(DOUBLE_WORD_BYTES);
        let offset = address.wrapping_sub(self.base());
        aligned && address >= self.base() && offset < self.size()
    }
}

/// A failure of an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The grant is empty or does not end inside the flash of the part, or the part has more
    /// than [`MAX_PAGES`] pages.
    BadGrant,
    /// The page or the double word is outside the grant, or the address is not aligned.
    OutsideGrant,
    /// FLASH_CR stays locked after the unlock sequence.
    Locked,
    /// FLASH_SR.BSY did not clear in time.
    Timeout,
    /// The bus did not take the write of a word of a program (SPH-DRV-STM32L4-050).
    NotWritten,
    /// An error flag of FLASH_SR was set after the operation. The value holds the flags.
    Failed(u32),
}

/// The flash driver.
pub struct Flash<B: Bus> {
    bus: B,
    grant: Grant,
    /// An erase ended with a timeout, and the data cache was not reset after it.
    cache_stale: bool,
}

impl<B: Bus> Flash<B> {
    /// A driver for `grant` on a part with `part_pages` pages of flash, which the chip layer
    /// gives. It refuses a grant that is empty or that does not end inside the flash of the part,
    /// and a part with more than [`MAX_PAGES`] pages, and makes no register access.
    pub fn new(bus: B, grant: Grant, part_pages: u16) -> Result<Self, Error> {
        let part_fits = part_pages <= MAX_PAGES;
        let grant_fits = grant.pages != 0 && grant.end_page() <= u32::from(part_pages);
        if !(part_fits && grant_fits) {
            return Err(Error::BadGrant);
        }
        Ok(Self {
            bus,
            grant,
            cache_stale: false,
        })
    }

    /// Gives the bus back.
    pub fn release(self) -> B {
        self.bus
    }

    /// The grant of the driver.
    pub fn grant(&self) -> Grant {
        self.grant
    }

    /// Erases `page`, then resets the data cache.
    pub fn erase(&mut self, page: u16) -> Result<(), Error> {
        if !self.grant.holds_page(page) {
            return Err(Error::OutsideGrant);
        }
        let prepared = self.prepare();
        let Ok(()) = prepared else {
            return prepared;
        };
        let select = CR_PER | ((u32::from(page) & CR_PNB_MASK) << CR_PNB_SHIFT);
        self.bus.write_register(CR, select);
        self.bus.write_register(CR, select | CR_STRT);
        let ended = self.wait_idle(ERASE_TIMEOUT_US);
        let Ok(()) = ended else {
            // The erase can still end later; the next access that finds BSY at 0 resets the cache
            // (SPH-DRV-STM32L4-053).
            self.cache_stale = true;
            return ended;
        };
        self.reset_data_cache();
        self.finish(ERASE_TIMEOUT_US)
    }

    /// Programs the double word `value` at `address`, in the byte order of the memory.
    pub fn program(&mut self, address: u32, value: [u8; 8]) -> Result<(), Error> {
        if !self.grant.holds_double_word(address) {
            return Err(Error::OutsideGrant);
        }
        let prepared = self.prepare();
        let Ok(()) = prepared else {
            return prepared;
        };
        let Some(second) = address.checked_add(4) else {
            return Err(Error::OutsideGrant);
        };
        let [b0, b1, b2, b3, b4, b5, b6, b7] = value;
        self.bus.write_register(CR, CR_PG);
        let first = self
            .bus
            .write_word(address, u32::from_le_bytes([b0, b1, b2, b3]));
        let both = first
            && self
                .bus
                .write_word(second, u32::from_le_bytes([b4, b5, b6, b7]));
        let finished = self.finish(PROGRAM_TIMEOUT_US);
        if !both {
            return Err(Error::NotWritten);
        }
        finished
    }

    /// Reads the double word at `address`, in the byte order of the memory.
    pub fn read(&mut self, address: u32) -> Result<[u8; 8], Error> {
        if !self.grant.holds_double_word(address) {
            return Err(Error::OutsideGrant);
        }
        let Some(second) = address.checked_add(4) else {
            return Err(Error::OutsideGrant);
        };
        if self.cache_stale && self.bus.read_register(SR) & SR_BSY == 0 {
            self.reset_stale_cache();
        }
        let [b0, b1, b2, b3] = self.bus.read_word(address).to_le_bytes();
        let [b4, b5, b6, b7] = self.bus.read_word(second).to_le_bytes();
        Ok([b0, b1, b2, b3, b4, b5, b6, b7])
    }

    /// Waits for no operation, clears the error flags and unlocks FLASH_CR.
    fn prepare(&mut self) -> Result<(), Error> {
        let idle = self.wait_idle(IDLE_TIMEOUT_US);
        let Ok(()) = idle else {
            return idle;
        };
        if self.cache_stale {
            self.reset_stale_cache();
        }
        self.bus.write_register(SR, SR_CLEAR);
        if self.bus.read_register(CR) & CR_LOCK != 0 {
            self.bus.write_register(KEYR, KEY1);
            self.bus.write_register(KEYR, KEY2);
        }
        if self.bus.read_register(CR) & CR_LOCK != 0 {
            return Err(Error::Locked);
        }
        Ok(())
    }

    /// Waits for the end of the operation, then clears PG and PER, locks FLASH_CR and gives the
    /// result. After a timeout it leaves FLASH_CR as it is: a write to FLASH_CR while BSY is 1
    /// stalls the bus until BSY clears (section 3.3.5), and the next operation waits for BSY first.
    fn finish(&mut self, timeout_us: u64) -> Result<(), Error> {
        let ended = self.wait_idle(timeout_us);
        let Ok(()) = ended else {
            return ended;
        };
        let errors = self.bus.read_register(SR) & SR_ERRORS;
        self.bus.write_register(CR, CR_LOCK);
        if errors != 0 {
            return Err(Error::Failed(errors));
        }
        Ok(())
    }

    /// Waits for FLASH_SR.BSY to be 0, at most `timeout_us`. A timeout needs BSY at 1 in a read
    /// that starts after the deadline, because a task of a higher priority can run between a read
    /// of BSY and the read of the clock (SPH-DRV-STM32L4-052).
    fn wait_idle(&mut self, timeout_us: u64) -> Result<(), Error> {
        let start = self.bus.now_us();
        // HA-ALLOW(HA-BOUNDED-LOOP): the monotonic time of the bus ends the wait after `timeout_us`.
        loop {
            let late = self.bus.now_us().saturating_sub(start) > timeout_us;
            if self.bus.read_register(SR) & SR_BSY == 0 {
                return Ok(());
            }
            if late {
                return Err(Error::Timeout);
            }
        }
    }

    /// Resets the data cache after an erase that ended late, and clears the mark of it.
    fn reset_stale_cache(&mut self) {
        self.reset_data_cache();
        self.cache_stale = false;
    }

    /// Resets the data cache: DCEN off, DCRST on and off, then DCEN as it was (section 3.3.5).
    fn reset_data_cache(&mut self) {
        let acr = self.bus.read_register(ACR);
        let off = acr & !ACR_DCEN & !ACR_DCRST;
        self.bus.write_register(ACR, off);
        self.bus.write_register(ACR, off | ACR_DCRST);
        self.bus.write_register(ACR, off);
        self.bus.write_register(ACR, acr & !ACR_DCRST);
    }
}

#[cfg(feature = "task")]
mod task;
#[cfg(feature = "task")]
pub use task::{Clock, TaskBus};

#[cfg(test)]
mod tests;
