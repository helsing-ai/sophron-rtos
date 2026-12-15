// @relation(SPH-HOST-010, SPH-LIB-MCAP-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A block device over a file of a fixed size (SPH-HOST-010): an SD card for host experiments.

use hs_sophron_block_device::{A4, Aligned, BlockDevice};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// The block size of the device in bytes.
pub const BLOCK_BYTES: usize = 512;

/// A failure of the file block device.
#[derive(Debug)]
pub enum FileBlockError {
    /// The file could not be opened, read or written.
    Io(std::io::Error),
    /// The access extends past the end of the file.
    OutOfRange {
        /// The first block of the access.
        block: u32,
        /// The number of blocks of the access.
        count: usize,
    },
    /// The caller gave a size of zero blocks, or the existing file holds no whole block.
    NoBlocks,
}

/// A block device of 512-byte blocks over a file of a fixed size.
pub struct FileBlockDevice {
    file: File,
    blocks: u64,
}

impl FileBlockDevice {
    /// Opens the file, or creates it with `blocks` zero blocks when it does not exist. An existing
    /// file keeps its size, rounded down to whole blocks.
    ///
    /// # Errors
    ///
    /// Gives [`FileBlockError::NoBlocks`] for a size of zero blocks or an existing file that holds
    /// no whole block, and the error of the file system.
    pub fn open(path: &Path, blocks: u64) -> Result<FileBlockDevice, FileBlockError> {
        if blocks == 0 {
            return Err(FileBlockError::NoBlocks);
        }
        if !path.exists() {
            create_whole(path, blocks)?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(FileBlockError::Io)?;
        let length = file.metadata().map_err(FileBlockError::Io)?.len();
        let blocks = length / BLOCK_BYTES as u64;
        if blocks == 0 {
            return Err(FileBlockError::NoBlocks);
        }
        Ok(FileBlockDevice { file, blocks })
    }

    /// Gives the number of blocks of the device.
    pub fn blocks(&self) -> u64 {
        self.blocks
    }

    fn seek_to(&mut self, block: u32, count: usize) -> Result<(), FileBlockError> {
        let end = u64::from(block).saturating_add(count as u64);
        if end > self.blocks {
            return Err(FileBlockError::OutOfRange { block, count });
        }
        let offset = u64::from(block) * BLOCK_BYTES as u64;
        self.file
            .seek(SeekFrom::Start(offset))
            .map_err(FileBlockError::Io)?;
        Ok(())
    }
}

/// Creates the file at `path` with `blocks` zero blocks. The file is made under a name of its own in
/// the same directory and renamed into place at its full size, so a restart of the caller during the
/// creation never leaves a file that is partly made at `path` (SPH-HOST-010). A rename in one
/// directory replaces the name in one step on POSIX.
fn create_whole(path: &Path, blocks: u64) -> Result<(), FileBlockError> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(
        ".{}.{:?}.creating",
        std::process::id(),
        std::thread::current().id()
    ));
    let creating = std::path::PathBuf::from(name);
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&creating)
        .map_err(FileBlockError::Io)?;
    file.set_len(blocks.saturating_mul(BLOCK_BYTES as u64))
        .map_err(FileBlockError::Io)?;
    drop(file);
    std::fs::rename(&creating, path).map_err(FileBlockError::Io)
}

impl BlockDevice<BLOCK_BYTES> for FileBlockDevice {
    type Error = FileBlockError;
    type Align = A4;

    fn read(
        &mut self,
        block_address: u32,
        data: &mut [Aligned<A4, [u8; BLOCK_BYTES]>],
    ) -> Result<(), FileBlockError> {
        self.seek_to(block_address, data.len())?;
        for block in data.iter_mut() {
            self.file
                .read_exact(&mut block[..])
                .map_err(FileBlockError::Io)?;
        }
        Ok(())
    }

    fn write(
        &mut self,
        block_address: u32,
        data: &[Aligned<A4, [u8; BLOCK_BYTES]>],
    ) -> Result<(), FileBlockError> {
        self.seek_to(block_address, data.len())?;
        for block in data {
            self.file
                .write_all(&block[..])
                .map_err(FileBlockError::Io)?;
        }
        self.file.flush().map_err(FileBlockError::Io)
    }

    fn size(&mut self) -> Result<u64, FileBlockError> {
        Ok(self.blocks * BLOCK_BYTES as u64)
    }
}
