// @relation(SPH-LIB-EXFAT-004, SPH-LIB-EXFAT-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Where the volume lives on the card (SPH-LIB-EXFAT-004).
//!
//! Sector 0 is either a partition table, a volume that starts at sector 0, or
//! nothing recognisable, and the three have to be told apart before anything can
//! be read. The awkward part is that an exFAT volume boot record ends with the
//! same `0x55AA` an MBR does — the specification requires it — so the signature
//! alone does not settle the question. A card this firmware formatted as a
//! super-floppy carries exactly such a sector, and reading its zeroed boot-code
//! region as partition entries finds no usable entry and concludes the card is
//! unrecognisable: a card rejected by the code that formatted it.
//!
//! Pure, so the round trip from the formatter's output back to this decision is
//! covered on a host rather than only on a card.
//!

/// Offset of the exFAT filesystem name in a volume boot record.
const FS_NAME: core::ops::Range<usize> = 3..11;
/// The name an exFAT volume boot record carries there, space-padded to eight.
const EXFAT: &[u8; 8] = b"EXFAT   ";
/// Boot signature offset, shared by an MBR and every FAT/exFAT boot record.
const SIGNATURE: usize = 510;
/// First MBR partition entry.
const TABLE: usize = 446;
/// Partition entries in an MBR.
const ENTRIES: usize = 4;
/// Offset of the type byte within a partition entry.
const TYPE: usize = 4;
/// Offset of the starting LBA within a partition entry.
const LBA: usize = 8;

/// The partition type an exFAT volume is named by (SPH-LIB-EXFAT-007).
///
/// Shared with NTFS, which is what the byte has always meant: the host is told to
/// probe the volume rather than told which of the two it is.
pub const EXFAT_PARTITION_TYPE: u8 = 0x07;

/// What sector 0 says about where the volume is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Volume {
    /// The volume starts at sector 0 and runs the length of the card — either a
    /// super-floppy volume or a card with no partition table at all.
    Whole,
    /// A partition table naming a region inside the card.
    Partition {
        /// First sector of the partition on the card.
        lba: u32,
        /// Length of the partition in sectors.
        sectors: u64,
    },
    /// A boot signature, but nothing after it this code understands. Distinct from
    /// [`Self::Whole`]: the caller may format this, and must not read it (SPH-LIB-EXFAT-006).
    Unrecognised,
}

/// Locate the volume from sector 0 and the card's true size.
///
/// A short sector cannot be classified and is reported as unrecognisable rather
/// than indexed into.
///
/// @relation(SPH-LIB-EXFAT-004, scope=function)
pub fn locate(sector0: &[u8], card_sectors: u64) -> Volume {
    if sector0.len() < SIGNATURE + 2 {
        return Volume::Unrecognised;
    }

    // Asked before the signature, because an exFAT boot record has both and only
    // this distinguishes it from a partition table.
    if &sector0[FS_NAME] == EXFAT {
        return Volume::Whole;
    }

    if sector0[SIGNATURE] != 0x55 || sector0[SIGNATURE + 1] != 0xAA {
        // No signature at all: nothing claims a partition table, so the card is
        // its own volume.
        return Volume::Whole;
    }

    for i in 0..ENTRIES {
        let at = TABLE + i * 16;
        if sector0[at + 4] == 0x00 {
            continue;
        }
        let lba = u32::from_le_bytes([
            sector0[at + 8],
            sector0[at + 9],
            sector0[at + 10],
            sector0[at + 11],
        ]);
        let count = u32::from_le_bytes([
            sector0[at + 12],
            sector0[at + 13],
            sector0[at + 14],
            sector0[at + 15],
        ]);
        if lba == 0 || count == 0 {
            continue;
        }
        // A table describing more card than exists is a table to distrust.
        if lba as u64 + count as u64 > card_sectors {
            continue;
        }
        return Volume::Partition {
            lba,
            sectors: count as u64,
        };
    }

    Volume::Unrecognised
}

/// Name the filesystem this crate created in the entry that describes it, so a
/// host routes the partition to a driver that can read it (SPH-LIB-EXFAT-007).
///
/// Reports whether `sector0` changed, which is also whether it is worth writing
/// back. Sector 0 is the one sector on the card whose loss costs every recording,
/// so it is not rewritten to say what it already says.
///
/// Amends only the entry starting at `lba` — the volume the caller just created.
/// A card may carry partitions this firmware knows nothing about, and the type of
/// a partition this crate did not write is not for this crate to correct.
///
/// The order of the checks matches [`locate`], and for the same reason: a
/// super-floppy volume boot record carries the boot signature too, and its
/// filesystem name is the only thing that distinguishes it from a partition table.
/// Writing an entry into one would corrupt boot code and invalidate the volume
/// checksum, so it is recognised and declined before the table is looked at.
///
/// @relation(SPH-LIB-EXFAT-007, scope=function)
pub fn declare_filesystem(sector0: &mut [u8], lba: u32, fs_type: u8) -> bool {
    if sector0.len() < SIGNATURE + 2 {
        return false;
    }
    if &sector0[FS_NAME] == EXFAT {
        return false;
    }
    if sector0[SIGNATURE] != 0x55 || sector0[SIGNATURE + 1] != 0xAA {
        return false;
    }

    for i in 0..ENTRIES {
        let at = TABLE + i * 16;
        if sector0[at + TYPE] == 0x00 {
            continue;
        }
        let entry = u32::from_le_bytes([
            sector0[at + LBA],
            sector0[at + LBA + 1],
            sector0[at + LBA + 2],
            sector0[at + LBA + 3],
        ]);
        if entry != lba {
            continue;
        }
        if sector0[at + TYPE] == fs_type {
            return false;
        }
        sector0[at + TYPE] = fs_type;
        return true;
    }
    false
}
