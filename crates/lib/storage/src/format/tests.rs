// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The formatter is tested by mounting what it wrote with the filesystem that
//! will mount it on the target. A layout that looks right but that the real
//! reader rejects is not a layout that helps anyone in a field.

#![allow(
    clippy::excessive_nesting,
    reason = "test code walks the sectors of a volume in nested loops to check each entry"
)]

use super::*;

use std::collections::BTreeMap;

/// A card in memory, sparse so a 64 GB volume costs only the sectors touched.
/// Reads of untouched sectors return zeros, as a freshly-erased card does.
struct MemCard {
    sectors: BTreeMap<u32, [u8; SECTOR]>,
    /// Sectors written since construction, for asserting how much of a card a
    /// format actually disturbs.
    writes: usize,
    /// When set, every access at or past this sector fails, standing in for a
    /// card that is smaller than claimed or is failing.
    fail_from: Option<u32>,
}

impl MemCard {
    fn new() -> Self {
        Self {
            sectors: BTreeMap::new(),
            writes: 0,
            fail_from: None,
        }
    }

    fn get(&self, sector: u32) -> [u8; SECTOR] {
        self.sectors.get(&sector).copied().unwrap_or([0; SECTOR])
    }

    fn u32_at(&self, sector: u32, offset: usize) -> u32 {
        let s = self.get(sector);
        u32::from_le_bytes(s[offset..offset + 4].try_into().unwrap())
    }
}

#[derive(Debug, PartialEq, Eq)]
struct CardFault;

impl BlockDevice<SECTOR> for MemCard {
    type Error = CardFault;
    type Align = A4;

    fn read(
        &mut self,
        lba: u32,
        data: &mut [Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        for (i, block) in data.iter_mut().enumerate() {
            let sector = lba + i as u32;
            if self.fail_from.is_some_and(|f| sector >= f) {
                return Err(CardFault);
            }
            **block = self.get(sector);
        }
        Ok(())
    }

    fn write(
        &mut self,
        lba: u32,
        data: &[Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        for (i, block) in data.iter().enumerate() {
            let sector = lba + i as u32;
            if self.fail_from.is_some_and(|f| sector >= f) {
                return Err(CardFault);
            }
            self.sectors.insert(sector, **block);
            self.writes += 1;
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok(u64::MAX)
    }
}

/// Gives the value of a blocking call. The calls were futures in the async version of the
/// crate; the helper keeps the call sites of the tests unchanged.
fn block_on<T>(value: T) -> T {
    value
}

/// 64 MB of 512-byte sectors — big enough for a realistic layout, small enough
/// that the FAT and bitmap writes stay quick.
const CARD_64MB: u64 = 64 * 1024 * 1024 / SECTOR as u64;

/// The embedded table is the one the specification recommends, identified by the
/// specification's own checksum. A substituted or corrupted table fails here
/// rather than on a laptop that refuses the card.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn upcase_table_is_the_recommended_one() {
    assert!(upcase_table_is_canonical());
}

/// The table's leading entries are the ASCII up-case mapping, which is what makes
/// writing the compressed form directly safe: the reader on the target takes its
/// mapping from the front of the stored table without expanding it.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn upcase_table_starts_with_the_ascii_mapping() {
    for i in 0u16..128 {
        let at = i as usize * 2;
        let mapped = u16::from_le_bytes([UPCASE_TABLE[at], UPCASE_TABLE[at + 1]]);
        let expected = if (b'a' as u16..=b'z' as u16).contains(&i) {
            i - 32
        } else {
            i
        };
        assert_eq!(mapped, expected, "up-case entry {i}");
    }
}

/// A layout is computed for the card sizes the firmware will meet, the metadata
/// fits inside the heap it describes, and a card too small to hold any of it is
/// refused rather than half-formatted.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn layouts_are_consistent_across_card_sizes() {
    let mb = 1024 * 1024 / SECTOR as u64;
    for sectors in [64 * mb, 512 * mb, 8 * 1024 * mb, 64 * 1024 * mb] {
        let l = plan(sectors)
            .unwrap_or_else(|TooSmall| panic!("{sectors} sectors should be formattable"));

        assert!(
            l.fat_offset >= FAT_OFFSET_MIN,
            "FAT must clear both boot regions"
        );
        assert!(
            l.cluster_heap_offset >= l.fat_offset + l.fat_length,
            "the heap must start past the FAT"
        );
        assert_eq!(
            l.cluster_heap_offset as u64 % l.sectors_per_cluster() as u64,
            0,
            "the heap is cluster-aligned so a cluster write cannot straddle two erase blocks"
        );
        assert!(
            l.cluster_heap_offset as u64 + l.cluster_count as u64 * l.sectors_per_cluster() as u64
                <= l.volume_sectors,
            "the heap must fit on the card"
        );
        // The FAT must describe every cluster the boot sector claims.
        let describable = l.fat_length as u64 * SECTOR as u64 / FAT_ENTRY as u64;
        assert!(describable >= l.cluster_count as u64 + FIRST_CLUSTER as u64);
        assert!(l.used_clusters() < l.cluster_count);
        assert!(
            l.root_capacity_files() >= TARGET_ROOT_FILES,
            "the root directory cannot grow, so it is sized up front for {TARGET_ROOT_FILES} \
             sessions — got {} on a {sectors}-sector card",
            l.root_capacity_files()
        );
    }

    assert!(
        plan(64).is_err(),
        "a card with no room for metadata is refused"
    );
}

/// The filesystem that will run on the target mounts a freshly formatted card,
/// creates a file, appends to it, and reads it back — the whole point of
/// formatting one in the field.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn a_formatted_card_mounts_and_round_trips_a_file() {
    use hs_sophron_exfat::file::OpenOptions;
    use hs_sophron_exfat::file_system::FileSystem;

    let mut card = MemCard::new();
    let layout = block_on(format(&mut card, CARD_64MB, 0xB7B0_0001, "BTBLOG")).expect("format");

    let mut fs: FileSystem<_, SECTOR, 4> = FileSystem::new(card);
    block_on(fs.mount()).expect("the target's own filesystem mounts what we wrote");

    let payload = b"\x89MCAP0\r\n-and-then-some-records";
    let mut file = block_on(fs.open(
        "00000001.mcap",
        OpenOptions::new().create(true).write(true).append(true),
    ))
    .expect("create");
    block_on(file.write(&mut fs, payload)).expect("write");
    block_on(file.close(&mut fs)).expect("close");

    let mut file = block_on(fs.open("00000001.mcap", OpenOptions::new().read(true))).expect("open");
    let mut read_back = [0u8; 64];
    let n = block_on(file.read(&mut fs, &mut read_back))
        .expect("read")
        .expect("the file has data");
    assert!(n >= payload.len());
    assert_eq!(&read_back[..payload.len()], payload);

    // The recorder picks its next session number by looking at what is already
    // there, so enumeration has to work on a card it formatted itself.
    let mut dir = block_on(fs.read_dir("/")).expect("read_dir");
    let mut names = Vec::new();
    let mut name = [0u8; 64];
    while let Some(entry) = block_on(dir.next_entry(&mut fs)).expect("next_entry") {
        let decoded = block_on(entry.file_name_into(&mut fs, &mut name)).expect("file_name");
        names.push(decoded.to_owned());
    }
    assert_eq!(names, ["00000001.mcap"]);

    assert!(
        layout.root_capacity_files() >= TARGET_ROOT_FILES,
        "room for a useful number of sessions"
    );
}

/// The boot region's checksum sector is recomputed independently from what landed
/// on the card. A reader validates this before trusting anything else, so getting
/// it wrong means a card nothing will mount.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn the_boot_checksum_matches_what_was_written() {
    let mut card = MemCard::new();
    block_on(format(&mut card, CARD_64MB, 0x1234_5678, "BTBLOG")).expect("format");

    for base in [0u32, BOOT_REGION_SECTORS] {
        // Transcribed from the specification's own pseudocode rather than shared
        // with the implementation. A test that recomputes a checksum the way the
        // code computes it agrees with the code and with nothing else, which is
        // exactly how a volume no other driver accepts passes its own tests.
        let mut checksum = 0u32;
        for sector in 0..11u32 {
            let bytes = card.get(base + sector);
            for (i, &byte) in bytes.iter().enumerate() {
                if sector == 0 && (i == 106 || i == 107 || i == 112) {
                    continue;
                }
                checksum = if checksum & 1 > 0 { 0x8000_0000u32 } else { 0 }
                    .wrapping_add(checksum >> 1)
                    .wrapping_add(byte as u32);
            }
        }
        let stored = card.u32_at(base + 11, 0);
        assert_eq!(stored, checksum, "checksum sector of the region at {base}");
        // The whole sector repeats the value.
        assert_eq!(card.u32_at(base + 11, SECTOR - 4), checksum);
    }
}

/// The backup boot region is byte-identical to the main one. It only helps
/// recover a damaged main region if it says the same thing.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn the_backup_boot_region_is_identical() {
    let mut card = MemCard::new();
    block_on(format(&mut card, CARD_64MB, 0xAAAA_5555, "BTBLOG")).expect("format");
    for sector in 0..BOOT_REGION_SECTORS {
        assert_eq!(
            card.get(sector),
            card.get(BOOT_REGION_SECTORS + sector),
            "boot sector {sector} differs from its backup"
        );
    }
}

/// The bitmap marks exactly the clusters the format used and no others, and the
/// FAT terminates each metadata chain. A bitmap that under-reports would let the
/// filesystem hand out a cluster the metadata is already living in.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn metadata_clusters_are_allocated_and_chained() {
    let mut card = MemCard::new();
    let l = block_on(format(&mut card, CARD_64MB, 1, "BTBLOG")).expect("format");

    let bitmap_sector = l.cluster_sector(l.bitmap_first_cluster());
    let bits = card.get(bitmap_sector);
    for i in 0..l.used_clusters() as usize {
        assert_eq!(
            bits[i / 8] >> (i % 8) & 1,
            1,
            "cluster {} should be allocated",
            i + 2
        );
    }
    let next = l.used_clusters() as usize;
    assert_eq!(
        bits[next / 8] >> (next % 8) & 1,
        0,
        "the first free cluster is free"
    );

    let fat_entry = |cluster: u32| {
        let per_sector = SECTOR as u32 / FAT_ENTRY;
        card.u32_at(
            l.fat_offset + cluster / per_sector,
            (cluster % per_sector * FAT_ENTRY) as usize,
        )
    };
    assert_eq!(fat_entry(0), FAT_MEDIA);
    assert_eq!(fat_entry(1), FAT_END);
    // Each object's last cluster ends its chain rather than running into the next.
    assert_eq!(fat_entry(l.upcase_first_cluster() - 1), FAT_END);
    assert_eq!(fat_entry(l.root_first_cluster() - 1), FAT_END);
    assert_eq!(
        fat_entry(l.root_first_cluster() + l.root_clusters - 1),
        FAT_END
    );
    // The first cluster past the metadata is free.
    assert_eq!(fat_entry(FIRST_CLUSTER + l.used_clusters()), 0);
}

/// Sector 0 is written last, so a formatting cut short leaves a card that is
/// still unmountable rather than one that mounts and describes a volume that was
/// never finished.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn an_interrupted_format_leaves_no_mountable_volume() {
    let mut card = MemCard::new();
    // Fail once the format reaches the boot regions, which it writes last.
    card.fail_from = Some(BOOT_REGION_SECTORS * 2 - 1);
    let err = block_on(format(&mut card, CARD_64MB, 1, "BTBLOG")).unwrap_err();
    assert_eq!(err, Error::Io(CardFault));

    assert_eq!(
        card.get(0),
        [0u8; SECTOR],
        "sector 0 never became a boot sector"
    );
    let mut fs: FileSystemUnderTest = hs_sophron_exfat::file_system::FileSystem::new(card);
    assert!(
        block_on(fs.mount()).is_err(),
        "a half-formatted card must not mount"
    );
}

type FileSystemUnderTest = hs_sophron_exfat::file_system::FileSystem<MemCard, SECTOR, 4>;

/// A device that fails every access is reported as an IO error, not treated as a
/// card that merely needs formatting — SPH-LIB-EXFAT-006 turns on exactly that distinction.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn a_failing_card_surfaces_as_io() {
    let mut card = MemCard::new();
    card.fail_from = Some(0);
    assert_eq!(
        block_on(format(&mut card, CARD_64MB, 1, "BTBLOG")).unwrap_err(),
        Error::Io(CardFault)
    );
}

/// A card this code formatted is a card this code can then find the volume on.
///
/// The formatter writes a super-floppy exFAT volume, whose boot record ends with
/// the same 0x55AA signature an MBR does. Read as a partition table, its zeroed
/// boot-code region yields no usable entry and the card is declared
/// unrecognisable — the formatter's own output rejected by the locator, with a
/// freshly formatted card reported as failed. Only crossing the seam catches it:
/// mounting the image directly never consults sector 0 this way.
/// @relation(SPH-LIB-EXFAT-004, SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn the_volume_on_a_card_we_formatted_is_locatable() {
    use crate::partition::{locate, Volume};

    let mut card = MemCard::new();
    block_on(format(&mut card, CARD_64MB, 0xB7B0_0001, "BTBLOG")).expect("format");

    let sector0 = card.get(0);
    // The three facts that together make this sector look like an empty partition
    // table: it carries the signature, its boot-code region (where the entries
    // would be) is zeroed, and only the filesystem name says what it really is.
    assert_eq!(
        &sector0[510..512],
        &[0x55, 0xAA],
        "exFAT requires the boot signature, which is what makes this ambiguous"
    );
    assert!(
        sector0[446..510].iter().all(|&b| b == 0),
        "read as a partition table this is four empty entries"
    );
    assert_eq!(&sector0[3..11], b"EXFAT   ");
    assert_eq!(
        locate(&sector0, CARD_64MB),
        Volume::Whole,
        "a card we just formatted must not read back as unrecognisable"
    );
}

/// The three shapes sector 0 can take, told apart.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn sector_zero_is_classified_by_what_it_actually_is() {
    use crate::partition::{locate, Volume};

    // Blank card: no signature, no table, so the card is its own volume.
    assert_eq!(locate(&[0u8; SECTOR], CARD_64MB), Volume::Whole);

    // An MBR naming a partition inside the card.
    let mut mbr = [0u8; SECTOR];
    mbr[510] = 0x55;
    mbr[511] = 0xAA;
    mbr[446 + 4] = 0x07; // type: exFAT/NTFS
    mbr[446 + 8..446 + 12].copy_from_slice(&2048u32.to_le_bytes());
    mbr[446 + 12..446 + 16].copy_from_slice(&(CARD_64MB as u32 - 2048).to_le_bytes());
    assert_eq!(
        locate(&mbr, CARD_64MB),
        Volume::Partition {
            lba: 2048,
            sectors: CARD_64MB - 2048
        }
    );

    // A table describing more card than exists is distrusted, not clamped.
    let mut liar = mbr;
    liar[446 + 12..446 + 16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(locate(&liar, CARD_64MB), Volume::Unrecognised);

    // A signature with nothing usable behind it: formattable, not readable.
    let mut bare = [0u8; SECTOR];
    bare[510] = 0x55;
    bare[511] = 0xAA;
    assert_eq!(locate(&bare, CARD_64MB), Volume::Unrecognised);

    // Too short to classify.
    assert_eq!(locate(&[0u8; 16], CARD_64MB), Volume::Unrecognised);
}

/// The partition entry an SD card is delivered with, verbatim off a 32 GB card the
/// this crate had formatted: type 0x0C, the volume at the 4 MiB offset.
///
/// A fabricated entry would have been written to match whatever the code did. This
/// one was read back from a card a host refused to mount.
const DELIVERED_ENTRY: [u8; 16] = [
    0x00, 0x82, 0x03, 0x00, 0x0c, 0xfe, 0xff, 0xff, 0x00, 0x20, 0x00, 0x00, 0x00, 0x00, 0xbe, 0x03,
];
/// Where that entry puts the volume.
const DELIVERED_LBA: u32 = 8192;

/// Sector 0 as such a card carries it.
fn delivered_mbr() -> [u8; SECTOR] {
    let mut s = [0u8; SECTOR];
    s[446..462].copy_from_slice(&DELIVERED_ENTRY);
    s[510] = 0x55;
    s[511] = 0xAA;
    s
}

/// A card this crate formats says so, so a host reaches the filesystem.
///
/// The delivered type routes the partition to a FAT32 driver, which finds no FAT32
/// volume and reports the card as carrying no filesystem — a valid exFAT volume,
/// full of recordings, presented as a blank or broken card.
///
/// @relation(SPH-LIB-EXFAT-007, scope=function, role=Verifies)
#[test]
fn a_formatted_partition_is_named_exfat() {
    use crate::partition::{declare_filesystem, EXFAT_PARTITION_TYPE};

    let mut s = delivered_mbr();
    assert_eq!(s[446 + 4], 0x0C, "the card ships saying FAT32");
    assert!(
        declare_filesystem(&mut s, DELIVERED_LBA, EXFAT_PARTITION_TYPE),
        "the entry was left as delivered"
    );
    assert_eq!(s[446 + 4], EXFAT_PARTITION_TYPE);
    // Nothing else in the sector moved: the entry's geometry is still the card's.
    assert_eq!(&s[446..450], &DELIVERED_ENTRY[..4]);
    assert_eq!(&s[446 + 5..462], &DELIVERED_ENTRY[5..]);
    assert_eq!(&s[510..512], &[0x55, 0xAA]);
}

/// Declaring is reported as unnecessary when it is, so sector 0 is not rewritten
/// on every format. Losing it costs every recording on the card.
///
/// @relation(SPH-LIB-EXFAT-007, scope=function, role=Verifies)
#[test]
fn a_partition_already_named_is_left_alone() {
    use crate::partition::{declare_filesystem, EXFAT_PARTITION_TYPE};

    let mut s = delivered_mbr();
    assert!(declare_filesystem(
        &mut s,
        DELIVERED_LBA,
        EXFAT_PARTITION_TYPE
    ));
    let once = s;
    assert!(
        !declare_filesystem(&mut s, DELIVERED_LBA, EXFAT_PARTITION_TYPE),
        "a second call reported a change it did not make"
    );
    assert_eq!(s, once);
}

/// Only the volume this crate created is renamed. A card may carry partitions this
/// firmware knows nothing about, and their type is not for this crate to correct.
///
/// @relation(SPH-LIB-EXFAT-007, scope=function, role=Verifies)
#[test]
fn another_partitions_type_is_not_touched() {
    use crate::partition::{declare_filesystem, EXFAT_PARTITION_TYPE};

    let mut s = delivered_mbr();
    // A second entry, earlier in the table and not ours.
    let other = 446 + 16;
    s[other + 4] = 0x83; // Linux
    s[other + 8..other + 12].copy_from_slice(&64u32.to_le_bytes());
    s[other + 12..other + 16].copy_from_slice(&8128u32.to_le_bytes());

    assert!(declare_filesystem(
        &mut s,
        DELIVERED_LBA,
        EXFAT_PARTITION_TYPE
    ));
    assert_eq!(s[446 + 4], EXFAT_PARTITION_TYPE, "ours was named");
    assert_eq!(s[other + 4], 0x83, "someone else's partition was retyped");

    // An lba no entry starts at names nothing, so nothing is written.
    let mut s = delivered_mbr();
    assert!(!declare_filesystem(&mut s, 4096, EXFAT_PARTITION_TYPE));
    assert_eq!(s, delivered_mbr());
}

/// A super-floppy volume has no table to amend, and its boot record carries the
/// same signature an MBR does. Writing an entry into one corrupts boot code and
/// invalidates the boot checksum — the volume this crate just made, destroyed by
/// the step meant to advertise it.
///
/// @relation(SPH-LIB-EXFAT-007, SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_super_floppy_volume_is_not_mistaken_for_a_table() {
    use crate::partition::{declare_filesystem, locate, Volume, EXFAT_PARTITION_TYPE};

    let mut card = MemCard::new();
    block_on(format(&mut card, CARD_64MB, 0xB7B0_0002, "BTBLOG")).expect("format");
    let mut sector0 = card.get(0);
    let before = sector0;

    assert!(
        !declare_filesystem(&mut sector0, 0, EXFAT_PARTITION_TYPE),
        "the formatter's own boot record was read as a partition table"
    );
    assert_eq!(sector0, before);
    assert_eq!(locate(&sector0, CARD_64MB), Volume::Whole);
}

/// Naming the filesystem does not disturb the discovery of the firmware, which
/// classifies sector 0 by the boot record and never reads the type byte.
///
/// @relation(SPH-LIB-EXFAT-007, SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn naming_the_filesystem_leaves_the_volume_where_it_was() {
    use crate::partition::{declare_filesystem, locate, Volume, EXFAT_PARTITION_TYPE};

    let card_sectors = DELIVERED_LBA as u64 + 62783488;
    let mut s = delivered_mbr();
    let found = locate(&s, card_sectors);
    assert!(declare_filesystem(
        &mut s,
        DELIVERED_LBA,
        EXFAT_PARTITION_TYPE
    ));
    assert_eq!(
        locate(&s, card_sectors),
        found,
        "the volume moved when its filesystem was named"
    );
    assert_eq!(
        found,
        Volume::Partition {
            lba: DELIVERED_LBA,
            sectors: 62783488
        }
    );
}

/// Sector 0 with no signature claims no table, so there is nothing to name.
///
/// @relation(SPH-LIB-EXFAT-007, scope=function, role=Verifies)
#[test]
fn a_sector_claiming_no_table_is_not_written() {
    use crate::partition::{declare_filesystem, EXFAT_PARTITION_TYPE};

    let mut blank = [0u8; SECTOR];
    assert!(!declare_filesystem(&mut blank, 8192, EXFAT_PARTITION_TYPE));
    assert_eq!(blank, [0u8; SECTOR]);

    let mut short = [0u8; 16];
    assert!(!declare_filesystem(&mut short, 8192, EXFAT_PARTITION_TYPE));
}

// Each scenario family is its own file, with the shared cards of this module in scope.
/// The length of a test file name: eight digits and `.mcap`.
const NAME_LEN: usize = 13;

/// Gives the name of test file `number`: eight digits and `.mcap`, so that the names sort in the
/// order of the numbers.
fn file_name(number: u32, buf: &mut [u8; NAME_LEN]) -> &str {
    let text = format!("{:08}.mcap", number.min(99_999_999));
    buf.copy_from_slice(text.as_bytes());
    std::str::from_utf8(buf).expect("ASCII")
}

mod faults;
mod interop;
mod ordering;
mod volume;
