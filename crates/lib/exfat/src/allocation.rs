// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.

/// the allocation bitmap signals whether or not a cluster is in use.
/// the AllocationBitmapDirEntry identifies where to locate the bitmap.
/// for example, first_cluster 2 means that the allocation bitmap is the very first cluster in the cluster heap (cluster id 0 and 1 are not valid)
/// each bit in the allocation bitmap points to a cluster (starting at cluster 2).
/// therefore the following bits (as they are layed out in memory) map to the following clusters
///         [byte 0                ][byte 1                ][byte 2                ][byte 3                ]
/// bit      7  6  5  4  3  2  1  0  7  6  5  4  3  2  1  0  7  6  5  4  3  2  1  0  7  6  5  4  3  2  1  0
/// cluster  9  8  7  6  5  4  3  2 17 16 15 14 13 12 11 10 25 24 23 22 21 20 19 18 33 32 31 30 29 28 27 26
/// NOTE: the above layout is not obvious from the spec but it has been confirmed with how the windows implementation writes the bits.
/// for example an allocation bitmap of this bit string "11111111 11111111 00000111" means that clusters 2 - 20 inclusive are allocated. That is 19 clusters in total.
/// Quote from the microsoft spec section 7.1.5 Note "The first bit in the bitmap is the lowest-order bit of the first byte."
///
/// NOTE: I encountered what appears to be a logic error in the linux kernel exfat implementation where bits are incorrectly counted from MSB to LSB and not the other way around when locating free allocations.
/// this does not affect the allocation bitmap write consistency but could possibly lead to unnecessary fragmentation
///
use core::{
    marker::PhantomData,
    ops::{ControlFlow, Range},
};

use super::{
    BlockDevice,
    directory_entry::AllocationBitmapDirEntry,
    error::ExFatError,
    fat::Fat,
    file::{NO_CLUSTER_ID, Touched, TouchedKind, TouchedSector},
    file_system::ExFatResult,
    slot_cache::SlotCache,
};

const FIRST_CLUSTER_ID: u32 = 2;

#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Debug, Clone)]
pub(crate) struct AllocationBitmap<const SIZE: usize> {
    /// start of the allocation bitmap table
    pub first_cluster: u32,
    /// size, in sectors, of the allocation bitmap
    pub num_sectors: u32,
}

impl<const SIZE: usize> AllocationBitmap<SIZE> {
    pub(crate) fn new(alloc_bitmap: &AllocationBitmapDirEntry) -> Self {
        let num_sectors = alloc_bitmap.data_length.div_ceil(SIZE as u64) as u32;

        Self {
            first_cluster: alloc_bitmap.first_cluster,
            num_sectors,
        }
    }
}

#[derive(Debug)]
pub(crate) struct AllocatedRun {
    pub first_cluster: u32,
    pub cluster_count: u32,
}

/// The state of a scan of the allocation bitmap for a run of free clusters.
struct RunSearch {
    /// Clusters the heap has. The bits past them are padding, not clusters.
    cluster_count: u32,
    /// Bits in one sector of the bitmap.
    bits_per_sector: u32,
    /// The run length that ends the search.
    wanted: u32,
    /// The run found so far: its first cluster and its length.
    open: Option<(u32, u32)>,
}

impl RunSearch {
    /// The run found so far, if any.
    fn run(&self) -> Option<AllocatedRun> {
        self.open
            .map(|(first_cluster, cluster_count)| AllocatedRun {
                first_cluster,
                cluster_count,
            })
    }

    /// Scan the bits of one bitmap sector from `start_bit`. `base` is the cluster
    /// of bit 0. Breaks with the result when the search is over.
    fn scan_sector(
        &mut self,
        bytes: &[u8],
        base: u32,
        start_bit: u32,
    ) -> ControlFlow<Option<AllocatedRun>> {
        let mut bit = start_bit;
        while bit < self.bits_per_sector {
            let cluster_id = base + bit;
            // The bitmap's last sector is padded past the end of the heap and
            // the padding reads as free; those clusters do not exist.
            if cluster_id - FIRST_CLUSTER_ID >= self.cluster_count {
                return ControlFlow::Break(self.run());
            }

            let byte = bytes[(bit / 8) as usize];
            if byte == u8::MAX && self.open.is_none() {
                // A fully allocated byte cannot start or extend a run.
                bit = (bit & !7) + 8;
                continue;
            }

            self.take(byte & (1 << (bit % 8)) == 0, cluster_id)?;
            bit += 1;
        }
        ControlFlow::Continue(())
    }

    /// Take one cluster into the search. A free cluster starts or extends the run;
    /// an allocated one ends a run that is open. Breaks with the result when the
    /// search is over.
    fn take(&mut self, free: bool, cluster_id: u32) -> ControlFlow<Option<AllocatedRun>> {
        if free {
            let (_, count) = self.open.get_or_insert((cluster_id, 0));
            *count += 1;
            if *count == self.wanted {
                return ControlFlow::Break(self.run());
            }
        } else if self.open.is_some() {
            return ControlFlow::Break(self.run());
        }
        ControlFlow::Continue(())
    }
}

#[derive(Debug, Clone)]
pub(crate) enum StoredChain {
    Empty,
    Contiguous {
        first: u32,
        cluster_count: u32,
    },
    Fat {
        first: u32,
        last: u32,
        cluster_count: u32,
    },
}

#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[derive(Debug, Default)]
pub(crate) struct AllocationBitmapSlim {
    pub first_sector: u32,
    pub num_sectors: u32,
    /// Clusters the heap actually has. The bitmap's last sector
    /// is padded out to a whole sector, and those padding bits read as free — so
    /// without this the allocator hands out clusters past the end of the volume
    /// once the real ones run out (SPH-LIB-EXFAT-005).
    pub cluster_count: u32,
}

#[derive(Debug)]
pub(crate) struct Allocator<D, const SIZE: usize, const N: usize>
where
    D: BlockDevice<SIZE>,
{
    pub bitmap: AllocationBitmapSlim,
    cache: SlotCache<D, SIZE, N>,
    next_search_cluster: u32,
    _phantom: PhantomData<D>,
}

impl<D, const SIZE: usize, const N: usize> Allocator<D, SIZE, N>
where
    D: BlockDevice<SIZE>,
{
    pub fn new() -> Self {
        Self {
            bitmap: AllocationBitmapSlim::default(),
            cache: SlotCache::new(),
            next_search_cluster: FIRST_CLUSTER_ID,
            _phantom: PhantomData,
        }
    }

    /// Clusters one sector of the bitmap describes: one bit each.
    ///
    /// Bits, not bytes. Using `SIZE` here — the sector's size in bytes — puts every
    /// mapping between a cluster and its bit in the wrong sector by a factor of
    /// eight. On any volume with more than `SIZE + 2` clusters, which is every real
    /// card, allocating past that point marks nothing and the same clusters are
    /// handed out again to the next file.
    const fn clusters_per_sector() -> u32 {
        SIZE as u32 * 8
    }

    /// Which bitmap sector holds a cluster's bit, and where in it.
    fn bit_position(&self, cluster_id: u32) -> ExFatResult<(u32, u32), D, SIZE> {
        if cluster_id < FIRST_CLUSTER_ID
            || cluster_id - FIRST_CLUSTER_ID >= self.bitmap.cluster_count
        {
            return Err(ExFatError::InvalidClusterId(cluster_id));
        }
        let index = cluster_id - FIRST_CLUSTER_ID;
        Ok((
            index / Self::clusters_per_sector(),
            index % Self::clusters_per_sector(),
        ))
    }

    pub fn flush_sector(&mut self, io: &mut D, sector: u32) -> ExFatResult<(), D, SIZE> {
        self.cache.flush_sector(io, sector)?;
        Ok(())
    }

    pub fn flush(&mut self, io: &mut D) -> ExFatResult<(), D, SIZE> {
        self.cache.flush(io)?;
        Ok(())
    }

    pub fn allocate(
        &mut self,
        io: &mut D,
        touched: &mut impl Touched,
        chain: &StoredChain,
        count: u32,
    ) -> ExFatResult<AllocatedRun, D, SIZE> {
        match chain {
            StoredChain::Empty => {
                let run = self.find_free_clusters(io, count)?;
                self.mark_allocated(io, touched, &run, true)?;
                Ok(run)
            }
            StoredChain::Contiguous {
                first,
                cluster_count,
            } => {
                let from_cluster = first + cluster_count;
                let run = self.find_free_clusters_from(io, from_cluster, count)?;
                self.mark_allocated(io, touched, &run, true)?;
                Ok(run)
            }
            StoredChain::Fat {
                first: _first,
                last,
                cluster_count: _len,
            } => {
                let from_cluster = last + 1;
                let run = self.find_free_clusters_from(io, from_cluster, count)?;
                self.mark_allocated(io, touched, &run, true)?;
                Ok(run)
            }
        }
    }

    pub fn free(
        &mut self,
        io: &mut D,
        touched: &mut impl Touched,
        fat: &mut Fat<D, SIZE, N>,
        chain: &StoredChain,
    ) -> ExFatResult<(), D, SIZE> {
        match chain {
            StoredChain::Empty => {
                // nothing to do
            }
            StoredChain::Contiguous {
                first,
                cluster_count,
            } => {
                let run = AllocatedRun {
                    first_cluster: *first,
                    cluster_count: *cluster_count,
                };
                self.mark_allocated(io, touched, &run, false)?
            }
            StoredChain::Fat {
                first,
                last: _last,
                cluster_count: _cluster_count,
            } => {
                let mut cluster_id = *first;

                // Bounded by the heap. A chain that points back into itself — which
                // a corrupt card can hold, and which nothing else would catch — otherwise
                // frees the same clusters round and round and never returns
                // (SPH-LIB-EXFAT-005).
                for _ in 0..self.cluster_count() {
                    let next = fat.next_cluster_in_fat_chain(cluster_id, io)?;
                    let run = AllocatedRun {
                        first_cluster: cluster_id,
                        cluster_count: 1,
                    };
                    // Every cluster in the chain, the last one included. Stopping
                    // clears the last one's FAT entry but never its bitmap bit, so
                    // one cluster of every fragmented file is leaked on delete and
                    // the card loses capacity that nothing can recover but a
                    // reformat.
                    self.mark_allocated(io, touched, &run, false)?;
                    fat.set(io, touched, cluster_id, NO_CLUSTER_ID)?;

                    match next {
                        Some(next) => cluster_id = next,
                        None => break,
                    }
                }
            }
        }
        Ok(())
    }

    fn set_bit_range(block: &mut [u8], range: Range<u32>, set: bool) {
        for bit in range {
            let Some(byte) = block.get_mut(bit as usize / 8) else {
                return;
            };
            let mask = 1u8 << (bit % 8);
            if set {
                *byte |= mask;
            } else {
                *byte &= !mask;
            }
        }
    }

    /// Mark a run of clusters allocated or free in the bitmap.
    ///
    /// Walks bitmap sectors and computes each
    /// sector's first cluster from the *starting* sector index rather than the one
    /// it is on, so a run spanning two bitmap sectors sets the wrong bits in the
    /// second; and it steps a bitmap sector every `SIZE` clusters rather than every
    /// `SIZE * 8`, so on any real volume the whole calculation is off by eight and
    /// runs past cluster `SIZE + 2` mark nothing at all. Between them, two files
    /// end up owning the same clusters.
    pub(crate) fn mark_allocated(
        &mut self,
        io: &mut D,
        touched: &mut impl Touched,
        run: &AllocatedRun,
        allocated: bool,
    ) -> ExFatResult<(), D, SIZE> {
        if run.cluster_count == 0 {
            return Ok(());
        }
        // Both ends of the run have to be clusters this volume has, or the bits
        // being set describe something that is not there.
        let (mut sector_offset, mut bit) = self.bit_position(run.first_cluster)?;
        let last = run
            .first_cluster
            .checked_add(run.cluster_count - 1)
            .ok_or(ExFatError::InvalidClusterId(run.first_cluster))?;
        self.bit_position(last)?;

        let first_sector = self.bitmap.first_sector;
        let mut remaining = run.cluster_count;

        while remaining > 0 {
            if sector_offset >= self.bitmap.num_sectors {
                return Err(ExFatError::InvalidClusterId(last));
            }
            let sector_id = first_sector + sector_offset;
            let slot = self.cache.read_mut(sector_id, io)?;

            let end = Self::clusters_per_sector().min(bit.saturating_add(remaining));
            Self::set_bit_range(slot.as_mut_slice(), bit..end, allocated);
            touched.insert(TouchedSector::new(TouchedKind::Bitmap, sector_id));

            remaining -= end - bit;
            sector_offset += 1;
            bit = 0;
        }

        Ok(())
    }

    /// Scan the bitmap forward from `from_cluster` for free clusters, returning the
    /// first run found: `num_clusters` long if the free space allows, shorter if it
    /// is fragmented. A caller that needs the full count calls again for the rest.
    ///
    /// One implementation, not two. Two near-identical copies of this
    /// scan, and both walk bits and cluster ids on separate counters that only
    /// agree when the search happens to start at a bitmap sector boundary — the
    /// second and every later allocation on a volume starts somewhere else, and
    /// from then on the run it reports is not the run it examined. On a fresh card
    /// the clusters it names happen to be free too, so nothing shows; once
    /// reclaiming has left holes (DEMO-REC-002) it hands out clusters another file is
    /// already living in.
    fn scan_free_from(
        &mut self,
        io: &mut D,
        from_cluster: u32,
        num_clusters: u32,
    ) -> ExFatResult<Option<AllocatedRun>, D, SIZE> {
        // A hint below the heap means "from the beginning"; one past its end means
        // there is nothing ahead to find. Neither is a fault — both arise from a
        // chain that ends at the last cluster of the volume.
        let from_cluster = from_cluster.max(FIRST_CLUSTER_ID);
        if num_clusters == 0 || from_cluster - FIRST_CLUSTER_ID >= self.cluster_count() {
            return Ok(None);
        }
        let (start_sector, start_bit) = self.bit_position(from_cluster)?;

        let first_sector = self.bitmap.first_sector;
        let num_sectors = self.bitmap.num_sectors;
        let mut search = RunSearch {
            cluster_count: self.bitmap.cluster_count,
            bits_per_sector: Self::clusters_per_sector(),
            wanted: num_clusters,
            open: None,
        };

        for sector_offset in start_sector..num_sectors {
            let base = FIRST_CLUSTER_ID + sector_offset * Self::clusters_per_sector();
            let slot = self.cache.read(first_sector + sector_offset, io)?;

            let bit = if sector_offset == start_sector {
                start_bit
            } else {
                0
            };
            if let ControlFlow::Break(run) = search.scan_sector(slot.as_slice(), base, bit) {
                return Ok(run);
            }
        }

        Ok(search.run())
    }

    fn cluster_count(&self) -> u32 {
        self.bitmap.cluster_count
    }

    /// locates the next free set of contiguous clusters.
    /// if from_cluster is Some it will, like all clusters, only be included if it is NOT allocated.
    fn find_free_clusters_from(
        &mut self,
        io: &mut D,
        from_cluster: u32,
        num_clusters: u32,
    ) -> ExFatResult<AllocatedRun, D, SIZE> {
        // Past the tail of the file first, so a growing file stays contiguous;
        // then from the start of the heap, because the space freed by reclaiming
        // an older recording is behind us (DEMO-REC-002).
        if let Some(run) = self.scan_free_from(io, from_cluster, num_clusters)? {
            return Ok(run);
        }
        match self.scan_free_from(io, FIRST_CLUSTER_ID, num_clusters)? {
            Some(run) => Ok(run),
            None => Err(ExFatError::DiskFull),
        }
    }

    /// locates the next free set of contiguous clusters.
    /// this is used for creating a new file
    pub(crate) fn find_free_clusters(
        &mut self,
        io: &mut D,
        num_clusters: u32,
    ) -> ExFatResult<AllocatedRun, D, SIZE> {
        let from = self.next_search_cluster;
        let run = match self.scan_free_from(io, from, num_clusters)? {
            Some(run) => Some(run),
            // Wrap: the hint is only a hint, and everything below it may be free.
            None if from > FIRST_CLUSTER_ID => {
                self.scan_free_from(io, FIRST_CLUSTER_ID, num_clusters)?
            }
            None => None,
        };

        match run {
            Some(run) => {
                self.next_search_cluster = run.first_cluster + run.cluster_count;
                Ok(run)
            }
            None => {
                self.next_search_cluster = FIRST_CLUSTER_ID;
                Err(ExFatError::DiskFull)
            }
        }
    }
}

#[allow(unused)]
#[cfg(test)]
mod tests;
