//! Bounded model-checking proofs over the on-disk structures (HA-PANIC-EVIDENCE).
//!
//! A card is untrusted input in the same sense as a radio frame, and more so: it
//! is removable, it outlives the firmware, and anything may have written it. The
//! firmware halts on panic, so a panic reading a corrupt card takes the vehicle's
//! sensors and actuators down with the recorder (SPH-LIB-EXFAT-005).
//!
//! What is proven here is the part that admits a proof: the fixed-size structures
//! are flat byte arrays, so Kani can range over every possible one rather than
//! sample. The paths that traverse a volume take a block device rather than a
//! slice; a proof there would need a symbolic device and does not discharge
//! cheaply, so those are fuzzed instead (fuzzing).
//!
//! These live in a subdirectory because the panic guard scans `src/*.rs` for
//! assertions, and a proof harness is made of them.

use super::boot_sector::BootSector;
use super::directory_entry::{
    EntryType, FileDirEntry, FileNameDirEntry, RawDirEntry, StreamExtensionDirEntry,
    is_end_of_directory,
};
use aligned::{A4, Aligned};

/// Validating a boot sector cannot panic, whatever the 512 bytes say.
///
/// This is where the shift overflow lived: `1 << sectors_per_cluster_shift` for a
/// 128 KB cluster, which is what every formatter picks for a card over 32 GB, so
/// mounting a 64 GB card halted the board. Sampling would not have found it —
/// only the one byte matters and only for values above a threshold.
#[kani::proof]
#[kani::unwind(9)]
fn boot_sector_validation_never_panics() {
    let bytes: [u8; 512] = kani::any();
    let _ = BootSector::check_is_valid(&bytes);
}

/// Decoding a boot sector cannot panic either, including for the sectors that
/// pass validation — the two are separate functions and the second is where the
/// arithmetic is.
#[kani::proof]
#[kani::unwind(9)]
fn boot_sector_decode_never_panics() {
    let bytes: Aligned<A4, [u8; 512]> = Aligned(kani::any());
    let _ = BootSector::try_from(&bytes);
}

/// Every 32-byte directory entry decodes without panicking, whichever of the
/// entry types it claims to be.
///
/// A directory is a run of these, and a corrupt one is the ordinary case after an
/// interrupted write. Each decoder reads fixed offsets into a fixed array, so the
/// risk is not indexing but the arithmetic on what it finds.
#[kani::proof]
fn directory_entry_decode_never_panics() {
    let raw: RawDirEntry = kani::any();

    // The dispatch a reader performs, then each decoder in turn — a corrupt entry
    // may claim any type, so every decoder must tolerate any bytes.
    let _ = EntryType::from(raw[0]);
    let _ = is_end_of_directory(&raw);
    let _ = FileDirEntry::from(&raw);
    let _ = StreamExtensionDirEntry::from(&raw);
    let _ = FileNameDirEntry::from(&raw);
}

/// The entry-type dispatch is total: every byte maps to something, and anything
/// with the in-use bit clear is free.
///
/// The second half is the property that was wrong — only an all-zero byte was
/// read as free, so a deleted entry's slot was never reused and reclaiming could
/// not make room on a card that had space (DEMO-REC-002).
#[kani::proof]
fn entry_type_treats_every_not_in_use_byte_as_free() {
    let b: u8 = kani::any();
    let kind = EntryType::from(b);
    if b & 0x80 == 0 {
        assert!(matches!(kind, EntryType::UnusedOrEndOfDirectory));
    }
}
