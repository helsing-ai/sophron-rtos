// @relation(SPH-BLD-018, SPH-PORT-041, SPH-TGT-012, SPH-TGT-013, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The handle of a DMA buffer of a task (SPH-BLD-018).
//!
//! The start code gives the task one [`DmaBuffer`] for each DMA buffer that the manifest declares
//! for it. The buffer is a region that is not cached, so the task and the bus master see the same
//! bytes. Task code cannot create or copy one, and the bytes are reachable through exclusive access
//! only. The address is for the bus master; the task gives it to the DMA task or to the peripheral
//! that it owns.

/// A DMA buffer of the task.
pub struct DmaBuffer {
    base: usize,
    size: usize,
    index: u8,
}

impl DmaBuffer {
    /// Creates the handle of buffer `index` of the manifest, at `base` with `size` bytes. Only the
    /// start code calls this, one time for each shared DMA buffer region of the manifest.
    #[doc(hidden)]
    pub fn from_start_code(base: u32, size: u32, index: u8) -> DmaBuffer {
        DmaBuffer {
            base: usize::try_from(base).unwrap_or(0),
            size: usize::try_from(size).unwrap_or(0),
            index,
        }
    }

    /// The index of the buffer in the manifest, by which a client names it to a DMA task
    /// (SPH-PORT-044).
    pub fn index(&self) -> u8 {
        self.index
    }

    /// The address of the first byte, for the bus master.
    pub fn address(&self) -> u32 {
        u32::try_from(self.base).unwrap_or(0)
    }

    /// The number of bytes.
    pub fn len(&self) -> usize {
        self.size
    }

    /// Tells whether the buffer holds no byte.
    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    /// The bytes of the buffer. A bus master can change them while a transfer runs: the owner reads
    /// them after the transfer completes.
    pub fn bytes(&mut self) -> &mut [u8] {
        let pointer: *mut u8 = core::ptr::with_exposed_provenance_mut(self.base);
        // SAFETY: the start code creates the handle one time for a shared region that the build
        // tool writes into the image table with this base and size (SPH-BLD-018, SPH-BLD-030), and
        // that the shim core checks at boot (SPH-SHIM-072); the region is normal memory, and the
        // exclusive borrow of the handle is the only path to it in the task.
        #[allow(unsafe_code)]
        unsafe {
            core::slice::from_raw_parts_mut(pointer, self.size)
        }
    }

    /// Divides the buffer into the bytes before `offset` and the bytes from `offset`, as two
    /// handles with the index of the buffer. The two handles reach disjoint bytes, so a driver can
    /// give one part to its receive path and the other part to its transmit path (SPH-TGT-012).
    /// Gives the buffer back when `offset` is above its length or is not a multiple of 4.
    pub fn split_at(self, offset: usize) -> Result<(DmaBuffer, DmaBuffer), DmaBuffer> {
        let aligned = offset.checked_rem(4) == Some(0);
        let Some(rest) = self.size.checked_sub(offset) else {
            return Err(self);
        };
        let Some(base) = self.base.checked_add(offset) else {
            return Err(self);
        };
        if !aligned {
            return Err(self);
        }
        let first = DmaBuffer {
            base: self.base,
            size: offset,
            index: self.index,
        };
        let second = DmaBuffer {
            base,
            size: rest,
            index: self.index,
        };
        Ok((first, second))
    }

    /// Gives the address of the word at `offset`, when the word lies in the buffer and `offset` is
    /// a multiple of 4.
    fn word_address(&self, offset: usize) -> Option<usize> {
        let Some(end) = offset.checked_add(4) else {
            return None;
        };
        let aligned = offset.checked_rem(4) == Some(0);
        if !(aligned && end <= self.size) {
            return None;
        }
        self.base.checked_add(offset)
    }

    /// Reads the 32-bit word at `offset` with a volatile read, so that each read sees the last
    /// write of the bus master (SPH-TGT-012). An offset outside the buffer or not aligned gives
    /// `None`.
    pub fn read_word(&mut self, offset: usize) -> Option<u32> {
        let Some(address) = self.word_address(offset) else {
            return None;
        };
        let pointer: *const u32 = core::ptr::with_exposed_provenance(address);
        // SAFETY: as for `bytes`; the word lies in the buffer and is aligned to 4 bytes, because
        // the build tool aligns each DMA buffer to its region (SPH-BLD-018).
        #[allow(unsafe_code)]
        let word = unsafe { pointer.read_volatile() };
        Some(word)
    }

    /// Writes the 32-bit word at `offset` with a volatile write (SPH-TGT-012). Gives false, and
    /// writes nothing, for an offset outside the buffer or not aligned.
    pub fn write_word(&mut self, offset: usize, value: u32) -> bool {
        let Some(address) = self.word_address(offset) else {
            return false;
        };
        let pointer: *mut u32 = core::ptr::with_exposed_provenance_mut(address);
        // SAFETY: as for `read_word`.
        #[allow(unsafe_code)]
        unsafe {
            pointer.write_volatile(value);
        }
        true
    }

    /// Executes a data synchronisation barrier: each earlier write of the task completes before
    /// the next write starts, so a bus master that a later register write starts sees the earlier
    /// writes to the buffer (SPH-TGT-013).
    pub fn barrier(&mut self) {
        data_synchronisation_barrier();
    }
}

/// The barrier instruction of the processor (SPH-TGT-013).
#[cfg(target_arch = "arm")]
fn data_synchronisation_barrier() {
    // SAFETY: `dsb sy` waits for the earlier memory accesses to complete; it reads and writes no
    // register and no memory.
    #[allow(unsafe_code)]
    unsafe {
        core::arch::asm!("dsb sy", options(nostack, preserves_flags));
    }
}

/// On another processor, a sequentially consistent fence: the strongest barrier of the language.
#[cfg(not(target_arch = "arm"))]
fn data_synchronisation_barrier() {
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
}

impl hs_sophron_task::SharedMemory for DmaBuffer {
    fn index(&self) -> u8 {
        self.index
    }

    fn bytes(&mut self) -> &mut [u8] {
        DmaBuffer::bytes(self)
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
