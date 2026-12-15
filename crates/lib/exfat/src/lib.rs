// @relation(SPH-LIB-EXFAT-001, SPH-LIB-EXFAT-002, scope=file)
// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.
//! exFAT for an embedded flight recorder. `no_std`, no allocator, no panics.
//!
//! Use the crate to mount an exFAT volume on any block device and to read and write files on it. The
//! filesystem is blocking (SPH-LIB-EXFAT-001): each operation returns when the block device has
//! completed it. It runs in a Sophron task, an RTOS thread or a host process with no executor. The
//! block device interface has the shape of an async one.
//!
//! The crate derives from ninjasource/exfat-slim by David Haig at 2ffd2c2 (Apache-2.0, LICENSE and
//! NOTICE alongside) and is substantially rewritten. `README.md` beside this directory explains what the crate has to do, how
//! it is verified, and why the design is as it is. The defect history is kept there because it is the
//! reasoning.
//!
//! # Use
//!
//! - A caller owns a [`file_system::FileSystem`] directly. The type parameters are the device, the
//!   sector size and the number of cached sectors.
//! - Format a card with the `hs-sophron-storage` crate. This crate mounts a volume and does not create
//!   one.
//! - Open a file with [`file::OpenOptions`]. The calls of [`file::File`] take the filesystem as an
//!   argument.
//! - There is no allocator and no `alloc` feature. The convenience readers that need one are absent,
//!   and so is the actor front-end that wrapped the filesystem in a handle table. Every operation that
//!   a recorder performs is allocation-free.
//!
//! # Features
//!
//! - `defmt`: derives `defmt::Format` and routes the log macros to `defmt`.
//! - `log`: routes the log macros to the `log` crate. The features `log` and `defmt` exclude each
//!   other.
//!
//! The default build has no logging.
//!
//! # Example
//!
//! A volume that no formatter wrote does not mount. The failure is an error, not a panic.
//!
//! ```rust
//! use hs_sophron_block_device::{A4, Aligned, BlockDevice};
//! use hs_sophron_exfat::file_system::FileSystem;
//!
//! /// A blank card: every sector reads as zeros, and a write has no effect.
//! struct Blank;
//!
//! impl BlockDevice<512> for Blank {
//!     type Error = ();
//!     type Align = A4;
//!
//!     fn read(&mut self, _lba: u32, data: &mut [Aligned<A4, [u8; 512]>]) -> Result<(), ()> {
//!         for block in data {
//!             **block = [0; 512];
//!         }
//!         Ok(())
//!     }
//!
//!     fn write(&mut self, _lba: u32, _data: &[Aligned<A4, [u8; 512]>]) -> Result<(), ()> {
//!         Ok(())
//!     }
//!
//!     fn size(&mut self) -> Result<u64, ()> {
//!         Ok(1 << 26)
//!     }
//! }
//!
//! let mut fs: FileSystem<Blank, 512, 4> = FileSystem::new(Blank);
//! assert!(fs.mount().is_err());
//! ```
//!
//! For a formatted volume that mounts, and for a file written and read back, see the example of the
//! `hs-sophron-storage` crate.
//!
//! # Requirements
//!
//! SPH-LIB-EXFAT-001 and SPH-LIB-EXFAT-002. Requirement annotations stay out of the rest of this
//! crate: it is reusable across projects and does not carry the requirement identifiers of one project.
//! The firmware that mounts the crate and the tests in `storage` cover the requirements that it serves.

#![deny(unsafe_code)]
#![cfg_attr(not(test), no_std)]
// Tests are allowed to panic — that is how they report. [lints] has no
// per-target granularity, so the exemption lives here.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

// The unit tests build vectors of sectors. Test builds are std builds,
// and nothing outside `cfg(test)` can reach the allocator.
#[cfg(test)]
extern crate alloc;

mod allocation;
pub mod boot_sector;
/// Directory walks: list the entries of a directory.
pub mod directory;
mod directory_entry;
pub mod error;
mod fat;
/// Files: open options, read, write, seek, flush and close.
pub mod file;
pub mod file_system;
mod slot_cache;
mod upcase_table;
/// Helpers for names and paths: UTF-16 encode, name hash and path split.
pub mod utils;

pub use hs_sophron_block_device::BlockDevice;

// Proofs over the on-disk structures (HA-PANIC-EVIDENCE). The panic guard skips `proofs.rs`,
// because a proof harness is made of assertions.
#[cfg(kani)]
mod proofs;

// Cargo features are additive, so `log` and `defmt` can both be on. Then `defmt` takes the log
// macros, because a target build selects it.
#[cfg(feature = "defmt")]
pub use defmt::{debug, error, info, trace, warn};

#[cfg(all(feature = "log", not(feature = "defmt")))]
pub use log::{debug, error, info, trace, warn};

// With no log feature, each log macro expands to nothing.
#[cfg(not(any(feature = "log", feature = "defmt")))]
mod no_log {
    /// Log an error. Expands to nothing with no log feature.
    #[macro_export]
    macro_rules! error {
        ($($tt:tt)*) => {};
    }
    /// Log a warning. Expands to nothing with no log feature.
    #[macro_export]
    macro_rules! warn {
        ($($tt:tt)*) => {};
    }
    /// Log information. Expands to nothing with no log feature.
    #[macro_export]
    macro_rules! info {
        ($($tt:tt)*) => {};
    }
    /// Log development detail. Expands to nothing with no log feature.
    #[macro_export]
    macro_rules! debug {
        ($($tt:tt)*) => {};
    }
    /// Log trace detail. Expands to nothing with no log feature.
    #[macro_export]
    macro_rules! trace {
        ($($tt:tt)*) => {};
    }
}
