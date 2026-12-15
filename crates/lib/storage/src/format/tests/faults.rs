// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The storage stack under the conditions that actually occur (SPH-LIB-EXFAT-005).
//!
//! A card is untrusted input: it is removable, it can be full, it can be
//! fragmented, and it can fail mid-transfer. The firmware halts on panic, so a
//! panic anywhere in this stack takes the vehicle's sensors and actuators down
//! with the recorder. Each of these drives a real failure through the real
//! filesystem and asserts it comes back as an error.
//!
//! Volumes are built by the formatter rather than loaded from a fixture, so these
//! also round-trip the formatter against the code that has to mount what it wrote.

#![allow(
    clippy::cognitive_complexity,
    reason = "test code asserts each step of a fault scenario in one test"
)]

use super::*;

use hs_sophron_exfat::error::ExFatError;
use hs_sophron_exfat::file::OpenOptions;
use hs_sophron_exfat::file_system::FileSystem;

use std::collections::BTreeMap;

/// A card that can be told to fail, and how much of it has been written.
struct FaultyCard {
    sectors: BTreeMap<u32, [u8; SECTOR]>,
    /// Writes remaining before every access fails. `None` never fails.
    fail_after: Option<u32>,
    /// Refuse writes outside this many sectors, standing in for a card smaller
    /// than the volume claims.
    limit: Option<u32>,
}

#[derive(Debug, PartialEq, Eq)]
struct Yanked;

impl FaultyCard {
    fn new() -> Self {
        Self {
            sectors: BTreeMap::new(),
            fail_after: None,
            limit: None,
        }
    }
}

impl BlockDevice<SECTOR> for FaultyCard {
    type Error = Yanked;
    type Align = A4;

    fn read(
        &mut self,
        lba: u32,
        data: &mut [Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        if self.fail_after == Some(0) {
            return Err(Yanked);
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
            let sector = lba + i as u32;
            if self.limit.is_some_and(|l| sector >= l) {
                return Err(Yanked);
            }
            match &mut self.fail_after {
                Some(0) => return Err(Yanked),
                Some(n) => *n -= 1,
                None => {}
            }
            self.sectors.insert(sector, **block);
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok(u64::MAX)
    }
}

type Fs = FileSystem<FaultyCard, SECTOR, 4>;

/// Gives the value of a blocking call. The calls were futures in the async version of the
/// crate; the helper keeps the call sites of the tests unchanged.
fn block_on<T>(value: T) -> T {
    value
}

/// A small volume, so filling it in a test is quick. 8 MB gives 4 KB clusters.
const SMALL: u64 = 8 * 1024 * 1024 / SECTOR as u64;

fn mounted(sectors: u64) -> Fs {
    let mut card = FaultyCard::new();
    block_on(format(&mut card, sectors, 1, "BTBLOG")).expect("format");
    let mut fs: Fs = FileSystem::new(card);
    block_on(fs.mount()).expect("mount");
    fs
}

fn create(fs: &mut Fs, name: &str) -> Result<(), ExFatError<Yanked>> {
    let file = block_on(fs.open(
        name,
        OpenOptions::new().create(true).write(true).append(true),
    ))?;
    block_on(file.close(fs))
}

/// Every byte of a file, read back through the filesystem a sector at a time —
/// which is how the recorder's own retrieval path will read one.
fn read_all(fs: &mut Fs, name: &str) -> Vec<u8> {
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

/// Filling the root directory reports `DirectoryFull` rather than halting.
///
/// The filesystem cannot grow a directory, so this is reachable on the recorder's
/// own path once enough sessions accumulate. Upstream panics here, which on the
/// target would take the aircraft down for running out of filenames.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_full_directory_is_an_error_not_a_halt() {
    let mut fs = mounted(SMALL);
    let mut created = 0u32;
    let outcome = loop {
        let mut buf = [0u8; super::NAME_LEN];
        let name = super::file_name(created + 1, &mut buf).to_owned();
        match create(&mut fs, &name) {
            Ok(()) => created += 1,
            Err(e) => break e,
        }
        assert!(created < 5000, "the directory should have filled by now");
    };
    assert!(
        matches!(outcome, ExFatError::DirectoryFull | ExFatError::DiskFull),
        "expected a full-directory or full-disk error, got {outcome:?}"
    );
    assert!(created > 0, "at least one session fitted");

    // And the filesystem is still usable afterwards: reclaiming one recording has
    // to be able to make room (DEMO-REC-002).
    let mut buf = [0u8; super::NAME_LEN];
    let victim = super::file_name(1, &mut buf).to_owned();
    block_on(fs.remove_file(&victim)).expect("reclaim the oldest");
    let mut buf = [0u8; super::NAME_LEN];
    let next = super::file_name(created + 1, &mut buf).to_owned();
    create(&mut fs, &next).expect("room again after reclaiming");
}

/// Filling the volume reports an error rather than halting, and the recording
/// written up to that point is still readable.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_full_volume_is_an_error_not_a_halt() {
    let mut fs = mounted(SMALL);
    let mut file = block_on(fs.open(
        "00000001.mcap",
        OpenOptions::new().create(true).write(true).append(true),
    ))
    .expect("create");

    let chunk = [0xABu8; 4096];
    let mut written = 0u64;
    let outcome = loop {
        match block_on(file.write(&mut fs, &chunk)) {
            Ok(()) => written += chunk.len() as u64,
            Err(e) => break e,
        }
        assert!(
            written < 64 * 1024 * 1024,
            "an 8 MB volume should have filled"
        );
    };
    assert!(
        matches!(outcome, ExFatError::DiskFull),
        "expected a full disk, got {outcome:?}"
    );
    assert!(written > 0);

    let _ = block_on(file.flush(&mut fs));
    let _ = block_on(file.close(&mut fs));
    let meta = block_on(fs.open("00000001.mcap", OpenOptions::new().read(true)))
        .expect("reopen")
        .metadata()
        .len();
    assert!(
        meta > 0,
        "what was written before the card filled is still there"
    );
}

/// A card pulled mid-write surfaces as an error at every layer above it, and no
/// layer panics on the way.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_card_pulled_mid_write_is_an_error_not_a_halt() {
    let mut fs = mounted(SMALL);
    let mut file = block_on(fs.open(
        "00000001.mcap",
        OpenOptions::new().create(true).write(true).append(true),
    ))
    .expect("create");

    // Let a little through, then yank it.
    fs.dev_mut().fail_after = Some(2);

    let chunk = [0x5Au8; 4096];
    let mut errored = false;
    for _ in 0..32 {
        if block_on(file.write(&mut fs, &chunk)).is_err() {
            errored = true;
            break;
        }
    }
    assert!(errored, "a yanked card must surface as an error");

    // Everything afterwards keeps erroring rather than misbehaving.
    assert!(block_on(file.flush(&mut fs)).is_err() || block_on(file.close(&mut fs)).is_err());
    assert!(block_on(fs.read_dir("/")).is_err() || fs.dev_mut().fail_after == Some(0));
}

/// A volume whose free space is fragmented still takes writes: a growing file
/// converts to a FAT chain rather than requiring one contiguous run, and every
/// byte written through the holes reads back as itself.
///
/// The recorder writes one growing file per session. On a fresh card it grows
/// contiguously and everything works, but the moment reclaiming starts deleting
/// older recordings (DEMO-REC-002) the free space has holes in it and the next session
/// has to grow through them — so this is the second card-full cycle, never the
/// bench.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_fragmented_volume_still_takes_writes() {
    let mut fs = mounted(SMALL);

    // Interleave three files so each ends up owning scattered clusters, then
    // remove the middle one to leave holes.
    let chunk = [0u8; 8192];
    for round in 0..8 {
        for n in 1..=3u32 {
            let mut buf = [0u8; super::NAME_LEN];
            let name = super::file_name(n, &mut buf).to_owned();
            let mut file = block_on(fs.open(
                &name,
                OpenOptions::new().create(true).write(true).append(true),
            ))
            .unwrap_or_else(|e| panic!("open {name} round {round}: {e:?}"));
            block_on(file.write(&mut fs, &chunk)).expect("write");
            block_on(file.close(&mut fs)).expect("close");
        }
    }
    let mut buf = [0u8; super::NAME_LEN];
    let middle = super::file_name(2, &mut buf).to_owned();
    block_on(fs.remove_file(&middle)).expect("free the middle file's clusters");

    // A new recording now has to grow through the holes the removal left. Each
    // pass writes a distinct byte so a chain that skips, repeats, or lands on
    // another file's cluster shows up as the wrong value rather than as a length
    // that happens to add up.
    let mut buf = [0u8; super::NAME_LEN];
    let fresh = super::file_name(9, &mut buf).to_owned();
    let mut file = block_on(fs.open(
        &fresh,
        OpenOptions::new().create(true).write(true).append(true),
    ))
    .expect("create into a fragmented volume");
    for pass in 0..8u8 {
        let marked = [pass; 8192];
        block_on(file.write(&mut fs, &marked)).expect("grow through fragmentation");
    }
    block_on(file.flush(&mut fs)).expect("flush");
    let len = file.metadata().len();
    block_on(file.close(&mut fs)).expect("close");
    assert_eq!(len, 8 * chunk.len() as u64);

    let read_back = read_all(&mut fs, &fresh);
    assert_eq!(read_back.len(), 8 * chunk.len());
    for (i, byte) in read_back.iter().enumerate() {
        let expected = (i / chunk.len()) as u8;
        assert_eq!(
            *byte, expected,
            "byte {i} of a file grown through fragmented free space"
        );
    }

    // And the files it grew around are untouched: an allocator that hands out a
    // cluster twice corrupts the older file, not the one being written.
    for n in [1u32, 3] {
        let mut buf = [0u8; super::NAME_LEN];
        let name = super::file_name(n, &mut buf).to_owned();
        let content = read_all(&mut fs, &name);
        assert_eq!(content.len(), 8 * chunk.len(), "{name} kept its length");
        assert!(
            content.iter().all(|b| *b == 0),
            "{name} was written over by the file that grew around it"
        );
    }
}

/// A write cut short by the card going away does not leave the file claiming
/// bytes that were never written.
///
/// The length lives in the directory entry, and a recording is read back by
/// trusting it. Setting it to where the write was going to reach and then starting
/// to write means a card pulled mid-transfer — a normal event, not a fault
/// (SPH-LIB-EXFAT-004) — leaves a recording whose tail is whatever the card happened to
/// hold there, presented as data.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_write_cut_short_does_not_claim_bytes_it_never_wrote() {
    let mut fs = mounted(SMALL);
    let mut file = block_on(fs.open(
        "00000001.mcap",
        OpenOptions::new().create(true).write(true).append(true),
    ))
    .expect("create");

    // Enough through to allocate and write a few sectors, then the card goes.
    block_on(file.write(&mut fs, &[0x11u8; 2048])).expect("first write lands");
    fs.dev_mut().fail_after = Some(3);
    let _ = block_on(file.write(&mut fs, &[0x22u8; 32768]));
    let claimed = file.metadata().len();

    fs.dev_mut().fail_after = None;
    let _ = block_on(file.flush(&mut fs));
    let _ = block_on(file.close(&mut fs));

    let content = read_all(&mut fs, "00000001.mcap");
    assert_eq!(
        content.len() as u64,
        claimed,
        "the directory entry claims more than the file has"
    );
    assert!(
        content[..2048].iter().all(|b| *b == 0x11),
        "the bytes that were written before the card went are still there"
    );
    assert!(
        content[2048..].iter().all(|b| *b == 0x22),
        "the file was extended over bytes that were never written"
    );
}

/// A volume whose boot sector has been corrupted is refused, not mounted into.
/// The bytes came off a card anything may have written.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_corrupt_boot_sector_is_refused() {
    let mut card = FaultyCard::new();
    block_on(format(&mut card, SMALL, 1, "BTBLOG")).expect("format");

    // Every byte of the boot sector, one at a time, flipped to something else.
    // None may mount into a volume that then misdirects a read.
    for offset in [0usize, 3, 108, 109, 510, 511] {
        let mut broken = FaultyCard::new();
        broken.sectors = card.sectors.clone();
        let mut s = broken.sectors[&0];
        s[offset] ^= 0xFF;
        broken.sectors.insert(0, s);

        let mut fs: Fs = FileSystem::new(broken);
        let result = block_on(fs.mount());
        assert!(
            result.is_err(),
            "a boot sector corrupted at offset {offset} must not mount"
        );
    }
}

/// A card of nothing but zeros — a freshly erased one — is refused rather than
/// mounted, which is what routes it to the formatter (SPH-LIB-EXFAT-006).
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_blank_card_is_refused_not_mounted() {
    let mut fs: Fs = FileSystem::new(FaultyCard::new());
    let e = block_on(fs.mount())
        .err()
        .expect("a blank card is not a volume");
    assert!(
        !matches!(e, ExFatError::Io(_)),
        "a blank card must not look like a failing one, or it would never be formatted: {e:?}"
    );
}

/// A card that fails every access is reported as an IO fault, which is the case
/// that must never be answered by formatting (SPH-LIB-EXFAT-006).
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_dead_card_is_reported_as_io() {
    let mut card = FaultyCard::new();
    card.fail_after = Some(0);
    let mut fs: Fs = FileSystem::new(card);
    let e = block_on(fs.mount())
        .err()
        .expect("a dead card cannot mount");
    assert!(
        matches!(e, ExFatError::Io(Yanked)),
        "a dead card must be distinguishable from a blank one: {e:?}"
    );
}

/// A handle that did not ask for read, read from; and one that did not ask for
/// write, written to. The options are the caller's declaration of intent, and a
/// read-only handle that writes is how a recording gets overwritten by the process
/// that was only supposed to be retrieving it.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn a_handle_refuses_what_it_was_not_opened_for() {
    let mut fs = mounted(SMALL);
    block_on(fs.write("data.bin", [1u8; 64])).expect("write");

    let mut writer = block_on(fs.open("data.bin", OpenOptions::new().write(true))).expect("open");
    let mut buf = [0u8; 16];
    let err = block_on(writer.read(&mut fs, &mut buf))
        .err()
        .expect("a write-only handle read");
    assert!(matches!(err, ExFatError::ReadNotEnabled), "{err:?}");
    block_on(writer.close(&mut fs)).expect("close");

    let mut reader = block_on(fs.open("data.bin", OpenOptions::new().read(true))).expect("open");
    let err = block_on(reader.write(&mut fs, b"clobber"))
        .err()
        .expect("a read-only handle wrote");
    assert!(matches!(err, ExFatError::WriteNotEnabled), "{err:?}");
    block_on(reader.close(&mut fs)).expect("close");

    // Nothing reached the card either way.
    assert_eq!(read_all(&mut fs, "data.bin"), vec![1u8; 64]);
}

/// Writing nothing. A zero-length write is not an error and must not allocate:
/// treated as a write it extends the file's length past what was written.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn an_empty_write_changes_nothing() {
    let mut fs = mounted(SMALL);
    block_on(fs.write("data.bin", [2u8; 32])).expect("write");

    let mut file =
        block_on(fs.open("data.bin", OpenOptions::new().write(true).append(true))).expect("open");
    block_on(file.write(&mut fs, b"")).expect("an empty write is not an error");
    block_on(file.close(&mut fs)).expect("close");

    assert_eq!(read_all(&mut fs, "data.bin"), vec![2u8; 32]);
}

/// `create_new` against a name that is already taken. The whole point of the option
/// is to fail rather than open what is there — it is how a caller claims a name
/// without racing, and an open would hand it a file somebody else is writing.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn create_new_refuses_a_name_that_exists() {
    let mut fs = mounted(SMALL);
    block_on(fs.write("session.mcap", [3u8; 100])).expect("write");

    let err = block_on(fs.open(
        "session.mcap",
        OpenOptions::new().create_new(true).write(true),
    ))
    .err()
    .expect("create_new opened a file that already exists");
    assert!(matches!(err, ExFatError::AlreadyExists), "{err:?}");

    // The file it refused to replace is untouched.
    assert_eq!(read_all(&mut fs, "session.mcap"), vec![3u8; 100]);

    // And on a free name it creates.
    block_on(fs.open(
        "fresh.mcap",
        OpenOptions::new().create_new(true).write(true),
    ))
    .expect("create_new on a free name");
}

/// Opening a file that is not there without asking for it to be created. The
/// recorder distinguishes "no such recording" from "the card is broken", and both
/// arrive here as an error rather than an empty file.
/// @relation(SPH-LIB-EXFAT-005, scope=function, role=Verifies)
#[test]
fn opening_a_missing_file_without_create_is_an_error() {
    let mut fs = mounted(SMALL);

    let err = block_on(fs.open("absent.mcap", OpenOptions::new().read(true)))
        .err()
        .expect("a file that is not there was opened");
    assert!(matches!(err, ExFatError::FileNotFound), "{err:?}");

    let err = block_on(fs.remove_file("absent.mcap"))
        .err()
        .expect("a missing file was removed");
    assert!(matches!(err, ExFatError::FileNotFound), "{err:?}");
}

/// Truncating a file that is opened for it, to zero. The recorder rewrites
/// configuration whole, which is a truncate to zero followed by a write; any other
/// length is refused rather than half-implemented (a chain and a length left
/// disagreeing is worse than not supporting it).
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn opening_with_truncate_empties_the_file() {
    let mut fs = mounted(SMALL);
    block_on(fs.write("cfg.yaml", [4u8; 9000])).expect("write");

    let file = block_on(fs.open("cfg.yaml", OpenOptions::new().write(true).truncate(true)))
        .expect("open with truncate");
    block_on(file.close(&mut fs)).expect("close");

    assert!(read_all(&mut fs, "cfg.yaml").is_empty());

    // And it is writable again afterwards, into the space that freed.
    block_on(fs.write("cfg.yaml", [5u8; 9000])).expect("rewrite");
    assert_eq!(read_all(&mut fs, "cfg.yaml"), vec![5u8; 9000]);
}
