// @relation(SPH-LIB-EXFAT-005, scope=file)
// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.
//! Volume mount and the cluster-to-sector arithmetic every read and write goes
//! through.
//!
//! A cluster id that escapes its bounds here steers a transfer off the volume, so
//! the conversion is checked rather than assumed.
//!

use aligned::Aligned;

use super::{
    BlockDevice,
    allocation::{AllocationBitmap, Allocator, StoredChain},
    boot_sector::BootSector,
    directory::{DirectoryIterator, ExactNameFilter, directory_list, get_leaf_file_entry},
    directory_entry::{
        AllocationBitmapDirEntry, DirSetWriter, DirectoryEntryChain, EntryType, FileAttributes,
        FileDirEntry, FileNameDirEntry, GeneralSecondaryFlags, Location, RAW_ENTRY_LEN,
        RawDirEntry, StreamExtensionDirEntry, UpcaseTableDirEntry, VolumeLabelDirEntry,
        is_end_of_directory,
    },
    error::ExFatError,
    fat::Fat,
    file::{
        File, FileDetails, FileDirty, NO_CLUSTER_ID, OpenOptions, Touched, TouchedKind,
        TouchedSector,
    },
    slot_cache::SlotCache,
    upcase_table::UpcaseTable,
    utils::{Utf16Chunks, calc_dir_entry_set_len, encode_utf16_upcase_and_hash, split_path},
};

/// The result of a file system operation on the block device `D` with sectors of `SIZE` bytes.
pub type ExFatResult<T, D, const SIZE: usize> =
    core::result::Result<T, ExFatError<<D as BlockDevice<SIZE>>::Error>>;

#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Debug, Clone)]
pub(crate) struct FileSystemDetails {
    /// volume-relative sector offset of the cluster heap
    pub cluster_heap_offset: u32,

    /// volume-relative sector offset of the first FAT
    pub fat_offset: u32,

    /// number of sectors per cluster (64 is normal for an SD card of 8GB - that equates to 32KB per cluster)
    pub sectors_per_cluster: u32,

    /// number of bytes in a cluster
    pub cluster_length: u32,

    /// first cluster of root directory
    pub first_cluster_of_root_dir: u32,

    /// number of clusters in the cluster heap
    ///
    /// Every cluster id read off the card is checked against it
    /// before it is turned into a sector: without an upper bound a corrupt chain,
    /// a corrupt directory entry, or the unused tail of the allocation bitmap
    /// steers a read — or a write — past the end of the volume (SPH-LIB-EXFAT-005).
    pub cluster_count: u32,

    /// length, in sectors, of one FAT
    pub fat_length: u32,
}

/// Lowest cluster index that exists in the heap; 0 and 1 are the FAT's reserved
/// entries.
pub(crate) const FIRST_CLUSTER: u32 = 2;

impl FileSystemDetails {
    pub(crate) const fn empty() -> Self {
        Self {
            cluster_heap_offset: 0,
            fat_offset: 0,
            sectors_per_cluster: 64,
            cluster_length: 32768,
            first_cluster_of_root_dir: 0,
            cluster_count: 0,
            fat_length: 0,
        }
    }

    pub(crate) fn new(boot_sector: &BootSector) -> Self {
        let cluster_length = boot_sector.bytes_per_sector as u32 * boot_sector.sectors_per_cluster;
        Self {
            cluster_heap_offset: boot_sector.cluster_heap_offset,
            sectors_per_cluster: boot_sector.sectors_per_cluster,
            cluster_length,
            fat_offset: boot_sector.fat_offset,
            first_cluster_of_root_dir: boot_sector.first_cluster_of_root_dir,
            cluster_count: boot_sector.cluster_count,
            fat_length: boot_sector.fat_length,
        }
    }

    /// Whether a cluster id names a cluster that exists in this heap.
    pub(crate) fn is_valid_cluster(&self, cluster_id: u32) -> bool {
        cluster_id >= FIRST_CLUSTER && (cluster_id - FIRST_CLUSTER) < self.cluster_count
    }

    pub(crate) fn get_heap_sector_id<D, const SIZE: usize>(
        &self,
        cluster_id: u32,
    ) -> ExFatResult<u32, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        // Both ends. Rejecting only ids below the heap lets any id at or past its
        // end — which is what a corrupt chain, a truncated directory entry, and the
        // padding bits at the tail of the allocation bitmap all produce — become a
        // sector somewhere off the volume, and then be read or written (SPH-LIB-EXFAT-005).
        if !self.is_valid_cluster(cluster_id) {
            return Err(ExFatError::InvalidClusterId(cluster_id));
        }

        let sector_id =
            self.cluster_heap_offset + (cluster_id - FIRST_CLUSTER) * self.sectors_per_cluster;
        Ok(sector_id)
    }
}

/// An exFAT file system on the block device `D`, with sectors of `SIZE` bytes and a sector cache of
/// `N` slots.
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Debug)]
pub struct FileSystem<D, const SIZE: usize, const N: usize>
where
    D: BlockDevice<SIZE>,
{
    pub(crate) dev: D,
    pub(crate) is_mounted: bool,
    pub(crate) fs: FileSystemDetails,
    pub(crate) upcase_table: UpcaseTable,
    pub(crate) allocator: Allocator<D, SIZE, N>,
    pub(crate) fat: Fat<D, SIZE, N>,
    pub(crate) data_blocks: SlotCache<D, SIZE, N>,
}

/// What a new entry set says about the file or the directory that it names.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EntryContent {
    /// The first cluster of the file or the directory that the entry points to.
    pub first_cluster: u32,
    /// The attributes of the file entry.
    pub file_attributes: FileAttributes,
    /// The flags of the stream extension entry.
    pub stream_ext_flags: GeneralSecondaryFlags,
    /// The number of bytes of valid data.
    pub valid_data_length: u64,
    /// The number of bytes that the allocation holds.
    pub data_length: u64,
}

pub(crate) struct FileSystemMetadata<const SIZE: usize> {
    details: FileSystemDetails,
    upcase_table: UpcaseTable,
    alloc_bitmap: AllocationBitmap<SIZE>,
}

impl<D, const SIZE: usize, const N: usize> FileSystem<D, SIZE, N>
where
    D: BlockDevice<SIZE>,
{
    /// Make an unmounted file system on `io`. The first operation mounts it.
    pub fn new(io: D) -> Self {
        let fs = FileSystemDetails::empty();
        let upcase_table = UpcaseTable::empty();
        let fat = Fat::new();
        let allocator = Allocator::new();
        let data_blocks: SlotCache<D, SIZE, N> = SlotCache::new();

        Self {
            dev: io,
            fs,
            upcase_table,
            is_mounted: false,
            fat,
            allocator,
            data_blocks,
        }
    }

    /// Give back the block device.
    pub fn into_inner(self) -> D {
        self.dev
    }
}

impl<D, const SIZE: usize, const N: usize> FileSystem<D, SIZE, N>
where
    D: BlockDevice<SIZE>,
{
    /// Calling this is optional as the file system will be automatically mounted upon first use if it is not already mounted
    /// Reads the boot sector using the block device and initializes the file system returning an instance of it
    pub fn mount(&mut self) -> ExFatResult<(), D, SIZE> {
        if self.is_mounted {
            return Ok(());
        }

        let FileSystemMetadata {
            details,
            upcase_table,
            alloc_bitmap,
        } = read_file_system_metadata(&mut self.dev)?;
        self.fat.configure(details.fat_offset, details.fat_length);
        self.fat.set_cluster_count(details.cluster_count);
        self.allocator.bitmap.first_sector =
            details.get_heap_sector_id::<D, SIZE>(alloc_bitmap.first_cluster)?;
        self.allocator.bitmap.num_sectors = alloc_bitmap.num_sectors;
        self.allocator.bitmap.cluster_count = details.cluster_count;

        // The bitmap has to describe every cluster the boot sector claims, or the
        // allocator reads a bit that is not there and treats whatever it finds as
        // free space.
        let described = (alloc_bitmap.num_sectors as u64).saturating_mul(SIZE as u64 * 8);
        if described < details.cluster_count as u64 {
            return Err(ExFatError::InvalidFileSystem {
                reason: "allocation bitmap is too short for the cluster count",
            });
        }

        self.fs = details;
        self.upcase_table = upcase_table;
        self.is_mounted = true;
        Ok(())
    }

    /// Open the file at `path` with `options`, and mount the volume first if it is not mounted.
    pub fn open(&mut self, path: &str, options: OpenOptions) -> ExFatResult<File, D, SIZE> {
        self.mount()?;

        // attempt to get the file details
        let file_details = self.find_file_or_directory(path, Some(FileAttributes::Archive));

        // get file details or create if required
        let file_details = match file_details {
            Ok(mut file_details) => {
                if options.create_new {
                    return Err(ExFatError::AlreadyExists);
                }

                if options.truncate {
                    self.truncate_file(&mut file_details, 0)?;
                }

                file_details
            }
            Err(ExFatError::FileNotFound) => {
                if options.create || options.create_new {
                    self.create_file(path)?
                } else {
                    return Err(ExFatError::FileNotFound);
                }
            }
            Err(e) => return Err(e),
        };

        let chain = self.get_stored_chain(&file_details)?;
        let cluster_id = if options.append {
            match &chain {
                StoredChain::Empty => file_details.first_cluster,
                StoredChain::Contiguous {
                    first,
                    cluster_count,
                } => first + cluster_count - 1,
                StoredChain::Fat {
                    first: _first,
                    last,
                    cluster_count: _cluster_count,
                } => *last,
            }
        } else {
            file_details.first_cluster
        };

        Ok(File::new(
            &file_details,
            cluster_id,
            self.fs.cluster_length,
            &options,
            chain,
        ))
    }

    /// Returns true if the file or directory exists
    ///
    /// Symbolic link following is not supported
    pub fn exists(&mut self, path: &str) -> ExFatResult<bool, D, SIZE> {
        self.mount()?;

        match self.find_file_or_directory(path, None) {
            Ok(_file) => Ok(true),
            Err(ExFatError::FileNotFound) => Ok(false),
            Err(ExFatError::DirectoryNotFound) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Returns an iterator over the entries in a directory
    ///
    /// Supports nested paths
    pub fn read_dir(&mut self, path: &str) -> ExFatResult<DirectoryIterator<SIZE>, D, SIZE> {
        self.mount()?;
        directory_list(self, path)
    }

    /// Deletes a file
    ///
    /// Returns an error if the file does not exist or something else failed
    pub fn remove_file(&mut self, path: &str) -> ExFatResult<(), D, SIZE> {
        self.mount()?;
        let file_details = self.find_file_inner(path, Some(FileAttributes::Archive))?;
        self.delete_inner(&file_details)?;
        Ok(())
    }

    /// Creates a directory recursively
    ///
    /// The dir path can be nested
    pub fn create_directory(&mut self, path: &str) -> ExFatResult<(), D, SIZE> {
        self.mount()?;
        let mut touched = FileDirty::new();

        // find directory or recursively create it if it does not already exist
        let _cluster_id = self.get_or_create_directory(&mut touched, path)?;

        touched.flush(self)?;
        Ok(())
    }

    /// Rename a file or folder (also know as `move`)
    ///
    /// The from_path is the old file or directory path (including all sub directories)
    /// The to_path is the new file or directory path (including all sub directories)
    /// If the file or directory changes parent directories then this is considered to be a file move, otherwise a rename
    /// If the to_path contains directories that don't yet exist they will be created.
    pub fn rename(&mut self, from_path: &str, to_path: &str) -> ExFatResult<(), D, SIZE> {
        self.mount()?;
        // in exFAT a directory cannot have a directory and file with the same name in it so no need to filter here
        let file_details = self.find_file_inner(from_path, None)?;
        let mut touched = FileDirty::new();

        // A destination that already exists is replaced, as every rename anywhere
        // else does. Writing the new entry set regardless would leave two sets
        // claiming the same name — and a reader that finds the stale one first
        // reads the clusters of a file that no longer exists. Write-new-then-rename
        // is the ordinary way to make a configuration update atomic, so the
        // destination existing is the normal case, not the exceptional one.
        match self.find_file_inner(to_path, None) {
            Ok(existing) => self.delete_inner(&existing)?,
            Err(ExFatError::FileNotFound) | Err(ExFatError::DirectoryNotFound) => {}
            Err(e) => return Err(e),
        }

        // Free the old entry set the way deleting one does: mark each entry not in
        // use. Writing thirty-two zero bytes over each is not "free"
        // — an all-zero entry is the end-of-directory marker, so every file after
        // the renamed one in that directory becomes invisible to any reader,
        // including this one. Its space is then handed out again on the next
        // create, over the top of files that are still there.
        self.free_dir_entry_set(&mut touched, &file_details)?;

        let (dir_path, file_or_dir_name) = split_path(to_path);

        // find directory or recursively create it if it does not already exist
        let directory_cluster_id = self.get_or_create_directory(&mut touched, dir_path)?;

        self.create_file_dir_entry_at(
            &mut touched,
            file_or_dir_name,
            directory_cluster_id,
            EntryContent {
                first_cluster: file_details.first_cluster,
                file_attributes: file_details.attributes,
                stream_ext_flags: file_details.flags,
                valid_data_length: file_details.valid_data_length,
                data_length: file_details.data_length,
            },
        )?;

        touched.flush(self)?;

        Ok(())
    }

    /// Removes an empty directory
    ///
    /// Will return an error if the directory does not exist or is not empty
    pub fn remove_dir(&mut self, path: &str) -> ExFatResult<(), D, SIZE> {
        self.mount()?;
        let file_details = self.find_file_inner(path, Some(FileAttributes::Directory))?;
        self.delete_inner(&file_details)?;
        Ok(())
    }

    /// Writes the entire contents to a file.
    ///
    /// The file will be overwritten if it already exists.
    /// This function will create any directories in the path that do not already exist.
    /// Relative paths are not supported.
    pub fn write(&mut self, path: &str, contents: impl AsRef<[u8]>) -> ExFatResult<(), D, SIZE> {
        self.mount()?;
        let options = OpenOptions::new().create(true).truncate(true).write(true);
        let mut file = self.open(path, options)?;
        file.write(self, contents.as_ref())?;
        file.close(self)?;
        Ok(())
    }

    pub(crate) fn get_stored_chain(
        &mut self,
        file_details: &FileDetails,
    ) -> ExFatResult<StoredChain, D, SIZE> {
        let no_fat_chain = file_details
            .flags
            .contains(GeneralSecondaryFlags::NoFatChain);
        let cluster_count = file_details
            .data_length
            .div_ceil(self.fs.cluster_length as u64) as u32;
        let is_empty = file_details.first_cluster == NO_CLUSTER_ID;

        let chain = if is_empty {
            StoredChain::Empty
        } else if no_fat_chain {
            // The run must lie inside the heap. Each user of a contiguous chain adds its first
            // cluster and its length, so a run that a forged entry steers past the end of the
            // cluster ids would otherwise overflow there (SPH-LIB-EXFAT-005).
            let last = file_details
                .first_cluster
                .checked_add(cluster_count.saturating_sub(1))
                .filter(|last| self.fs.is_valid_cluster(*last));
            if !self.fs.is_valid_cluster(file_details.first_cluster) || last.is_none() {
                return Err(ExFatError::InvalidClusterId(file_details.first_cluster));
            }
            StoredChain::Contiguous {
                first: file_details.first_cluster,
                cluster_count,
            }
        } else {
            let last = self.get_last_cluster_id(file_details.data_length, file_details)?;
            StoredChain::Fat {
                first: file_details.first_cluster,
                last,
                cluster_count,
            }
        };

        Ok(chain)
    }

    pub(crate) fn find_file_or_directory(
        &mut self,
        path: &str,
        file_attributes: Option<FileAttributes>,
    ) -> ExFatResult<FileDetails, D, SIZE> {
        let file_details = self.find_file_inner(path, file_attributes)?;
        Ok(file_details)
    }

    // TODO: figure out visibility (pub or private)
    pub(crate) fn find_file_inner(
        &mut self,
        path: &str,
        file_attributes: Option<FileAttributes>,
    ) -> ExFatResult<FileDetails, D, SIZE> {
        match get_leaf_file_entry(self, path, file_attributes)? {
            Some(file_details) => Ok(file_details),
            None => Err(ExFatError::FileNotFound),
        }
    }

    /// Sets a file to length specified and allocates or frees up all the clusters linked to the file
    /// If length is set to zero then only the first cluster in the file will be allocated.
    pub(crate) fn truncate_file(
        &mut self,
        file_details: &mut FileDetails,
        length: u64,
    ) -> ExFatResult<(), D, SIZE> {
        // TODO: support length greater than 0 for preallocated files
        if length > 0 {
            return Err(ExFatError::Unsupported {
                operation: "truncate to a non-zero length",
            });
        }
        let mut touched = FileDirty::new();

        // The chain has to be read from the lengths the file still has. Zeroing
        // sets them to zero first and only then asks what the file owns, so for a
        // contiguous file — which is most of them — it computes a chain of zero
        // clusters and frees nothing at all. Every truncating open then leaks the
        // whole file, and a configuration file rewritten in place eats the card one
        // copy at a time.
        let chain = self.get_stored_chain(file_details)?;
        self.allocator
            .free(&mut self.dev, &mut touched, &mut self.fat, &chain)?;

        // A file of no bytes owns no first cluster: the format requires it, and
        // leaving the old one in place points the entry at a cluster that is now
        // free for anything else to take. It is contiguous again by virtue of being
        // empty.
        file_details.data_length = length;
        file_details.valid_data_length = file_details.valid_data_length.min(length);
        file_details.first_cluster = NO_CLUSTER_ID;
        file_details.flags.insert(GeneralSecondaryFlags::NoFatChain);

        let mut chain = DirectoryEntryChain::new_from_file_details(file_details, &self.fs);
        let mut count = 0;
        let mut dir_set_writer = DirSetWriter::new(file_details.location);
        let mut file_dir: Option<RawDirEntry> = None;

        while let Some((dir_entry, _location)) = chain.next(self)? {
            match count {
                0 => {
                    // file dir
                    dir_set_writer.add_no_write::<SIZE>(dir_entry, true);
                    let mut raw = [0u8; RAW_ENTRY_LEN];
                    raw.copy_from_slice(dir_entry);
                    file_dir = Some(raw);
                }
                1 => {
                    // stream ext
                    let mut stream_ext: StreamExtensionDirEntry = dir_entry.into();
                    stream_ext.data_length = file_details.data_length;
                    stream_ext.valid_data_length = file_details.valid_data_length;
                    stream_ext.first_cluster = file_details.first_cluster;
                    stream_ext.general_secondary_flags = file_details.flags;
                    dir_set_writer.add(self, &mut touched, &stream_ext.serialize(), false)?;
                }
                _ => {
                    // file name
                    dir_set_writer.add_no_write::<SIZE>(dir_entry, false);
                }
            }

            count += 1;
        }

        if let Some(file_dir) = file_dir {
            dir_set_writer.finish(self, &mut touched, &file_dir)?;
        }

        touched.flush(self)?;

        Ok(())
    }

    pub(crate) fn create_file(&mut self, path: &str) -> ExFatResult<FileDetails, D, SIZE> {
        let (dir_path, file_or_dir_name) = split_path(path);
        let mut touched = FileDirty::new();

        // find directory or recursively create it if it does not already exist
        let directory_cluster_id = self.get_or_create_directory(&mut touched, dir_path)?;
        let content = EntryContent {
            first_cluster: NO_CLUSTER_ID, // sentinel value for no allocation
            file_attributes: FileAttributes::Archive,
            stream_ext_flags: GeneralSecondaryFlags::AllocationPossible
                | GeneralSecondaryFlags::NoFatChain,
            valid_data_length: 0,
            data_length: 0,
        };
        let file_details = self.create_file_dir_entry_at(
            &mut touched,
            file_or_dir_name,
            directory_cluster_id,
            content,
        )?;

        touched.flush(self)?;

        Ok(file_details)
    }

    pub(crate) fn get_or_create_directory(
        &mut self,
        touched: &mut impl Touched,
        path: &str,
    ) -> ExFatResult<u32, D, SIZE> {
        let mut names = path_to_iter(path).peekable();
        let mut cluster_id = self.fs.first_cluster_of_root_dir;

        while let Some(dir_name) = names.next() {
            let is_last = names.peek().is_none();

            let filter = ExactNameFilter::new(
                dir_name,
                &self.upcase_table,
                Some(FileAttributes::Directory),
            );
            let mut entries = DirectoryEntryChain::new(cluster_id, &self.fs);
            let file_details = entries.next_file_entry(self, &filter)?;

            match file_details {
                Some(file_details) => {
                    // directory already exists
                    cluster_id = file_details.first_cluster;
                }
                None => {
                    // directory does not exist, create it
                    let run = self.allocator.find_free_clusters(&mut self.dev, 1)?;
                    self.allocator
                        .mark_allocated(&mut self.dev, touched, &run, true)?;

                    let content = EntryContent {
                        first_cluster: run.first_cluster,
                        file_attributes: FileAttributes::Directory,
                        stream_ext_flags: GeneralSecondaryFlags::AllocationPossible
                            | GeneralSecondaryFlags::NoFatChain,
                        valid_data_length: self.fs.cluster_length as u64,
                        data_length: self.fs.cluster_length as u64,
                    };
                    self.create_file_dir_entry_at(touched, dir_name, cluster_id, content)?;

                    cluster_id = run.first_cluster;
                }
            }

            if is_last {
                return Ok(cluster_id);
            }
        }

        // return the root directory cluster
        Ok(cluster_id)
    }

    // assume that the file dir entry does NOT already exist
    // TODO: this is a fairly dangerous assumption, try to enforce it without redundant checks
    // assume that name is valid
    pub(crate) fn create_file_dir_entry_at(
        &mut self,
        touched: &mut impl Touched,
        name: &str,
        directory_cluster_id: u32,
        content: EntryContent,
    ) -> ExFatResult<FileDetails, D, SIZE> {
        let EntryContent {
            first_cluster,
            file_attributes,
            stream_ext_flags,
            valid_data_length,
            data_length,
        } = content;
        let (name_hash, file_name_char_count) =
            encode_utf16_upcase_and_hash(name, &self.upcase_table);
        let dir_entry_set_len = calc_dir_entry_set_len(file_name_char_count);
        let location = self.find_empty_dir_entry_set(directory_cluster_id, dir_entry_set_len)?;
        let location_copy = location;
        let secondary_count = dir_entry_set_len as u8 - 1;

        let mut dir_set_writer = DirSetWriter::new(location);

        // write file directory entry set
        let file = FileDirEntry {
            secondary_count,
            set_checksum: 0,
            file_attributes,
            create_timestamp: 0,
            last_modified_timestamp: 0,
            last_accessed_timestamp: 0,
            create_10ms_increment: 0,
            last_modified_10ms_increment: 0,
            create_utc_offset: 0,
            last_modified_utc_offset: 0,
            last_accessed_utc_offset: 0,
        };
        let file_dir = file.serialize();
        dir_set_writer.add(self, touched, &file_dir, true)?;

        // write stream extension directory entry
        let stream_ext = StreamExtensionDirEntry {
            general_secondary_flags: stream_ext_flags,
            name_length: file_name_char_count as u8,
            name_hash,
            valid_data_length,
            first_cluster,
            data_length,
        };
        dir_set_writer.add(self, touched, &stream_ext.serialize(), false)?;
        self.write_file_name_entries(&mut dir_set_writer, touched, name)?;
        dir_set_writer.finish(self, touched, &file_dir)?;

        let file_details = FileDetails {
            attributes: file_attributes,
            data_length,
            valid_data_length,
            first_cluster,
            flags: stream_ext_flags,
            location: location_copy,
            secondary_count,
        };

        Ok(file_details)
    }

    /// Write the file name entries of `name` through `dir_set_writer`, 15 UTF-16
    /// units in each entry.
    fn write_file_name_entries(
        &mut self,
        dir_set_writer: &mut DirSetWriter,
        touched: &mut impl Touched,
        name: &str,
    ) -> ExFatResult<(), D, SIZE> {
        let mut chunk_iter = Utf16Chunks::new(name);
        loop {
            let mut file_name = FileNameDirEntry {
                general_secondary_flags: GeneralSecondaryFlags::empty(),
                file_name: [0u16; 15],
            };
            if let Some(_len) = chunk_iter.next_chunk(&mut file_name.file_name) {
                dir_set_writer.add(self, touched, &file_name.serialize(), false)?;
            } else {
                break;
            }
        }
        Ok(())
    }

    /// Geometry of the mounted volume: bytes per cluster, and the first cluster of
    /// the root directory.
    ///
    /// A recorder records the geometry it is actually writing
    /// into (REC-006) — a card formatted elsewhere has a different one, so
    /// reporting the layout this firmware *would* have chosen would be a guess
    /// presented as fact. Meaningless before a successful mount.
    pub fn geometry(&self) -> (u32, u32) {
        (self.fs.cluster_length, self.fs.first_cluster_of_root_dir)
    }

    /// The underlying block device, while mounted.
    ///
    /// For tests that drive a device into failure with a
    /// filesystem live on top of it (SPH-LIB-EXFAT-005). Not used by the firmware.
    pub fn dev_mut(&mut self) -> &mut D {
        &mut self.dev
    }

    /// Stop the use of the volume, and give back the block device.
    pub fn unmount(self) -> D {
        self.dev
    }

    #[inline(always)]
    fn mark_dir_entry_free(dir_entry: &mut [u8; RAW_ENTRY_LEN]) {
        dir_entry[0] = 0x01;
    }

    /// The last cluster a file of `data_length` bytes occupies.
    ///
    /// Dividing the length by the cluster size and
    /// steps one fewer than the quotient, which is the wrong cluster for every file
    /// whose length is not an exact multiple — and for a file shorter than one
    /// cluster the quotient is zero, so `num_clusters - 1` underflows and, with
    /// overflow checks on, halts the board. Both are reached by simply opening such
    /// a file: the result is the tail this file appends from, so getting it wrong
    /// links the next allocation onto the middle of the chain.
    fn get_last_cluster_id(
        &mut self,
        data_length: u64,
        file_details: &FileDetails,
    ) -> ExFatResult<u32, D, SIZE> {
        let cluster_index = data_length
            .div_ceil(self.fs.cluster_length as u64)
            .saturating_sub(1);

        if file_details
            .flags
            .contains(GeneralSecondaryFlags::NoFatChain)
        {
            let cluster_id = (file_details.first_cluster as u64) + cluster_index;
            return u32::try_from(cluster_id)
                .map_err(|_| ExFatError::InvalidClusterId(file_details.first_cluster));
        }

        let mut cluster_id = file_details.first_cluster;
        for _ in 0..cluster_index {
            let next = self
                .fat
                .next_cluster_in_fat_chain(cluster_id, &mut self.dev)?;
            cluster_id = next.ok_or(ExFatError::EndOfFatChain)?;
        }
        Ok(cluster_id)
    }

    fn confirm_has_no_children(&mut self, file_details: &FileDetails) -> ExFatResult<(), D, SIZE> {
        if !file_details.attributes.contains(FileAttributes::Directory) {
            return Ok(());
        }

        let mut reader = DirectoryEntryChain::new(file_details.first_cluster, &self.fs);
        while let Some((dir_entry, _location)) = reader.next(self)? {
            let entry_type_val = dir_entry[0];
            match EntryType::from(entry_type_val) {
                EntryType::UnusedOrEndOfDirectory => {
                    // TODO: consider checking for end of directory
                    // as this cluster may contain junk from previous use after the end of directory marker
                    continue;
                }
                _ => return Err(ExFatError::DirectoryNotEmpty),
            }
        }

        Ok(())
    }

    // the only difference between deleting a file and a directory is that we must
    // first check tha the directory is empty.
    fn delete_inner(&mut self, file_details: &FileDetails) -> ExFatResult<(), D, SIZE> {
        self.confirm_has_no_children(file_details)?;
        let mut touched = FileDirty::new();

        // TODO: if this is no-fat-chain then don't use the FAT
        let chain = self.get_stored_chain(file_details)?;
        self.allocator
            .free(&mut self.dev, &mut touched, &mut self.fat, &chain)?;

        self.free_dir_entry_set(&mut touched, file_details)?;

        touched.flush(self)?;

        Ok(())
    }

    /// Mark every entry of a file's directory entry set as not in use.
    ///
    /// The set is the file entry plus its secondaries, so one more than the count
    /// the file entry names. Freeing only `secondary_count` of them leaves
    /// the last — the file name — marked in use: every deletion leaks a directory
    /// slot and orphans a name entry. The recorder deletes to make room (DEMO-REC-002),
    /// so the leak lands exactly where the room was supposed to come from.
    ///
    /// Entries are walked by consecutive sector, which is what the set occupies in
    /// any directory this implementation creates — directories are allocated whole
    /// and never grown. A foreign card could hold a directory fragmented across a
    /// cluster boundary mid-set; the walk would then free the wrong sector's
    /// entries, so it is bounded to the sectors a set can span rather than left to
    /// run.
    fn free_dir_entry_set(
        &mut self,
        touched: &mut impl Touched,
        file_details: &FileDetails,
    ) -> ExFatResult<(), D, SIZE> {
        let entries_per_sector = SIZE / RAW_ENTRY_LEN;
        if entries_per_sector == 0 || file_details.location.dir_entry_offset >= entries_per_sector {
            return Err(ExFatError::InvalidSectorId(file_details.location.sector_id));
        }

        let mut sector_id = file_details.location.sector_id;
        let mut from = file_details.location.dir_entry_offset;
        let mut remaining = file_details.secondary_count as usize + 1;
        // A set is at most 256 entries, so it cannot span more sectors than that.
        let max_sectors = remaining.div_ceil(entries_per_sector) + 1;

        for _ in 0..max_sectors {
            let slot = self.data_blocks.read_mut(sector_id, &mut self.dev)?;
            let (dir_entries, _remainder) = slot.as_mut_slice().as_chunks_mut::<RAW_ENTRY_LEN>();

            let to = (from + remaining).min(dir_entries.len());
            for dir_entry in &mut dir_entries[from..to] {
                Self::mark_dir_entry_free(dir_entry);
                remaining -= 1;
            }
            touched.insert(TouchedSector::new(TouchedKind::Dir, sector_id));

            if remaining == 0 {
                return Ok(());
            }
            sector_id += 1;
            from = 0;
        }

        Err(ExFatError::InvalidSectorId(sector_id))
    }

    fn find_empty_dir_entry_set(
        &mut self,
        cluster_id: u32,
        dir_entry_set_len: usize,
    ) -> ExFatResult<Location, D, SIZE> {
        let mut entries = DirectoryEntryChain::new(cluster_id, &self.fs);
        let mut counter = 0;
        let mut start = None;
        while let Some((entry, location)) = entries.next(self)? {
            let entry_type_val = entry[0];
            match EntryType::from(entry_type_val) {
                EntryType::UnusedOrEndOfDirectory => {
                    start.get_or_insert(location);
                    counter += 1;
                }

                _entry_type => {
                    // slot taken, reset search run
                    counter = 0;
                    start = None
                }
            }
            if counter == dir_entry_set_len {
                break;
            }
        }

        // The run has to be long enough, not merely non-empty. Returning
        // whatever it was looking at when the directory ran out, so a directory
        // whose last free run is shorter than the set being written hands back a
        // location with no room after it — and the writer walks straight off the end
        // of the directory, laying directory entries over the clusters of whatever
        // file is next on the card.
        //
        // Not a panic, on the empty case either. The directory holding the
        // recordings fills at a bounded count (an entry set per file, in the
        // directory's initial cluster), and a firmware that halts when it does is a
        // worse outcome than one that reports it and reclaims (SPH-LIB-EXFAT-005, DEMO-REC-002).
        match start {
            Some(location) if counter == dir_entry_set_len => Ok(location),
            _ => Err(ExFatError::DirectoryFull),
        }
    }
}

fn path_to_iter(path: &str) -> impl Iterator<Item = &str> {
    path.split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .map(|c| c.trim())
}

fn read_boot_sector<D, const SIZE: usize>(
    io: &mut D,
    sector_id: u32,
) -> ExFatResult<BootSector, D, SIZE>
where
    D: BlockDevice<SIZE>,
{
    let mut data = [Aligned([0u8; SIZE])];
    io.read(sector_id, &mut data).map_err(ExFatError::Io)?;
    let boot_sector: BootSector = (&data[0]).try_into()?;
    let device_sectors = io.size().map_err(ExFatError::Io)? / SIZE as u64;
    check_regions_fit::<D, SIZE>(&boot_sector, device_sectors)?;
    Ok(boot_sector)
}

/// Check the boot sector's regions against each other and against the card.
///
/// The volume's own numbers are untrusted input. Without this every
/// field. Each of these offsets is multiplied out into a sector address that is
/// then read or written, so a volume whose FAT overlaps its heap, or whose heap
/// runs off the end of the card, is one that steers writes into its own metadata
/// or off the volume entirely. The card is untrusted input: it is removable, and
/// the bytes on it are whatever the last thing to hold it wrote (SPH-LIB-EXFAT-005).
fn check_regions_fit<D, const SIZE: usize>(
    boot_sector: &BootSector,
    device_sectors: u64,
) -> ExFatResult<(), D, SIZE>
where
    D: BlockDevice<SIZE>,
{
    let invalid = |reason| ExFatError::InvalidFileSystem { reason };

    let fat_offset = boot_sector.fat_offset as u64;
    let fat_length = boot_sector.fat_length as u64;
    let heap_offset = boot_sector.cluster_heap_offset as u64;
    let cluster_count = boot_sector.cluster_count as u64;
    let sectors_per_cluster = boot_sector.sectors_per_cluster as u64;

    // The FAT clears the boot regions, and every FAT clears the heap.
    if fat_offset < 24 {
        return Err(invalid("fat overlaps the boot regions"));
    }
    let fats = boot_sector.number_of_fats as u64;
    if fat_offset + fat_length * fats > heap_offset {
        return Err(invalid("fat overlaps the cluster heap"));
    }

    // And it is long enough to hold an entry for every cluster plus the two
    // reserved ones — otherwise following a chain reads past the FAT's end.
    let entries = fat_length * SIZE as u64 / 4;
    if entries < cluster_count + FIRST_CLUSTER as u64 {
        return Err(invalid("fat is too short for the cluster count"));
    }

    // The heap fits on the volume, the volume fits on the card, and the last
    // cluster's sector address is expressible as the u32 the block device takes.
    let heap_end = heap_offset + cluster_count * sectors_per_cluster;
    if cluster_count == 0 || cluster_count > 0xFFFF_FFF5 {
        return Err(invalid("impossible cluster count"));
    }
    if heap_end > boot_sector.volume_length || heap_end > u32::MAX as u64 {
        return Err(invalid("cluster heap does not fit in the volume"));
    }
    if device_sectors > 0 && boot_sector.volume_length > device_sectors {
        return Err(invalid("volume is larger than the device"));
    }

    // The root directory is somewhere in the heap it just described.
    let root = boot_sector.first_cluster_of_root_dir as u64;
    if root < FIRST_CLUSTER as u64 || root - FIRST_CLUSTER as u64 >= cluster_count {
        return Err(invalid("root directory is outside the cluster heap"));
    }

    Ok(())
}

/// The metadata entries of the root directory that a mount needs.
#[derive(Default)]
struct RootMetadataEntries {
    /// The allocation bitmap entry.
    allocation_bitmap: Option<AllocationBitmapDirEntry>,
    /// The volume label entry.
    volume_label: Option<VolumeLabelDirEntry>,
    /// The up-case table entry.
    upcase_table: Option<UpcaseTableDirEntry>,
}

impl RootMetadataEntries {
    /// Whether the scan found each of the entries.
    fn is_complete(&self) -> bool {
        self.allocation_bitmap.is_some()
            && self.upcase_table.is_some()
            && self.volume_label.is_some()
    }
}

/// Find the metadata entries in the first sector of the root directory. The scan
/// stops at the end-of-directory marker or when it has found each entry.
fn scan_root_metadata_entries<E>(sector: &[u8]) -> Result<RootMetadataEntries, ExFatError<E>> {
    let mut found = RootMetadataEntries::default();
    let (chunks, _remainder) = sector.as_chunks::<RAW_ENTRY_LEN>();

    for chunk in chunks {
        let entry_type_val = chunk[0];
        match EntryType::from(entry_type_val) {
            EntryType::AllocationBitmap => found.allocation_bitmap = Some(chunk.into()),
            EntryType::VolumeLabel => found.volume_label = Some(chunk.try_into()?),
            EntryType::UpcaseTable => found.upcase_table = Some(chunk.into()),
            EntryType::UnusedOrEndOfDirectory if is_end_of_directory(chunk) => break,
            _ => {} // ignore
        }

        if found.is_complete() {
            break;
        }
    }
    Ok(found)
}

pub(crate) fn read_file_system_metadata<D, const SIZE: usize>(
    io: &mut D,
) -> ExFatResult<FileSystemMetadata<SIZE>, D, SIZE>
where
    D: BlockDevice<SIZE>,
{
    // the boot sector is always at sector_id 0 and everything is relative from there
    // you need to offset the sector_id in your block device if there is a master boot record before this
    let boot_sector = read_boot_sector(io, 0)?;

    let details = FileSystemDetails::new(&boot_sector);

    let cluster_id = details.first_cluster_of_root_dir;
    let sector_id = details.get_heap_sector_id::<D, SIZE>(cluster_id)?;
    let mut data = [Aligned([0u8; SIZE])];
    io.read(sector_id, &mut data).map_err(ExFatError::Io)?;

    let RootMetadataEntries {
        allocation_bitmap: allocation_bitmap_dir_entry,
        volume_label,
        upcase_table: upcase_table_dir_entry,
    } = scan_root_metadata_entries(data[0].as_slice())?;

    let upcase_table_dir_entry = match upcase_table_dir_entry {
        Some(entry) => entry,
        None => {
            return Err(ExFatError::InvalidFileSystem {
                reason: "no upcase table found in root dir",
            });
        }
    };

    if volume_label.is_none() {
        return Err(ExFatError::InvalidFileSystem {
            reason: "no volume label found in root dir",
        });
    }

    let allocation_bitmap_dir_entry = match allocation_bitmap_dir_entry {
        Some(entry) => entry,
        None => {
            return Err(ExFatError::InvalidFileSystem {
                reason: "no allocation bitmap found in root dir",
            });
        }
    };

    let mut upcase_table = UpcaseTable::default();
    upcase_table.load(&upcase_table_dir_entry, &details, io)?;

    let alloc_bitmap = AllocationBitmap::new(&allocation_bitmap_dir_entry);
    Ok(FileSystemMetadata {
        details,
        upcase_table,
        alloc_bitmap,
    })
}

#[allow(unused)]
#[cfg(test)]
mod tests;
