// @relation(SPH-LIB-EXFAT-005, scope=file)
// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.
//! The error surface every fault in this crate resolves to.
//!
//! There is no panic path: a corrupt, hostile, full or withdrawn medium becomes a
//! value the caller can act on, because a panic here halts the firmware and takes
//! the sensors and actuators down with the recorder.
//!

use super::{boot_sector, directory_entry};

/// A fault of a file system operation. `E` is the error type of the block device.
#[non_exhaustive]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(thiserror::Error, Debug)]
pub enum ExFatError<E> {
    /// The block device failed.
    #[error("io")]
    Io(E),

    /// A directory entry on the medium is not valid.
    #[error("directory entry ({0:?})")]
    DirectoryEntry(#[from] directory_entry::Error),

    /// The boot sector does not describe a valid exFAT volume.
    #[error("boot sector not valid exFAT ({0:?})")]
    NotExFat(#[from] boot_sector::Error),

    /// A cluster chain ended before the operation reached its end.
    #[error("end of fat chain")]
    EndOfFatChain,

    /// A name is not valid UTF-16.
    #[error("invalid uft16 string encountered ({reason})")]
    InvalidUtf16String {
        /// What is wrong with the name.
        reason: &'static str,
    },

    /// The structures on the medium disagree with each other or with the specification.
    #[error("invalid file system ({reason})")]
    InvalidFileSystem {
        /// Which check failed.
        reason: &'static str,
    },

    /// No file has the path.
    #[error("file not found")]
    FileNotFound,

    /// No directory has the path.
    #[error("directory not found")]
    DirectoryNotFound,

    /// A path or a name is not valid UTF-8.
    #[error("invalid utf8 bytes")]
    Utf8Error,

    /// The volume has no free cluster for the operation.
    #[error("disk is full")]
    DiskFull,

    /// A cluster identifier is outside the cluster heap.
    #[error("invalid cluster id ({0})")]
    InvalidClusterId(u32),

    /// A sector identifier is outside the volume.
    #[error("invalid sector id ({0})")]
    InvalidSectorId(u32),

    /// The directory to remove holds an entry.
    #[error("directory is not empty")]
    DirectoryNotEmpty,

    /// The file is not open for writing.
    #[error("write not enabled")]
    WriteNotEnabled,

    /// The file is not open for reading.
    #[error("read not enabled")]
    ReadNotEnabled,

    /// A file or a directory with the path exists.
    #[error("file already exists")]
    AlreadyExists,

    /// The seek target is past the valid data of the file.
    #[error("cannot seek past the end of the valid data in the file")]
    SeekOutOfRange,

    /// A change to the allocation bitmap would set a bit to the value that it holds.
    #[error("attempt to change the allocation bitmap to a value with no effect")]
    InvalidAllocation {
        /// The sector of the bitmap that holds the bit.
        lba: u32,
        /// The index of the byte in the sector.
        index: usize,
        /// The state of the cluster before the change.
        allocated: bool,
        /// The state of the cluster that the change requests.
        allocated_new: bool,
    },

    /// The open options are not a valid combination.
    #[error("the combination of flags set when opening the file is not valid")]
    InvalidOptions,

    /// An internal state that the code does not expect.
    #[error("unexpected error occured: {0}")]
    Unexpected(&'static str),

    /// The directory has no free entry slot and this implementation cannot grow
    /// one. The storage stack may not halt the firmware
    /// (SPH-LIB-EXFAT-005), and a caller that is choosing a filename can respond to this.
    #[error("directory is full and cannot be grown")]
    DirectoryFull,

    /// A path this implementation does not implement. Reported rather than
    /// panicked on: on the target a panic is a halt, not a diagnosis (SPH-LIB-EXFAT-005).
    #[error("operation not supported by this implementation ({operation})")]
    Unsupported {
        /// The operation that the crate does not implement.
        operation: &'static str,
    },

    /// The buffer for a decoded file name is too small for the name.
    #[error("supplied buffer to decode file name into was too small")]
    FileNameBufferTooSmall,
}
