// @relation(SPH-LIB-EXFAT-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! exFAT formatting for a card the firmware cannot mount (SPH-LIB-EXFAT-006).
//!
//! A blank or foreign card must become a working one without a laptop, because in
//! the field there is no laptop. This writes the minimum conformant volume: the
//! two boot regions, one FAT, the allocation bitmap, the recommended up-case
//! table, and a root directory holding the three entries a reader expects.
//!
//! Only formatting lives here, not a filesystem. Formatting is a fixed layout
//! computed from one number — how many sectors the card has — so it needs none of
//! the machinery reading does, and keeping it separate keeps the destructive code
//! in one small auditable place.
//!
//! Nothing here allocates or panics: a bad card is untrusted input, and the
//! storage stack may not halt the firmware (SPH-LIB-EXFAT-005).
//!

use aligned::{Aligned, A4};
use hs_sophron_block_device::BlockDevice;

/// Sector size. Every SD card the firmware will meet presents 512-byte logical
/// sectors, and the filesystem above is instantiated at the same size.
pub const SECTOR: usize = 512;

/// The recommended up-case table from the exFAT specification, in its compressed
/// form, verbatim.
///
/// A conformant table matters because a card that a laptop refuses to mount
/// defeats the point of writing files at all. This is stored and written as-is:
/// the compressed form is what the specification's own checksum covers, and its
/// leading entries are literal, so the ASCII range a reader needs to fold
/// `NNNNNNNN.mcap` correctly is directly present without expanding anything.
///
/// `upcase_table_is_canonical` checks the bytes against the specification's
/// checksum, so a corrupted or substituted table fails on the host.
const UPCASE_TABLE: &[u8] = include_bytes!("upcase.bin");

/// The exFAT specification's checksum of [`UPCASE_TABLE`]. Its value identifies
/// the table as the recommended one; any other table would produce another.
const UPCASE_CHECKSUM: u32 = 0xe619_d30d;

/// First cluster index in the heap. Clusters 0 and 1 have no heap entry — the
/// two FAT slots at those indices hold the media descriptor and an end marker.
const FIRST_CLUSTER: u32 = 2;

/// Size of one directory entry, and of a FAT entry.
const DIR_ENTRY: usize = 32;
const FAT_ENTRY: u32 = 4;

/// FAT values: `END` terminates a chain, `MEDIA` is the descriptor in slot 0.
const FAT_END: u32 = 0xFFFF_FFFF;
const FAT_MEDIA: u32 = 0xFFFF_FFF8;

/// Boot regions occupy 12 sectors each, main then backup, before anything else.
const BOOT_REGION_SECTORS: u32 = 12;
const FAT_OFFSET_MIN: u32 = BOOT_REGION_SECTORS * 2;

/// The largest cluster count the format permits.
const MAX_CLUSTER_COUNT: u64 = 0xFFFF_FFF5;

/// What formatting can refuse to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error<E> {
    /// The block device failed.
    Io(E),
    /// The card is too small to hold a volume with any metadata in it.
    TooSmall,
}

/// Why a layout could not be computed. Only one thing can go wrong — there is not
/// enough card — but it is named so a caller can report it rather than an empty
/// error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooSmall;

/// A volume layout: every offset and length the boot sector will declare,
/// computed from the card size alone.
///
/// Derived up front and separately from any writing so it can be checked on the
/// host without a device, and so a layout that does not fit is refused before a
/// single sector of the card has been overwritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// Length of the volume in sectors.
    pub volume_sectors: u64,
    /// Base-2 logarithm of the number of sectors in one cluster.
    pub sectors_per_cluster_shift: u8,
    /// Volume-relative sector of the first sector of the FAT.
    pub fat_offset: u32,
    /// Length of the FAT in sectors.
    pub fat_length: u32,
    /// Volume-relative sector of the first sector of the cluster heap.
    pub cluster_heap_offset: u32,
    /// Number of clusters in the cluster heap.
    pub cluster_count: u32,
    /// Clusters occupied by the allocation bitmap, the up-case table, and the
    /// root directory, in that order, starting at `FIRST_CLUSTER`.
    pub bitmap_clusters: u32,
    /// Clusters occupied by the up-case table.
    pub upcase_clusters: u32,
    /// Clusters occupied by the root directory.
    pub root_clusters: u32,
}

impl Layout {
    /// Number of sectors in one cluster.
    pub const fn sectors_per_cluster(&self) -> u32 {
        1 << self.sectors_per_cluster_shift
    }

    /// Number of bytes in one cluster.
    pub const fn cluster_bytes(&self) -> u64 {
        (self.sectors_per_cluster() as u64) * SECTOR as u64
    }

    /// First cluster of each of the three metadata objects.
    pub const fn bitmap_first_cluster(&self) -> u32 {
        FIRST_CLUSTER
    }
    /// First cluster of the up-case table.
    pub const fn upcase_first_cluster(&self) -> u32 {
        self.bitmap_first_cluster() + self.bitmap_clusters
    }
    /// First cluster of the root directory.
    pub const fn root_first_cluster(&self) -> u32 {
        self.upcase_first_cluster() + self.upcase_clusters
    }

    /// Clusters allocated by the format itself.
    pub const fn used_clusters(&self) -> u32 {
        self.bitmap_clusters + self.upcase_clusters + self.root_clusters
    }

    /// Volume-relative sector of a cluster's first sector.
    pub const fn cluster_sector(&self, cluster: u32) -> u32 {
        self.cluster_heap_offset + (cluster - FIRST_CLUSTER) * self.sectors_per_cluster()
    }

    /// How many whole files the root directory can hold.
    ///
    /// The vendored filesystem cannot grow a directory, so this is a hard ceiling
    /// on sessions present at once — reaching it is `DirectoryFull`, which the
    /// recorder handles by reclaiming (DEMO-REC-002) exactly as it handles a full
    /// card. Three entry sets per file: the file entry, its stream extension, and
    /// one name entry, which covers the `NNNNNNNN.mcap` names the recorder uses.
    pub const fn root_capacity_files(&self) -> u32 {
        let entries = (self.cluster_bytes() as u32 / DIR_ENTRY as u32) * self.root_clusters;
        entries.saturating_sub(ROOT_METADATA_ENTRIES) / ENTRIES_PER_FILE
    }
}

/// Directory entries one file costs: the file entry, its stream extension, and
/// one name entry, which covers the `NNNNNNNN.mcap` names the recorder uses.
const ENTRIES_PER_FILE: u32 = 3;

/// Entries the format's own three root entries occupy.
const ROOT_METADATA_ENTRIES: u32 = 3;

/// Sessions the root directory is sized to hold.
///
/// The filesystem cannot grow a directory, so whatever the root is given at format
/// time is a hard ceiling on sessions present at once — and on a small card with
/// small clusters a single cluster holds only a few dozen. Reaching the ceiling is
/// survivable (it reclaims, DEMO-REC-002) but it reclaims recordings that the card had
/// room for, which is the wrong reason to lose one. Directory space is trivially
/// cheap next to a recording, so buy plenty.
const TARGET_ROOT_FILES: u32 = 1024;

/// Cluster size for a volume, following the convention formatting tools use.
///
/// Larger clusters cost slack per file and buy a smaller bitmap, a smaller FAT,
/// and more room in the root directory — all of which matter more here than
/// slack, because the files are recordings of many megabytes and the directory
/// cannot grow.
const fn sectors_per_cluster_shift(volume_sectors: u64) -> u8 {
    const MB: u64 = 1024 * 1024 / SECTOR as u64;
    const GB: u64 = 1024 * MB;
    if volume_sectors <= 256 * MB {
        3 // 4 KB
    } else if volume_sectors <= 32 * GB {
        6 // 32 KB
    } else {
        8 // 128 KB
    }
}

const fn div_ceil_u64(a: u64, b: u64) -> u64 {
    a.div_ceil(b)
}

/// Compute the layout for a card of `volume_sectors` 512-byte sectors.
///
/// @relation(SPH-LIB-EXFAT-006, scope=function)
pub fn plan(volume_sectors: u64) -> Result<Layout, TooSmall> {
    let shift = sectors_per_cluster_shift(volume_sectors);
    let spc = 1u64 << shift;

    // The heap starts at a cluster boundary past the FAT: SD cards erase in large
    // blocks, and a heap aligned to its own cluster size keeps a cluster write
    // from straddling two erase blocks.
    //
    // Both the FAT's length and where the heap can start depend on the cluster
    // count, which depends on where the heap starts. Solve it by assuming the
    // whole card is heap, sizing the FAT for that, then recomputing the count
    // against the space actually left — the first estimate is never smaller than
    // the truth, so the FAT is never undersized.
    let optimistic_clusters = volume_sectors / spc;
    let fat_entries = optimistic_clusters.saturating_add(FIRST_CLUSTER as u64);
    let fat_length = div_ceil_u64(fat_entries * FAT_ENTRY as u64, SECTOR as u64);

    let heap_start = div_ceil_u64(FAT_OFFSET_MIN as u64 + fat_length, spc) * spc;
    if heap_start >= volume_sectors {
        return Err(TooSmall);
    }
    let cluster_count = ((volume_sectors - heap_start) / spc).min(MAX_CLUSTER_COUNT);
    if cluster_count < 4 {
        return Err(TooSmall);
    }

    let cluster_bytes = spc * SECTOR as u64;
    let bitmap_bytes = div_ceil_u64(cluster_count, 8);
    let bitmap_clusters = div_ceil_u64(bitmap_bytes, cluster_bytes);
    let upcase_clusters = div_ceil_u64(UPCASE_TABLE.len() as u64, cluster_bytes);
    let root_entries =
        TARGET_ROOT_FILES as u64 * ENTRIES_PER_FILE as u64 + ROOT_METADATA_ENTRIES as u64;
    let root_clusters = div_ceil_u64(root_entries * DIR_ENTRY as u64, cluster_bytes);

    if bitmap_clusters + upcase_clusters + root_clusters >= cluster_count {
        return Err(TooSmall);
    }

    Ok(Layout {
        volume_sectors,
        sectors_per_cluster_shift: shift,
        fat_offset: FAT_OFFSET_MIN,
        fat_length: fat_length as u32,
        cluster_heap_offset: heap_start as u32,
        cluster_count: cluster_count as u32,
        bitmap_clusters: bitmap_clusters as u32,
        upcase_clusters: upcase_clusters as u32,
        root_clusters: root_clusters as u32,
    })
}

/// Fold one boot-region sector into the region checksum.
///
/// The three bytes holding the volume's mutable state — the volume flags and the
/// percent-in-use — are excluded, because they change while the volume is mounted
/// and a checksum covering them would be wrong the moment anything was written.
///
/// Excluded means the loop body is skipped entirely, rotation included, not that
/// a zero is folded in its place. Rotating for a skipped byte yields a checksum
/// that is self-consistent and that no other implementation agrees with, so the
/// volume is refused by every real driver while passing any test written against
/// the same mistake.
fn boot_sector_checksum(acc: u32, sector: &[u8]) -> u32 {
    let mut c = acc;
    for (i, &byte) in sector.iter().enumerate() {
        if i == 106 || i == 107 || i == 112 {
            continue;
        }
        c = c.rotate_right(1);
        c = c.wrapping_add(byte as u32);
    }
    c
}

/// The exFAT checksum used for the remaining boot-region sectors and the up-case
/// table: a one-bit right rotation folded with each byte in turn.
fn exfat_checksum(acc: u32, bytes: &[u8]) -> u32 {
    let mut c = acc;
    for &b in bytes {
        c = c.rotate_right(1);
        c = c.wrapping_add(b as u32);
    }
    c
}

/// Whether the embedded table is the specification's recommended one.
///
/// A table is only useful if readers agree with it, and the specification's
/// checksum is what identifies the agreed table. Checked in a host test rather
/// than at runtime — the bytes are in the image, so a runtime check could only
/// discover a corrupt image far too late to help.
pub fn upcase_table_is_canonical() -> bool {
    exfat_checksum(0, UPCASE_TABLE) == UPCASE_CHECKSUM
}

/// A 512-byte sector staged for writing, aligned for the device's DMA.
type Block = Aligned<A4, [u8; SECTOR]>;

const fn zero_block() -> Block {
    Aligned([0u8; SECTOR])
}

fn put_u16(buf: &mut [u8], at: usize, v: u16) {
    buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
}
fn put_u32(buf: &mut [u8], at: usize, v: u32) {
    buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_u64(buf: &mut [u8], at: usize, v: u64) {
    buf[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

/// Build the main boot sector for a layout.
fn boot_sector(layout: &Layout, volume_serial: u32) -> Block {
    let mut b = zero_block();
    let s = b.as_mut_slice();

    // Jump instruction and file system name — what a reader checks first to tell
    // an exFAT volume from a partition table or another filesystem.
    s[0..3].copy_from_slice(&[0xEB, 0x76, 0x90]);
    s[3..11].copy_from_slice(b"EXFAT   ");
    // s[11..64] MustBeZero.

    put_u64(s, 64, 0); // partition offset: the caller presents the partition as sector 0
    put_u64(s, 72, layout.volume_sectors);
    put_u32(s, 80, layout.fat_offset);
    put_u32(s, 84, layout.fat_length);
    put_u32(s, 88, layout.cluster_heap_offset);
    put_u32(s, 92, layout.cluster_count);
    put_u32(s, 96, layout.root_first_cluster());
    put_u32(s, 100, volume_serial);
    put_u16(s, 104, 0x0100); // revision 1.00
    put_u16(s, 106, 0); // volume flags: clean, first FAT active
    s[108] = 9; // bytes per sector shift: 512
    s[109] = layout.sectors_per_cluster_shift;
    s[110] = 1; // one FAT
    s[111] = 0x80; // drive select
    s[112] = percent_in_use(layout);
    // s[113..120] reserved, s[120..510] boot code — zero is valid for both.
    s[510] = 0x55;
    s[511] = 0xAA;
    b
}

/// Proportion of the heap the format itself consumes, rounded down, as the
/// specification records it.
fn percent_in_use(layout: &Layout) -> u8 {
    let used = layout.used_clusters() as u64 * 100;
    (used / layout.cluster_count as u64) as u8
}

/// An extended boot sector: empty but for the signature that marks it as one.
fn extended_boot_sector() -> Block {
    let mut b = zero_block();
    put_u32(b.as_mut_slice(), SECTOR - 4, 0xAA55_0000);
    b
}

/// Write one of the two identical boot regions, starting at `base`.
///
/// The backup exists so a reader can recover from a damaged main region; writing
/// them from the same bytes is what makes it a backup rather than a second
/// opportunity to disagree.
fn write_boot_region<D>(
    dev: &mut D,
    base: u32,
    layout: &Layout,
    volume_serial: u32,
) -> Result<(), Error<D::Error>>
where
    D: BlockDevice<SECTOR, Align = A4>,
{
    let main = boot_sector(layout, volume_serial);
    let ext = extended_boot_sector();

    // The region's checksum covers sectors 0..=10, excluding the three bytes the
    // volume's state lives in — they change while mounted, and a checksum over
    // them would be wrong the moment anything was written.
    let mut checksum = boot_sector_checksum(0, main.as_slice());

    dev.write(base, core::slice::from_ref(&main))
        .map_err(Error::Io)?;
    for i in 1..=8 {
        checksum = exfat_checksum(checksum, ext.as_slice());
        dev.write(base + i, core::slice::from_ref(&ext))
            .map_err(Error::Io)?;
    }
    // Sector 9 is OEM parameters and sector 10 is reserved; zero is valid for both
    // and both are covered by the checksum.
    let zero = zero_block();
    for i in 9..=10 {
        checksum = exfat_checksum(checksum, zero.as_slice());
        dev.write(base + i, core::slice::from_ref(&zero))
            .map_err(Error::Io)?;
    }

    // Sector 11 is the checksum, repeated to fill it.
    let mut sum = zero_block();
    for chunk in sum.as_mut_slice().chunks_exact_mut(4) {
        chunk.copy_from_slice(&checksum.to_le_bytes());
    }
    dev.write(base + 11, core::slice::from_ref(&sum))
        .map_err(Error::Io)?;
    Ok(())
}

/// Write the FAT: the two reserved slots, then a chain per metadata object.
///
/// Only the three objects the format creates are chained. Every other slot is
/// free, which is zero — so the sectors past the chains are written as zeros
/// rather than left holding whatever the card had, which a reader would follow.
fn write_fat<D>(dev: &mut D, layout: &Layout) -> Result<(), Error<D::Error>>
where
    D: BlockDevice<SECTOR, Align = A4>,
{
    let last_used = FIRST_CLUSTER + layout.used_clusters() - 1;

    for sector in 0..layout.fat_length {
        let mut b = zero_block();
        let first_entry = sector * FAT_ENTRIES_PER_SECTOR;

        if first_entry <= last_used {
            fill_fat_sector(b.as_mut_slice(), layout, first_entry, last_used);
        }
        dev.write(layout.fat_offset + sector, core::slice::from_ref(&b))
            .map_err(Error::Io)?;
    }
    Ok(())
}

/// Number of FAT entries in one sector.
const FAT_ENTRIES_PER_SECTOR: u32 = SECTOR as u32 / FAT_ENTRY;

/// Write the FAT entries of one sector, whose first entry is `first_entry`, into
/// `s`. An entry past `last_used` is free and stays zero.
fn fill_fat_sector(s: &mut [u8], layout: &Layout, first_entry: u32, last_used: u32) {
    for i in 0..FAT_ENTRIES_PER_SECTOR {
        if let Some(value) = fat_entry(layout, first_entry + i, last_used) {
            put_u32(s, (i * FAT_ENTRY) as usize, value);
        }
    }
}

/// The FAT value of `cluster`, or `None` for a free cluster past `last_used`.
fn fat_entry(layout: &Layout, cluster: u32, last_used: u32) -> Option<u32> {
    match cluster {
        0 => Some(FAT_MEDIA),
        1 => Some(FAT_END),
        c if c > last_used => None,
        // Each object's clusters are contiguous, so a cluster points at
        // its successor unless it is the last of its own object.
        c if c == layout.upcase_first_cluster() - 1
            || c == layout.root_first_cluster() - 1
            || c == last_used =>
        {
            Some(FAT_END)
        }
        c => Some(c + 1),
    }
}

/// Write the allocation bitmap: the format's own clusters allocated, the rest
/// free.
fn write_bitmap<D>(dev: &mut D, layout: &Layout) -> Result<(), Error<D::Error>>
where
    D: BlockDevice<SECTOR, Align = A4>,
{
    let used = layout.used_clusters();
    let bitmap_sectors = layout.bitmap_clusters * layout.sectors_per_cluster();
    let base = layout.cluster_sector(layout.bitmap_first_cluster());

    for sector in 0..bitmap_sectors {
        let mut b = zero_block();
        let first_bit = sector as u64 * SECTOR as u64 * 8;
        if first_bit < used as u64 {
            fill_bitmap_sector(b.as_mut_slice(), first_bit, used as u64);
        }
        dev.write(base + sector, core::slice::from_ref(&b))
            .map_err(Error::Io)?;
    }
    Ok(())
}

/// Set the bits of one bitmap sector, whose first bit is `first_bit`, for each
/// cluster below `used`. The bits from `used` on stay clear.
fn fill_bitmap_sector(s: &mut [u8], first_bit: u64, used: u64) {
    for bit in 0..(SECTOR * 8) as u64 {
        if first_bit + bit >= used {
            break;
        }
        s[(bit / 8) as usize] |= 1 << (bit % 8);
    }
}

/// Write the up-case table, zero-padded to its cluster.
fn write_upcase<D>(dev: &mut D, layout: &Layout) -> Result<(), Error<D::Error>>
where
    D: BlockDevice<SECTOR, Align = A4>,
{
    let base = layout.cluster_sector(layout.upcase_first_cluster());
    let sectors = layout.upcase_clusters * layout.sectors_per_cluster();

    for sector in 0..sectors {
        let mut b = zero_block();
        let start = sector as usize * SECTOR;
        if start < UPCASE_TABLE.len() {
            let end = (start + SECTOR).min(UPCASE_TABLE.len());
            b.as_mut_slice()[..end - start].copy_from_slice(&UPCASE_TABLE[start..end]);
        }
        dev.write(base + sector, core::slice::from_ref(&b))
            .map_err(Error::Io)?;
    }
    Ok(())
}

/// Write the root directory: the three entries every reader expects, then free
/// slots.
///
/// The volume label entry is not optional here even though it carries no name —
/// the filesystem that will mount this refuses a volume without one.
fn write_root<D>(dev: &mut D, layout: &Layout, label: &str) -> Result<(), Error<D::Error>>
where
    D: BlockDevice<SECTOR, Align = A4>,
{
    let base = layout.cluster_sector(layout.root_first_cluster());
    let sectors = layout.root_clusters * layout.sectors_per_cluster();

    let mut first = zero_block();
    {
        let s = first.as_mut_slice();

        // Volume label (0x83). Truncated at the 11 UTF-16 units the entry holds;
        // the recorder's label is ASCII and far shorter.
        s[0] = 0x83;
        let mut units = 0usize;
        for ch in label.encode_utf16().take(11) {
            put_u16(s, 2 + units * 2, ch);
            units += 1;
        }
        s[1] = units as u8;

        // Allocation bitmap (0x81).
        let e = DIR_ENTRY;
        s[e] = 0x81;
        s[e + 1] = 0; // first (and only) bitmap
        put_u32(s, e + 20, layout.bitmap_first_cluster());
        put_u64(s, e + 24, div_ceil_u64(layout.cluster_count as u64, 8));

        // Up-case table (0x82), with the checksum of exactly the bytes written.
        let e = 2 * DIR_ENTRY;
        s[e] = 0x82;
        put_u32(s, e + 4, UPCASE_CHECKSUM);
        put_u32(s, e + 20, layout.upcase_first_cluster());
        put_u64(s, e + 24, UPCASE_TABLE.len() as u64);
    }
    dev.write(base, core::slice::from_ref(&first))
        .map_err(Error::Io)?;

    // The remaining sectors must be zero: a zero entry type is the end-of-directory
    // marker, and stale bytes here would be read as entries.
    let zero = zero_block();
    for sector in 1..sectors {
        dev.write(base + sector, core::slice::from_ref(&zero))
            .map_err(Error::Io)?;
    }
    Ok(())
}

/// Format `dev` as an exFAT volume occupying `volume_sectors` sectors from its
/// sector 0.
///
/// Destructive by definition. The caller decides whether formatting is the right
/// response — SPH-LIB-EXFAT-006 permits it only when the card mounts-fails because it
/// carries no volume the firmware recognises, never when the transfers themselves
/// are failing.
///
/// `volume_serial` distinguishes one formatting of a card from another. The firmware
/// has no clock and no entropy at this point, so the caller supplies something
/// stable and distinct, such as a hash of the die's unique identifier.
///
/// @relation(SPH-LIB-EXFAT-006, scope=function)
pub fn format<D>(
    dev: &mut D,
    volume_sectors: u64,
    volume_serial: u32,
    label: &str,
) -> Result<Layout, Error<D::Error>>
where
    D: BlockDevice<SECTOR, Align = A4>,
{
    let layout = plan(volume_sectors).map_err(|TooSmall| Error::TooSmall)?;

    // Metadata first, boot region last: until sector 0 says "EXFAT" nothing will
    // try to mount what is on the card, so a formatting interrupted part-way
    // leaves a card that is still unmountable rather than one that mounts and
    // lies. The card was unmountable before this started, so that costs nothing.
    write_fat(dev, &layout)?;
    write_bitmap(dev, &layout)?;
    write_upcase(dev, &layout)?;
    write_root(dev, &layout, label)?;
    write_boot_region(dev, BOOT_REGION_SECTORS, &layout, volume_serial)?;
    write_boot_region(dev, 0, &layout, volume_serial)?;

    Ok(layout)
}

#[cfg(test)]
mod tests;
