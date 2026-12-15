// @relation(DEMO-REC-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! What survives losing power mid-write (DEMO-REC-005, SPH-LIB-EXFAT-005).
//!
//! Power loss during an experimental flight is expected, not exceptional. What
//! bounds the damage is not that writes are atomic — they are not — but that they
//! reach the card in an order where every prefix leaves a volume that still makes
//! sense. The filesystem sorts its dirtied sectors by kind before flushing, so
//! data lands before the allocation that claims it and both land before the
//! directory entry that names them.
//!
//! That ordering was a property of the code with nothing checking it. These cut
//! the card off after every prefix of a write and assert two things of each: the
//! volume still mounts, and it never claims more than actually reached it. A
//! recording that is short is a recording; a directory saying a file has bytes
//! that were never written is a recording that lies.
//!

use super::*;

use std::collections::BTreeMap;

use hs_sophron_exfat::file::OpenOptions;
use hs_sophron_exfat::file_system::FileSystem;

/// A card that records the order sectors reached it and can be cut off after a
/// given number of writes, as a power failure would.
#[derive(Clone)]
struct RecordingCard {
    sectors: BTreeMap<u32, [u8; SECTOR]>,
    /// Sectors written, in order, with the value each carried.
    writes: Vec<u32>,
    /// Writes to accept before every access fails.
    accept: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
struct PowerLost;

impl RecordingCard {
    fn new() -> Self {
        Self {
            sectors: BTreeMap::new(),
            writes: Vec::new(),
            accept: None,
        }
    }
}

impl BlockDevice<SECTOR> for RecordingCard {
    type Error = PowerLost;
    type Align = A4;

    fn read(
        &mut self,
        lba: u32,
        data: &mut [Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        if self.accept == Some(0) {
            return Err(PowerLost);
        }
        for (i, block) in data.iter_mut().enumerate() {
            **block = self
                .sectors
                .get(&(lba + i as u32))
                .copied()
                .unwrap_or([0; SECTOR]);
        }
        Ok(())
    }

    fn write(
        &mut self,
        lba: u32,
        data: &[Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        for (i, block) in data.iter().enumerate() {
            match &mut self.accept {
                Some(0) => return Err(PowerLost),
                Some(n) => *n -= 1,
                None => {}
            }
            let sector = lba + i as u32;
            self.sectors.insert(sector, **block);
            self.writes.push(sector);
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok(u64::MAX)
    }
}

type Fs = FileSystem<RecordingCard, SECTOR, 4>;

/// Gives the value of a blocking call. The calls were futures in the async version of the
/// crate; the helper keeps the call sites of the tests unchanged.
fn block_on<T>(value: T) -> T {
    value
}

/// 16 MB: small enough that cutting the power at every prefix is quick.
const CARD: u64 = 16 * 1024 * 1024 / SECTOR as u64;

fn formatted() -> RecordingCard {
    let mut card = RecordingCard::new();
    block_on(format(&mut card, CARD, 1, "BTBLOG")).expect("format");
    card.writes.clear();
    card
}

/// Write a recording, cutting the card off after `accept` writes. Returns the
/// card as it was left.
fn interrupted_after(accept: usize, chunks: usize) -> RecordingCard {
    let mut card = formatted();
    card.accept = Some(accept);
    let mut fs: Fs = FileSystem::new(card);
    if block_on(fs.mount()).is_err() {
        return fs.unmount();
    }

    let opened = block_on(fs.open(
        "00000001.mcap",
        OpenOptions::new().create(true).write(true).append(true),
    ));
    let Ok(mut file) = opened else {
        return fs.unmount();
    };
    for i in 0..chunks {
        let body = [b'A' + (i % 26) as u8; 1500];
        if block_on(file.write(&mut fs, &body)).is_err() {
            break;
        }
        if block_on(file.flush(&mut fs)).is_err() {
            break;
        }
    }
    let _ = block_on(file.close(&mut fs));
    fs.unmount()
}

/// What a card holds after the power came back.
struct Recovered {
    mounted: bool,
    /// Length the directory claims for the recording, if it is there at all.
    claimed: Option<u64>,
    /// Bytes that actually read back.
    readable: usize,
}

fn recover(mut card: RecordingCard) -> Recovered {
    card.accept = None; // power is back
    let mut fs: Fs = FileSystem::new(card);
    if block_on(fs.mount()).is_err() {
        return Recovered {
            mounted: false,
            claimed: None,
            readable: 0,
        };
    }
    let Ok(mut file) = block_on(fs.open("00000001.mcap", OpenOptions::new().read(true))) else {
        return Recovered {
            mounted: true,
            claimed: None,
            readable: 0,
        };
    };
    let claimed = file.metadata().len();
    let mut readable = 0usize;
    let mut buf = [0u8; SECTOR];
    while let Ok(Some(n)) = block_on(file.read(&mut fs, &mut buf)) {
        if n == 0 {
            break;
        }
        readable += n;
    }
    Recovered {
        mounted: true,
        claimed: Some(claimed),
        readable,
    }
}

/// Cutting the power at any point during a recording leaves a card that still
/// mounts, and a recording no longer than what actually reached the card.
///
/// Every prefix, not a sample of them: the interesting cut is always the one
/// nobody thought to try. A short recording is fine and expected — DEMO-REC-005 bounds
/// the loss rather than eliminating it. A recording that claims bytes which were
/// never written is not, because everything downstream believes the length.
/// @relation(DEMO-REC-005, scope=function, role=Verifies)
#[test]
fn every_interruption_leaves_a_mountable_card_that_does_not_overclaim() {
    // How many writes a complete run takes, so every prefix can be tried.
    let complete = {
        let card = interrupted_after(usize::MAX, 6);
        card.writes.len()
    };
    assert!(complete > 10, "expected a non-trivial write sequence");

    let mut ever_readable = 0usize;
    for accept in 0..=complete {
        let card = interrupted_after(accept, 6);
        let r = recover(card);
        assert!(
            r.mounted,
            "cutting the power after {accept} of {complete} writes left a card that will not mount"
        );
        if let Some(claimed) = r.claimed {
            assert!(
                r.readable as u64 >= claimed,
                "after {accept} of {complete} writes the directory claims {claimed} bytes \
                 but only {} read back — the recording lies about its own length",
                r.readable
            );
            ever_readable = ever_readable.max(r.readable);
        }
    }
    assert!(
        ever_readable > 0,
        "no prefix produced a readable recording, so this proved nothing"
    );
}

/// A completed flush is durable: everything flushed before the power went is
/// still there afterwards.
///
/// This is the half of DEMO-REC-005 that makes the flush cadence worth paying for. If
/// a flush did not actually commit, bounding power loss to "one flush interval"
/// would be a claim about nothing.
/// @relation(DEMO-REC-005, scope=function, role=Verifies)
#[test]
fn what_was_flushed_survives() {
    let mut card = formatted();
    let mut fs: Fs = FileSystem::new(card.clone());
    block_on(fs.mount()).expect("mount");

    let mut file = block_on(fs.open(
        "00000001.mcap",
        OpenOptions::new().create(true).write(true).append(true),
    ))
    .expect("create");

    let committed = b"this much was flushed";
    block_on(file.write(&mut fs, committed)).expect("write");
    block_on(file.flush(&mut fs)).expect("flush");

    // Everything after the flush is written but never flushed, and may or may not
    // survive; the flushed prefix must.
    block_on(file.write(&mut fs, b"and this much was not")).expect("write");

    // Power goes here: no close, no second flush.
    card = fs.unmount();

    let r = recover(card);
    assert!(r.mounted, "the card must still mount");
    let claimed = r.claimed.expect("the recording must be there");
    assert!(
        claimed >= committed.len() as u64,
        "a completed flush must be durable: {claimed} bytes survived, {} were flushed",
        committed.len()
    );
    assert!(r.readable as u64 >= claimed);
}

/// The order sectors reach the card puts data before the directory entry naming
/// it, so no prefix of a write leaves a directory pointing at content that never
/// arrived.
///
/// Asserted on the write sequence directly rather than inferred from recovery,
/// because recovery only samples the orderings that happen to break. The
/// filesystem sorts dirtied sectors by kind for exactly this reason; nothing was
/// checking that it kept doing so.
/// @relation(DEMO-REC-005, scope=function, role=Verifies)
#[test]
fn data_reaches_the_card_before_the_directory_entry_naming_it() {
    let mut card = formatted();
    let layout = plan(CARD).expect("layout");
    let root_first = layout.cluster_sector(layout.root_first_cluster());
    let root_last = root_first + layout.root_clusters * layout.sectors_per_cluster() - 1;
    let heap_first_free = layout.cluster_sector(FIRST_CLUSTER + layout.used_clusters());

    let mut fs: Fs = FileSystem::new(card);
    block_on(fs.mount()).expect("mount");
    let mut file = block_on(fs.open(
        "00000001.mcap",
        OpenOptions::new().create(true).write(true).append(true),
    ))
    .expect("create");
    block_on(file.write(&mut fs, &[0x5Au8; 4000])).expect("write");
    block_on(file.flush(&mut fs)).expect("flush");
    card = fs.unmount();

    // Within each flush the filesystem sorts by kind; across the whole sequence,
    // the last directory write must come after the first data write, or the
    // directory could name content the card never received.
    let first_data = card
        .writes
        .iter()
        .position(|s| *s >= heap_first_free)
        .expect("the recording's own content must have been written");
    let last_dir = card
        .writes
        .iter()
        .rposition(|s| (root_first..=root_last).contains(s))
        .expect("the directory entry must have been written");
    assert!(
        last_dir > first_data,
        "the directory entry was written before the content it names \
         (data at index {first_data}, directory at {last_dir}) — a power cut between \
         them leaves a recording claiming bytes that never arrived"
    );
}
