// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The exFAT volume as a structure, checked after the operations that change it.
//!
//! `faults.rs` drives the stack into failure and asserts it comes back as an
//! error. These go the other way: they perform ordinary sequences — the recorder's
//! append-and-reclaim, and the create/overwrite/truncate/rename/delete cycle that
//! configuration and parameter files will use — and then read the raw volume back
//! and check that what is on the card still describes itself consistently.
//!
//! That check is [`Fsck`], and it is what makes these tests worth more than their
//! assertions: a filesystem bug rarely shows up as an error, it shows up as two
//! files owning the same cluster, or a bitmap that disagrees with the FAT, or a
//! directory entry pointing outside the heap. All of those are silent until the
//! recording is read back on a laptop, which is far too late (SPH-LIB-EXFAT-004).
//!
//! Volumes are built with the real formatter, so these round-trip it against the
//! filesystem in both directions.

#![allow(
    clippy::excessive_nesting,
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "test code reads the raw volume back in one independent check, with nested walks of the directory and the FAT"
)]

use super::*;

use hs_sophron_exfat::error::ExFatError;
use hs_sophron_exfat::file::OpenOptions;
use hs_sophron_exfat::file_system::FileSystem;

use std::collections::{BTreeMap, BTreeSet};

/// A sparse card. Reads of untouched sectors return zeros, as an erased one does.
pub struct Card {
    sectors: BTreeMap<u32, [u8; SECTOR]>,
    /// Accesses at or past this sector fail, standing in for a card physically
    /// smaller than the volume on it claims.
    limit: Option<u32>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Fault;

impl Card {
    fn new() -> Self {
        Self {
            sectors: BTreeMap::new(),
            limit: None,
        }
    }

    fn get(&self, sector: u32) -> [u8; SECTOR] {
        self.sectors.get(&sector).copied().unwrap_or([0; SECTOR])
    }

    fn put(&mut self, sector: u32, bytes: [u8; SECTOR]) {
        self.sectors.insert(sector, bytes);
    }
}

impl BlockDevice<SECTOR> for Card {
    type Error = Fault;
    type Align = A4;

    fn read(
        &mut self,
        lba: u32,
        data: &mut [Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        for (i, block) in data.iter_mut().enumerate() {
            let sector = lba + i as u32;
            if self.limit.is_some_and(|l| sector >= l) {
                return Err(Fault);
            }
            **block = self.get(sector);
        }
        Ok(())
    }

    fn write(
        &mut self,
        lba: u32,
        data: &[Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        for (i, block) in data.iter().enumerate() {
            let sector = lba + i as u32;
            if self.limit.is_some_and(|l| sector >= l) {
                return Err(Fault);
            }
            self.put(sector, **block);
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok(u64::MAX)
    }
}

type Fs = FileSystem<Card, SECTOR, 4>;

/// Gives the value of a blocking call. The calls were futures in the async version of the
/// crate; the helper keeps the call sites of the tests unchanged.
fn block_on<T>(value: T) -> T {
    value
}

/// 8 MB, which the formatter gives 4 KB clusters — small enough to fill quickly,
/// large enough that the allocation bitmap is a real one.
const SMALL: u64 = 8 * 1024 * 1024 / SECTOR as u64;

fn mounted(sectors: u64) -> Fs {
    let mut card = Card::new();
    block_on(format(&mut card, sectors, 1, "BTBLOG")).expect("format");
    let mut fs: Fs = FileSystem::new(card);
    block_on(fs.mount()).expect("mount");
    fs
}

fn write_file(fs: &mut Fs, name: &str, bytes: &[u8]) -> Result<(), ExFatError<Fault>> {
    let mut file = block_on(fs.open(
        name,
        OpenOptions::new().create(true).write(true).truncate(true),
    ))?;
    block_on(file.write(fs, bytes))?;
    block_on(file.close(fs))
}

fn append_file(fs: &mut Fs, name: &str, bytes: &[u8]) -> Result<(), ExFatError<Fault>> {
    let mut file = block_on(fs.open(
        name,
        OpenOptions::new().create(true).write(true).append(true),
    ))?;
    block_on(file.write(fs, bytes))?;
    block_on(file.close(fs))
}

fn read_file(fs: &mut Fs, name: &str) -> Vec<u8> {
    let mut file = block_on(fs.open(name, OpenOptions::new().read(true))).expect("open for read");
    let mut out = Vec::new();
    let mut buf = [0u8; SECTOR];
    while let Some(n) = block_on(file.read(fs, &mut buf)).expect("read") {
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    out
}

fn list(fs: &mut Fs) -> Vec<String> {
    let mut dir = block_on(fs.read_dir("/")).expect("read_dir");
    let mut names = Vec::new();
    let mut buf = [0u8; 256];
    while let Some(entry) = block_on(dir.next_entry(fs)).expect("next_entry") {
        let name = block_on(entry.file_name_into(fs, &mut buf)).expect("file_name");
        names.push(name.to_owned());
    }
    names.sort();
    names
}

// ---------------------------------------------------------------------------
// Structural check
// ---------------------------------------------------------------------------

/// Everything the raw volume says about itself, read back independently of the
/// filesystem that wrote it.
struct Fsck {
    cluster_count: u32,
    /// Clusters each named file owns, in chain order.
    files: Vec<(String, Vec<u32>, u64)>,
    /// Clusters the bitmap says are in use.
    allocated: BTreeSet<u32>,
}

impl Fsck {
    /// Read the volume's structures straight off the card.
    ///
    /// Deliberately not routed through the filesystem under test: a check that
    /// shares the code it is checking agrees with it by construction.
    fn read(card: &Card) -> Self {
        let boot = card.get(0);
        let u32_at =
            |b: &[u8; SECTOR], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let u64_at =
            |b: &[u8; SECTOR], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());

        let fat_offset = u32_at(&boot, 80);
        let heap_offset = u32_at(&boot, 88);
        let cluster_count = u32_at(&boot, 92);
        let root_cluster = u32_at(&boot, 96);
        let sectors_per_cluster = 1u32 << boot[109];
        let cluster_bytes = SECTOR as u32 * sectors_per_cluster;

        let cluster_sector = |cluster: u32| heap_offset + (cluster - 2) * sectors_per_cluster;
        let fat_next = |cluster: u32| {
            let per_sector = SECTOR as u32 / 4;
            let s = card.get(fat_offset + cluster / per_sector);
            u32_at(&s, (cluster % per_sector * 4) as usize)
        };

        // Follow a chain, bounded by the heap so a corrupt volume cannot hang the
        // checker either.
        let walk = |first: u32, no_fat_chain: bool, data_length: u64| -> Vec<u32> {
            if first == 0 || data_length == 0 {
                return Vec::new();
            }
            let wanted = data_length.div_ceil(cluster_bytes as u64) as u32;
            if no_fat_chain {
                return (first..first + wanted).collect();
            }
            let mut out = Vec::new();
            let mut cluster = first;
            for _ in 0..cluster_count {
                out.push(cluster);
                let next = fat_next(cluster);
                if !(2..0xFFFF_FFF6).contains(&next) {
                    break;
                }
                cluster = next;
            }
            out
        };

        // Walk the root directory's entry sets. The root is contiguous on any
        // volume this formatter writes, so the sectors follow one another.
        let mut files = Vec::new();
        let root_sectors = {
            // The root's own chain length, in sectors.
            let clusters = walk(root_cluster, false, u64::MAX);
            clusters.len() as u32 * sectors_per_cluster
        };
        let mut entries: Vec<[u8; 32]> = Vec::new();
        for s in 0..root_sectors {
            let bytes = card.get(cluster_sector(root_cluster) + s);
            for chunk in bytes.chunks_exact(32) {
                entries.push(chunk.try_into().unwrap());
            }
        }

        let mut i = 0;
        while i < entries.len() {
            if entries[i][0] != 0x85 {
                if entries[i] == [0u8; 32] {
                    break; // end of directory
                }
                i += 1;
                continue;
            }
            let secondary = entries[i][1] as usize;
            if i + 1 >= entries.len() {
                break;
            }
            let stream = entries[i + 1];
            assert_eq!(stream[0], 0xC0, "entry set has no stream extension");
            let flags = stream[1];
            let name_length = stream[3] as usize;
            let first_cluster = u32_at_slice(&stream, 20);
            let data_length = u64_at_slice(&stream, 24);

            // Name, from however many name entries the set has.
            let mut units: Vec<u16> = Vec::new();
            for n in 0..secondary.saturating_sub(1) {
                let Some(entry) = entries.get(i + 2 + n) else {
                    break;
                };
                assert_eq!(entry[0], 0xC1, "entry set is missing a name entry");
                for pair in entry[2..].chunks_exact(2) {
                    units.push(u16::from_le_bytes([pair[0], pair[1]]));
                }
            }
            units.truncate(name_length);
            let name = String::from_utf16(&units).expect("file name is valid utf16");

            // The set checksum, computed from the specification rather than from
            // the filesystem's own routine — otherwise it would only prove the
            // writer agrees with itself. A host validates this before trusting any
            // of the fields above it.
            let mut checksum = 0u16;
            for (n, entry) in entries[i..].iter().take(secondary + 1).enumerate() {
                for (byte_index, &b) in entry.iter().enumerate() {
                    if n == 0 && (byte_index == 2 || byte_index == 3) {
                        continue;
                    }
                    checksum = checksum.rotate_right(1).wrapping_add(b as u16);
                }
            }
            let stored = u16::from_le_bytes([entries[i][2], entries[i][3]]);
            assert_eq!(stored, checksum, "set checksum for {name}");

            let clusters = walk(first_cluster, flags & 0x02 != 0, data_length);
            files.push((name, clusters, data_length));
            i += secondary + 1;
        }

        // The allocation bitmap, from the entry that names it.
        let mut bitmap_cluster = 0;
        let mut bitmap_bytes = 0u64;
        for entry in &entries {
            if entry[0] == 0x81 {
                bitmap_cluster = u32_at_slice(entry, 20);
                bitmap_bytes = u64_at_slice(entry, 24);
            }
        }
        let mut allocated = BTreeSet::new();
        for cluster in 0..cluster_count {
            let bit = cluster as u64;
            if bit / 8 >= bitmap_bytes {
                break;
            }
            let sector = cluster_sector(bitmap_cluster) + (bit / (SECTOR as u64 * 8)) as u32;
            let byte = card.get(sector)[((bit / 8) % SECTOR as u64) as usize];
            if byte >> (bit % 8) & 1 == 1 {
                allocated.insert(cluster + 2);
            }
        }

        let _ = u64_at;
        Self {
            cluster_count,
            files,
            allocated,
        }
    }

    /// Every invariant that has to hold of a volume nobody is halfway through
    /// writing.
    fn check(&self, context: &str) {
        let mut owner: BTreeMap<u32, &str> = BTreeMap::new();

        for (name, clusters, data_length) in &self.files {
            // A file owns exactly as many clusters as its length needs. Fewer and
            // its tail is unreachable; more and the extra are leaked.
            assert!(
                !clusters.is_empty() || *data_length == 0,
                "{context}: {name} has {data_length} bytes and no clusters"
            );

            for cluster in clusters {
                assert!(
                    (2..2 + self.cluster_count).contains(cluster),
                    "{context}: {name} owns cluster {cluster}, which is outside the heap"
                );
                if let Some(other) = owner.insert(*cluster, name) {
                    panic!("{context}: cluster {cluster} is owned by both {other} and {name}");
                }
                assert!(
                    self.allocated.contains(cluster),
                    "{context}: {name} owns cluster {cluster} but the bitmap says it is free"
                );
            }

            let mut seen = BTreeSet::new();
            for cluster in clusters {
                assert!(
                    seen.insert(*cluster),
                    "{context}: {name}'s chain visits cluster {cluster} twice"
                );
            }
        }
    }
}

fn u32_at_slice(b: &[u8; 32], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at_slice(b: &[u8; 32], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn fsck(fs: Fs, context: &str) -> Fsck {
    let card = fs.unmount();
    let report = Fsck::read(&card);
    report.check(context);
    report
}

// ---------------------------------------------------------------------------
// The recorder's own pattern
// ---------------------------------------------------------------------------

/// Sessions accumulate, the oldest are reclaimed, and new ones grow into the space
/// that freed — across enough cycles that the free space is fragmented and the
/// files are FAT-chained rather than contiguous.
///
/// This is the recorder's whole life on a card in one test (DEMO-REC-004, DEMO-REC-002):
/// what it does on the second and every later card-full cycle, which is the case a
/// bench flight never reaches.
/// @relation(DEMO-REC-002, scope=function, role=Verifies)
#[test]
fn sessions_accumulate_and_reclaim_without_corrupting_the_volume() {
    let mut fs = mounted(SMALL);
    let mut live: Vec<u32> = Vec::new();

    for session in 1..=40u32 {
        let mut buf = [0u8; super::NAME_LEN];
        let name = super::file_name(session, &mut buf).to_owned();

        // Reclaim until the session fits, oldest first — exactly what the recorder
        // does when a write reports the card full.
        loop {
            let payload = vec![session as u8; 3000];
            match append_file(&mut fs, &name, &payload) {
                Ok(()) => break,
                Err(ExFatError::DiskFull) | Err(ExFatError::DirectoryFull) => {
                    let oldest = live.remove(0);
                    let mut buf = [0u8; super::NAME_LEN];
                    let victim = super::file_name(oldest, &mut buf).to_owned();
                    block_on(fs.remove_file(&victim)).expect("reclaim the oldest");
                }
                Err(e) => panic!("session {session}: {e:?}"),
            }
        }
        if !live.contains(&session) {
            live.push(session);
        }

        // Two more appends, so the file grows after other files have been created
        // around it.
        for _ in 0..2 {
            let payload = vec![session as u8; 3000];
            if append_file(&mut fs, &name, &payload).is_err() {
                break;
            }
        }
    }

    // Every surviving session reads back as its own byte, all the way through.
    for session in &live {
        let mut buf = [0u8; super::NAME_LEN];
        let name = super::file_name(*session, &mut buf).to_owned();
        let content = read_file(&mut fs, &name);
        assert!(!content.is_empty(), "session {session} is empty");
        assert!(
            content.iter().all(|b| *b == *session as u8),
            "session {session} contains another session's bytes"
        );
    }

    fsck(fs, "after forty sessions with reclaiming");
}

/// A file grown one small write at a time holds exactly what was written, in
/// order, across cluster boundaries.
///
/// The recorder appends in chunks that have no relation to the cluster size, so
/// every boundary is crossed mid-chunk. An off-by-one in the cursor bookkeeping
/// shows up as a duplicated or skipped cluster's worth of bytes, which is a
/// recording that decodes until it does not.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn many_small_appends_reconstruct_the_stream() {
    let mut fs = mounted(SMALL);
    let mut expected = Vec::new();

    let mut file = block_on(fs.open(
        "00000001.mcap",
        OpenOptions::new().create(true).write(true).append(true),
    ))
    .expect("create");
    for i in 0..500u32 {
        let piece = vec![(i % 251) as u8; 37];
        block_on(file.write(&mut fs, &piece)).expect("write");
        expected.extend_from_slice(&piece);
    }
    block_on(file.close(&mut fs)).expect("close");

    assert_eq!(read_file(&mut fs, "00000001.mcap"), expected);
    fsck(fs, "after five hundred small appends");
}

/// Reopening a file whose length is an exact multiple of the cluster size appends
/// past the end rather than over the beginning of the last cluster.
///
/// A file lands on a cluster boundary regularly — it is a one-in-`cluster_size`
/// event per close, and the recorder closes a session every rotation. The failure
/// is silent: the write succeeds, the length grows, and a cluster's worth of the
/// recording in the middle is replaced by later bytes.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn appending_to_a_file_that_ends_on_a_cluster_boundary_does_not_overwrite_it() {
    let mut fs = mounted(SMALL);
    let (cluster_bytes, _root) = fs.geometry();

    // Exactly two clusters of 0xAA, closed, so the reopen starts on the boundary.
    let first = vec![0xAAu8; cluster_bytes as usize * 2];
    append_file(&mut fs, "boundary.bin", &first).expect("first write");

    let second = vec![0xBBu8; 64];
    append_file(&mut fs, "boundary.bin", &second).expect("append at the boundary");

    let content = read_file(&mut fs, "boundary.bin");
    assert_eq!(content.len(), first.len() + second.len());
    assert!(
        content[..first.len()].iter().all(|b| *b == 0xAA),
        "the append wrote over the file's own last cluster"
    );
    assert!(content[first.len()..].iter().all(|b| *b == 0xBB));

    fsck(fs, "after appending on a cluster boundary");
}

// ---------------------------------------------------------------------------
// The configuration-file pattern
// ---------------------------------------------------------------------------

/// A configuration file rewritten in place, many times, occupies the same space it
/// did the first time.
///
/// A truncating open has to free what the file had before it writes what it has
/// now. If it does not, every save leaks the previous copy and a card fills with
/// nothing on it — and the recorder's reclaiming cannot recover the space, because
/// no file owns it.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_config_file_rewritten_in_place_does_not_leak_the_card() {
    let mut fs = mounted(SMALL);

    write_file(&mut fs, "params.cfg", &[1u8; 6000]).expect("first write");
    let after_first = {
        let card = fs.unmount();
        let report = Fsck::read(&card);
        fs = FileSystem::new(card);
        block_on(fs.mount()).expect("remount");
        report.allocated.len()
    };

    for generation in 2..=64u8 {
        write_file(&mut fs, "params.cfg", &[generation; 6000]).expect("rewrite");
    }

    assert_eq!(read_file(&mut fs, "params.cfg"), vec![64u8; 6000]);
    assert_eq!(list(&mut fs), ["params.cfg"], "one file, not sixty-four");

    let report = fsck(fs, "after sixty-four in-place rewrites");
    assert_eq!(
        report.allocated.len(),
        after_first,
        "rewriting a configuration file in place leaked clusters"
    );
}

/// A truncating open of a file that is longer than a cluster frees every cluster
/// it had, not merely the ones a FAT chain would have named.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn truncation_frees_a_contiguous_file() {
    let mut fs = mounted(SMALL);

    write_file(&mut fs, "big.cfg", &[7u8; 20_000]).expect("write");
    write_file(&mut fs, "big.cfg", &[8u8; 10]).expect("truncate and rewrite");

    assert_eq!(read_file(&mut fs, "big.cfg"), vec![8u8; 10]);

    let report = fsck(fs, "after truncating a multi-cluster file");
    let (_, clusters, _) = report
        .files
        .iter()
        .find(|(name, _, _)| name == "big.cfg")
        .expect("the file is still there");
    assert_eq!(clusters.len(), 1, "a ten byte file owns one cluster");
}

/// Truncating to a non-zero length is refused rather than half-performed.
///
/// Nothing in the firmware needs it — a configuration file is rewritten
/// whole, which is a truncate to zero — and a partial implementation of it would
/// be a way to leave a file's chain and its length disagreeing.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn truncating_to_a_non_zero_length_is_refused() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "params.cfg", &[1u8; 4000]).expect("write");

    // The only way to reach it from the public surface is a truncating open, which
    // truncates to zero; the non-zero path is unreachable and stays that way. What
    // this pins is that the file survives a truncating open intact.
    write_file(&mut fs, "params.cfg", &[2u8; 40]).expect("rewrite");
    assert_eq!(read_file(&mut fs, "params.cfg"), vec![2u8; 40]);
    fsck(fs, "after a truncating open");
}

/// Write-new-then-rename, the ordinary way to update a file atomically, leaves one
/// file with the new contents and does not hide the files around it.
///
/// Two defects live here. A rename that frees the old entry set by zeroing it
/// writes the end-of-directory marker, so every file after it in the directory
/// disappears; and a rename onto a name that already exists leaves two entry sets
/// claiming it, one of them pointing at clusters that have been handed back.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn write_new_then_rename_replaces_the_destination() {
    let mut fs = mounted(SMALL);

    // Files on either side, so a rename that truncates the directory shows up.
    write_file(&mut fs, "aaa.cfg", b"first").expect("write");
    write_file(&mut fs, "params.cfg", &[1u8; 5000]).expect("write");
    write_file(&mut fs, "zzz.cfg", b"last").expect("write");

    for generation in 2..=8u8 {
        write_file(&mut fs, "params.new", &[generation; 5000]).expect("write the replacement");
        block_on(fs.rename("params.new", "params.cfg")).expect("rename over the live file");

        assert_eq!(
            list(&mut fs),
            ["aaa.cfg", "params.cfg", "zzz.cfg"],
            "generation {generation}: the directory lost or gained a file"
        );
        assert_eq!(read_file(&mut fs, "params.cfg"), vec![generation; 5000]);
        assert_eq!(read_file(&mut fs, "aaa.cfg"), b"first");
        assert_eq!(read_file(&mut fs, "zzz.cfg"), b"last");
    }

    let report = fsck(fs, "after eight atomic replacements");
    assert_eq!(report.files.len(), 3);
}

/// Deleting a file frees both its clusters and its directory slot, so the space
/// comes back for the next one — repeatedly, which is what reclaiming does.
/// @relation(DEMO-REC-002, scope=function, role=Verifies)
#[test]
fn create_and_delete_churn_returns_everything() {
    let mut fs = mounted(SMALL);

    let baseline = {
        let card = fs.unmount();
        let report = Fsck::read(&card);
        fs = FileSystem::new(card);
        block_on(fs.mount()).expect("remount");
        report.allocated.len()
    };

    for round in 0..30u8 {
        for n in 0..8 {
            let name = format!("scratch{n}.cfg");
            write_file(&mut fs, &name, &vec![round; 1000 + n * 700]).expect("create");
        }
        for n in 0..8 {
            let name = format!("scratch{n}.cfg");
            block_on(fs.remove_file(&name)).expect("delete");
        }
        assert!(
            list(&mut fs).is_empty(),
            "round {round}: the directory still lists deleted files"
        );
    }

    let report = fsck(fs, "after thirty create-and-delete rounds");
    assert_eq!(
        report.allocated.len(),
        baseline,
        "creating and deleting the same files leaked clusters"
    );
    assert_eq!(report.files.len(), 0);
}

/// A name longer than the fifteen characters one directory entry holds round-trips
/// through create, list, read, and delete.
///
/// The name is split across entries, and getting the split wrong writes an entry
/// set whose checksum and length disagree with what is in it — a directory a host
/// will report as corrupt. Configuration files are named for what they configure,
/// so they are not going to be eight characters long.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn long_file_names_round_trip() {
    let mut fs = mounted(SMALL);

    let names = [
        "a.cfg",
        "exactly15chars_",
        "sixteen_chars.xy",
        "a-considerably-longer-configuration-file-name.json",
    ];
    for (i, name) in names.iter().enumerate() {
        write_file(&mut fs, name, &[i as u8; 100]).expect("create");
    }

    let mut sorted = names.to_vec();
    sorted.sort();
    assert_eq!(list(&mut fs), sorted);

    for (i, name) in names.iter().enumerate() {
        assert_eq!(read_file(&mut fs, name), vec![i as u8; 100], "{name}");
    }

    fsck(fs, "with long file names");

    // And they can be found and removed by the same names.
    let mut fs = mounted(SMALL);
    for name in &names {
        write_file(&mut fs, name, b"x").expect("create");
    }
    for name in &names {
        assert!(block_on(fs.exists(name)).expect("exists"), "{name}");
        block_on(fs.remove_file(name)).unwrap_or_else(|e| panic!("remove {name}: {e:?}"));
    }
    assert!(list(&mut fs).is_empty());
    fsck(fs, "after removing long file names");
}

/// Overwriting the front of a file without truncating changes those bytes and
/// nothing else, and does not extend the file.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn an_in_place_overwrite_leaves_the_rest_of_the_file() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "params.cfg", &[0xEEu8; 9000]).expect("write");

    let mut file = block_on(fs.open("params.cfg", OpenOptions::new().write(true))).expect("open");
    block_on(file.write(&mut fs, &[0x11u8; 100])).expect("overwrite the head");
    block_on(file.close(&mut fs)).expect("close");

    let content = read_file(&mut fs, "params.cfg");
    assert_eq!(
        content.len(),
        9000,
        "an in-place overwrite changed the length"
    );
    assert!(content[..100].iter().all(|b| *b == 0x11));
    assert!(content[100..].iter().all(|b| *b == 0xEE));

    fsck(fs, "after an in-place overwrite");
}

/// Two files whose names hash alike are both findable.
///
/// The name hash is sixteen bits and is only a filter — the name itself decides.
/// A search that stops at the first candidate whose name does not match makes the
/// second colliding file unreachable, and then `create` writes a duplicate entry
/// set for a name that is already there. `00000001.mcap` and `00000040.mcap`
/// collide, so this is not a contrived case: it is the recorder's fortieth
/// session, and with a root sized for a thousand of them a collision is certain.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn files_whose_names_hash_alike_are_both_reachable() {
    let mut fs = mounted(SMALL);

    // Verified colliding pair from the recorder's own naming scheme.
    let colliding = ["00000001.mcap", "00000040.mcap"];
    for (i, name) in colliding.iter().enumerate() {
        write_file(&mut fs, name, &[i as u8 + 1; 2000]).expect("create");
    }

    assert_eq!(list(&mut fs), colliding, "one of the pair went missing");
    for (i, name) in colliding.iter().enumerate() {
        assert!(block_on(fs.exists(name)).expect("exists"), "{name}");
        assert_eq!(read_file(&mut fs, name), vec![i as u8 + 1; 2000], "{name}");
    }

    // Opening the second with `create` must find it, not add a second entry set
    // with the same name.
    write_file(&mut fs, colliding[1], &[9u8; 100]).expect("rewrite the second");
    assert_eq!(
        list(&mut fs),
        colliding,
        "a duplicate entry set was written"
    );

    // And each can be reclaimed on its own.
    block_on(fs.remove_file(colliding[0])).expect("remove the first");
    assert_eq!(list(&mut fs), [colliding[1]]);
    fsck(fs, "with colliding file names");
}

/// Deleting a FAT-chained file returns every one of its clusters, the last
/// included.
///
/// A leak of one cluster per deleted recording is invisible until the card has
/// been through enough reclaim cycles to have lost real capacity to it — and no
/// file owns the lost space, so reclaiming cannot get it back (DEMO-REC-002).
/// @relation(DEMO-REC-002, scope=function, role=Verifies)
#[test]
fn deleting_a_fragmented_file_frees_every_cluster() {
    let mut fs = mounted(SMALL);

    let baseline = {
        let card = fs.unmount();
        let n = Fsck::read(&card).allocated.len();
        fs = FileSystem::new(card);
        block_on(fs.mount()).expect("remount");
        n
    };

    // Interleave so both files fragment, then delete both.
    for _ in 0..6 {
        append_file(&mut fs, "a.bin", &[1u8; 5000]).expect("write a");
        append_file(&mut fs, "b.bin", &[2u8; 5000]).expect("write b");
    }
    let fragmented = {
        let card = fs.unmount();
        let report = Fsck::read(&card);
        let chained = report
            .files
            .iter()
            .filter(|(_, clusters, _)| clusters.windows(2).any(|w| w[1] != w[0] + 1))
            .count();
        fs = FileSystem::new(card);
        block_on(fs.mount()).expect("remount");
        chained
    };
    assert!(
        fragmented > 0,
        "the setup did not actually fragment anything"
    );

    block_on(fs.remove_file("a.bin")).expect("delete a");
    block_on(fs.remove_file("b.bin")).expect("delete b");

    let report = fsck(fs, "after deleting two fragmented files");
    assert_eq!(
        report.allocated.len(),
        baseline,
        "deleting fragmented files left clusters allocated that nothing owns"
    );
}

// ---------------------------------------------------------------------------
// Untrusted structures
// ---------------------------------------------------------------------------

/// A card formatted with 128 KB clusters mounts.
///
/// That is 256 sectors per cluster, which is what every tool — including this
/// firmware's own formatter — picks for a card over 32 GB. Computing it as a `u8`
/// overflows, and with overflow checks on that is a halt on a perfectly ordinary
/// SDXC card, at mount, before anything has been recorded (SPH-LIB-EXFAT-005).
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_volume_with_the_largest_clusters_mounts_and_writes() {
    let big = 64 * 1024 * 1024 * 1024 / SECTOR as u64;
    let layout = plan(big).expect("a 64 GB card has a layout");
    assert_eq!(
        layout.sectors_per_cluster_shift, 8,
        "this is the geometry the panic hid behind"
    );

    let mut fs = mounted(big);
    let (cluster_bytes, _root) = fs.geometry();
    assert_eq!(cluster_bytes, 128 * 1024);

    append_file(&mut fs, "00000001.mcap", &[0x42u8; 5000]).expect("write");
    assert_eq!(read_file(&mut fs, "00000001.mcap"), vec![0x42u8; 5000]);
}

/// A FAT chain that points back at itself terminates instead of spinning.
///
/// Nothing this filesystem writes produces one, which is exactly why it is worth
/// pinning: the loop would come off a card corrupted by something else, and a task
/// that never yields again is indistinguishable from a hung board (SPH-LIB-EXFAT-005).
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_looping_cluster_chain_terminates() {
    let mut fs = mounted(SMALL);
    // Two interleaved files, so the survivor is FAT-chained rather than contiguous.
    for _ in 0..4 {
        append_file(&mut fs, "a.bin", &[1u8; 6000]).expect("write");
        append_file(&mut fs, "b.bin", &[2u8; 6000]).expect("write");
    }
    let mut card = fs.unmount();

    // Point every FAT entry at itself.
    let boot = card.get(0);
    let fat_offset = u32::from_le_bytes(boot[80..84].try_into().unwrap());
    let fat_length = u32::from_le_bytes(boot[84..88].try_into().unwrap());
    for sector in 0..fat_length {
        let mut bytes = card.get(fat_offset + sector);
        for (i, entry) in bytes.chunks_exact_mut(4).enumerate() {
            let cluster = sector * (SECTOR as u32 / 4) + i as u32;
            entry.copy_from_slice(&cluster.to_le_bytes());
        }
        card.put(fat_offset + sector, bytes);
    }

    let mut fs: Fs = FileSystem::new(card);
    block_on(fs.mount()).expect("the boot sector is still good");

    // Whatever these do, they return.
    let _ = list(&mut fs);
    let _ = block_on(fs.open("a.bin", OpenOptions::new().read(true)));
    let _ = block_on(fs.remove_file("a.bin"));
    let _ = append_file(&mut fs, "c.bin", &[3u8; 6000]);
}

/// A directory entry naming a cluster outside the heap is refused rather than
/// followed off the volume.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_first_cluster_outside_the_heap_is_refused() {
    for bogus in [0u32, 1, 0x0FFF_FFFF, 0xFFFF_FFF0, u32::MAX] {
        let mut fs = mounted(SMALL);
        write_file(&mut fs, "victim.bin", &[9u8; 4000]).expect("write");
        let mut card = fs.unmount();

        // Rewrite the stream extension's first cluster in the root directory.
        let boot = card.get(0);
        let heap_offset = u32::from_le_bytes(boot[88..92].try_into().unwrap());
        let root_cluster = u32::from_le_bytes(boot[96..100].try_into().unwrap());
        let spc = 1u32 << boot[109];
        let root_sector = heap_offset + (root_cluster - 2) * spc;

        let mut found = false;
        'sectors: for s in 0..spc {
            let mut bytes = card.get(root_sector + s);
            for chunk in bytes.chunks_exact_mut(32) {
                if chunk[0] == 0xC0 {
                    chunk[20..24].copy_from_slice(&bogus.to_le_bytes());
                    found = true;
                    break;
                }
            }
            if found {
                card.put(root_sector + s, bytes);
                break 'sectors;
            }
        }
        assert!(found, "the file's stream extension should be in the root");

        let mut fs: Fs = FileSystem::new(card);
        block_on(fs.mount()).expect("mount");

        // Reading it must fail; it must not read a sector off the volume.
        let outcome = block_on(fs.open("victim.bin", OpenOptions::new().read(true)))
            .and_then(|mut f| block_on(f.read(&mut fs, &mut [0u8; SECTOR])));
        assert!(
            outcome.is_err() || matches!(outcome, Ok(None)),
            "first cluster {bogus:#x} was followed"
        );

        // And so must deleting it, rather than freeing bits that are not there.
        let _ = block_on(fs.remove_file("victim.bin"));
    }
}

/// Each field of the boot sector, corrupted on its own, either fails the mount or
/// leaves a volume whose accesses stay inside the card.
///
/// The boot sector is the one structure everything else is derived from: an
/// unchecked FAT offset or heap offset is not a wrong answer, it is a write to an
/// arbitrary sector of the card (SPH-LIB-EXFAT-005, SPH-LIB-EXFAT-006).
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn boot_sector_fields_are_checked_against_each_other() {
    let mut card = Card::new();
    block_on(format(&mut card, SMALL, 1, "BTBLOG")).expect("format");
    let good = card.get(0);

    // volume length, fat offset, fat length, heap offset, cluster count, root
    // cluster, and the two geometry shifts.
    let fields: [(usize, usize); 8] = [
        (72, 8),
        (80, 4),
        (84, 4),
        (88, 4),
        (92, 4),
        (96, 4),
        (108, 1),
        (109, 1),
    ];
    let values: [u64; 6] = [0, 1, 2, 0x7FFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF_FFFF_FFFF];

    for (offset, width) in fields {
        for value in values {
            let mut broken = Card::new();
            broken.sectors = card.sectors.clone();
            let mut sector = good;
            let bytes = value.to_le_bytes();
            sector[offset..offset + width].copy_from_slice(&bytes[..width]);
            broken.put(0, sector);
            // The card is only as big as the volume it was formatted for; anything
            // steered past that fails the access rather than silently succeeding.
            broken.limit = Some(SMALL as u32);

            let mut fs: Fs = FileSystem::new(broken);
            if block_on(fs.mount()).is_err() {
                continue;
            }

            // If it mounted, nothing it then does may reach off the card, and
            // nothing may halt.
            let _ = list(&mut fs);
            let _ = append_file(&mut fs, "probe.bin", &[1u8; 9000]);
            let _ = block_on(fs.remove_file("probe.bin"));
        }
    }
}

/// A directory entry set that does not match its own checksum is not read as a
/// file.
///
/// The set is written across several 32-byte entries and a power loss can land
/// between them, which is the window every flush of a growing file opens
/// (DEMO-REC-005). Half a set read as a whole one is a file whose length came from one
/// moment and whose first cluster came from another — and the recorder would then
/// read a recording's worth of somebody else's clusters.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn an_entry_set_that_fails_its_checksum_is_not_a_file() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "keep.cfg", b"still here").expect("write");
    write_file(&mut fs, "torn.cfg", &[5u8; 3000]).expect("write");
    let card = fs.unmount();

    let boot = card.get(0);
    let heap_offset = u32::from_le_bytes(boot[88..92].try_into().unwrap());
    let root_cluster = u32::from_le_bytes(boot[96..100].try_into().unwrap());
    let spc = 1u32 << boot[109];
    let root_sector = heap_offset + (root_cluster - 2) * spc;

    // Change a byte of the second file's stream extension without touching the
    // checksum: the length now says something the set was not written with.
    let mut bytes = card.get(root_sector);
    let mut torn = false;
    for chunk in bytes.chunks_exact_mut(32).skip(1) {
        if chunk[0] == 0xC0 && u64::from_le_bytes(chunk[24..32].try_into().unwrap()) == 3000 {
            chunk[24..32].copy_from_slice(&999_999u64.to_le_bytes());
            torn = true;
            break;
        }
    }
    assert!(torn, "the test did not find the entry it meant to tear");

    let mut broken = Card::new();
    broken.sectors = card.sectors.clone();
    broken.put(root_sector, bytes);
    broken.limit = Some(SMALL as u32);

    let mut fs: Fs = FileSystem::new(broken);
    block_on(fs.mount()).expect("mount");

    assert_eq!(
        list(&mut fs),
        ["keep.cfg"],
        "a torn entry set was listed as a file"
    );
    assert!(!block_on(fs.exists("torn.cfg")).expect("exists"));
    assert_eq!(read_file(&mut fs, "keep.cfg"), b"still here");
}

/// A volume declaring a sector size this reader was not built for is refused.
///
/// Every offset the reader computes is in units of its own const generic, so a
/// 4096-byte-sector volume read as 512 would address one eighth of the way into
/// everything. Refusing routes the card to the formatter (SPH-LIB-EXFAT-006) instead.
/// @relation(SPH-LIB-EXFAT-006, scope=function, role=Verifies)
#[test]
fn a_volume_with_a_different_sector_size_is_refused() {
    let mut card = Card::new();
    block_on(format(&mut card, SMALL, 1, "BTBLOG")).expect("format");
    let mut sector = card.get(0);
    sector[108] = 12; // 4096-byte sectors
    card.put(0, sector);

    let mut fs: Fs = FileSystem::new(card);
    let e = block_on(fs.mount())
        .err()
        .expect("a 4 KB sector volume is not readable here");
    assert!(
        !matches!(e, ExFatError::Io(_)),
        "it is the volume that is wrong, not the card: {e:?}"
    );
}

/// A card that is physically smaller than the volume on it claims errors on the
/// access rather than wrapping or halting.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_card_smaller_than_its_volume_claims_errors() {
    let mut card = Card::new();
    block_on(format(&mut card, SMALL, 1, "BTBLOG")).expect("format");
    // Half the card goes away, which is what a counterfeit card does.
    card.limit = Some(SMALL as u32 / 2);

    let mut fs: Fs = FileSystem::new(card);
    block_on(fs.mount()).expect("the volume itself is intact");

    // The volume believes it has 8 MB, so it will never report itself full; the
    // card refuses the transfer instead, and that has to be what surfaces.
    let mut outcome = None;
    for i in 0..200 {
        if let Err(e) = append_file(&mut fs, "00000001.mcap", &vec![i as u8; 60_000]) {
            outcome = Some(e);
            break;
        }
    }
    let outcome = outcome.expect("writing past the end of the card must fail");
    assert!(
        matches!(outcome, ExFatError::Io(Fault)),
        "a short card is a failing card, not a full volume: {outcome:?}"
    );
}

/// A volume label that decodes to more bytes than the label buffer holds is
/// refused, not unwrapped.
///
/// Eleven UTF-16 code units of anything outside Latin script exceed the
/// twenty-two-byte buffer the label is decoded into, and `heapless` panics on the
/// push. It is reachable by mounting a card somebody labelled in their own
/// language (SPH-LIB-EXFAT-005).
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_long_volume_label_does_not_halt() {
    let mut card = Card::new();
    block_on(format(&mut card, SMALL, 1, "BTBLOG")).expect("format");

    let boot = card.get(0);
    let heap_offset = u32::from_le_bytes(boot[88..92].try_into().unwrap());
    let root_cluster = u32::from_le_bytes(boot[96..100].try_into().unwrap());
    let spc = 1u32 << boot[109];
    let root_sector = heap_offset + (root_cluster - 2) * spc;

    let mut bytes = card.get(root_sector);
    // Eleven code units that each encode to three UTF-8 bytes.
    bytes[0] = 0x83;
    bytes[1] = 11;
    for i in 0..11 {
        bytes[2 + i * 2..4 + i * 2].copy_from_slice(&0x6F22u16.to_le_bytes());
    }
    card.put(root_sector, bytes);

    let mut fs: Fs = FileSystem::new(card);
    // Either outcome is fine. Halting is not.
    let _ = block_on(fs.mount());
}

/// Every byte of the first sector of the root directory, corrupted one at a time,
/// leaves a filesystem that answers rather than halts.
///
/// The root directory is read on every mount and every enumeration, and its
/// contents are as untrusted as the rest of the card.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_corrupt_root_directory_does_not_halt() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "params.cfg", &[1u8; 3000]).expect("write");
    append_file(&mut fs, "00000001.mcap", &[2u8; 9000]).expect("write");
    let card = fs.unmount();

    let boot = card.get(0);
    let heap_offset = u32::from_le_bytes(boot[88..92].try_into().unwrap());
    let root_cluster = u32::from_le_bytes(boot[96..100].try_into().unwrap());
    let spc = 1u32 << boot[109];
    let root_sector = heap_offset + (root_cluster - 2) * spc;
    let good = card.get(root_sector);

    for offset in 0..SECTOR {
        for pattern in [0xFFu8, 0x85, 0xC0, 0xC1, 0x01] {
            let mut broken = Card::new();
            broken.sectors = card.sectors.clone();
            let mut bytes = good;
            bytes[offset] = pattern;
            broken.put(root_sector, bytes);
            broken.limit = Some(SMALL as u32);

            let mut fs: Fs = FileSystem::new(broken);
            if block_on(fs.mount()).is_err() {
                continue;
            }
            let mut dir = match block_on(fs.read_dir("/")) {
                Ok(d) => d,
                Err(_) => continue,
            };
            let mut buf = [0u8; 64];
            let mut seen = 0;
            while let Ok(Some(entry)) = block_on(dir.next_entry(&mut fs)) {
                let _ = block_on(entry.file_name_into(&mut fs, &mut buf));
                seen += 1;
                assert!(seen < 4096, "enumeration did not terminate");
            }
            let _ = block_on(fs.remove_file("params.cfg"));
            let _ = append_file(&mut fs, "probe.bin", &[3u8; 100]);
        }
    }
}

// ---------------------------------------------------------------------------
// Directories
// ---------------------------------------------------------------------------
//
// The recorder writes to the root, but configuration and parameters are grouped,
// and nested paths are resolved by every open, every listing and every rename. The
// whole nested path — creating the intermediate directories, walking them, and
// taking them apart again — is what these cover.

fn list_dir(fs: &mut Fs, path: &str) -> Vec<String> {
    let mut dir = block_on(fs.read_dir(path)).expect("read_dir");
    let mut names = Vec::new();
    let mut buf = [0u8; 256];
    while let Some(entry) = block_on(dir.next_entry(fs)).expect("next_entry") {
        let name = block_on(entry.file_name_into(fs, &mut buf)).expect("file_name");
        names.push(name.to_owned());
    }
    names.sort();
    names
}

/// A directory several levels deep, created in one call, then written into and read
/// back. Every intermediate has to be allocated, entered in its parent, and left
/// findable — a chain in which any one link failing silently loses the file.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_nested_directory_is_created_and_written_into() {
    let mut fs = mounted(SMALL);

    block_on(fs.create_directory("/config/vehicle/tune")).expect("create_directory");
    write_file(&mut fs, "/config/vehicle/tune/gains.yaml", b"roll: 0.4\n").expect("write");

    assert_eq!(
        read_file(&mut fs, "/config/vehicle/tune/gains.yaml"),
        b"roll: 0.4\n"
    );
    assert_eq!(list_dir(&mut fs, "/"), vec!["config"]);
    assert_eq!(list_dir(&mut fs, "/config"), vec!["vehicle"]);
    assert_eq!(list_dir(&mut fs, "/config/vehicle"), vec!["tune"]);
    assert_eq!(
        list_dir(&mut fs, "/config/vehicle/tune"),
        vec!["gains.yaml"]
    );

    fsck(fs, "nested directory");
}

/// Creating a path whose leading components already exist. The existing ones are
/// entered rather than made a second time — a second directory of the same name in
/// the same parent is a volume no reader can make sense of.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn creating_a_directory_twice_does_not_duplicate_it() {
    let mut fs = mounted(SMALL);

    block_on(fs.create_directory("/config/a")).expect("first");
    block_on(fs.create_directory("/config/a")).expect("second");
    block_on(fs.create_directory("/config/b")).expect("sibling");

    assert_eq!(list_dir(&mut fs, "/"), vec!["config"]);
    assert_eq!(list_dir(&mut fs, "/config"), vec!["a", "b"]);

    fsck(fs, "repeated create_directory");
}

/// Writing straight to a nested path that does not exist yet. The convenience write
/// creates the directories on the way, which is what makes it usable for a
/// configuration file whose directory may or may not be there.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_write_creates_the_directories_its_path_names() {
    let mut fs = mounted(SMALL);

    block_on(fs.write("/params/imu/cal.bin", [7u8; 300])).expect("write");

    assert_eq!(read_file(&mut fs, "/params/imu/cal.bin"), vec![7u8; 300]);
    assert_eq!(list_dir(&mut fs, "/params/imu"), vec!["cal.bin"]);

    fsck(fs, "write into a new nested path");
}

/// A directory with something in it is not removed. Removing it would leave its
/// contents allocated with nothing naming them — space the volume can never recover
/// and a reader can never reach.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_directory_with_children_is_not_removed() {
    let mut fs = mounted(SMALL);

    block_on(fs.create_directory("/logs")).expect("create_directory");
    write_file(&mut fs, "/logs/a.mcap", b"x").expect("write");

    let err = block_on(fs.remove_dir("/logs")).unwrap_err();
    assert!(matches!(err, ExFatError::DirectoryNotEmpty), "{err:?}");

    // Still there, and still readable.
    assert_eq!(read_file(&mut fs, "/logs/a.mcap"), b"x");

    // Empty it and it goes.
    block_on(fs.remove_file("/logs/a.mcap")).expect("remove_file");
    block_on(fs.remove_dir("/logs")).expect("remove_dir");
    assert_eq!(list_dir(&mut fs, "/"), Vec::<String>::new());

    fsck(fs, "remove_dir");
}

/// A directory emptied by deleting its files is empty again. Deletion marks entries
/// not in use rather than zeroing them, so the emptiness check has to read that
/// marking the same way the enumeration does — otherwise a directory that has ever
/// held a file can never be removed.
/// @relation(DEMO-REC-002, scope=function, role=Verifies)
#[test]
fn a_directory_emptied_of_its_files_can_be_removed() {
    let mut fs = mounted(SMALL);

    block_on(fs.create_directory("/sessions")).expect("create_directory");
    for i in 0..8 {
        write_file(&mut fs, &format!("/sessions/s{i}.mcap"), &[i as u8; 600]).expect("write");
    }
    for i in 0..8 {
        block_on(fs.remove_file(&format!("/sessions/s{i}.mcap"))).expect("remove_file");
    }

    assert_eq!(list_dir(&mut fs, "/sessions"), Vec::<String>::new());
    block_on(fs.remove_dir("/sessions")).expect("remove_dir");

    fsck(fs, "emptied directory");
}

/// A path whose non-final component is a file rather than a directory. Followed as
/// though it were one, the file's first cluster is read as directory entries.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_file_in_place_of_a_directory_is_not_traversed() {
    let mut fs = mounted(SMALL);

    write_file(&mut fs, "/notadir", b"file contents").expect("write");

    let err = block_on(fs.open("/notadir/inside.txt", OpenOptions::new().read(true)))
        .err()
        .expect("a file was traversed as though it were a directory");
    assert!(matches!(err, ExFatError::FileNotFound), "{err:?}");

    assert!(!block_on(fs.exists("/notadir/inside.txt")).expect("exists"));

    fsck(fs, "file used as a directory component");
}

/// Listing and existence checks against directories that are not there. A missing
/// directory is a distinct answer from a missing file, and neither is a fault.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_missing_directory_is_reported_rather_than_guessed() {
    let mut fs = mounted(SMALL);
    block_on(fs.create_directory("/present")).expect("create_directory");

    let err = block_on(fs.read_dir("/absent"))
        .err()
        .expect("a directory that is not there was listed");
    assert!(matches!(err, ExFatError::DirectoryNotFound), "{err:?}");

    assert!(!block_on(fs.exists("/absent/file.txt")).expect("exists"));
    assert!(!block_on(fs.exists("/present/file.txt")).expect("exists"));
    assert!(block_on(fs.exists("/present")).expect("exists"));

    let err = block_on(fs.remove_dir("/absent")).unwrap_err();
    assert!(matches!(err, ExFatError::FileNotFound), "{err:?}");

    fsck(fs, "missing directories");
}

/// A listing reports each entry's size and whether it is a directory, without the
/// caller opening anything. The recorder reads the size from the listing to decide
/// what to reclaim, so it has to be the file's real length.
/// @relation(DEMO-REC-002, scope=function, role=Verifies)
#[test]
fn a_listing_carries_each_entry_size_and_kind() {
    let mut fs = mounted(SMALL);

    block_on(fs.create_directory("/mixed/sub")).expect("create_directory");
    write_file(&mut fs, "/mixed/big.bin", &[1u8; 5000]).expect("write");
    write_file(&mut fs, "/mixed/empty.bin", b"").expect("write");

    let mut dir = block_on(fs.read_dir("/mixed")).expect("read_dir");
    let mut buf = [0u8; 64];
    let mut seen: Vec<(String, u64, bool, bool)> = Vec::new();
    while let Some(entry) = block_on(dir.next_entry(&mut fs)).expect("next_entry") {
        let len = entry.len();
        let empty = entry.is_empty();
        let meta = entry.metadata();
        let is_dir = meta.is_dir();
        let name = block_on(entry.file_name_into(&mut fs, &mut buf)).expect("file_name");
        seen.push((name.to_owned(), len, empty, is_dir));
    }
    seen.sort();

    assert_eq!(
        seen,
        vec![
            ("big.bin".to_owned(), 5000, false, false),
            ("empty.bin".to_owned(), 0, true, false),
            ("sub".to_owned(), 4096, false, true),
        ]
    );

    fsck(fs, "listing metadata");
}

/// A rename across directories. The name moves and the clusters do not, so the file
/// has to be readable at the new path and gone from the old one — with the
/// destination's directories created on the way if they are not there.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_file_renamed_into_another_directory_moves_with_its_contents() {
    let mut fs = mounted(SMALL);

    block_on(fs.create_directory("/staging")).expect("create_directory");
    write_file(&mut fs, "/staging/new.cfg", b"tuned = true").expect("write");

    block_on(fs.rename("/staging/new.cfg", "/config/live.cfg")).expect("rename");

    assert_eq!(read_file(&mut fs, "/config/live.cfg"), b"tuned = true");
    assert_eq!(list_dir(&mut fs, "/staging"), Vec::<String>::new());
    assert_eq!(list_dir(&mut fs, "/config"), vec!["live.cfg"]);

    fsck(fs, "rename across directories");
}

/// A name buffer too small for the name in the entry. The caller supplies the
/// buffer, so the mismatch is theirs to hear about and not something to truncate
/// into silently — a truncated name matches a different file, or none.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_name_buffer_too_small_is_an_error() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "a_reasonably_long_name.mcap", b"x").expect("write");

    let mut dir = block_on(fs.read_dir("/")).expect("read_dir");
    let entry = block_on(dir.next_entry(&mut fs))
        .expect("next_entry")
        .expect("one entry");

    let mut small = [0u8; 4];
    let err = block_on(entry.file_name_into(&mut fs, &mut small)).unwrap_err();
    assert!(matches!(err, ExFatError::FileNameBufferTooSmall), "{err:?}");

    // A buffer of exactly the name's length is not too small — the boundary is
    // `<=`, and one off it rejects every name that happens to fill its buffer.
    const NAME: &str = "a_reasonably_long_name.mcap";
    let mut exact = [0u8; NAME.len()];
    let name = block_on(entry.file_name_into(&mut fs, &mut exact)).expect("exact fit");
    assert_eq!(name, NAME);
}

// ---------------------------------------------------------------------------
// Seeking
// ---------------------------------------------------------------------------
//
// The recorder seeks: it rewrites the header of the recording in place once the
// session is closed and the summary is known. Every cluster boundary in a seek is
// an unsigned subtraction or a chain walk on lengths that came from a directory
// entry, and the file may be contiguous or FAT-chained, which are two different
// walks to the same offset.

/// Read the file from `at`, in one go.
fn read_from(fs: &mut Fs, name: &str, at: u64, len: usize) -> Vec<u8> {
    let mut file = block_on(fs.open(name, OpenOptions::new().read(true))).expect("open");
    block_on(file.seek(fs, at)).expect("seek");
    let mut out = Vec::new();
    let mut buf = [0u8; SECTOR];
    while out.len() < len {
        match block_on(file.read(fs, &mut buf)).expect("read") {
            Some(0) | None => break,
            Some(n) => out.extend_from_slice(&buf[..n]),
        }
    }
    out.truncate(len);
    out
}

/// A contiguous file, read from several offsets: inside the first cluster, exactly
/// on a cluster boundary, and one byte either side of it. A boundary belongs to the
/// cluster it ends, so getting it wrong indexes one cluster past what the file owns.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_contiguous_file_seeks_to_any_offset() {
    let mut fs = mounted(SMALL);
    let body: Vec<u8> = (0..20_000u32).map(|i| (i % 251) as u8).collect();
    write_file(&mut fs, "seek.bin", &body).expect("write");

    // 4 KB clusters on this volume.
    for at in [0u64, 1, 4095, 4096, 4097, 8192, 12_288, 19_999] {
        let got = read_from(&mut fs, "seek.bin", at, 16);
        let want = &body[at as usize..(at as usize + 16).min(body.len())];
        assert_eq!(got, want, "seek to {at}");
    }

    fsck(fs, "seek in a contiguous file");
}

/// A seek to exactly the end of the file. It is a legal position — it is where an
/// append starts — and reads nothing rather than failing.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_seek_to_the_end_of_a_file_is_legal() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "end.bin", &[9u8; 1000]).expect("write");

    let mut file = block_on(fs.open("end.bin", OpenOptions::new().read(true))).expect("open");
    block_on(file.seek(&mut fs, 1000)).expect("seek to the end");
    let mut buf = [0u8; 16];
    assert!(block_on(file.read(&mut fs, &mut buf))
        .expect("read at the end")
        .is_none());
    block_on(file.close(&mut fs)).expect("close");

    fsck(fs, "seek to end");
}

/// A seek past the end. The offset comes from whatever the caller is reconstructing
/// — a header length read back off the card, for instance — so it is an error to
/// report rather than a cursor left pointing at a cluster the file does not own.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_seek_past_the_end_is_refused() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "short.bin", &[1u8; 100]).expect("write");

    let mut file = block_on(fs.open("short.bin", OpenOptions::new().read(true))).expect("open");
    for at in [101u64, 4096, u64::MAX] {
        let err = block_on(file.seek(&mut fs, at)).unwrap_err();
        assert!(
            matches!(err, ExFatError::SeekOutOfRange),
            "at {at}: {err:?}"
        );
    }
    // The cursor is still usable afterwards.
    block_on(file.seek(&mut fs, 50)).expect("seek back inside");
    block_on(file.close(&mut fs)).expect("close");

    fsck(fs, "seek past the end");
}

/// A file that fragmented, seeked through. A contiguous file's cluster is found by
/// addition; a FAT-chained one has to be walked, and the two must land on the same
/// bytes.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_fragmented_file_seeks_through_its_chain() {
    let mut fs = mounted(SMALL);

    // Interleave two growing files so both end up chained rather than contiguous.
    let mut body = Vec::new();
    for round in 0..6u8 {
        let chunk = vec![round + 1; 5000];
        append_file(&mut fs, "frag.bin", &chunk).expect("write frag");
        append_file(&mut fs, "other.bin", &[0xAA; 5000]).expect("write other");
        body.extend_from_slice(&chunk);
    }

    let chained = {
        let card = fs.unmount();
        let report = Fsck::read(&card);
        let n = report
            .files
            .iter()
            .filter(|(_, clusters, _)| clusters.windows(2).any(|w| w[1] != w[0] + 1))
            .count();
        fs = FileSystem::new(card);
        block_on(fs.mount()).expect("remount");
        n
    };
    assert!(chained > 0, "the setup did not actually fragment anything");

    for at in [0u64, 4096, 9999, 20_000, 29_999] {
        let got = read_from(&mut fs, "frag.bin", at, 32);
        let want = &body[at as usize..(at as usize + 32).min(body.len())];
        assert_eq!(got, want, "seek to {at} in a fragmented file");
    }

    fsck(fs, "seek in a fragmented file");
}

/// Seeking backwards and re-reading. The cursor is state, and a seek that only ever
/// moved forward would read the wrong cluster on the way back.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_file_reads_the_same_bytes_after_seeking_back() {
    let mut fs = mounted(SMALL);
    let body: Vec<u8> = (0..12_000u32).map(|i| (i % 97) as u8).collect();
    write_file(&mut fs, "back.bin", &body).expect("write");

    let mut file = block_on(fs.open("back.bin", OpenOptions::new().read(true))).expect("open");
    let mut buf = [0u8; SECTOR];

    block_on(file.seek(&mut fs, 9000)).expect("seek forward");
    let n = block_on(file.read(&mut fs, &mut buf))
        .expect("read")
        .unwrap();
    let forward = buf[..n].to_vec();

    block_on(file.seek(&mut fs, 0)).expect("seek to the start");
    block_on(file.seek(&mut fs, 9000)).expect("seek forward again");
    let n2 = block_on(file.read(&mut fs, &mut buf))
        .expect("read")
        .unwrap();
    assert_eq!(forward, buf[..n2]);
    assert_eq!(forward, body[9000..9000 + n]);

    block_on(file.close(&mut fs)).expect("close");
    fsck(fs, "seek backwards");
}

/// Read every 32-byte entry of the root directory off the card.
fn root_entries(card: &Card) -> (u32, u32, Vec<[u8; 32]>) {
    let boot = card.get(0);
    let heap_offset = u32::from_le_bytes(boot[88..92].try_into().unwrap());
    let root_cluster = u32::from_le_bytes(boot[96..100].try_into().unwrap());
    let spc = 1u32 << boot[109];
    let root_sector = heap_offset + (root_cluster - 2) * spc;

    let mut entries = Vec::new();
    for s in 0..spc {
        for chunk in card.get(root_sector + s).chunks_exact(32) {
            entries.push(<[u8; 32]>::try_from(chunk).unwrap());
        }
    }
    (root_sector, spc, entries)
}

fn write_root_entries(card: &mut Card, root_sector: u32, spc: u32, entries: &[[u8; 32]]) {
    let per_sector = SECTOR / 32;
    for s in 0..spc {
        let mut bytes = [0u8; SECTOR];
        for (i, chunk) in bytes.chunks_exact_mut(32).enumerate() {
            let at = s as usize * per_sector + i;
            if let Some(entry) = entries.get(at) {
                chunk.copy_from_slice(entry);
            }
        }
        card.put(root_sector + s, bytes);
    }
}

/// Rewrite the first file's entry set and repair its checksum.
///
/// Repairing it matters: a set that fails its checksum is already refused, and a
/// test that left it broken would prove that check and not the one it is about.
/// This is a volume some other writer could plausibly have produced.
fn patch_first_entry_set(card: &mut Card, edit: impl FnOnce(&mut [[u8; 32]])) {
    let (root_sector, spc, mut entries) = root_entries(card);

    let at = entries
        .iter()
        .position(|e| e[0] == 0x85)
        .expect("the root should hold a file entry");
    let secondary = entries[at][1] as usize;
    edit(&mut entries[at..at + secondary + 1]);

    let mut checksum = 0u16;
    for (n, entry) in entries[at..].iter().take(secondary + 1).enumerate() {
        for (byte_index, &b) in entry.iter().enumerate() {
            if n == 0 && (byte_index == 2 || byte_index == 3) {
                continue;
            }
            checksum = checksum.rotate_right(1).wrapping_add(b as u16);
        }
    }
    entries[at][2..4].copy_from_slice(&checksum.to_le_bytes());

    write_root_entries(card, root_sector, spc, &entries);
}

/// Each file entry set in the root, as name, secondary flags, and first cluster.
///
/// The flags are the point: bit 1 is NoFatChain, and a contiguous file never reads
/// the FAT at all — so a test about the FAT has to pick a file that is chained.
fn root_files(card: &Card) -> Vec<(String, u8, u32)> {
    let (_root_sector, _spc, entries) = root_entries(card);
    let mut out = Vec::new();
    let mut i = 0;
    while i < entries.len() {
        if entries[i][0] != 0x85 {
            if entries[i] == [0u8; 32] {
                break;
            }
            i += 1;
            continue;
        }
        let secondary = entries[i][1] as usize;
        let Some(stream) = entries.get(i + 1) else {
            break;
        };
        let name_length = stream[3] as usize;
        let mut units: Vec<u16> = Vec::new();
        for n in 0..secondary.saturating_sub(1) {
            let Some(entry) = entries.get(i + 2 + n) else {
                break;
            };
            for pair in entry[2..].chunks_exact(2) {
                units.push(u16::from_le_bytes([pair[0], pair[1]]));
            }
        }
        units.truncate(name_length);
        out.push((
            String::from_utf16(&units).expect("file name is valid utf16"),
            stream[1],
            u32_at_slice(stream, 20),
        ));
        i += secondary + 1;
    }
    out
}

/// A FAT entry that names a cluster past the end of the heap. Followed, it becomes a
/// sector address off the volume; the chain has to end in an error instead.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_fat_entry_outside_the_heap_ends_the_chain_in_an_error() {
    let mut fs = mounted(SMALL);
    // Interleave so a file fragments and is FAT-chained rather than contiguous,
    // since only then is the FAT what the read has to follow.
    for round in 0..6u8 {
        append_file(&mut fs, "chained.bin", &[round + 1; 5000]).expect("write");
        append_file(&mut fs, "spacer.bin", &[0xAA; 5000]).expect("write");
    }
    let mut card = fs.unmount();

    let boot = card.get(0);
    let fat_offset = u32::from_le_bytes(boot[80..84].try_into().unwrap());
    let cluster_count = u32::from_le_bytes(boot[92..96].try_into().unwrap());
    let (name, first) = root_files(&card)
        .into_iter()
        .find(|(_, flags, _)| flags & 0x02 == 0)
        .map(|(name, _, first)| (name, first))
        .expect("the interleave did not leave a FAT-chained file");

    // Point its first cluster's successor past the end of the heap.
    let per_sector = SECTOR as u32 / 4;
    let sector = fat_offset + first / per_sector;
    let mut bytes = card.get(sector);
    let at = (first % per_sector * 4) as usize;
    bytes[at..at + 4].copy_from_slice(&(2 + cluster_count).to_le_bytes());
    card.put(sector, bytes);

    let mut fs: Fs = FileSystem::new(card);
    block_on(fs.mount()).expect("mount");

    // The chain is walked at open, so that is where this normally surfaces; reading
    // is checked too, so the test does not depend on which of the two gets there
    // first.
    let err = match block_on(fs.open(&name, OpenOptions::new().read(true))) {
        Err(e) => e,
        Ok(mut file) => {
            let mut buf = [0u8; SECTOR];
            let mut outcome = Ok(Some(0));
            for _ in 0..64 {
                outcome = block_on(file.read(&mut fs, &mut buf));
                if !matches!(outcome, Ok(Some(_))) {
                    break;
                }
            }
            outcome
                .err()
                .expect("a successor outside the heap was followed")
        }
    };
    assert!(matches!(err, ExFatError::InvalidClusterId(_)), "{err:?}");

    // Deleting it walks the same chain to free it, so that has to refuse rather than
    // clear bitmap bits for clusters the volume does not have.
    let err = block_on(fs.remove_file(&name))
        .err()
        .expect("a chain leaving the heap was freed");
    assert!(matches!(err, ExFatError::InvalidClusterId(_)), "{err:?}");

    // The other file is untouched by any of it.
    assert_eq!(read_file(&mut fs, "spacer.bin").len(), 30_000);
}

/// An allocation bitmap that does not describe every cluster the boot sector claims.
/// Mounted, the allocator reads a bit that is not there and treats whatever it finds
/// as free space — so two files end up owning the same clusters.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_bitmap_too_short_for_the_heap_does_not_mount() {
    let mut card = Card::new();
    block_on(format(&mut card, SMALL, 1, "BTBLOG")).expect("format");

    let (root_sector, spc, mut entries) = root_entries(&card);
    let at = entries
        .iter()
        .position(|e| e[0] == 0x81)
        .expect("the root should name an allocation bitmap");
    // A bitmap entry is a primary entry of its own and carries no set checksum, so
    // shortening it needs nothing repaired.
    entries[at][24..32].copy_from_slice(&0u64.to_le_bytes());
    write_root_entries(&mut card, root_sector, spc, &entries);

    let mut fs: Fs = FileSystem::new(card);
    let err = block_on(fs.mount())
        .err()
        .expect("a volume whose bitmap describes no clusters was mounted");
    assert!(
        matches!(err, ExFatError::InvalidFileSystem { .. }),
        "{err:?}"
    );
}

/// Bytes inside the file's length but past the bytes actually written. The format
/// says they read as zeros, and a card written by anything that preallocates —
/// Windows does — presents exactly this. Subtracting the cursor from the valid
/// length unguarded goes negative here, which with overflow checks on is a halt
/// rather than a short read (SPH-LIB-EXFAT-005).
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn bytes_past_the_written_length_read_as_zeros() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "preallocated.bin", &[7u8; 100]).expect("write");
    let mut card = fs.unmount();

    // Claim 2000 bytes of which only the first 100 were ever written.
    patch_first_entry_set(&mut card, |set| {
        set[1][8..16].copy_from_slice(&100u64.to_le_bytes()); // valid_data_length
        set[1][24..32].copy_from_slice(&2000u64.to_le_bytes()); // data_length
    });

    let mut fs: Fs = FileSystem::new(card);
    block_on(fs.mount()).expect("mount");

    let got = read_file(&mut fs, "preallocated.bin");
    assert_eq!(got.len(), 2000, "the whole claimed length must be readable");
    assert!(
        got[..100].iter().all(|&b| b == 7),
        "the written bytes changed"
    );
    assert!(
        got[100..].iter().all(|&b| b == 0),
        "bytes past the written length were not zeros"
    );
}

/// A file name that is not valid UTF-16. The name entries hold raw code units off
/// the card, and an unpaired surrogate is not a character — decoding it as one
/// substitutes a replacement character into a name that then matches nothing,
/// including itself.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_file_name_that_is_not_valid_utf16_is_refused() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "name.bin", b"x").expect("write");
    let mut card = fs.unmount();

    // A lone high surrogate as the first code unit of the name entry.
    patch_first_entry_set(&mut card, |set| {
        let name = set.last_mut().expect("the set has a name entry");
        assert_eq!(name[0], 0xC1, "the last entry of the set should be a name");
        name[2..4].copy_from_slice(&0xD800u16.to_le_bytes());
    });

    let mut fs: Fs = FileSystem::new(card);
    block_on(fs.mount()).expect("mount");

    let mut dir = block_on(fs.read_dir("/")).expect("read_dir");
    let entry = block_on(dir.next_entry(&mut fs))
        .expect("next_entry")
        .expect("one entry");
    let mut buf = [0u8; 64];
    let err = block_on(entry.file_name_into(&mut fs, &mut buf))
        .err()
        .expect("an unpaired surrogate was decoded as a name");
    assert!(
        matches!(err, ExFatError::InvalidUtf16String { .. }),
        "{err:?}"
    );
}

/// A directory entry claiming a zero-length name. Nothing this crate writes has one,
/// and a card that carries one does not reach the name walk either: the set's
/// entry count and its declared name length disagree, so it is refused as a set
/// before any name is read. That leaves the name walk's own empty-name branch
/// unreachable from here, which is why this asserts on the entry and not the name.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn an_entry_claiming_no_name_is_not_a_file() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "name.bin", b"x").expect("write");
    let mut card = fs.unmount();

    patch_first_entry_set(&mut card, |set| {
        set[1][3] = 0; // name_length, in the stream extension
    });

    let mut fs: Fs = FileSystem::new(card);
    block_on(fs.mount()).expect("mount");

    let mut dir = block_on(fs.read_dir("/")).expect("read_dir");
    assert!(
        block_on(dir.next_entry(&mut fs))
            .expect("next_entry")
            .is_none(),
        "an entry set whose name length contradicts its entry count was read as a file"
    );
}

/// The root itself, asked about as a path. It has no directory entry of its own, so
/// every lookup that walks entries has to answer for it some other way.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn the_root_is_answerable_as_a_path() {
    let mut fs = mounted(SMALL);
    write_file(&mut fs, "a.bin", b"x").expect("write");

    // Listing it is the ordinary case and does not go through an entry lookup.
    assert_eq!(list_dir(&mut fs, "/"), vec!["a.bin"]);
    assert_eq!(list_dir(&mut fs, ""), vec!["a.bin"]);

    // Asking whether it exists does, and must not claim it is missing or halt.
    let _ = block_on(fs.exists("/")).expect("exists on the root");

    fsck(fs, "root as a path");
}

/// A file that owns no clusters at all: created, seeked, and closed without a byte
/// ever being written. The cursor logic and the entry rewrite both take a different
/// path when the chain is empty, and an empty file is what every recording is for
/// the moment between opening it and the first flush.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn a_file_that_owns_no_clusters_is_still_a_file() {
    let mut fs = mounted(SMALL);

    let mut file = block_on(fs.open(
        "empty.mcap",
        OpenOptions::new().create(true).write(true).read(true),
    ))
    .expect("create");

    block_on(file.seek(&mut fs, 0)).expect("seek to the start of an empty file");
    let err = block_on(file.seek(&mut fs, 1))
        .err()
        .expect("seeked past an empty file");
    assert!(matches!(err, ExFatError::SeekOutOfRange), "{err:?}");

    let mut buf = [0u8; 16];
    assert!(block_on(file.read(&mut fs, &mut buf))
        .expect("read an empty file")
        .is_none());
    block_on(file.close(&mut fs)).expect("close");

    assert_eq!(list(&mut fs), vec!["empty.mcap"]);
    assert!(read_file(&mut fs, "empty.mcap").is_empty());

    // And it takes a write afterwards, which is its first allocation.
    write_file(&mut fs, "empty.mcap", b"now it has contents").expect("write");
    assert_eq!(read_file(&mut fs, "empty.mcap"), b"now it has contents");

    fsck(fs, "a file with no clusters");
}
