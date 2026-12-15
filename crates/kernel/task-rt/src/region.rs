// @relation(SPH-PORT-041, SPH-PORT-042, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The handle of a peripheral that a task owns (SPH-PORT-041).
//!
//! The start code gives the task one [`Region`] for each peripheral of the manifest that the task
//! owns. Task code cannot create one, and cannot copy one. Each access needs exclusive access to
//! the handle, so the compiler proves that two users of the task do not touch the peripheral at the
//! same time. The volatile access is here, so task code and driver crates hold no `unsafe` code for
//! it (SPH-PORT-042). An offset outside the region gives no access: a read gives zero.

/// The registers of one peripheral that the task owns.
pub struct Region {
    base: usize,
    size: u32,
}

/// The width of a register access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Width {
    /// One byte.
    Byte,
    /// One word of four bytes.
    Word,
}

impl Width {
    /// Gives the number of bytes of the width.
    fn bytes(self) -> u32 {
        if let Width::Byte = self {
            return 1;
        }
        4
    }
}

impl Region {
    /// Creates the handle of the peripheral at `base` with `size` bytes. Only the start code calls
    /// this, one time for each peripheral that the manifest gives the task; the build tool gives
    /// the task a device region over the peripheral (SPH-BLD-005, SPH-PORT-042).
    #[doc(hidden)]
    pub fn from_start_code(base: u32, size: u32) -> Region {
        Region {
            base: usize::try_from(base).unwrap_or(0),
            size,
        }
    }

    /// Gives the address of a register of `width` at `offset`, when it lies in the region and is
    /// aligned to its width.
    fn address(&self, offset: u32, width: Width) -> Option<usize> {
        let Some(end) = offset.checked_add(width.bytes()) else {
            return None;
        };
        let inside = end <= self.size;
        let aligned = offset.checked_rem(width.bytes()) == Some(0);
        if !(inside && aligned) {
            return None;
        }
        let Ok(offset) = usize::try_from(offset) else {
            return None;
        };
        self.base.checked_add(offset)
    }

    /// Reads the word register at `offset`.
    pub fn read(&mut self, offset: u32) -> u32 {
        let Some(address) = self.address(offset, Width::Word) else {
            return 0;
        };
        let pointer: *const u32 = core::ptr::with_exposed_provenance(address);
        // SAFETY: the start code creates the handle for a device region that the build tool writes
        // into the image table from the manifest (SPH-BLD-005), and that the shim core checks at
        // boot (SPH-SHIM-072); the address lies in that region and is word-aligned.
        #[allow(unsafe_code)]
        unsafe {
            pointer.read_volatile()
        }
    }

    /// Writes the word register at `offset`.
    pub fn write(&mut self, offset: u32, value: u32) {
        let Some(address) = self.address(offset, Width::Word) else {
            return;
        };
        let pointer: *mut u32 = core::ptr::with_exposed_provenance_mut(address);
        // SAFETY: as for `read`.
        #[allow(unsafe_code)]
        unsafe {
            pointer.write_volatile(value);
        }
    }

    /// Reads the byte register at `offset`. A byte access to a data register moves one byte of a
    /// FIFO.
    pub fn read_byte(&mut self, offset: u32) -> u8 {
        let Some(address) = self.address(offset, Width::Byte) else {
            return 0;
        };
        let pointer: *const u8 = core::ptr::with_exposed_provenance(address);
        // SAFETY: as for `read`; a byte has no alignment.
        #[allow(unsafe_code)]
        unsafe {
            pointer.read_volatile()
        }
    }

    /// Writes the byte register at `offset`.
    pub fn write_byte(&mut self, offset: u32, value: u8) {
        let Some(address) = self.address(offset, Width::Byte) else {
            return;
        };
        let pointer: *mut u8 = core::ptr::with_exposed_provenance_mut(address);
        // SAFETY: as for `read_byte`.
        #[allow(unsafe_code)]
        unsafe {
            pointer.write_volatile(value);
        }
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
