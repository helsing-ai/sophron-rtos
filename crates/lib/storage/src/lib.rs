// @relation(SPH-LIB-EXFAT-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Portable storage layer: the exFAT formatter and the partition table (SPH-LIB-EXFAT-003).
//!
//! Everything here is expressed over the `hs_sophron_block_device::BlockDevice` seam and nothing else:
//! no HAL types, no runtime and no allocator. The same code builds for the MCU and runs on the host
//! against an in-memory device. The tests of the formatter mount what it wrote with the filesystem that
//! mounts it on the target.
//!
//! That seam is also where encryption inserts: a wrapper block device enciphers each sector under a
//! tweak derived from its address, with the formatter and the filesystem above it unchanged.
//!
//! # Use
//!
//! - Call [`partition::locate`] on sector 0 to find the volume: the whole card, a partition, or a
//!   layout that the code does not recognise (SPH-LIB-EXFAT-004).
//! - Call [`format::format`] to write an exFAT volume. It is destructive. The caller decides that
//!   formatting is the right response (SPH-LIB-EXFAT-006).
//! - Call [`format::plan`] to compute the layout of a volume without a write.
//! - Mount the volume with `hs-sophron-exfat`.
//!
//! # Example
//!
//! Format a sparse in-memory card, then mount the volume with the exFAT crate.
//!
//! ```rust
//! use std::collections::BTreeMap;
//!
//! use hs_sophron_block_device::{A4, Aligned, BlockDevice};
//! use hs_sophron_exfat::file_system::FileSystem;
//! use hs_sophron_storage::format::{SECTOR, format};
//!
//! /// A card in memory. A sector that no write touched reads as zeros.
//! struct Card(BTreeMap<u32, [u8; SECTOR]>);
//!
//! impl BlockDevice<SECTOR> for Card {
//!     type Error = core::convert::Infallible;
//!     type Align = A4;
//!
//!     fn read(&mut self, lba: u32, data: &mut [Aligned<A4, [u8; SECTOR]>]) -> Result<(), Self::Error> {
//!         for (sector, block) in (lba..).zip(data.iter_mut()) {
//!             **block = self.0.get(&sector).copied().unwrap_or([0; SECTOR]);
//!         }
//!         Ok(())
//!     }
//!
//!     fn write(&mut self, lba: u32, data: &[Aligned<A4, [u8; SECTOR]>]) -> Result<(), Self::Error> {
//!         for (sector, block) in (lba..).zip(data.iter()) {
//!             self.0.insert(sector, **block);
//!         }
//!         Ok(())
//!     }
//!
//!     fn size(&mut self) -> Result<u64, Self::Error> {
//!         Ok(u64::MAX)
//!     }
//! }
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let mut card = Card(BTreeMap::new());
//!     // 64 MiB of 512-byte sectors.
//!     format(&mut card, 64 * 1024 * 1024 / 512, 0x0000_0001, "LOG")
//!         .map_err(|_| "the format failed")?;
//!
//!     let mut fs: FileSystem<_, SECTOR, 4> = FileSystem::new(card);
//!     fs.mount().map_err(|_| "the mount failed")?;
//!     assert!(!fs.exists("missing.mcap").map_err(|_| "the lookup failed")?);
//!     Ok(())
//! }
//! ```
//!
//! # Requirements
//!
//! SPH-LIB-EXFAT-003, and through its functions SPH-LIB-EXFAT-004, SPH-LIB-EXFAT-006 and
//! SPH-LIB-EXFAT-007.

#![cfg_attr(not(test), no_std)]
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
// Tests are allowed to panic — that is how they report. [lints] has no
// per-target granularity, so the exemption lives here.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        // The file handle has no Debug implementation, so `expect_err` does not apply to it.
        clippy::err_expect,
    )
)]

pub mod format;
pub mod partition;
