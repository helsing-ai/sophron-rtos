//! FAT lookup bounds. Every cluster id reaching these functions came off the card,
//! so each of them is an input and each rejection is a fault the card is answerable
//! for rather than one the board dies on (SPH-LIB-EXFAT-005).

use super::*;
use crate::file::FileDirty;
use aligned::Aligned;
use alloc::{vec, vec::Vec};

const BLOCK_SIZE: usize = 512;
/// Four bytes per FAT entry.
const PER_SECTOR: u32 = BLOCK_SIZE as u32 / 4;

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

type TestFat = Fat<DummyBlockDevice, BLOCK_SIZE, 4>;

/// Gives the value of a blocking call. The calls were futures in the async version of the
/// crate; the helper keeps the call sites of the tests unchanged.
fn block_on<T>(value: T) -> T {
    value
}

/// A one-sector FAT at device sector 0, over a heap of `cluster_count` clusters.
fn fat(cluster_count: u32) -> (TestFat, DummyBlockDevice) {
    let mut f = TestFat::new();
    f.configure(0, 1);
    f.set_cluster_count(cluster_count);
    let dev = DummyBlockDevice {
        blocks: vec![[0; BLOCK_SIZE]; 1],
    };
    (f, dev)
}

/// Write a raw FAT entry, as a card written by something else would carry it.
fn entry(dev: &mut DummyBlockDevice, cluster_id: u32, next: u32) {
    let at = (cluster_id % PER_SECTOR) as usize * 4;
    dev.blocks[0][at..at + 4].copy_from_slice(&next.to_le_bytes());
}

/// Cluster 0 and 1 are reserved by the format and index nothing.
#[test]
fn a_cluster_below_the_first_has_no_entry() {
    let (f, _dev) = fat(64);
    for id in [0, 1] {
        let err = f.get_sector_id(id).unwrap_err();
        assert!(
            matches!(err, ExFatError::InvalidClusterId(bad) if bad == id),
            "{err:?}"
        );
    }
    assert!(f.get_sector_id(2).is_ok());
}

/// A lookup before the volume is mounted. The FAT's own location is read from the
/// boot sector, so until that has happened there is no sector to address and the
/// answer is an error rather than sector zero.
#[test]
fn an_unconfigured_fat_is_not_read() {
    let f = TestFat::new();
    let err = f.get_sector_id(2).unwrap_err();
    assert!(matches!(err, ExFatError::Unexpected(_)), "{err:?}");
}

/// A cluster whose entry would fall past the end of the table. The table's length
/// comes from the boot sector and the cluster id from a directory entry; nothing
/// makes the two agree, so the bound is what keeps the lookup on the volume.
#[test]
fn a_cluster_past_the_table_has_no_entry() {
    let (f, _dev) = fat(4 * PER_SECTOR);
    let past = PER_SECTOR;
    let err = f.get_sector_id(past).unwrap_err();
    assert!(
        matches!(err, ExFatError::InvalidClusterId(bad) if bad == past),
        "{err:?}"
    );
    assert!(f.get_sector_id(PER_SECTOR - 1).is_ok());
}

/// A successor pointing past the end of the heap. Passed back unchecked it becomes a
/// sector address off the volume.
#[test]
fn a_successor_outside_the_heap_is_refused() {
    let (mut f, mut dev) = fat(8);
    let outside = 2 + 8;
    entry(&mut dev, 2, outside);

    let err = block_on(f.next_cluster_in_fat_chain(2, &mut dev)).unwrap_err();
    assert!(
        matches!(err, ExFatError::InvalidClusterId(bad) if bad == outside),
        "{err:?}"
    );
}

/// The terminator and a free entry read the same way — as no successor. A chain
/// that runs off a card written by something else ends here rather than continuing
/// into whatever the entry happened to hold.
#[test]
fn the_end_of_a_chain_reads_as_no_successor() {
    let (mut f, mut dev) = fat(8);
    entry(&mut dev, 2, END_OF_CHAIN);
    entry(&mut dev, 3, 0);
    entry(&mut dev, 4, 1);

    for id in [2, 3, 4] {
        assert!(
            block_on(f.next_cluster_in_fat_chain(id, &mut dev))
                .unwrap()
                .is_none()
        );
    }
}

/// A successor inside the heap is the ordinary case and comes back as written.
#[test]
fn a_successor_inside_the_heap_is_followed() {
    let (mut f, mut dev) = fat(8);
    entry(&mut dev, 2, 5);

    let next = block_on(f.next_cluster_in_fat_chain(2, &mut dev)).unwrap();
    assert_eq!(next, Some(5));
}

/// Writing an entry lands where reading it looks.
#[test]
fn an_entry_written_reads_back() {
    let (mut f, mut dev) = fat(8);
    let mut touched = FileDirty::new();

    block_on(f.set(&mut dev, &mut touched, 2, 6)).unwrap();
    block_on(f.flush(&mut dev)).unwrap();

    assert_eq!(
        block_on(f.next_cluster_in_fat_chain(2, &mut dev)).unwrap(),
        Some(6)
    );
}
