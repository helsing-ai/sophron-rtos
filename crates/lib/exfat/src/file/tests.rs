//! Cursor arithmetic, open options, and the dirty-sector set.
//!
//! The cursor functions are where a cluster boundary is decided, and every one of
//! them is an unsigned subtraction or division on values that come from a directory
//! entry — so the boundary cases are both the interesting behaviour and the ones
//! that would halt the board rather than return a wrong answer (SPH-LIB-EXFAT-005).

use super::*;
use crate::directory_entry::Location;

const CLUSTER: u32 = 4096;

fn details(data_length: u64, attributes: FileAttributes) -> FileDetails {
    FileDetails {
        first_cluster: 2,
        data_length,
        valid_data_length: data_length,
        attributes,
        location: Location::new(0, 0),
        flags: GeneralSecondaryFlags::AllocationPossible,
        secondary_count: 1,
    }
}

/// A cursor on a cluster boundary is at the end of the cluster it filled, not at the
/// start of one the file may not own yet. Reported as a full cluster's worth of room
/// it is a write into a cluster that was never allocated.
#[test]
fn a_cursor_on_a_boundary_has_no_room_left() {
    assert_eq!(remaining_in_cluster(0, CLUSTER), CLUSTER);
    assert_eq!(remaining_in_cluster(1, CLUSTER), CLUSTER - 1);
    assert_eq!(remaining_in_cluster(CLUSTER as u64 - 1, CLUSTER), 1);
    assert_eq!(remaining_in_cluster(CLUSTER as u64, CLUSTER), 0);
    assert_eq!(remaining_in_cluster(2 * CLUSTER as u64, CLUSTER), 0);
    assert_eq!(
        remaining_in_cluster(CLUSTER as u64 + 1, CLUSTER),
        CLUSTER - 1
    );
}

/// The same boundary, seen as an index into the chain. On a boundary the cursor
/// belongs to the cluster it just filled — the one before the quotient names —
/// and indexing the quotient runs one cluster past the end of a full file.
#[test]
fn a_cursor_on_a_boundary_indexes_the_cluster_it_filled() {
    assert_eq!(position_in_chain(0, CLUSTER), (0, CLUSTER));
    assert_eq!(position_in_chain(1, CLUSTER), (0, CLUSTER - 1));
    assert_eq!(position_in_chain(CLUSTER as u64 - 1, CLUSTER), (0, 1));
    assert_eq!(position_in_chain(CLUSTER as u64, CLUSTER), (0, 0));
    assert_eq!(
        position_in_chain(CLUSTER as u64 + 1, CLUSTER),
        (1, CLUSTER - 1)
    );
    assert_eq!(position_in_chain(2 * CLUSTER as u64, CLUSTER), (1, 0));
    assert_eq!(position_in_chain(3 * CLUSTER as u64, CLUSTER), (2, 0));
}

/// Each option is set by its own builder and none of them disturbs another.
#[test]
fn the_open_options_are_independent() {
    let o = OpenOptions::new();
    assert!(!o.read && !o.write && !o.append && !o.truncate && !o.create && !o.create_new);

    let o = OpenOptions::new()
        .read(true)
        .write(true)
        .append(true)
        .truncate(true)
        .create(true)
        .create_new(true);
    assert!(o.read && o.write && o.append && o.truncate && o.create && o.create_new);

    let o = OpenOptions::new().read(true).write(false);
    assert!(o.read);
    assert!(!o.write);

    // The default is the same as `new`, since both are the "nothing asked for" state.
    let d = OpenOptions::default();
    assert!(!d.read && !d.write && !d.append && !d.truncate && !d.create && !d.create_new);
}

/// A directory and a file are told apart by the attribute the entry carries, not by
/// anything about its contents.
#[test]
fn metadata_reports_what_the_entry_says() {
    let file = Metadata {
        details: details(1234, FileAttributes::Archive),
    };
    assert_eq!(file.len(), 1234);
    assert!(!file.is_empty());
    assert!(file.is_file());
    assert!(!file.is_dir());

    let dir = Metadata {
        details: details(0, FileAttributes::Directory),
    };
    assert_eq!(dir.len(), 0);
    assert!(dir.is_empty());
    assert!(dir.is_dir());
    assert!(!dir.is_file());
}

/// Dirty sectors are flushed data first, then bitmap, then FAT, then directory
/// entry. The order is the crash-consistency argument: a cut anywhere in it leaves
/// the volume claiming less than arrived rather than more (SPH-LIB-EXFAT-004).
#[test]
fn dirty_sectors_flush_in_dependency_order() {
    let mut dirty = FileDirty::new();
    dirty.insert(TouchedSector::new(TouchedKind::Dir, 40));
    dirty.insert(TouchedSector::new(TouchedKind::Fat, 30));
    dirty.insert(TouchedSector::new(TouchedKind::None, 50));
    dirty.insert(TouchedSector::new(TouchedKind::Bitmap, 20));
    dirty.insert(TouchedSector::new(TouchedKind::Data, 10));
    dirty.sort();

    let order: alloc::vec::Vec<u32> = dirty.sectors.iter().map(|s| s.sector).collect();
    assert_eq!(order, [10, 30, 20, 40, 50]);
}

/// Within one kind, the sectors flush in ascending order, whatever the order of the
/// inserts (SPH-LIB-EXFAT-004).
#[test]
fn dirty_sectors_of_one_kind_flush_in_ascending_sector_order() {
    let mut dirty = FileDirty::new();
    for sector in [60, 50, 40, 30, 20, 10] {
        let kind = if sector > 30 {
            TouchedKind::Data
        } else {
            TouchedKind::Fat
        };
        dirty.insert(TouchedSector::new(kind, sector));
    }
    dirty.sort();

    let order: alloc::vec::Vec<u32> = dirty.sectors.iter().map(|s| s.sector).collect();
    assert_eq!(order, [40, 50, 60, 10, 20, 30]);
}

/// A sector touched twice is one sector. Recorded twice it is flushed twice, and the
/// set is bounded — so duplicates are what push a normal write into the overflow
/// path and cost it the ordering above.
#[test]
fn a_sector_touched_twice_is_recorded_once() {
    let mut dirty = FileDirty::new();
    dirty.insert(TouchedSector::new(TouchedKind::Data, 7));
    dirty.insert(TouchedSector::new(TouchedKind::Fat, 7));
    dirty.insert(TouchedSector::new(TouchedKind::Data, 8));

    assert_eq!(dirty.sectors.len(), 2);
    assert!(!dirty.overflowed);
}

/// More distinct sectors than the set holds. Overflow is not a failure — it falls
/// back to flushing every cache whole, which is correct but unordered, so it has to
/// be recorded rather than silently dropping the sectors that did not fit.
#[test]
fn more_sectors_than_fit_marks_the_set_overflowed() {
    let mut dirty = FileDirty::new();
    for sector in 0..64 {
        dirty.insert(TouchedSector::new(TouchedKind::Data, sector));
    }
    assert!(dirty.overflowed);
}
