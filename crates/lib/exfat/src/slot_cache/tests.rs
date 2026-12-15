use super::*;
use aligned::Aligned;
use alloc::{vec, vec::Vec};

const SECTOR_OFFSET: usize = 100;
const BLOCK_SIZE: usize = 512;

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
        data[0].copy_from_slice(&self.blocks[block_address as usize - SECTOR_OFFSET]);
        Ok(())
    }

    fn write(
        &mut self,
        block_address: u32,
        data: &[Aligned<Self::Align, [u8; BLOCK_SIZE]>],
    ) -> Result<(), Self::Error> {
        self.blocks[block_address as usize - SECTOR_OFFSET].copy_from_slice(data[0].as_slice());
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok((self.blocks.len() * BLOCK_SIZE) as u64)
    }
}

#[test]
fn read_and_write_cache() {
    {
        let mut io = DummyBlockDevice {
            blocks: vec![
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
            ],
        };
        let mut cache = SlotCache::<DummyBlockDevice, BLOCK_SIZE, 4>::new();

        let slot = cache.read_mut(100, &mut io).unwrap();
        slot.as_mut_slice()[..4].copy_from_slice(&[1, 2, 3, 4]);
        cache.flush(&mut io).unwrap();

        assert_eq!(&io.blocks[0][..4], &[1, 2, 3, 4]);
        for slot in &cache.cache {
            assert!(!slot.is_dirty);
        }
    }
}

#[test]
fn evicted_cache_should_flush() {
    {
        let mut io = DummyBlockDevice {
            blocks: vec![
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
            ],
        };
        let mut cache = SlotCache::<DummyBlockDevice, BLOCK_SIZE, 4>::new();

        let slot0 = cache.read_mut(100, &mut io).unwrap();
        slot0.as_mut_slice()[..4].copy_from_slice(&[1, 2, 3, 4]);
        let slot1 = cache.read_mut(101, &mut io).unwrap();
        slot1.as_mut_slice()[..4].copy_from_slice(&[5, 6, 7, 8]);
        let slot2 = cache.read_mut(102, &mut io).unwrap();
        slot2.as_mut_slice()[..4].copy_from_slice(&[9, 10, 11, 12]);
        let slot3 = cache.read_mut(103, &mut io).unwrap();
        slot3.as_mut_slice()[..4].copy_from_slice(&[13, 14, 15, 16]);
        let slot4 = cache.read_mut(104, &mut io).unwrap();
        slot4.as_mut_slice()[..4].copy_from_slice(&[17, 18, 19, 20]);

        assert_eq!(&io.blocks[0][..4], &[1, 2, 3, 4]);
    }
}

/// A whole-sector write to a sector the cache is already holding. The cached copy
/// has to be replaced and marked clean: left dirty, the stale bytes it holds are
/// flushed over the ones just written the next time the slot is evicted.
#[test]
fn a_whole_sector_write_replaces_the_cached_copy() {
    {
        let mut io = DummyBlockDevice {
            blocks: vec![[0; BLOCK_SIZE]; 4],
        };
        let mut cache = SlotCache::<DummyBlockDevice, BLOCK_SIZE, 4>::new();

        // Cache the sector and dirty it, as a partial-sector write would.
        let slot = cache.read_mut(100, &mut io).unwrap();
        slot.as_mut_slice()[..4].copy_from_slice(&[1, 2, 3, 4]);

        let mut block = Aligned([0u8; BLOCK_SIZE]);
        block[..4].copy_from_slice(&[9, 9, 9, 9]);
        cache.write(&mut io, 100, &block).unwrap();

        assert_eq!(&io.blocks[0][..4], &[9, 9, 9, 9]);

        // Flushing must not put the superseded bytes back.
        cache.flush(&mut io).unwrap();
        assert_eq!(&io.blocks[0][..4], &[9, 9, 9, 9]);

        // And a read comes back with what was written, not what the slot held.
        let slot = cache.read(100, &mut io).unwrap();
        assert_eq!(&slot.as_slice()[..4], &[9, 9, 9, 9]);
    }
}

/// A whole-sector write to a sector nothing is holding goes straight to the device.
#[test]
fn a_whole_sector_write_to_an_uncached_sector_reaches_the_device() {
    {
        let mut io = DummyBlockDevice {
            blocks: vec![[0; BLOCK_SIZE]; 4],
        };
        let mut cache = SlotCache::<DummyBlockDevice, BLOCK_SIZE, 4>::new();

        let mut block = Aligned([0u8; BLOCK_SIZE]);
        block[..4].copy_from_slice(&[7, 7, 7, 7]);
        cache.write(&mut io, 101, &block).unwrap();

        assert_eq!(&io.blocks[1][..4], &[7, 7, 7, 7]);
    }
}

/// The cache renders for a log line without borrowing the device or the slots. It is
/// read when a mount fails, which is the one time the cache's own state matters.
#[test]
fn the_cache_renders_for_a_log_line() {
    let cache = SlotCache::<DummyBlockDevice, BLOCK_SIZE, 4>::new();
    let rendered = alloc::format!("{cache:?}");
    assert!(rendered.contains("SlotCache"), "{rendered}");
    assert!(rendered.contains("hand"), "{rendered}");
}
