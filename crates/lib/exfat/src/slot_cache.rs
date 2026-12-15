// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.

use core::{array, fmt::Debug, marker::PhantomData};

use aligned::Aligned;
use hs_sophron_block_device::{block_bytes, block_bytes_mut};

use super::{BlockDevice, error::ExFatError, file_system::ExFatResult};

#[derive(Debug)]
pub(crate) struct Slot<D, const SIZE: usize>
where
    D: BlockDevice<SIZE>,
{
    sector_id: u32,
    is_dirty: bool, // slot must be written before eviction
    is_used: bool,  // slot was accessed recently
    is_valid: bool, // slot contains a cached sector
    blocks: [Aligned<D::Align, [u8; SIZE]>; 1],
}

impl<D, const SIZE: usize> Slot<D, SIZE>
where
    D: BlockDevice<SIZE>,
{
    pub const fn new() -> Self {
        Self {
            sector_id: 0,
            is_dirty: false,
            is_used: false,
            is_valid: false,
            blocks: [Aligned([0u8; SIZE])],
        }
    }

    pub fn as_blocks_for_read(&mut self) -> &mut [Aligned<D::Align, [u8; SIZE]>] {
        &mut self.blocks
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        self.is_dirty = true;
        let [block] = &mut self.blocks;
        block_bytes_mut(block)
    }

    pub fn as_slice(&self) -> &[u8] {
        let [block] = &self.blocks;
        block_bytes(block)
    }

    pub fn flush(&mut self, io: &mut D) -> ExFatResult<(), D, SIZE>
    where
        D: BlockDevice<SIZE>,
    {
        if self.is_dirty {
            io.write(self.sector_id, &self.blocks)
                .map_err(ExFatError::Io)?;
            self.is_dirty = false;
        }

        Ok(())
    }
}

// this cache uses the clock algorithm for least recently used slot replacement
pub(crate) struct SlotCache<D, const SIZE: usize, const N: usize>
where
    D: BlockDevice<SIZE>,
{
    cache: [Slot<D, SIZE>; N],
    hand: usize,
    _phantom: PhantomData<D>,
}

impl<D, const SIZE: usize, const N: usize> Debug for SlotCache<D, SIZE, N>
where
    D: BlockDevice<SIZE>,
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SlotCache")
            .field("hand", &self.hand)
            .field("_phantom", &self._phantom)
            .finish()
    }
}

impl<D, const SIZE: usize, const N: usize> SlotCache<D, SIZE, N>
where
    D: BlockDevice<SIZE>,
{
    pub fn new() -> Self {
        Self {
            cache: array::from_fn(|_| Slot::new()),
            hand: 0,
            _phantom: PhantomData,
        }
    }

    pub fn flush(&mut self, io: &mut D) -> ExFatResult<(), D, SIZE> {
        for slot in &mut self.cache {
            slot.flush(io)?;
        }

        Ok(())
    }

    pub fn flush_sector(&mut self, io: &mut D, sector: u32) -> ExFatResult<(), D, SIZE> {
        for slot in &mut self.cache {
            if slot.sector_id == sector {
                slot.flush(io)?;
                break;
            }
        }

        Ok(())
    }

    pub fn read_mut(
        &mut self,
        sector_id: u32,
        io: &mut D,
    ) -> ExFatResult<&mut Slot<D, SIZE>, D, SIZE> {
        self.read_inner(sector_id, io)
    }

    pub fn read(&mut self, sector_id: u32, io: &mut D) -> ExFatResult<&Slot<D, SIZE>, D, SIZE> {
        let slot = self.read_inner(sector_id, io)?;
        Ok(slot)
    }

    fn read_inner(
        &mut self,
        sector_id: u32,
        io: &mut D,
    ) -> ExFatResult<&mut Slot<D, SIZE>, D, SIZE> {
        if let Some(index) = self.cache_hit(sector_id) {
            return Ok(&mut self.cache[index]);
        }

        let index = self.choose_victim(io)?;

        let data = self.cache[index].as_blocks_for_read();
        io.read(sector_id, data).map_err(ExFatError::Io)?;
        let slot = &mut self.cache[index];
        slot.sector_id = sector_id;
        slot.is_valid = true;
        slot.is_used = true;
        Ok(slot)
    }

    // write a full block
    pub fn write(
        &mut self,
        io: &mut D,
        sector_id: u32,
        block: &Aligned<D::Align, [u8; SIZE]>,
    ) -> ExFatResult<(), D, SIZE> {
        if let Some(index) = self.cache_hit(sector_id) {
            // we are not interested in the bytes of this slot
            // and we don't want something to overwrite it later
            let slot = &mut self.cache[index];
            slot.blocks[0].copy_from_slice(block.as_slice());
            slot.is_dirty = false;
        }

        io.write(sector_id, &[*block]).map_err(ExFatError::Io)?;
        Ok(())
    }

    fn cache_hit(&mut self, sector_id: u32) -> Option<usize> {
        let (left, right) = self.cache.split_at_mut(self.hand);

        for slot in right.iter_mut().chain(left) {
            if slot.sector_id == sector_id && slot.is_valid {
                slot.is_used = true;
                return Some(self.hand);
            }
            self.hand += 1;
            if self.hand == N {
                self.hand = 0;
            }
        }

        None
    }

    fn choose_victim(&mut self, io: &mut D) -> ExFatResult<usize, D, SIZE> {
        loop {
            let i = self.hand;
            self.hand += 1;
            if self.hand == N {
                self.hand = 0;
            }

            let slot = &mut self.cache[i];

            if !slot.is_valid {
                return Ok(i);
            }

            if slot.is_used {
                // give the slot another chance
                slot.is_used = false;
                continue;
            }

            if slot.is_dirty {
                Self::write_back(io, slot)?;
                slot.is_dirty = false;
            }

            return Ok(i);
        }
    }

    fn write_back(io: &mut D, slot: &mut Slot<D, SIZE>) -> ExFatResult<(), D, SIZE> {
        io.write(slot.sector_id, &slot.blocks)
            .map_err(ExFatError::Io)?;
        slot.is_dirty = false;
        Ok(())
    }
}

#[allow(unused)]
#[cfg(test)]
mod tests;
