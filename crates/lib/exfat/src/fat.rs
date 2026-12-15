// @relation(SPH-LIB-EXFAT-005, scope=file)
// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.
//! File-allocation-table traversal.
//!
//! Cluster ids are bounded at both ends before they become sector addresses, and
//! chain traversal is bounded by the cluster count, so a cyclic or out-of-range
//! chain terminates as an error instead of looping or reading off the volume.
//!

use core::marker::PhantomData;

use super::{
    BlockDevice,
    error::ExFatError,
    file::{Touched, TouchedKind, TouchedSector},
    file_system::ExFatResult,
    slot_cache::SlotCache,
};

const MIN_CLUSER_ID: u32 = 2;
const CLUSTER_LEN: u32 = 0xFFFFFFF6;
const ENTRY_SIZE: usize = size_of::<u32>();

/// Terminates a cluster chain. The write path marks the end of a chain it has
/// just extended; a chain left unterminated reads as having no successor, so the
/// next write past its last cluster fails even though the file was extended.
pub(crate) const END_OF_CHAIN: u32 = 0xFFFF_FFFF;

#[derive(Debug)]
pub struct Fat<D, const SIZE: usize, const N: usize>
where
    D: BlockDevice<SIZE>,
{
    // a sector offset from the volume boot sector
    pub start_of_fat_sector: Option<u32>,
    /// Length of the FAT in sectors, so an entry lookup cannot address a sector
    /// beyond it, and the heap's cluster count, so a chain cannot leave the
    /// volume.
    fat_length: u32,
    cluster_count: u32,
    cache: SlotCache<D, SIZE, N>,
    _phantom: PhantomData<D>,
}

impl<D, const SIZE: usize, const N: usize> Fat<D, SIZE, N>
where
    D: BlockDevice<SIZE>,
{
    pub fn new() -> Self {
        Self {
            start_of_fat_sector: None,
            fat_length: 0,
            cluster_count: 0,
            cache: SlotCache::new(),
            _phantom: PhantomData,
        }
    }

    /// Point the FAT at the mounted volume's table.
    pub(crate) fn configure(&mut self, start_of_fat_sector: u32, fat_length: u32) {
        self.start_of_fat_sector = Some(start_of_fat_sector);
        self.fat_length = fat_length;
    }

    /// Tell the FAT how large the heap it describes is.
    pub(crate) fn set_cluster_count(&mut self, cluster_count: u32) {
        self.cluster_count = cluster_count;
    }

    pub fn flush(&mut self, io: &mut D) -> ExFatResult<(), D, SIZE> {
        self.cache.flush(io)?;
        Ok(())
    }

    pub fn flush_sector(&mut self, io: &mut D, sector: u32) -> ExFatResult<(), D, SIZE> {
        self.cache.flush_sector(io, sector)?;
        Ok(())
    }

    /// sets a fat record to build up the fat chain
    /// a cluster_id_to of 0 is used for unlinking
    pub(crate) fn set(
        &mut self,
        io: &mut D,
        touched: &mut impl Touched,
        cluster_id: u32,
        cluster_id_to: u32,
    ) -> ExFatResult<(), D, SIZE> {
        let sector_id = self.get_sector_id(cluster_id)?;
        touched.insert(TouchedSector::new(TouchedKind::Fat, sector_id));
        let slot = self.cache.read_mut(sector_id, io)?;

        let (chunks, _remainder) = slot.as_mut_slice().as_chunks_mut::<ENTRY_SIZE>();
        let sector_offset = (cluster_id % Self::num_entries()) as usize;
        chunks[sector_offset].copy_from_slice(&cluster_id_to.to_le_bytes());

        Ok(())
    }

    const fn num_entries() -> u32 {
        (SIZE / ENTRY_SIZE) as u32
    }

    /// Locate the sector holding a cluster's FAT entry.
    ///
    /// Both bounds, and neither by assertion. An assertion is a panic, and a panic
    /// in the storage stack halts the firmware (SPH-LIB-EXFAT-005); the cluster ids reaching
    /// here come off the card, so an out-of-range one is the caller's problem to
    /// hear about rather than the board's to die on.
    fn get_sector_id(&self, cluster_id: u32) -> ExFatResult<u32, D, SIZE> {
        if cluster_id < MIN_CLUSER_ID {
            return Err(ExFatError::InvalidClusterId(cluster_id));
        }
        let Some(fat_offset) = self.start_of_fat_sector else {
            return Err(ExFatError::Unexpected(
                "attemt to access fat when not initialized",
            ));
        };
        let sector_offset = cluster_id / Self::num_entries();
        if sector_offset >= self.fat_length {
            return Err(ExFatError::InvalidClusterId(cluster_id));
        }
        Ok(fat_offset + sector_offset)
    }

    /// gets the next cluster_id in the fat chain
    pub(crate) fn next_cluster_in_fat_chain(
        &mut self,
        cluster_id: u32,
        io: &mut D,
    ) -> ExFatResult<Option<u32>, D, SIZE> {
        let sector_id = self.get_sector_id(cluster_id)?;
        let sector_offset = (cluster_id % Self::num_entries()) as usize;

        let slot = self.cache.read(sector_id, io)?;
        let (chunks, _remainder) = slot.as_slice().as_chunks::<ENTRY_SIZE>();
        let next_cluster_id = u32::from_le_bytes(chunks[sector_offset]);

        if !(MIN_CLUSER_ID..CLUSTER_LEN).contains(&next_cluster_id) {
            // End of chain, or a free/reserved entry, which reads the same way.
            return Ok(None);
        }

        // A successor past the end of the heap is not a chain this volume can
        // have. Passed back unchecked it becomes a sector address off the
        // volume; refusing it here names the fault where it can still be
        // attributed to the card (SPH-LIB-EXFAT-005).
        if next_cluster_id - MIN_CLUSER_ID >= self.cluster_count {
            return Err(ExFatError::InvalidClusterId(next_cluster_id));
        }

        Ok(Some(next_cluster_id))
    }
}

#[allow(unused)]
#[cfg(test)]
mod tests;
