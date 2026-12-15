// @relation(SPH-DBG-060, SPH-DBG-061, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The access to the status block in memory (SPH-DBG-060, SPH-DBG-061).
//!
//! The kernel image writes the block with [`write_status`] after each trap. The monitor task reads
//! it through a [`StatusReader`], which the start code creates for the read-only region of the
//! block. Each access is a volatile word access, so that a read sees the last write of the kernel.
//! The volatile access is here, so that the kernel image and the monitor task hold no `unsafe`
//! code for it.

use crate::status::Status;

/// The number of words of the status block.
pub const STATUS_WORDS: usize = size_of::<Status>() / 4;

/// The status block of the system monitor, read only.
pub struct StatusReader {
    base: usize,
    words: usize,
}

impl StatusReader {
    /// Creates the reader of the block at `base` with `size` bytes. Only the start code calls this,
    /// for the read-only region of the monitor task.
    #[doc(hidden)]
    pub fn from_start_code(base: u32, size: u32) -> StatusReader {
        let words = usize::try_from(size / 4).unwrap_or(0).min(STATUS_WORDS);
        StatusReader {
            base: usize::try_from(base).unwrap_or(0),
            words,
        }
    }

    /// Reads word `index` of the block, or zero outside the block.
    pub fn word(&self, index: usize) -> u32 {
        if index >= self.words {
            return 0;
        }
        let Some(address) = index
            .checked_mul(4)
            .and_then(|offset| self.base.checked_add(offset))
        else {
            return 0;
        };
        let pointer: *const u32 = core::ptr::with_exposed_provenance(address);
        // SAFETY: the start code creates the reader for the read-only region of the status block;
        // the address lies in the block and is word-aligned, because the block is.
        #[allow(unsafe_code)]
        unsafe {
            pointer.read_volatile()
        }
    }

    /// Reads the whole block.
    pub fn read(&self) -> Status {
        let mut words = [0u32; STATUS_WORDS];
        for (index, word) in words.iter_mut().enumerate() {
            *word = self.word(index);
        }
        Status::from_words(&words)
    }
}

/// Writes `status` into the block at `base`, which holds `size` bytes. The kernel image calls this
/// after each trap, with the address of its linker script (SPH-DBG-061).
pub fn write_status(base: usize, size: usize, status: &Status) {
    let words = status.to_words();
    let count = (size / 4).min(STATUS_WORDS);
    for (index, word) in words.iter().take(count).enumerate() {
        let Some(address) = index
            .checked_mul(4)
            .and_then(|offset| base.checked_add(offset))
        else {
            return;
        };
        let pointer: *mut u32 = core::ptr::with_exposed_provenance_mut(address);
        // SAFETY: the kernel image gives the status block of its linker script, in task RAM that no
        // other kernel object uses; the address lies in the block and is word-aligned.
        #[allow(unsafe_code)]
        unsafe {
            pointer.write_volatile(*word);
        }
    }
}
