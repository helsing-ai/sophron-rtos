// @relation(SPH-LIB-EXFAT-005, scope=file)
// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.
//! Directory entry-set decode.
//!
//! Entry sets are checksum-verified and every length is bounded against the set
//! actually read, so a truncated or forged set is an error and never an index
//! past the end of a buffer.
//!

use bitflags::bitflags;
use thiserror::Error;

use super::{
    BlockDevice,
    directory::DirectoryEntryFilter,
    error::ExFatError,
    file::{FileDetails, Touched, TouchedKind, TouchedSector},
    file_system::{ExFatResult, FileSystem, FileSystemDetails},
    utils::{read_u16_le, read_u32_le, read_u64_le},
};

pub const RAW_ENTRY_LEN: usize = 32;
//pub const DIR_ENTRIES_PER_BLOCK: usize = BLOCK_SIZE / RAW_ENTRY_LEN;

pub type RawDirEntry = [u8; RAW_ENTRY_LEN];

#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Error, Debug, Clone, Copy)]
pub enum Error {
    #[error("invalid uft16 string encountered ({reason})")]
    InvalidUtf16String { reason: &'static str },
}

/// Entry Type (identifies what kind of 32 byte entry this is)
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum EntryType {
    UnusedOrEndOfDirectory,
    AllocationBitmap,
    UpcaseTable,
    VolumeLabel,
    FileAndDirectory,
    VolumeGuid,
    TexFATPadding,
    StreamExtension,
    Filename,
    Reserved(u8),
}

/// Allocation bitmap
#[derive(Debug)]
pub(crate) struct AllocationBitmapDirEntry {
    pub _bitmap_flags: BitmapFlags,
    pub first_cluster: u32,
    /// size, in bytes, of the allocation bitmap
    pub data_length: u64,
}

/// Up-case table
#[derive(Debug)]
pub(crate) struct UpcaseTableDirEntry {
    pub _table_checksum: u32,
    pub first_cluster: u32,
    pub _data_length: u64,
}

/// Volume label
#[derive(Debug)]
#[allow(unused)]
pub(crate) struct VolumeLabelDirEntry(pub heapless::String<22>); // 11 characters

/// File and directory (file attribute and timestamp) also known as DirectoryEntry
#[derive(Debug)]
pub(crate) struct FileDirEntry {
    /// the number of entries following this one
    pub secondary_count: u8,

    /// the checksum of all the directory entries in this set (excluding this field)
    pub set_checksum: u16,

    /// file or directory flags like Directory or Archive for example
    pub file_attributes: FileAttributes,

    /// local date and time of creation of the entry set (see spec for bit offsets - it is NOT a unix timestamp)
    pub create_timestamp: u32,

    /// local date and time that any of the clusters associated with the stream extension were last modified
    pub last_modified_timestamp: u32,

    /// local date and time that any of the clusters associated with the stream extension were last modified or read
    pub last_accessed_timestamp: u32,

    /// extra resolution for create timestamp (0-199 = 0ms-1990ms)
    pub create_10ms_increment: u8,

    /// extra resolution for modify timestamp (0-199 = 0ms-1990ms)
    pub last_modified_10ms_increment: u8,

    /// utc offset of the local time for the create timestamp
    pub create_utc_offset: u8,

    /// utc offset of the local time for the modify timestamp
    pub last_modified_utc_offset: u8,

    /// utc offset of the local time for the last accessed timestamp
    pub last_accessed_utc_offset: u8,
}

impl FileDirEntry {
    pub(crate) fn serialize(&self) -> RawDirEntry {
        let mut raw = [0u8; RAW_ENTRY_LEN];
        raw[0] = EntryType::FileAndDirectory.serialize();
        raw[1] = self.secondary_count;
        raw[2..4].copy_from_slice(&self.set_checksum.to_le_bytes());
        raw[4..6].copy_from_slice(&self.file_attributes.bits().to_le_bytes());
        raw[8..12].copy_from_slice(&self.create_timestamp.to_le_bytes());
        raw[12..16].copy_from_slice(&self.last_modified_timestamp.to_le_bytes());
        raw[16..20].copy_from_slice(&self.last_accessed_timestamp.to_le_bytes());
        raw[20] = self.create_10ms_increment;
        raw[21] = self.last_modified_10ms_increment;
        raw[22] = self.create_utc_offset;
        raw[23] = self.last_modified_utc_offset;
        raw[24] = self.last_accessed_utc_offset;
        raw
    }
}

/// Stream extension (file allocation information)
#[derive(Debug)]
pub(crate) struct StreamExtensionDirEntry {
    pub general_secondary_flags: GeneralSecondaryFlags,

    // length, in number of characters, of the unicode string (range 1-255 is valid)
    pub name_length: u8,

    /// hash of the upcased filename
    pub name_hash: u16,

    /// how far into the data stream the user data has been written in number of bytes.
    /// if the user requests data beyond the valid data length then zeros must be supplied.
    pub valid_data_length: u64,

    /// first cluster of the data stream
    pub first_cluster: u32,

    /// size, in bytes, of the data the associated cluster allocation contains
    pub data_length: u64,
}

impl StreamExtensionDirEntry {
    pub(crate) fn serialize(&self) -> RawDirEntry {
        let mut raw = [0u8; RAW_ENTRY_LEN];
        raw[0] = EntryType::StreamExtension.serialize();
        raw[1] = self.general_secondary_flags.bits();
        raw[3] = self.name_length;
        raw[4..6].copy_from_slice(&self.name_hash.to_le_bytes());
        raw[8..16].copy_from_slice(&self.valid_data_length.to_le_bytes());
        raw[20..24].copy_from_slice(&self.first_cluster.to_le_bytes());
        raw[24..32].copy_from_slice(&self.data_length.to_le_bytes());
        raw
    }
}

/// File name (name of the file - part)
#[derive(Debug)]
pub(crate) struct FileNameDirEntry {
    pub general_secondary_flags: GeneralSecondaryFlags,
    pub file_name: [u16; 15], // utf16 formatted
}

impl FileNameDirEntry {
    pub(crate) fn serialize(&self) -> RawDirEntry {
        let mut raw = [0u8; RAW_ENTRY_LEN];
        raw[0] = EntryType::Filename.serialize();
        raw[1] = self.general_secondary_flags.bits();

        let (chunks, _remainder) = raw[2..32].as_chunks_mut::<2>();
        for (to, from) in chunks.iter_mut().zip(&self.file_name) {
            to.copy_from_slice(&from.to_le_bytes());
        }
        raw
    }
}

impl From<u8> for EntryType {
    fn from(value: u8) -> Self {
        // Bit 7 is InUse. An entry with it clear is not in use, whatever the rest
        // of the byte says — which is how a deleted entry is marked, including by
        // this crate's own `mark_dir_entry_free` (it writes 0x01).
        //
        // Recognising only an all-zero byte as free would read every value written
        // when deleting a file as an in-use reserved type, so the slot would never
        // be reused: deleting a recording would free its clusters but not its
        // directory entry, and once the directory filled, reclaiming could not make
        // room — a recorder sitting at "full" with a card that has space on it.
        if value & 0x80 == 0 {
            return Self::UnusedOrEndOfDirectory;
        }
        match value {
            0x00 => Self::UnusedOrEndOfDirectory,
            0x81 => Self::AllocationBitmap,
            0x82 => Self::UpcaseTable,
            0x83 => Self::VolumeLabel,
            0x85 => Self::FileAndDirectory,
            0xA0 => Self::VolumeGuid,
            0xA1 => Self::TexFATPadding,
            0xC0 => Self::StreamExtension,
            0xC1 => Self::Filename,
            x => Self::Reserved(x),
        }
    }
}

impl EntryType {
    pub(crate) fn serialize(&self) -> u8 {
        match self {
            Self::UnusedOrEndOfDirectory => 0x00,
            Self::AllocationBitmap => 0x81,
            Self::UpcaseTable => 0x82,
            Self::VolumeLabel => 0x83,
            Self::FileAndDirectory => 0x85,
            Self::VolumeGuid => 0xA0,
            Self::TexFATPadding => 0xA1,
            Self::StreamExtension => 0xC0,
            Self::Filename => 0xC1,
            Self::Reserved(x) => *x,
        }
    }
}

impl From<&[u8; RAW_ENTRY_LEN]> for AllocationBitmapDirEntry {
    fn from(value: &[u8; RAW_ENTRY_LEN]) -> Self {
        let _bitmap_flags = BitmapFlags::from_bits_truncate(value[1]);
        let first_cluster = read_u32_le::<20, _>(value);
        let data_length = read_u64_le::<24, _>(value);
        Self {
            _bitmap_flags,
            first_cluster,
            data_length,
        }
    }
}

impl From<&[u8; RAW_ENTRY_LEN]> for UpcaseTableDirEntry {
    fn from(value: &[u8; RAW_ENTRY_LEN]) -> Self {
        let _table_checksum = read_u32_le::<4, _>(value);
        let first_cluster = read_u32_le::<20, _>(value);
        let _data_length = read_u64_le::<24, _>(value);

        Self {
            _table_checksum,
            first_cluster,
            _data_length,
        }
    }
}

impl TryFrom<&[u8; RAW_ENTRY_LEN]> for VolumeLabelDirEntry {
    type Error = Error;

    fn try_from(value: &[u8; RAW_ENTRY_LEN]) -> Result<Self, Self::Error> {
        let character_count = value[1] as usize;
        if character_count > 11 {
            return Err(Error::InvalidUtf16String {
                reason: "character count exceeds 11",
            });
        }
        let character_num_bytes = character_count * 2; // utf-16 encoded

        let volume_label = decode_utf16_le(&value[2..2 + character_num_bytes])?;
        Ok(Self(volume_label))
    }
}

impl From<&[u8; RAW_ENTRY_LEN]> for FileDirEntry {
    fn from(value: &[u8; RAW_ENTRY_LEN]) -> Self {
        let secondary_count = value[1];
        let set_checksum = read_u16_le::<2, _>(value);
        let file_attributes = FileAttributes::from_bits_truncate(read_u16_le::<4, _>(value));
        let create_timestamp = read_u32_le::<8, _>(value);
        let last_modified_timestamp = read_u32_le::<12, _>(value);
        let last_accessed_timestamp = read_u32_le::<16, _>(value);
        let create_10ms_increment = value[20];
        let last_modified_10ms_increment = value[21];
        let create_utc_offset = value[22];
        let last_modified_utc_offset = value[23];
        let last_accessed_utc_offset = value[24];

        Self {
            secondary_count,
            set_checksum,
            file_attributes,
            create_timestamp,
            last_modified_timestamp,
            last_accessed_timestamp,
            create_10ms_increment,
            last_modified_10ms_increment,
            create_utc_offset,
            last_modified_utc_offset,
            last_accessed_utc_offset,
        }
    }
}

impl From<&[u8; RAW_ENTRY_LEN]> for StreamExtensionDirEntry {
    fn from(value: &[u8; RAW_ENTRY_LEN]) -> Self {
        let general_secondary_flags = GeneralSecondaryFlags::from_bits_truncate(value[1]);
        let name_length = value[3];
        let name_hash = read_u16_le::<4, _>(value);
        let valid_data_length = read_u64_le::<8, _>(value);
        let first_cluster = read_u32_le::<20, _>(value);
        let data_length = read_u64_le::<24, _>(value);

        Self {
            general_secondary_flags,
            name_length,
            name_hash,
            valid_data_length,
            first_cluster,
            data_length,
        }
    }
}

impl From<&[u8; RAW_ENTRY_LEN]> for FileNameDirEntry {
    fn from(value: &[u8; RAW_ENTRY_LEN]) -> Self {
        let general_secondary_flags = GeneralSecondaryFlags::from_bits_truncate(value[1]);
        let mut file_name: [u16; 15] = [0; 15];
        let (chunks, _remainder) = value[2..RAW_ENTRY_LEN].as_chunks::<2>();
        let u16_iter = chunks.iter().map(|x| u16::from_le_bytes(*x));
        for (from, to) in u16_iter.zip(file_name.iter_mut()) {
            *to = from;
        }

        Self {
            general_secondary_flags,
            file_name,
        }
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for FileAttributes {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "FileAttributes({=u16:#010b})", self.bits());
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for GeneralSecondaryFlags {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(f, "GeneralSecondaryFlags({=u8:#010b})", self.bits());
    }
}

bitflags! {
    /// Represents a set of bitmap flags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub(crate) struct BitmapFlags: u8 {
        /// The value `FirstOrSecondBitmap`, at bit position `0`.
        /// 0 = 1st bitmap
        /// 1 = 2nd bitmap
        const FirstOrSecondBitmap = 0b0000_0001;
    }


    /// Represents a set of volume flags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub(crate) struct GeneralSecondaryFlags: u8 {
        /// The value `AllocationPossible`, at bit position `0`.
        /// 0 = Cluster allocation is not possible and FirstCluster and DataLength field are undefined,
        /// 1 = Cluster allocation is possible and FirstCluster and DataLength field are valid as defined.
        const AllocationPossible = 0b0000_0001;

        /// The value `NoFatChain`, at bit position `1`.
        /// 0 = Cluster chain on the FAT is valid, 1 = Cluster chain is contiguous and not recorded on the FAT.
        const NoFatChain = 0b0000_0010;
    }

    /// Represents a set of file attributes.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub(crate) struct FileAttributes: u16 {
        /// The value `ReadOnly`, at bit position `0`.
        const ReadOnly = 0b0000_0001;

        /// The value `ReadOnly`, at bit position `1`.
        const Hidden = 0b0000_0010;

        /// The value `ReadOnly`, at bit position `2`.
        const System = 0b0000_0100;

        /// The value `ReadOnly`, at bit position `4`.
        const Directory = 0b0001_0000;

        /// The value `ReadOnly`, at bit position `5`.
        const Archive = 0b0010_0000;
    }
}

#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Location {
    /// the absolute sector_id.
    /// all sectors in a cluster are contiguous
    pub sector_id: u32,

    /// number of 32 byte directory entries to skip
    pub dir_entry_offset: usize,
}

impl Location {
    pub(crate) fn new(sector_id: u32, dir_entry_offset: usize) -> Self {
        Self {
            sector_id,
            dir_entry_offset,
        }
    }
}

/// Decode a little-endian UTF-16 run into a fixed string.
///
/// Pushed one character at a time rather than collected. `heapless::String`'s
/// `FromIterator` unwraps every push, so collecting into one panics the moment the
/// decoded text is longer than the string can hold — and it can be: a volume label
/// is eleven UTF-16 code units, which is up to thirty-three UTF-8 bytes, into a
/// buffer of twenty-two. A card labelled in anything but Latin script would halt
/// the board at mount (SPH-LIB-EXFAT-005), before the recorder had done anything at all.
fn decode_utf16_le<const N: usize>(bytes: &[u8]) -> Result<heapless::String<N>, Error> {
    let (chunks, _remainder) = bytes.as_chunks::<2>();
    let u16_iter = chunks.iter().map(|x| u16::from_le_bytes(*x));

    let mut decoded = heapless::String::new();
    for character in core::char::decode_utf16(u16_iter) {
        // TODO reject illegal character like quotes (see spec)
        let character = character.map_err(|_| Error::InvalidUtf16String {
            reason: "invalid u16 char detected",
        })?;
        decoded
            .push(character)
            .map_err(|_| Error::InvalidUtf16String {
                reason: "decoded string does not fit",
            })?;
    }

    Ok(decoded)
}

pub(crate) struct DirectoryEntryChain<const SIZE: usize> {
    cluster_id: u32,
    fs: FileSystemDetails,
    // offset, in number of sectors, from start of cluster
    cluster_offset: usize,
    // offset, in number of RAW_ENTRY_LEN chunks, from start of sector
    dir_entry_offset: usize,
    buf: [u8; SIZE], // TODO: figure out if this is still needed after slot cache was introduced
    fetch_required: bool,
    cursor: usize,
    num_entries: Option<usize>,
    /// Clusters followed so far, so a chain that points back into itself
    /// terminates.
    clusters_followed: u32,
    /// Entry pushed back after a truncated entry set so the next `next()` call
    /// yields it instead of skipping the following file (SPH-LIB-EXFAT-005).
    pending_entry: RawDirEntry,
    pending: Option<Location>,
}

impl<const SIZE: usize> DirectoryEntryChain<SIZE> {
    pub(crate) fn new_from_file_details(details: &FileDetails, fs: &FileSystemDetails) -> Self {
        // This is so gross, make it better
        //
        // Saturating: a location before the start of the heap is not one this
        // volume can have, and the underflow it causes is a halt with overflow
        // checks on. Clamping produces a cluster id the read then refuses.
        let sector_id_from_start = details
            .location
            .sector_id
            .saturating_sub(fs.cluster_heap_offset);
        let sectors_per_cluster = fs.sectors_per_cluster.max(1);
        let cluster_id = 2 + sector_id_from_start / sectors_per_cluster;
        let cluster_offset = (sector_id_from_start % sectors_per_cluster) as usize;
        let dir_entry_offset = details.location.dir_entry_offset;
        let num_entries = Some(details.secondary_count as usize + 1);

        Self {
            buf: [0; SIZE],
            fs: fs.clone(),
            cluster_id,
            cluster_offset,
            dir_entry_offset,
            fetch_required: true,
            cursor: 0,
            num_entries,
            clusters_followed: 0,
            pending_entry: [0; RAW_ENTRY_LEN],
            pending: None,
        }
    }

    pub(crate) fn new(cluster_id: u32, fs: &FileSystemDetails) -> Self {
        Self {
            buf: [0; SIZE],
            fs: fs.clone(),
            cluster_id,
            cluster_offset: 0,
            dir_entry_offset: 0,
            fetch_required: true,
            cursor: 0,
            num_entries: None,
            clusters_followed: 0,
            pending_entry: [0; RAW_ENTRY_LEN],
            pending: None,
        }
    }

    pub(crate) fn next_file_dir_entry<D, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<Option<(RawDirEntry, FileDirEntry, Location)>, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        while let Some((entry, location)) = self.next(fs)? {
            let entry_type_val = entry[0];
            match EntryType::from(entry_type_val) {
                EntryType::UnusedOrEndOfDirectory if is_end_of_directory(entry) => {
                    return Ok(None);
                }
                EntryType::FileAndDirectory => {
                    // The raw bytes come back as well as the parsed entry: the set
                    // checksum covers what is on the card, and reconstructing it
                    // from the parsed fields would silently assume the reserved
                    // bytes are what this crate writes.
                    let raw = *entry;
                    let file_entry: FileDirEntry = entry.into();
                    return Ok(Some((raw, file_entry, location)));
                }
                _entry_type => {} // ignore and keep going
            }
        }

        Ok(None)
    }

    pub(crate) fn next_file_entry<D, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        filter: &impl DirectoryEntryFilter,
    ) -> ExFatResult<Option<FileDetails>, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        // An entry set that does not match is *skipped*, not treated as the end of
        // the search. Returning `Ok(None)` — "no such file" — the moment a
        // candidate fails on its name, and the candidates it examines are chosen by
        // a sixteen-bit hash, so any two names in a directory that happen to collide
        // make the second one unreachable: it cannot be opened, read, or deleted,
        // and opening it with `create` writes a second entry set with the same name
        // over the top of a directory that a host will then report as corrupt. The
        // recorder's own names collide — `00000001.mcap` and `00000040.mcap` hash
        // alike — and with a root directory sized for a thousand sessions a
        // collision is not a possibility but a certainty.
        'outer: loop {
            let Some((raw_file_dir, file_dir_entry, location)) = self.next_file_dir_entry(fs)?
            else {
                return Ok(None);
            };
            // The set's own checksum, recomputed as the entries are read. Nothing
            // anything checks it, so an entry set left half-written by a power loss
            // — the file entry updated, the stream extension not, which is exactly
            // the window flushing a growing file opens (DEMO-REC-005) — is read as a
            // file whose length and first cluster belong to two different moments.
            let mut progress = SetProgress {
                checksum: SetChecksum::new(),
                entries_read: 1,
            };
            progress.checksum.add(&raw_file_dir, true);

            let Some((stream_entry, stream_location)) = self.next(fs)? else {
                return Ok(None);
            };
            let raw_stream = *stream_entry;
            let Some(stream_entry) =
                try_into::<StreamExtensionDirEntry>(&raw_stream, EntryType::StreamExtension)
            else {
                self.push_back_if_boundary(raw_stream, stream_location);
                // Not a well-formed set. Resynchronise on the next file entry
                // rather than declaring the directory over.
                continue 'outer;
            };
            progress.checksum.add(&raw_stream, false);
            progress.entries_read += 1;

            let name_length = stream_entry.name_length as usize;
            let candidate = filter.hash(stream_entry.name_hash, file_dir_entry.file_attributes)
                && filter.file_name_length(name_length);

            // The name entries are walked whether or not this set is a candidate,
            // because the iterator has to be left at the start of the next set.
            let compare = if candidate { Some(filter) } else { None };
            let Some(matches) = self.read_name_entries(fs, compare, name_length, &mut progress)?
            else {
                return Ok(None);
            };

            if !matches {
                continue 'outer;
            }

            // A set is the file entry plus the secondaries it declares, and its
            // checksum covers exactly those. Either disagreeing means the entries
            // on the card are not a set anybody finished writing.
            if progress.entries_read != file_dir_entry.secondary_count as u32 + 1
                || progress.checksum.value() != file_dir_entry.set_checksum
            {
                continue 'outer;
            }

            let file_details = FileDetails {
                attributes: file_dir_entry.file_attributes,
                data_length: stream_entry.data_length,
                valid_data_length: stream_entry.valid_data_length,
                first_cluster: stream_entry.first_cluster,
                location,
                flags: stream_entry.general_secondary_flags,
                secondary_count: file_dir_entry.secondary_count,
            };
            return Ok(Some(file_details));
        }
    }

    /// Read the name entries of an entry set, `name_length` UTF-16 units in all,
    /// and add each to `progress`.
    ///
    /// Gives `None` at the end of the directory. Otherwise gives whether the name
    /// matches `filter`; `None` as the filter means the set is not a candidate,
    /// and the walk reads its entries without a comparison. A malformed name entry
    /// ends the walk as a mismatch.
    fn read_name_entries<D, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        filter: Option<&impl DirectoryEntryFilter>,
        name_length: usize,
        progress: &mut SetProgress,
    ) -> ExFatResult<Option<bool>, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        let mut matches = filter.is_some();
        let mut cursor = 0;
        while cursor < name_length {
            let Some((file_name_entry, name_location)) = self.next(fs)? else {
                return Ok(None);
            };
            let raw_name = *file_name_entry;
            let Some(file_name_entry) =
                try_into::<FileNameDirEntry>(&raw_name, EntryType::Filename)
            else {
                self.push_back_if_boundary(raw_name, name_location);
                return Ok(Some(false));
            };
            progress.checksum.add(&raw_name, false);
            progress.entries_read += 1;

            let len = (name_length - cursor).min(file_name_entry.file_name.len());
            if matches
                && let Some(filter) = filter
                && !filter.file_name(&file_name_entry.file_name[..len], cursor, &fs.upcase_table)
            {
                matches = false;
            }
            cursor += len;
        }
        Ok(Some(matches))
    }

    /// Move the walk to the start of `cluster_id`, the next cluster of the chain.
    fn enter_cluster<D>(&mut self, cluster_id: u32) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        // A directory cannot have more clusters than the heap holds, so
        // a chain still going after that many hops is one that points
        // back into itself. Following it forever would, on the
        // target is a task that never yields again (SPH-LIB-EXFAT-005).
        self.clusters_followed += 1;
        if self.clusters_followed > self.fs.cluster_count {
            return Err(ExFatError::InvalidFileSystem {
                reason: "directory cluster chain does not terminate",
            });
        }
        self.cluster_id = cluster_id;
        self.cluster_offset = 0;
        self.dir_entry_offset = 0;
        self.fetch_required = true;
        Ok(())
    }

    fn get_current_sector_id<D>(&self) -> ExFatResult<u32, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        let mut sector_id = self.fs.get_heap_sector_id::<D, SIZE>(self.cluster_id)?;
        sector_id += self.cluster_offset as u32;
        Ok(sector_id)
    }

    const fn dir_entries_per_block() -> usize {
        SIZE / RAW_ENTRY_LEN
    }

    fn push_back_if_boundary(&mut self, entry: RawDirEntry, location: Location) {
        if EntryType::from(entry[0]) == EntryType::FileAndDirectory || is_end_of_directory(&entry) {
            self.pending_entry = entry;
            self.pending = Some(location);
        }
    }

    pub(crate) fn next<D, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<Option<(&RawDirEntry, Location)>, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        if let Some(location) = self.pending.take() {
            return Ok(Some((&self.pending_entry, location)));
        }

        // return early if we have reached the num entries in our file
        if let Some(num_entries) = self.num_entries.as_ref()
            && self.cursor == *num_entries
        {
            return Ok(None);
        }

        if self.dir_entry_offset >= Self::dir_entries_per_block() {
            self.cluster_offset += 1;
            self.dir_entry_offset = 0;
            self.fetch_required = true;
        }

        // `>=`, not `>`. A cluster holds `sectors_per_cluster` sectors numbered
        // 0..n, so offset n is already past it. Advancing at `>` reads one sector beyond
        // each cluster before following the chain. On a contiguous directory that
        // sector happens to belong to the next cluster and the damage is limited to
        // scanning it twice; on a fragmented one it belongs to another file
        // entirely, and its bytes are read as directory entries.
        if self.cluster_offset >= self.fs.sectors_per_cluster as usize {
            // we have reached the end of the cluster
            let cluster_id = fs
                .fat
                .next_cluster_in_fat_chain(self.cluster_id, &mut fs.dev)?;
            match cluster_id {
                Some(cluster_id) => self.enter_cluster::<D>(cluster_id)?,
                None => return Ok(None),
            }
        }

        if self.fetch_required {
            let sector_id = self.get_current_sector_id::<D>()?;
            let slot = fs.data_blocks.read(sector_id, &mut fs.dev)?;
            self.buf.copy_from_slice(slot.as_slice());
            self.fetch_required = false;
        }

        let (entries, _remainder) = self.buf.as_chunks::<RAW_ENTRY_LEN>();
        let entry = &entries[self.dir_entry_offset];
        let location = Location::new(self.get_current_sector_id::<D>()?, self.dir_entry_offset);
        self.dir_entry_offset += 1;
        self.cursor += 1;
        Ok(Some((entry, location)))
    }
}

pub(crate) fn is_end_of_directory(directory_entry: &[u8; 32]) -> bool {
    // all bytes in the entry must be zero for this to be an end of directory marker
    directory_entry.iter().all(|&x| x == 0)
}

fn try_into<'a, T: From<&'a RawDirEntry>>(
    dir_entry: &'a RawDirEntry,
    entry_type: EntryType,
) -> Option<T> {
    let et: EntryType = dir_entry[0].into();
    if et == entry_type {
        let entry: T = dir_entry.into();
        Some(entry)
    } else {
        None
    }
}

/// The entries of an entry set that a reader has read so far, and their checksum.
struct SetProgress {
    /// The checksum over the entries read.
    checksum: SetChecksum,
    /// The number of entries read, the file entry included.
    entries_read: u32,
}

/// The checksum over a directory entry set: a one-bit right rotation folded with
/// every byte of every entry, skipping the two bytes the checksum itself lives in.
///
/// One definition, so the reader and the writer cannot drift apart — a
/// checksum only means anything if both sides compute the same one.
#[derive(Default)]
pub(crate) struct SetChecksum {
    value: u16,
}

impl SetChecksum {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn add(&mut self, raw: &RawDirEntry, is_file_dir: bool) {
        for (byte_index, &b) in raw.iter().enumerate() {
            if is_file_dir && (byte_index == 2 || byte_index == 3) {
                continue;
            }

            self.value = self.value.rotate_right(1).wrapping_add(b as u16);
        }
    }

    pub(crate) fn value(&self) -> u16 {
        self.value
    }
}

pub(crate) struct DirSetWriter {
    start: Location,
    current: Location,
    checksum: SetChecksum,
}

impl DirSetWriter {
    pub fn new(location: Location) -> Self {
        Self {
            start: location,
            current: location,
            checksum: SetChecksum::new(),
        }
    }

    pub fn add<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        touched: &mut impl Touched,
        dir_entry: &[u8; RAW_ENTRY_LEN],
        is_file_dir: bool,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        let sector_id = self.current.sector_id;
        let offset = self.current.dir_entry_offset * RAW_ENTRY_LEN;

        let slot = fs.data_blocks.read_mut(sector_id, &mut fs.dev)?;

        slot.as_mut_slice()[offset..offset + RAW_ENTRY_LEN].copy_from_slice(dir_entry);
        touched.insert(TouchedSector::new(TouchedKind::Dir, sector_id));

        self.next_dir_entry_location::<SIZE>();
        self.checksum.add(dir_entry, is_file_dir);

        Ok(())
    }

    pub fn add_no_write<const SIZE: usize>(&mut self, dir_entry: &RawDirEntry, is_file_dir: bool) {
        self.next_dir_entry_location::<SIZE>();
        self.checksum.add(dir_entry, is_file_dir);
    }

    fn next_dir_entry_location<const SIZE: usize>(&mut self) {
        self.current.dir_entry_offset += 1;
        if self.current.dir_entry_offset == SIZE / RAW_ENTRY_LEN {
            self.current.sector_id += 1;
            self.current.dir_entry_offset = 0;
        }
    }

    pub fn finish<D, const SIZE: usize, const N: usize>(
        self,
        fs: &mut FileSystem<D, SIZE, N>,
        touched: &mut impl Touched,
        file_dir: &RawDirEntry,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        let sector_id = self.start.sector_id;
        let offset = self.start.dir_entry_offset * RAW_ENTRY_LEN;

        let slot = fs.data_blocks.read_mut(sector_id, &mut fs.dev)?;
        let slice = slot.as_mut_slice();
        slice[offset..offset + RAW_ENTRY_LEN].copy_from_slice(file_dir);
        slice[offset + 2..offset + 4].copy_from_slice(&self.checksum.value().to_le_bytes());
        touched.insert(TouchedSector::new(TouchedKind::Dir, sector_id));
        Ok(())
    }
}

#[allow(unused)]
#[cfg(test)]
mod tests;
