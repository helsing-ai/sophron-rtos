//! The allocation bitmap, driven directly rather than through a formatted volume.
//!
//! The scan's edges are all at bitmap-sector boundaries and at the end of the heap,
//! and a volume large enough to have a second bitmap sector is 8 MB of test fixture.
//! Building the bitmap by hand reaches those edges in a few bytes, and lets a test
//! state the bit pattern it is about rather than arranging for a formatter to
//! produce it.

use super::*;
use crate::file::FileDirty;
use aligned::Aligned;
use alloc::{vec, vec::Vec};

const BLOCK_SIZE: usize = 512;
/// One bit per cluster, so a 512-byte sector describes 4096 of them.
const PER_SECTOR: u32 = BLOCK_SIZE as u32 * 8;

#[derive(Debug)]
struct DummyBlockDevice {
    blocks: Vec<[u8; BLOCK_SIZE]>,
}

impl BlockDevice<BLOCK_SIZE> for DummyBlockDevice {
    type Error = ();
    type Align = aligned::A4;

    fn read(
        &mut self,
        block_address: u32,
        data: &mut [Aligned<Self::Align, [u8; BLOCK_SIZE]>],
    ) -> Result<(), Self::Error> {
        data[0].copy_from_slice(&self.blocks[block_address as usize]);
        Ok(())
    }

    fn write(
        &mut self,
        block_address: u32,
        data: &[Aligned<Self::Align, [u8; BLOCK_SIZE]>],
    ) -> Result<(), Self::Error> {
        self.blocks[block_address as usize].copy_from_slice(data[0].as_slice());
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok((self.blocks.len() * BLOCK_SIZE) as u64)
    }
}

type Alloc = Allocator<DummyBlockDevice, BLOCK_SIZE, 4>;

/// Gives the value of a blocking call. The calls were futures in the async version of the
/// crate; the helper keeps the call sites of the tests unchanged.
fn block_on<T>(value: T) -> T {
    value
}

/// An allocator over `num_sectors` of bitmap starting at device sector 0, describing
/// `cluster_count` clusters, with every bit clear.
fn allocator(num_sectors: u32, cluster_count: u32) -> (Alloc, DummyBlockDevice) {
    let mut a = Alloc::new();
    a.bitmap.first_sector = 0;
    a.bitmap.num_sectors = num_sectors;
    a.bitmap.cluster_count = cluster_count;
    let dev = DummyBlockDevice {
        blocks: vec![[0; BLOCK_SIZE]; num_sectors as usize],
    };
    (a, dev)
}

/// Mark a cluster allocated by writing its bit straight into the bitmap image.
fn occupy(dev: &mut DummyBlockDevice, cluster_id: u32) {
    let index = cluster_id - 2;
    let sector = (index / PER_SECTOR) as usize;
    let bit = index % PER_SECTOR;
    dev.blocks[sector][(bit / 8) as usize] |= 1 << (bit % 8);
}

/// A run that starts near the end of one bitmap sector and continues into the next.
///
/// The scan tracks the bit within the sector and the cluster id it names on separate
/// counters; they agree only while both are in the sector the scan started in. A
/// volume big enough to have a second bitmap sector is the first place they can
/// disagree, and the run reported would then not be the run examined.
#[test]
fn a_scan_crosses_into_the_next_bitmap_sector() {
    let (mut a, mut dev) = allocator(2, 2 * PER_SECTOR);
    // Six clusters free at the end of sector 0, one at the start of sector 1, then
    // occupied — so a request for more than seven has to stop in the second sector,
    // at a cluster id only the crossing computes correctly.
    let last_of_first_sector = 2 + PER_SECTOR - 1;
    let first_of_second_sector = 2 + PER_SECTOR;
    for c in first_of_second_sector + 1..first_of_second_sector + 16 {
        occupy(&mut dev, c);
    }

    let run = block_on(a.scan_free_from(&mut dev, last_of_first_sector - 5, 16))
        .unwrap()
        .expect("a free run at the end of the first sector was not found");

    assert_eq!(run.first_cluster, last_of_first_sector - 5);
    assert_eq!(run.cluster_count, 7, "the run stopped in the wrong sector");
}

/// A hint past the last cluster of the heap. Reached by a file whose chain ends on
/// the last cluster of the volume, which asks to grow from one past it.
#[test]
fn a_hint_past_the_heap_finds_nothing() {
    let (mut a, mut dev) = allocator(1, 64);
    let past_the_end = 2 + 64;
    assert!(
        block_on(a.scan_free_from(&mut dev, past_the_end, 1))
            .unwrap()
            .is_none()
    );
}

/// Asking for no clusters. A write that needs no more space than the file already
/// owns computes a count of zero rather than skipping the call.
#[test]
fn a_request_for_no_clusters_finds_nothing() {
    let (mut a, mut dev) = allocator(1, 64);
    assert!(
        block_on(a.scan_free_from(&mut dev, 2, 0))
            .unwrap()
            .is_none()
    );
}

/// The bitmap's last sector is padded out to a whole sector and the padding reads as
/// free. Those clusters are not on the volume, so a scan that runs into them must
/// stop at the heap's end and report what it had.
#[test]
fn the_padding_past_the_heap_is_not_free_space() {
    let (mut a, mut dev) = allocator(1, 10);

    let run = block_on(a.scan_free_from(&mut dev, 2, 40))
        .unwrap()
        .expect("the free heap was not found");

    assert_eq!(run.first_cluster, 2);
    assert_eq!(
        run.cluster_count, 10,
        "clusters past the heap were handed out"
    );
}

/// A byte of the bitmap with every bit set cannot start or extend a run, and the
/// scan steps over it whole. The run after it still has to be found.
#[test]
fn a_fully_allocated_byte_is_stepped_over() {
    let (mut a, mut dev) = allocator(1, 64);
    for c in 2..2 + 8 {
        occupy(&mut dev, c);
    }

    let run = block_on(a.scan_free_from(&mut dev, 2, 4))
        .unwrap()
        .expect("the free space after the allocated byte was not found");

    assert_eq!(run.first_cluster, 2 + 8);
    assert_eq!(run.cluster_count, 4);
}

/// The hint is only a hint. Space freed by reclaiming an older recording is behind
/// it, so a scan that finds nothing ahead has to wrap rather than report the card
/// full (DEMO-REC-002).
#[test]
fn the_search_wraps_past_its_hint() {
    let (mut a, mut dev) = allocator(1, 64);
    // Everything from cluster 34 on is taken; the free space is all below it.
    for c in 34..2 + 64 {
        occupy(&mut dev, c);
    }
    // Put the hint in the occupied region, as a file that grew up there would.
    block_on(a.find_free_clusters(&mut dev, 1)).unwrap();
    a.bitmap.cluster_count = 64;

    let run = block_on(a.find_free_clusters_from(&mut dev, 40, 4))
        .expect("the space below the hint was not found");

    assert!(run.first_cluster < 34, "wrapped to the wrong place");
    assert_eq!(run.cluster_count, 4);
}

/// A card with no free cluster left. The error is what the recorder acts on to
/// reclaim an older recording, so it has to arrive rather than be a short run.
#[test]
fn a_full_bitmap_reports_disk_full() {
    let (mut a, mut dev) = allocator(1, 64);
    for c in 2..2 + 64 {
        occupy(&mut dev, c);
    }

    let err = block_on(a.find_free_clusters(&mut dev, 1)).unwrap_err();
    assert!(matches!(err, ExFatError::DiskFull), "{err:?}");

    let err = block_on(a.find_free_clusters_from(&mut dev, 2, 1)).unwrap_err();
    assert!(matches!(err, ExFatError::DiskFull), "{err:?}");
}

/// Cluster ids come off the card, and one outside the heap has no bit to read. It is
/// the caller's error to hear about rather than a bit somewhere else in the bitmap
/// (SPH-LIB-EXFAT-005).
#[test]
fn a_cluster_outside_the_heap_has_no_bit() {
    let (a, _dev) = allocator(1, 64);

    for id in [0, 1, 2 + 64, u32::MAX] {
        let err = a.bit_position(id).unwrap_err();
        assert!(
            matches!(err, ExFatError::InvalidClusterId(bad) if bad == id),
            "{err:?}"
        );
    }

    assert!(a.bit_position(2).is_ok());
    assert!(a.bit_position(2 + 63).is_ok());
}

/// Marking an empty run. A file closed without ever having been written asks to free
/// nothing, and the bitmap must be left alone rather than the first cluster cleared.
#[test]
fn marking_an_empty_run_changes_nothing() {
    let (mut a, mut dev) = allocator(1, 64);
    occupy(&mut dev, 2);
    let before = dev.blocks[0];

    let mut touched = FileDirty::new();
    let run = AllocatedRun {
        first_cluster: 2,
        cluster_count: 0,
    };
    block_on(a.mark_allocated(&mut dev, &mut touched, &run, false)).unwrap();
    block_on(a.flush(&mut dev)).unwrap();

    assert_eq!(dev.blocks[0], before);
}

/// A bitmap shorter than the cluster count the boot sector claims. Mount refuses such
/// a volume, and this is the check underneath: the run is inside the claimed heap but
/// its bits are past the end of the bitmap, so there is nothing to set.
#[test]
fn a_run_past_the_end_of_the_bitmap_is_refused() {
    // One sector of bitmap describes 4096 clusters; the heap claims twice that.
    let (mut a, mut dev) = allocator(1, 2 * PER_SECTOR);

    let mut touched = FileDirty::new();
    let run = AllocatedRun {
        first_cluster: 2 + PER_SECTOR,
        cluster_count: 1,
    };
    let err = block_on(a.mark_allocated(&mut dev, &mut touched, &run, true)).unwrap_err();
    assert!(matches!(err, ExFatError::InvalidClusterId(_)), "{err:?}");
}

/// A run is marked from its first bit to its last, both ends inclusive. Stopping one
/// short leaks a cluster out of every file that is freed.
#[test]
fn a_marked_run_covers_both_of_its_ends() {
    let (mut a, mut dev) = allocator(1, 64);

    let mut touched = FileDirty::new();
    let run = AllocatedRun {
        first_cluster: 3,
        cluster_count: 5,
    };
    block_on(a.mark_allocated(&mut dev, &mut touched, &run, true)).unwrap();
    block_on(a.flush(&mut dev)).unwrap();

    // Clusters 3..=7 are bits 1..=5 of byte 0.
    assert_eq!(dev.blocks[0][0], 0b0011_1110);
}

/// The bit walk stops at the end of the block it was handed rather than indexing past
/// it. Unreachable through `mark_allocated`, which only ever passes a whole sector —
/// which is why it is exercised here: the guard is what makes that stay true.
#[test]
fn setting_bits_stops_at_the_end_of_the_block() {
    let mut block = [0u8; 2];
    Alloc::set_bit_range(&mut block, 0..64, true);
    assert_eq!(block, [0xFF, 0xFF]);
}

/// A scan that runs to the end of the last bitmap sector still holding an open run,
/// on a volume whose heap exactly fills the bitmap so there is no padding to stop at
/// first. The run it has is the answer; dropping it reports the card full while free
/// space sits at the end of it.
#[test]
fn a_run_at_the_very_end_of_the_bitmap_is_reported() {
    let (mut a, mut dev) = allocator(1, PER_SECTOR);
    // Everything allocated but the last four clusters.
    for c in 2..2 + PER_SECTOR - 4 {
        occupy(&mut dev, c);
    }

    let run = block_on(a.scan_free_from(&mut dev, 2, 16))
        .unwrap()
        .expect("the free tail of the bitmap was not found");

    assert_eq!(run.first_cluster, 2 + PER_SECTOR - 4);
    assert_eq!(run.cluster_count, 4);
}

/// The allocation hint left by the previous file, pointing into space that is now
/// full. `find_free_clusters` has to wrap on its own rather than only when a caller
/// asks it to — it is the path every new file takes, and the space an older
/// recording freed is always behind the hint (DEMO-REC-002).
#[test]
fn a_new_file_search_wraps_past_a_stale_hint() {
    let (mut a, mut dev) = allocator(1, 64);

    // Everything from cluster 6 up is taken and only the clusters below it are free
    // — the state a card reaches once reclaiming has deleted an older recording.
    for c in 6..2 + 64 {
        occupy(&mut dev, c);
    }
    // The hint is where the last allocation ended, which is now inside that region.
    a.next_search_cluster = 6;

    let run = block_on(a.find_free_clusters(&mut dev, 4)).expect("allocation");
    assert_eq!(
        run.first_cluster, 2,
        "the search did not wrap past its hint"
    );
    assert_eq!(run.cluster_count, 4);
}
