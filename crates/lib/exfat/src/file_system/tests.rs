use crate::file_system;

use super::*;
use aligned::Aligned;
use alloc::{vec, vec::Vec};

const SECTOR_OFFSET: usize = 0;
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
fn open_file_creates_empty_file() {
    {
        let mut io = DummyBlockDevice {
            blocks: vec![
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
                [0; BLOCK_SIZE],
            ],
        };
        let mut fs = FileSystem::<_, _, 4>::new(io);
        fs.is_mounted = true;
        fs.fs.first_cluster_of_root_dir = 2;
        // Set by `mount` on a real volume; these tests construct the filesystem by
        // hand and every cluster id is now checked against it.
        fs.fs.cluster_count = 1;
        fs.upcase_table = UpcaseTable::default();
        let options = OpenOptions::new().create(true).write(true);

        let file = fs.open("hello.txt", options).unwrap();

        let dir_entries = &fs.dev.blocks[0][..32 * 3];
        #[rustfmt::skip]
        assert_eq!(
            dir_entries,
            &[
                133, 2, 90, 123, 32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                192, 3, 0, 9, 70, 48, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                193, 0, 104, 0, 101, 0, 108, 0, 108, 0, 111, 0, 46, 0, 116, 0, 120, 0, 116, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
            ]
        );
    }
}

#[test]
fn write_text_to_file() {
    {
        // arrange
        let mut io = DummyBlockDevice {
            blocks: vec![[0; BLOCK_SIZE]; 128], // 2 clusters
        };
        io.blocks[1][0] = 1; // mark the first cluster (cluster 2) as allocated
        let mut fs = FileSystem::<_, _, 4>::new(io);
        fs.is_mounted = true;
        fs.fs.first_cluster_of_root_dir = 2;
        fs.fs.cluster_count = 2;
        fs.upcase_table = UpcaseTable::default();
        fs.allocator.bitmap.first_sector = 1;
        fs.allocator.bitmap.num_sectors = 1;
        fs.allocator.bitmap.cluster_count = 2;
        let options = OpenOptions::new().create(true).write(true);

        // act
        let mut file = fs.open("hello.txt", options).unwrap();
        file.write(&mut fs, b"world").unwrap();
        file.close(&mut fs).unwrap();

        // check first 8 bits of the alloc bitmap
        // it was 0b0000_0001 before the file was allocated
        let alloc_bitmap = fs.dev.blocks[1][0];
        assert_eq!(alloc_bitmap, 0b0000_0011);

        // check the first 3 directory entried of the root directory
        let dir_entries = &fs.dev.blocks[0][..32 * 3];
        #[rustfmt::skip]
        assert_eq!(
            dir_entries,
            &[
                133, 2, 186, 143, 32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                192, 3, 0, 9, 70, 48, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0,
                193, 0, 104, 0, 101, 0, 108, 0, 108, 0, 111, 0, 46, 0, 116, 0, 120, 0, 116, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
            ]
        );

        // check the first sector of cluster 3
        // there are 64 sectors in a cluster here and clusters start at 2
        let data = &fs.dev.blocks[64][..5];
        assert_eq!(data, b"world");
    }
}

/// A contiguous file whose first cluster and length run past the end of the cluster ids is a forged
/// card, not an arithmetic fault: opening it to append gives an error and does not panic
/// (SPH-LIB-EXFAT-005).
#[test]
fn append_to_a_forged_contiguous_file_is_refused() {
    let mut fs = FileSystem::<_, _, 4>::new(DummyBlockDevice {
        blocks: vec![[0; BLOCK_SIZE]; 128],
    });
    fs.dev.blocks[1][0] = 1;
    fs.is_mounted = true;
    fs.fs.first_cluster_of_root_dir = 2;
    fs.fs.cluster_count = 2;
    fs.upcase_table = UpcaseTable::default();
    fs.allocator.bitmap.first_sector = 1;
    fs.allocator.bitmap.num_sectors = 1;
    fs.allocator.bitmap.cluster_count = 2;
    let mut file = fs
        .open("hello.txt", OpenOptions::new().create(true).write(true))
        .expect("create the file");
    file.write(&mut fs, b"world").expect("write the file");
    file.close(&mut fs).expect("close the file");

    // Forge the stream extension entry: a first cluster at the end of the ids and two clusters of
    // data, so that the id of the last cluster overflows. Then make the set checksum agree.
    let mut blocks = fs.dev.blocks.clone();
    let root = &mut blocks[0];
    root[32 + 20..32 + 24].copy_from_slice(&u32::MAX.to_le_bytes());
    root[32 + 24..32 + 32].copy_from_slice(&(2 * 64 * BLOCK_SIZE as u64).to_le_bytes());
    let mut checksum = crate::directory_entry::SetChecksum::new();
    for index in 0..3 {
        let entry: [u8; 32] = root[index * 32..index * 32 + 32]
            .try_into()
            .expect("an entry is 32 bytes");
        checksum.add(&entry, index == 0);
    }
    root[2..4].copy_from_slice(&checksum.value().to_le_bytes());

    // A new file system on the forged blocks, so that no cached block hides the forgery.
    let mut forged = FileSystem::<_, _, 4>::new(DummyBlockDevice { blocks });
    forged.is_mounted = true;
    forged.fs = fs.fs.clone();
    forged.upcase_table = UpcaseTable::default();
    let details = forged
        .find_file_or_directory("hello.txt", None)
        .expect("the forged entry set is valid");
    assert_eq!(
        details.first_cluster,
        u32::MAX,
        "the forgery did not reach the reader"
    );

    let result = forged.open("hello.txt", OpenOptions::new().write(true).append(true));
    assert!(result.is_err(), "a forged contiguous file opened to append");
}

/// A block device that can simulate a power cut by failing writes to a chosen
/// sector, leaving earlier sectors of a multi-sector flush persisted.
#[derive(Debug)]
struct PowerCutBlockDevice {
    blocks: Vec<[u8; BLOCK_SIZE]>,
    cut_on_sector: Option<u32>,
}

impl BlockDevice<BLOCK_SIZE> for PowerCutBlockDevice {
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
        if self.cut_on_sector == Some(block_address) {
            return Err(());
        }
        self.blocks[block_address as usize].copy_from_slice(data[0].as_slice());
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok((self.blocks.len() * BLOCK_SIZE) as u64)
    }
}

fn mount_test_volume(
    blocks: Vec<[u8; BLOCK_SIZE]>,
) -> FileSystem<PowerCutBlockDevice, BLOCK_SIZE, 4> {
    let mut fs = FileSystem::<_, _, 4>::new(PowerCutBlockDevice {
        blocks,
        cut_on_sector: None,
    });
    fs.is_mounted = true;
    fs.fs.cluster_heap_offset = 4;
    fs.fs.sectors_per_cluster = 4;
    fs.fs.cluster_length = 4 * BLOCK_SIZE as u32;
    fs.fs.first_cluster_of_root_dir = 2;
    fs.fs.cluster_count = 8;
    fs.upcase_table = UpcaseTable::default();
    fs.allocator.bitmap.first_sector = 1;
    fs.allocator.bitmap.num_sectors = 1;
    fs.allocator.bitmap.cluster_count = 8;
    fs
}

/// A power cut that leaves a lone `FileDirEntry` at the end of a directory sector
/// must not hide the next valid file written at the start of the following sector
/// (SPH-LIB-EXFAT-001, SPH-LIB-EXFAT-005).
///
/// @relation(SPH-LIB-EXFAT-001, SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn file_created_after_truncated_entry_set_missing_stream_extension_is_visible() {
    let mut blocks = vec![[0; BLOCK_SIZE]; 40];
    // Mark cluster 2 (root directory, sectors 4..8) allocated in bitmap sector 1.
    blocks[1][0] = 0b0000_0001;
    let mut fs = mount_test_volume(blocks);

    // Five short-named files occupy 15 of the 16 entries in root sector 4.
    let create = || OpenOptions::new().create(true).write(true);
    for name in ["f0.txt", "f1.txt", "f2.txt", "f3.txt", "f4.txt"] {
        let f = fs.open(name, create()).expect("create filler file");
        f.close(&mut fs).expect("close filler file");
    }

    // Power cut when flushing sector 5: sector 4 persists the FileDirEntry at
    // offset 15, while sector 5 stays empty (missing StreamExtension and FileName).
    fs.dev_mut().cut_on_sector = Some(5);
    assert!(
        fs.open("cut.txt", create()).is_err(),
        "power cut on sector 5 must fail creation"
    );
    let persisted = fs.unmount().blocks;

    // Remount after power returns, then create, write, flush and close a new file.
    let mut fs = mount_test_volume(persisted);
    let mut file = fs
        .open("after.txt", create())
        .expect("create file after power cut");
    file.write(&mut fs, b"data").expect("write file");
    file.flush(&mut fs).expect("flush file");
    file.close(&mut fs).expect("close file");

    assert!(
        fs.exists("after.txt").expect("exists check"),
        "newly created, flushed and closed file is invisible after a truncated set"
    );
}

/// A power cut that leaves a `FileDirEntry` and `StreamExtension` at the end of a
/// directory sector must not hide the next valid file written at the start of the
/// following sector (SPH-LIB-EXFAT-001, SPH-LIB-EXFAT-005).
///
/// @relation(SPH-LIB-EXFAT-001, SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn file_created_after_truncated_entry_set_missing_file_name_is_visible() {
    let mut blocks = vec![[0; BLOCK_SIZE]; 40];
    blocks[1][0] = 0b0000_0001;
    let mut fs = mount_test_volume(blocks);

    // Two 4-entry files (16-char names) + two 3-entry files = 14 entries in sector 4,
    // leaving offsets 14 and 15 for FileDirEntry + StreamExtension of the cut file.
    let create = || OpenOptions::new().create(true).write(true);
    for name in ["long_name_01.txt", "long_name_02.txt", "f0.txt", "f1.txt"] {
        let f = fs.open(name, create()).expect("create filler file");
        f.close(&mut fs).expect("close filler file");
    }

    // Power cut when flushing sector 5: sector 4 persists FileDirEntry (offset 14)
    // and StreamExtension (offset 15), while sector 5 stays empty (missing FileName).
    fs.dev_mut().cut_on_sector = Some(5);
    assert!(
        fs.open("cut.txt", create()).is_err(),
        "power cut on sector 5 must fail creation"
    );
    let persisted = fs.unmount().blocks;

    let mut fs = mount_test_volume(persisted);
    let mut file = fs
        .open("after.txt", create())
        .expect("create file after power cut");
    file.write(&mut fs, b"data").expect("write file");
    file.flush(&mut fs).expect("flush file");
    file.close(&mut fs).expect("close file");

    assert!(
        fs.exists("after.txt").expect("exists check"),
        "newly created, flushed and closed file is invisible after a truncated set"
    );
}

/// Build a valid 3-entry directory set for `name` by creating it in a clean test volume.
fn build_valid_entry_set(name: &str) -> [u8; 3 * 32] {
    let mut blocks = vec![[0; BLOCK_SIZE]; 40];
    blocks[1][0] = 0b0000_0001;
    let mut fs = mount_test_volume(blocks);
    let file = fs
        .open(name, OpenOptions::new().create(true).write(true))
        .expect("create template file");
    file.close(&mut fs).expect("close template file");
    let persisted = fs.unmount().blocks;
    let mut raw = [0u8; 3 * 32];
    raw.copy_from_slice(&persisted[4][..3 * 32]);
    raw
}

/// A truncated entry set followed by an all-zero end-of-directory entry must stop
/// the directory scan rather than reading stale entries past the end marker
/// (SPH-LIB-EXFAT-005).
///
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn truncated_entry_set_before_end_of_directory_does_not_read_past_zero_marker() {
    let stale_set = build_valid_entry_set("stale.txt");
    let cases: [&[&str]; 2] = [
        // 15 entries in sector 4 -> cut leaves lone FileDirEntry at offset 15.
        &["f0.txt", "f1.txt", "f2.txt", "f3.txt", "f4.txt"],
        // 14 entries in sector 4 -> cut leaves FileDirEntry + StreamExtension at offsets 14..16.
        &["long_name_01.txt", "long_name_02.txt", "f0.txt", "f1.txt"],
    ];

    for fillers in cases {
        let mut blocks = vec![[0; BLOCK_SIZE]; 40];
        blocks[1][0] = 0b0000_0001;
        let mut fs = mount_test_volume(blocks);
        let create = || OpenOptions::new().create(true).write(true);
        for name in fillers {
            let f = fs.open(name, create()).expect("create filler file");
            f.close(&mut fs).expect("close filler file");
        }

        fs.dev_mut().cut_on_sector = Some(5);
        assert!(
            fs.open("cut.txt", create()).is_err(),
            "power cut on sector 5 must fail creation"
        );
        let mut persisted = fs.unmount().blocks;

        // Leave (sector 5, offset 0) as an all-zero end-of-directory marker and
        // place a stale valid entry set behind it, as in a reused cluster.
        persisted[5][32..32 + stale_set.len()].copy_from_slice(&stale_set);

        let mut fs = mount_test_volume(persisted);
        assert!(
            !fs.exists("stale.txt").expect("exists check"),
            "directory scan crossed the all-zero end-of-directory marker"
        );
    }
}
