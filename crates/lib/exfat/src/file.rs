// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.

use aligned::Aligned;

use super::fat::END_OF_CHAIN;
use super::{
    BlockDevice,
    allocation::{AllocatedRun, StoredChain},
    directory_entry::{
        DirSetWriter,
        DirectoryEntryChain,
        FileAttributes,
        GeneralSecondaryFlags,
        Location,
        RAW_ENTRY_LEN,
        RawDirEntry,
        StreamExtensionDirEntry, //update_checksum,
    },
    error::ExFatError,
    file_system::{ExFatResult, FileSystem},
};

/// How to open a file. The fields have the meaning of the fields of `std::fs::OpenOptions`.
#[derive(Clone, Debug, Default)]
pub struct OpenOptions {
    /// Open the file for reading.
    pub read: bool,
    /// Open the file for writing.
    pub write: bool,
    /// Write each byte at the end of the file.
    pub append: bool,
    /// Set the length of the file to zero when it opens.
    pub truncate: bool,
    /// Make the file if it does not exist.
    pub create: bool,
    /// Make the file, and fail if it exists.
    pub create_new: bool,
}

pub(crate) const NO_CLUSTER_ID: u32 = 0;
pub(crate) const DEFAULT_TOUCHED_SECTORS: usize = 6;

impl OpenOptions {
    /// Make a set of options with each option off.
    pub const fn new() -> Self {
        Self {
            read: false,
            write: false,
            append: false,
            truncate: false,
            create: false,
            create_new: false,
        }
    }

    /// Set option for read access
    ///
    /// If read it true the file should be readable if opened
    pub const fn read(mut self, read: bool) -> Self {
        self.read = read;
        self
    }

    /// Set option for write access
    ///
    /// If write is true the file should be writable if opened
    pub const fn write(mut self, write: bool) -> Self {
        self.write = write;
        self
    }

    /// Sets the option for append mode
    ///
    /// If append is true then writes will append to a file instead of overwriting its contents
    /// Setting `.write(true).append(true)` has the same affect as only setting `.append(true)`
    /// This option does not create a file if it does not exist, use create or create_new for that
    pub const fn append(mut self, append: bool) -> Self {
        self.append = append;
        self
    }

    /// Sets the option to truncate the previous file
    ///
    /// If truncate is true, opening the file will truncate the file length to 0 if it already exists.
    /// The file must be opened with `.write(true)` for this to work.
    pub const fn truncate(mut self, truncate: bool) -> Self {
        self.truncate = truncate;
        self
    }

    /// Sets the option to create a new file or simply open it if it already exists
    ///
    /// In order for the file to be created either `.write(true)` or `.append(true)` must be used.
    /// Calling `.create()` without `.write()` or `append()` will return an error on open
    pub const fn create(mut self, create: bool) -> Self {
        self.create = create;
        self
    }

    /// Sets the option to create a new file and failing if it already exists
    ///
    /// In order for the file to be created either `.write(true)` or `.append(true)` must be used.
    /// If true `.create()` and `.truncate()` are ignored
    pub const fn create_new(mut self, create_new: bool) -> Self {
        self.create_new = create_new;
        self
    }
}

#[derive(Debug, Clone)]
pub(crate) struct FileDetails {
    pub first_cluster: u32,
    pub data_length: u64,
    pub valid_data_length: u64, // number of valid bytes in the file (reads past valid_data_length should return zeros)
    pub attributes: FileAttributes,
    pub location: Location,
    pub flags: GeneralSecondaryFlags,
    pub secondary_count: u8,
}

#[cfg(feature = "defmt")]
impl defmt::Format for FileDetails {
    fn format(&self, f: defmt::Formatter) {
        defmt::write!(
            f,
            "FileDetails {{ first_cluster: {=u32}, data_length: {=u64}, valid_data_length: {=u64}, attributes: {}, location: {}, flags: {}, secondary_count: {=u8} }}",
            self.first_cluster,
            self.data_length,
            self.valid_data_length,
            self.attributes,
            self.location,
            self.flags,
            self.secondary_count,
        );
    }
}

/// The properties of a file: its length and its attributes.
#[derive(Debug)]
pub struct Metadata {
    pub(crate) details: FileDetails,
}

#[allow(async_fn_in_trait)]
pub(crate) trait Touched {
    fn insert(&mut self, touched: TouchedSector);

    fn flush<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>;

    fn sort(&mut self);
}

#[derive(Debug)]
pub(crate) struct FileDirty<const N: usize = DEFAULT_TOUCHED_SECTORS> {
    sectors: heapless::Vec<TouchedSector, N>,
    overflowed: bool,
    is_dir_entry_dirty: bool,
}

impl FileDirty {
    pub fn new() -> Self {
        Self {
            sectors: heapless::Vec::new(),
            overflowed: false,
            is_dir_entry_dirty: false,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum TouchedKind {
    Data,
    Fat,
    Bitmap,
    Dir,
    #[default]
    None,
}

impl TouchedKind {
    fn rank(&self) -> u8 {
        match self {
            Self::Data => 0,
            Self::Fat => 1,
            Self::Bitmap => 2,
            Self::Dir => 3,
            Self::None => 4,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct TouchedSector {
    kind: TouchedKind,
    sector: u32,
}

impl TouchedSector {
    pub fn new(kind: TouchedKind, sector: u32) -> Self {
        Self { kind, sector }
    }
}

impl<const NUM_SECTORS: usize> Touched for FileDirty<NUM_SECTORS> {
    fn insert(&mut self, touched: TouchedSector) {
        if self
            .sectors
            .iter()
            .find(|x| x.sector == touched.sector)
            .is_none()
            && self.sectors.push(touched).is_err()
        {
            self.overflowed = true;
        }
    }

    fn flush<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        if self.overflowed {
            fs.fat.flush(&mut fs.dev)?;
            fs.allocator.flush(&mut fs.dev)?;
            fs.data_blocks.flush(&mut fs.dev)?;
        } else {
            // make sure we save in the following order: Data, Bitmap, Fat, Dir
            self.sort();
            for item in &self.sectors {
                flush_touched_sector(fs, item)?;
            }
        }

        self.sectors.clear();
        self.overflowed = false;
        self.is_dir_entry_dirty = true;
        Ok(())
    }

    /// Sorts by kind, then by sector. An insertion sort over the few entries of the set uses a
    /// fixed stack without recursion.
    fn sort(&mut self) {
        let key = |x: &TouchedSector| (x.kind.rank(), x.sector);
        for end in 1..self.sectors.len() {
            let mut at = end;
            while at > 0 && key(&self.sectors[at - 1]) > key(&self.sectors[at]) {
                self.sectors.swap(at - 1, at);
                at -= 1;
            }
        }
    }
}

/// Write one touched sector from the cache that holds it to the block device.
fn flush_touched_sector<D, const SIZE: usize, const N: usize>(
    fs: &mut FileSystem<D, SIZE, N>,
    item: &TouchedSector,
) -> ExFatResult<(), D, SIZE>
where
    D: BlockDevice<SIZE>,
{
    match item.kind {
        TouchedKind::Bitmap => fs.allocator.flush_sector(&mut fs.dev, item.sector),
        TouchedKind::Fat => fs.fat.flush_sector(&mut fs.dev, item.sector),
        TouchedKind::Data | TouchedKind::Dir => {
            fs.data_blocks.flush_sector(&mut fs.dev, item.sector)
        }
        TouchedKind::None => Ok(()),
    }
}

// TODO: add created and modified timestamps here
impl Metadata {
    /// Size of the file in bytes
    pub fn len(&self) -> u64 {
        self.details.data_length
    }

    /// Returns true if the file contains zero bytes
    pub fn is_empty(&self) -> bool {
        self.details.data_length == 0
    }

    /// Returns true if the metadata is for a directory
    pub fn is_dir(&self) -> bool {
        self.details.attributes.contains(FileAttributes::Directory)
    }

    /// Returns true if the metadata is for a file (aka archive)
    pub fn is_file(&self) -> bool {
        self.details.attributes.contains(FileAttributes::Archive)
    }
}

/// Bytes left in the cluster the cursor is in.
///
/// Zero when the cursor is on a cluster boundary and past the start of the file:
/// the byte at that offset belongs to the next cluster, which the file may not own
/// yet. Callers read zero as "advance before writing".
fn remaining_in_cluster(cursor: u64, cluster_length: u32) -> u32 {
    let offset = (cursor % cluster_length as u64) as u32;
    if offset == 0 && cursor > 0 {
        0
    } else {
        cluster_length - offset
    }
}

/// How many clusters into the chain the cursor is, and how much of that cluster is
/// left. A cursor on a boundary belongs to the cluster it just filled.
fn position_in_chain(cursor: u64, cluster_length: u32) -> (u32, u32) {
    let remaining = remaining_in_cluster(cursor, cluster_length);
    let index = if remaining == 0 && cursor > 0 {
        (cursor / cluster_length as u64) as u32 - 1
    } else {
        (cursor / cluster_length as u64) as u32
    };
    (index, remaining)
}

/// An open file. Each operation takes the [`FileSystem`] that holds the file.
pub struct File {
    pub(crate) details: FileDetails,
    current_cluster: u32,
    remaining_bytes_in_cluster: u32,
    cursor: u64,
    open_options: OpenOptions,
    chain: StoredChain,
    touched: FileDirty<DEFAULT_TOUCHED_SECTORS>,
}

impl File {
    pub(crate) fn new(
        file_details: &FileDetails,
        cluster_id: u32,
        cluster_length: u32,
        open_options: &OpenOptions,
        chain: StoredChain,
    ) -> Self {
        let cursor = if open_options.append {
            file_details.valid_data_length
        } else {
            0
        };

        // A cursor sitting exactly on a cluster boundary is at the *start* of a
        // cluster the file does not own yet, not at the start of the one it is in.
        // Reporting a whole cluster free in that case means the first append
        // to a file whose length is a multiple of the cluster size writes over the
        // file's own last cluster instead of extending it — silently, and on every
        // file that happens to end on a boundary.
        let remaining_bytes_in_cluster = match &chain {
            StoredChain::Empty => 0,
            _ => remaining_in_cluster(cursor, cluster_length),
        };

        Self {
            details: file_details.clone(),
            current_cluster: cluster_id,
            remaining_bytes_in_cluster,
            cursor,
            open_options: open_options.clone(),
            chain,
            touched: FileDirty::new(),
        }
    }

    /// Gets the metadata about the file
    pub fn metadata(&self) -> Metadata {
        Metadata {
            details: self.details.clone(),
        }
    }

    /// Write the changed sectors and the directory entry of the file to the block device.
    pub fn flush<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        // check if we need to update the file directory entry
        if self.touched.is_dir_entry_dirty {
            self.write_dir_entry_set(fs)?;
        }

        self.touched.flush(fs)?;

        Ok(())
    }

    /// Rewrite the entry set of the file with the chain, the lengths and the flags
    /// that the file holds, and a new set checksum.
    fn write_dir_entry_set<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        let mut chain = DirectoryEntryChain::new_from_file_details(&self.details, &fs.fs);
        let mut counter = 0;
        let mut dir_set_writer = DirSetWriter::new(self.details.location);
        let mut file_dir: Option<RawDirEntry> = None;

        while let Some((dir_entry, _location)) = chain.next(fs)? {
            match counter {
                0 => {
                    // file dir
                    dir_set_writer.add_no_write::<SIZE>(dir_entry, true);
                    let mut raw = [0u8; RAW_ENTRY_LEN];
                    raw.copy_from_slice(dir_entry);
                    file_dir = Some(raw);
                }
                1 => {
                    // stream ext
                    let stream_ext = self.stream_extension(dir_entry);
                    dir_set_writer.add(fs, &mut self.touched, &stream_ext.serialize(), false)?;
                }
                _ => {
                    // file name
                    dir_set_writer.add_no_write::<SIZE>(dir_entry, false);
                }
            }
            counter += 1;
        }

        if let Some(file_dir) = file_dir {
            // writes the checksum
            dir_set_writer.finish(fs, &mut self.touched, &file_dir)?;
        }
        Ok(())
    }

    /// The stream extension entry `dir_entry`, with the first cluster, the lengths
    /// and the flags that the file holds.
    fn stream_extension(&self, dir_entry: &RawDirEntry) -> StreamExtensionDirEntry {
        let mut stream_ext: StreamExtensionDirEntry = dir_entry.into();
        stream_ext.first_cluster = match &self.chain {
            StoredChain::Empty => NO_CLUSTER_ID,
            StoredChain::Contiguous {
                first,
                cluster_count: _cluster_count,
            } => *first,
            StoredChain::Fat {
                first,
                last: _last,
                cluster_count: _cluster_count,
            } => *first,
        };
        stream_ext.data_length = self.details.data_length;
        stream_ext.valid_data_length = self.details.valid_data_length;
        stream_ext.general_secondary_flags = self.details.flags;
        stream_ext
    }

    /// Flush the file, and close it.
    pub fn close<D, const SIZE: usize, const N: usize>(
        mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        self.flush(fs)?;
        Ok(())
    }

    /// Read bytes from file into buf and return the number of bytes read
    ///
    /// Read begins at the cursor position and ends at the lesser of the buf or file length
    pub fn read<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        buf: &mut [u8],
    ) -> ExFatResult<Option<usize>, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        fs.mount()?;
        if !self.open_options.read {
            return Err(ExFatError::ReadNotEnabled);
        }

        // check for end of file
        if self.eof() {
            return Ok(None);
        }

        // Bytes past `valid_data_length` but inside `data_length` are allocated but
        // never written, and the format says they read as zeros. Subtracting
        // the cursor from `valid_data_length` unguarded, so on a file written by
        // anything that preallocates — Windows does — the subtraction goes negative
        // and, with overflow checks on, halts the board (SPH-LIB-EXFAT-005).
        let remainder_in_file = self.details.valid_data_length.saturating_sub(self.cursor);
        if remainder_in_file == 0 {
            let num_bytes = buf
                .len()
                .min((self.details.data_length - self.cursor) as usize);
            buf[..num_bytes].fill(0);
            self.move_file_cursor::<D, SIZE>(num_bytes)?;
            return Ok(Some(num_bytes));
        }

        self.next_cluster_if_required(fs)?;
        let cluster_id = self.current_cluster;
        let cluster_offset = self.get_cluster_offset(fs);
        let start_sector_id = fs.fs.get_heap_sector_id::<D, SIZE>(cluster_id)?;
        let sector_id = start_sector_id + cluster_offset / SIZE as u32;
        let sector_offset = cluster_offset as usize % SIZE;
        let remainder_in_sector = SIZE - sector_offset;

        // calculate max num bytes we can read
        let num_bytes = (remainder_in_sector as u64)
            .min(remainder_in_file)
            .min(buf.len() as u64) as usize;

        // read a single sector and copy the bytes into the user supplied buffer
        let slot = fs.data_blocks.read(sector_id, &mut fs.dev)?;
        buf[..num_bytes]
            .copy_from_slice(&slot.as_slice()[sector_offset..sector_offset + num_bytes]);

        // update file read cursor position
        self.move_file_cursor::<D, SIZE>(num_bytes)?;

        Ok(Some(num_bytes))
    }

    fn should_convert_to_fat_chain(&self, run: &AllocatedRun) -> bool {
        match &self.chain {
            StoredChain::Empty => false,
            StoredChain::Contiguous {
                first,
                cluster_count: len,
            } => {
                let no_fat_chain = self
                    .details
                    .flags
                    .contains(GeneralSecondaryFlags::NoFatChain);

                no_fat_chain && (first + len) != run.first_cluster
            }
            StoredChain::Fat {
                first: _first,
                last: _last,
                cluster_count: _len,
            } => false,
        }
    }

    /// The last cluster the file owns, or `None` if it owns none.
    fn last_cluster(&self) -> Option<u32> {
        match &self.chain {
            StoredChain::Empty => None,
            StoredChain::Contiguous {
                first,
                cluster_count,
            } => (*cluster_count > 0).then(|| first + cluster_count - 1),
            StoredChain::Fat { last, .. } => Some(*last),
        }
    }

    /// Clusters the file owns.
    fn cluster_count(&self) -> u32 {
        match &self.chain {
            StoredChain::Empty => 0,
            StoredChain::Contiguous { cluster_count, .. }
            | StoredChain::Fat { cluster_count, .. } => *cluster_count,
        }
    }

    fn update_chain<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        run: &AllocatedRun,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        if self.should_convert_to_fat_chain(run) {
            self.convert_file_to_fat_chain_if_required(fs)?;
        }

        let has_fat_chain = !self
            .details
            .flags
            .contains(GeneralSecondaryFlags::NoFatChain);

        if has_fat_chain {
            self.link_run(fs, run)?;
        }

        let old_chain = self.chain.clone();

        match old_chain {
            StoredChain::Empty => {
                self.chain = if has_fat_chain {
                    StoredChain::Fat {
                        first: run.first_cluster,
                        last: run.first_cluster + run.cluster_count - 1,
                        cluster_count: run.cluster_count,
                    }
                } else {
                    StoredChain::Contiguous {
                        first: run.first_cluster,
                        cluster_count: run.cluster_count,
                    }
                };
                self.details.first_cluster = run.first_cluster;
                self.current_cluster = run.first_cluster;
                self.remaining_bytes_in_cluster = fs.fs.cluster_length;
            }
            StoredChain::Contiguous {
                first,
                cluster_count,
            } => {
                if has_fat_chain {
                    self.chain = StoredChain::Fat {
                        first,
                        last: run.first_cluster + run.cluster_count - 1,
                        cluster_count: cluster_count + run.cluster_count,
                    };
                } else {
                    self.chain = StoredChain::Contiguous {
                        first,
                        cluster_count: cluster_count + run.cluster_count,
                    }
                }
            }
            StoredChain::Fat {
                first,
                last: _last,
                cluster_count,
            } => {
                self.chain = StoredChain::Fat {
                    first,
                    last: run.first_cluster + run.cluster_count - 1,
                    cluster_count: cluster_count + run.cluster_count,
                }
            }
        }
        Ok(())
    }

    /// Link the clusters of `run` in the FAT onto the end of the chain of the file,
    /// and terminate the chain at the last cluster of the run.
    fn link_run<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        run: &AllocatedRun,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        // Link from the last cluster the file owns, not from the one the cursor
        // happens to be in. Linking from `current_cluster` is correct only
        // the tail while the cursor is at the end of the file — an overwrite
        // that then extends links the new run onto the middle of the chain and
        // orphans everything after it.
        let mut cluster_id = self.last_cluster();
        for cluster_next in run.first_cluster..run.first_cluster + run.cluster_count {
            if let Some(previous) = cluster_id {
                fs.fat
                    .set(&mut fs.dev, &mut self.touched, previous, cluster_next)?;
            }
            cluster_id = Some(cluster_next);
        }
        // Terminate the chain. Linking each new cluster to the next and stopping there
        // then stops, leaving the last one's entry as whatever the FAT already
        // held — free, on a freshly formatted volume. Reading it back yields no
        // successor, so the next write past that cluster fails with
        // `EndOfFatChain` even though the file was extended correctly.
        //
        // Only files that fragment take this path, so a fresh card never shows
        // it — but a card in service fragments the moment reclaiming starts
        // deleting recordings (DEMO-REC-002), which is to say by the second flight.
        if let Some(last) = cluster_id {
            fs.fat
                .set(&mut fs.dev, &mut self.touched, last, END_OF_CHAIN)?;
        }
        Ok(())
    }

    /// Grow the file's allocation by `cluster_count` clusters.
    ///
    /// The allocator returns whatever contiguous run it can find, which on a
    /// fragmented volume is shorter than asked for, so this loops until the whole
    /// count is met — each short run converting the file to a FAT chain as it goes.
    fn allocate_clusters<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        cluster_count: u32,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        let mut remaining = cluster_count;

        while remaining > 0 {
            let run =
                fs.allocator
                    .allocate(&mut fs.dev, &mut self.touched, &self.chain, remaining)?;
            // A run of nothing would spin here forever rather than reporting that
            // the card is full.
            if run.cluster_count == 0 {
                return Err(ExFatError::DiskFull);
            }
            remaining -= run.cluster_count.min(remaining);
            self.update_chain(fs, &run)?;
        }

        Ok(())
    }

    fn next_cluster_if_required<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        if self.remaining_bytes_in_cluster == 0 {
            self.current_cluster = self.next_cursor_id(fs)?;
            self.remaining_bytes_in_cluster = fs.fs.cluster_length;
        }

        Ok(())
    }

    /// Writes all bytes from buf into the file from the file cursor position
    ///
    /// This function will automatically increase the length of the file if necessary
    pub fn write<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        buf: &[u8],
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        if buf.is_empty() {
            return Ok(());
        }

        fs.mount()?;
        if !self.open_options.write {
            return Err(ExFatError::WriteNotEnabled);
        }

        // Allocate against what the file owns and where the cursor is, not against
        // its length. Measuring the space left in "the current cluster"
        // from the file's length, which is a different cluster whenever the cursor
        // is not at the end, and assumes that cluster exists even when the file has
        // no clusters at all — so the first write to an empty file is one cluster
        // short of what it needs whenever it spans a cluster boundary, and the
        // write fails part way through with `EndOfFatChain` having already
        // allocated. It is the whole of the fragmented-growth failure: nothing to
        // do with fragmentation, only with a file that starts empty.
        let end = self.cursor.saturating_add(buf.len() as u64);
        let clusters_needed = end.div_ceil(fs.fs.cluster_length as u64);
        if clusters_needed > u32::MAX as u64 {
            return Err(ExFatError::DiskFull);
        }
        let owned = self.cluster_count();
        if clusters_needed as u32 > owned {
            self.allocate_clusters(fs, clusters_needed as u32 - owned)?;
        }

        // write the first sector (could be partially full)
        self.next_cluster_if_required(fs)?;
        let len = self.write_partial_sector(fs, buf)?;

        // if there are still more bytes to write
        if len < buf.len() {
            let start_index = len;
            let mut aligned = Aligned([0u8; SIZE]);
            let (blocks, remainder) = buf[start_index..].as_chunks::<SIZE>();

            // write full sectors
            for block in blocks {
                aligned.copy_from_slice(block);
                self.next_cluster_if_required(fs)?;
                let sector_id = self.get_current_sector_id(fs)?;
                fs.data_blocks.write(&mut fs.dev, sector_id, &aligned)?;
                self.move_file_cursor::<D, SIZE>(block.len())?;
                self.extend_to_cursor();
            }

            // write the last sector (could be partially full)
            //
            // The cluster advance is not optional here. Advancing only before
            // each whole sector and before the first partial one, but not before
            // the last — so a write whose tail crosses a cluster boundary computes
            // the tail's sector from the cluster it has just left, and lands it at
            // that cluster's start instead. Both the bytes that should have been
            // written and the bytes that were already there are lost, silently, and
            // it happens on any write whose length is not a whole number of
            // sectors.
            //
            // Only when there is a tail: a write that ends exactly on a cluster
            // boundary has nothing left to place, and advancing would ask for a
            // cluster the file has no reason to own yet.
            if !remainder.is_empty() {
                self.next_cluster_if_required(fs)?;
                let _len = self.write_partial_sector(fs, remainder)?;
            }
        }

        Ok(())
    }

    fn set_current_cluster(&mut self, cluster_id: u32, remaining_bytes_in_cluster: u32) {
        self.current_cluster = cluster_id;
        self.remaining_bytes_in_cluster = remaining_bytes_in_cluster;
    }

    /// Seek to an offset, in bytes, in the file
    pub fn seek<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        cursor: u64,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        fs.mount()?;
        if cursor > self.details.valid_data_length {
            return Err(ExFatError::SeekOutOfRange);
        }

        self.cursor = cursor;
        // A cursor on a cluster boundary is at the end of the cluster it just
        // filled, not at the start of one the file may not own. Indexing
        // one cluster past the end of the chain in that case, and for a contiguous
        // file it does so without noticing.
        let (num_clusters, remaining) = position_in_chain(cursor, fs.fs.cluster_length);
        match self.chain {
            StoredChain::Empty => self.current_cluster = self.details.first_cluster,
            StoredChain::Contiguous {
                first,
                cluster_count,
            } => {
                if num_clusters >= cluster_count {
                    return Err(ExFatError::SeekOutOfRange);
                }
                self.set_current_cluster(first + num_clusters, remaining)
            }
            StoredChain::Fat {
                first,
                last: _last,
                cluster_count: _cluster_count,
            } => {
                let mut cluster_id = first;
                for _ in 0..num_clusters {
                    match fs.fat.next_cluster_in_fat_chain(cluster_id, &mut fs.dev)? {
                        Some(cluster_id_next) => cluster_id = cluster_id_next,
                        None => return Err(ExFatError::EndOfFatChain),
                    }
                }

                self.set_current_cluster(cluster_id, remaining);
            }
        }

        Ok(())
    }

    /// Extend the recorded length to reach the cursor, if the cursor has passed it.
    ///
    /// Called after each piece of a write lands rather than once before any of it
    /// does. Setting the length to what the whole write *will* reach and then
    /// starts writing; a write that fails part way — a card pulled mid-transfer,
    /// which is a normal event (SPH-LIB-EXFAT-004) — then leaves a directory entry claiming
    /// bytes that were never written, and reading the file back yields whatever the
    /// card held there.
    fn extend_to_cursor(&mut self) {
        if self.cursor > self.details.valid_data_length {
            self.details.valid_data_length = self.cursor;
            self.details.data_length = self.cursor.max(self.details.data_length);
            self.touched.is_dir_entry_dirty = true;
        }
    }

    fn get_current_sector_id<D, const SIZE: usize, const N: usize>(
        &self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<u32, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        let cluster_offset_bytes = self.cursor % fs.fs.cluster_length as u64;
        let start_sector_id = fs.fs.get_heap_sector_id::<D, SIZE>(self.current_cluster)?;
        let sector_id = start_sector_id + cluster_offset_bytes as u32 / SIZE as u32;
        Ok(sector_id)
    }

    /// helps to convert a file that had no_fat_chain to one with a fat chain
    fn convert_file_to_fat_chain_if_required<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        if !self
            .details
            .flags
            .contains(GeneralSecondaryFlags::NoFatChain)
        {
            return Ok(());
        }

        // unset the no_fat_chain flag
        self.details
            .flags
            .set(GeneralSecondaryFlags::NoFatChain, false);
        self.touched.is_dir_entry_dirty = true;

        // Every cluster the file owns, not just the ones up to the cursor.
        // Stopping at `current_cluster` means converting a file whose cursor
        // is not at its end writes a FAT chain that describes less of the file
        // than the directory entry claims, and the tail is read as whatever the
        // FAT already said.
        if let StoredChain::Contiguous {
            first,
            cluster_count,
        } = self.chain
        {
            for cluster_id in first..first + cluster_count.saturating_sub(1) {
                fs.fat
                    .set(&mut fs.dev, &mut self.touched, cluster_id, cluster_id + 1)?;
            }
        }

        Ok(())
    }

    fn write_partial_sector<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
        buf: &[u8],
    ) -> ExFatResult<usize, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        if buf.is_empty() {
            return Ok(0);
        }

        let start_index = (self.cursor % SIZE as u64) as usize;
        let end_index = SIZE.min(start_index + buf.len());
        let sector_id = self.get_current_sector_id(fs)?;

        // for the first block, if the write does not start on a block boundary
        // we need to read the existing sector and add in the bit we want to write
        // for max efficiency the user should write in block size chunks
        if start_index > 0 || end_index < SIZE {
            let slot = fs.data_blocks.read_mut(sector_id, &mut fs.dev)?;
            let len = end_index - start_index;
            slot.as_mut_slice()[start_index..end_index].copy_from_slice(&buf[..len]);
            self.touched
                .insert(TouchedSector::new(TouchedKind::Data, sector_id));
            self.move_file_cursor::<D, SIZE>(len)?;
            self.extend_to_cursor();
            return Ok(len);
        }

        Ok(0)
    }

    fn get_cluster_offset<D, const SIZE: usize, const N: usize>(
        &self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> u32
    where
        D: BlockDevice<SIZE>,
    {
        (self.cursor % fs.fs.cluster_length as u64) as u32
    }

    // end of file
    fn eof(&self) -> bool {
        self.cursor >= self.details.data_length
    }

    fn move_file_cursor<D, const SIZE: usize>(
        &mut self,
        num_bytes: usize,
    ) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        self.cursor += num_bytes as u64;
        // Saturating: the two counters are kept in step by the callers, and a state
        // that has fallen out of step is not worth halting the firmware over
        // (SPH-LIB-EXFAT-005) — the next cluster advance re-derives it.
        self.remaining_bytes_in_cluster = self
            .remaining_bytes_in_cluster
            .saturating_sub(num_bytes as u32);
        Ok(())
    }

    fn next_cursor_id<D, const SIZE: usize, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<u32, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        match self.chain {
            StoredChain::Empty => Err(ExFatError::EndOfFatChain),
            StoredChain::Contiguous {
                first,
                cluster_count,
            } => {
                let cursor_id = self.current_cluster + 1;
                if (first..first + cluster_count).contains(&cursor_id) {
                    Ok(cursor_id)
                } else {
                    Err(ExFatError::EndOfFatChain)
                }
            }
            StoredChain::Fat {
                first: _first,
                last: _last,
                cluster_count: _len,
            } => {
                match fs
                    .fat
                    .next_cluster_in_fat_chain(self.current_cluster, &mut fs.dev)?
                {
                    Some(cluster_id) => Ok(cluster_id),
                    None => Err(ExFatError::EndOfFatChain),
                }
            }
        }
    }
}

#[allow(unused)]
#[cfg(test)]
mod tests;
