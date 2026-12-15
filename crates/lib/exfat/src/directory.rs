// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.

use core::char::decode_utf16;

use super::{
    BlockDevice,
    directory_entry::{
        DirectoryEntryChain, FileAttributes, FileNameDirEntry, StreamExtensionDirEntry,
    },
    error::ExFatError,
    file::{FileDetails, Metadata},
    file_system::{ExFatResult, FileSystem},
    upcase_table::UpcaseTable,
    utils::encode_utf16_upcase_and_hash,
};

pub(crate) trait DirectoryEntryFilter {
    fn hash(&self, file_name_hash: u16, file_attributes: FileAttributes) -> bool;
    fn file_name_length(&self, length: usize) -> bool;
    fn file_name(&self, file_name: &[u16], ordinal: usize, upcase_table: &UpcaseTable) -> bool;
}

pub(crate) struct AllPassFilter {}

impl DirectoryEntryFilter for AllPassFilter {
    fn hash(&self, _file_name_hash: u16, _file_attributes: FileAttributes) -> bool {
        true
    }

    fn file_name(&self, _file_name: &[u16], _ordinal: usize, _upcase_table: &UpcaseTable) -> bool {
        true
    }

    fn file_name_length(&self, _length: usize) -> bool {
        true
    }
}

pub(crate) struct ExactNameFilter<'a> {
    file_name: &'a str,
    file_name_hash: u16,
    file_attributes: Option<FileAttributes>,
}

impl<'a> ExactNameFilter<'a> {
    pub(crate) fn new(
        file_name: &'a str,
        upcase_table: &UpcaseTable,
        file_attributes: Option<FileAttributes>,
    ) -> Self {
        let (file_name_hash, _file_name_count) =
            encode_utf16_upcase_and_hash(file_name, upcase_table);
        Self {
            file_name,
            file_name_hash,
            file_attributes,
        }
    }
}

impl<'a> DirectoryEntryFilter for ExactNameFilter<'a> {
    fn hash(&self, file_name_hash: u16, file_attributes: FileAttributes) -> bool {
        match self.file_attributes {
            Some(attributes) => {
                self.file_name_hash == file_name_hash && file_attributes.contains(attributes)
            }
            None => self.file_name_hash == file_name_hash,
        }
    }

    fn file_name(
        &self,
        file_name_part: &[u16],
        ordinal: usize,
        upcase_table: &UpcaseTable,
    ) -> bool {
        // perform case insensitive name match
        for (left, right) in self
            .file_name
            .encode_utf16()
            .skip(ordinal)
            .zip(file_name_part.iter())
        {
            let upcased_left = upcase_table.upcase(left);
            let upcased_right = upcase_table.upcase(*right);
            if upcased_left != upcased_right {
                // name does not match
                return false;
            }
        }

        true
    }

    /// The stored length is in UTF-16 code units. Comparing it against the
    /// query's length in UTF-8 *bytes*, which agree only while the name is ASCII;
    /// any other name never matches its own directory entry, so the file cannot be
    /// opened, deleted, or renamed, and creating it again makes a second entry with
    /// the same name.
    fn file_name_length(&self, length: usize) -> bool {
        self.file_name.encode_utf16().count() == length
    }
}

pub(crate) fn get_leaf_file_entry<D, const SIZE: usize, const N: usize>(
    fs: &mut FileSystem<D, SIZE, N>,
    path: &str,
    file_attributes: Option<FileAttributes>,
) -> ExFatResult<Option<FileDetails>, D, SIZE>
where
    D: BlockDevice<SIZE>,
{
    let mut splits = path
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .map(|c| c.trim())
        .peekable();

    let mut cluster_id = fs.fs.first_cluster_of_root_dir;

    while let Some(part) = splits.next() {
        let is_last = splits.peek().is_none();
        let attributes = if is_last {
            file_attributes
        } else {
            Some(FileAttributes::Directory)
        };

        let filter = ExactNameFilter::new(part, &fs.upcase_table, attributes);
        let mut entries = DirectoryEntryChain::new(cluster_id, &fs.fs);
        let Some(file_details) = entries.next_file_entry(fs, &filter)? else {
            return Ok(None);
        };

        if is_last {
            // file or directory (there might be a directory and a file with the same name but that would have been filtered out above)
            return Ok(Some(file_details));
        }
        // directory
        if !file_details.attributes.contains(FileAttributes::Directory) {
            return Ok(None);
        }
        cluster_id = file_details.first_cluster;
    }

    Ok(None)
}

fn is_root_directory(path: &str) -> bool {
    let mut splits = path
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .map(|c| c.trim())
        .peekable();

    splits.peek().is_none()
}

pub(crate) fn directory_list<D, const SIZE: usize, const N: usize>(
    fs: &mut FileSystem<D, SIZE, N>,
    path: &str,
) -> ExFatResult<DirectoryIterator<SIZE>, D, SIZE>
where
    D: BlockDevice<SIZE>,
{
    let cluster_id = if is_root_directory(path) {
        fs.fs.first_cluster_of_root_dir
    } else {
        match get_leaf_file_entry(fs, path, Some(FileAttributes::Directory))? {
            Some(file_details) if file_details.attributes.contains(FileAttributes::Directory) => {
                file_details.first_cluster
            }
            _ => return Err(ExFatError::DirectoryNotFound),
        }
    };

    let entries = DirectoryEntryChain::new(cluster_id, &fs.fs);
    Ok(DirectoryIterator { entries })
}

/// Decode the UTF-16 `units` of a name entry as UTF-8 into `buf` from the byte
/// `written`, and give the number of bytes in `buf` after them.
fn decode_name_units<E>(
    units: &[u16],
    buf: &mut [u8],
    written: usize,
) -> Result<usize, ExFatError<E>> {
    let mut written = written;
    for ch in decode_utf16(units.iter().copied()) {
        let ch = ch.map_err(|_| ExFatError::InvalidUtf16String {
            reason: "file name contains an invalif utf16 character",
        })?;

        let needed = ch.len_utf8();
        // `>`, not `>=`: a name that exactly fills the buffer fits in it.
        if written + needed > buf.len() {
            return Err(ExFatError::FileNameBufferTooSmall);
        }
        ch.encode_utf8(&mut buf[written..written + needed]);
        written += needed;
    }
    Ok(written)
}

/// A walk of the entries of one directory.
pub struct DirectoryIterator<const SIZE: usize> {
    entries: DirectoryEntryChain<SIZE>,
}

/// One file or directory that a directory walk found.
#[derive(Debug)]
pub struct DirectoryEntry {
    details: FileDetails,
}

impl DirectoryEntry {
    /// Size of the file in bytes.
    ///
    /// Already carried by the entry, so a listing can report sizes without opening
    /// anything — the directory walk is the whole cost.
    pub fn len(&self) -> u64 {
        self.details.data_length
    }

    /// Whether the file is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// file or directly name using a buffer
    pub fn file_name_into<'a, D, const SIZE: usize, const N: usize>(
        &self,
        fs: &mut FileSystem<D, SIZE, N>,
        buf: &'a mut [u8],
    ) -> ExFatResult<&'a str, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        let mut chain = DirectoryEntryChain::new_from_file_details(&self.details, &fs.fs);
        let mut count = 0;
        let mut name_len = 0;
        // Two cursors, because they count different things. Using one for
        // both the code units consumed from the entries and the bytes produced into
        // the buffer; the two agree only while the name is ASCII, and on any other
        // name `name_len - cursor` goes negative and halts the board (SPH-LIB-EXFAT-005).
        let mut units = 0;
        let mut written = 0;

        while let Some((dir_entry, _location)) = chain.next(fs)? {
            match count {
                0 => {
                    // ignore
                }
                1 => {
                    let stream_ext: StreamExtensionDirEntry = dir_entry.into();
                    name_len = stream_ext.name_length as usize;
                }
                _ if name_len == 0 => return Ok(""),
                _ => {
                    let file_name: FileNameDirEntry = dir_entry.into();
                    let len = file_name.file_name.len().min(name_len - units);
                    units += len;
                    written = decode_name_units(&file_name.file_name[..len], buf, written)?;
                }
            }

            if count >= 2 && units == name_len {
                break;
            }
            count += 1;
        }

        let s = core::str::from_utf8(&buf[..written]).map_err(|_| ExFatError::Utf8Error)?;
        Ok(s)
    }

    /// metadata for the file or directory
    pub fn metadata(&self) -> Metadata {
        Metadata {
            details: self.details.clone(),
        }
    }
}

impl<const SIZE: usize> DirectoryIterator<SIZE> {
    /// The next entry of the directory, or `None` at its end.
    pub fn next_entry<D, const N: usize>(
        &mut self,
        fs: &mut FileSystem<D, SIZE, N>,
    ) -> ExFatResult<Option<DirectoryEntry>, D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        let filter = AllPassFilter {};
        Ok(self
            .entries
            .next_file_entry(fs, &filter)?
            .map(|x| DirectoryEntry { details: x.clone() }))
    }
}
