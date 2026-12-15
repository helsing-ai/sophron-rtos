// @relation(DEMO-REC-001, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the session selection on an exFAT volume that the exFAT library mounts, through blocking
//! calls on a card in memory.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure"
)]

use std::collections::BTreeMap;

use hs_sophron_block_device::{Aligned, BlockDevice, A4};
use hs_sophron_exfat::file::OpenOptions;
use hs_sophron_exfat::file_system::FileSystem;
use hs_sophron_recorder::session::{format_name, Scan, NAME_LEN};
use hs_sophron_storage::format::{format, SECTOR};

/// A card in memory. A sector that no write touched reads as zeros.
struct Card(BTreeMap<u32, [u8; SECTOR]>);

impl BlockDevice<SECTOR> for Card {
    type Error = core::convert::Infallible;
    type Align = A4;

    fn read(
        &mut self,
        lba: u32,
        data: &mut [Aligned<A4, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        for (sector, block) in (lba..).zip(data.iter_mut()) {
            **block = self.0.get(&sector).copied().unwrap_or([0; SECTOR]);
        }
        Ok(())
    }

    fn write(&mut self, lba: u32, data: &[Aligned<A4, [u8; SECTOR]>]) -> Result<(), Self::Error> {
        for (sector, block) in (lba..).zip(data.iter()) {
            self.0.insert(sector, **block);
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok(u64::MAX)
    }
}

type Volume = FileSystem<Card, SECTOR, 4>;

/// Gives a mounted volume of 64 MiB that holds a file of each name.
fn volume_with(names: &[&str]) -> Volume {
    let mut card = Card(BTreeMap::new());
    format(&mut card, 64 * 1024 * 1024 / SECTOR as u64, 1, "LOG").expect("the format");
    let mut volume: Volume = FileSystem::new(card);
    volume.mount().expect("the mount");
    for name in names {
        let mut file = volume
            .open(name, OpenOptions::new().create(true).write(true))
            .expect("the file opens");
        file.write(&mut volume, b"\x89MCAP0\r\n")
            .expect("the write");
        file.close(&mut volume).expect("the close");
    }
    volume
}

/// Scans the root directory of the volume, as a recorder does at its start.
fn scan_of(volume: &mut Volume) -> Scan {
    let mut scan = Scan::new();
    let mut directory = volume.read_dir("/").expect("the root directory");
    while let Some(entry) = directory.next_entry(volume).expect("the next entry") {
        let mut name = [0u8; 255];
        scan.observe(entry.file_name_into(volume, &mut name).expect("the name"));
    }
    scan
}

/// @relation(DEMO-REC-001, scope=function, role=Verifies)
#[test]
fn the_sessions_on_a_mounted_volume_give_the_next_and_the_oldest_session() {
    let mut volume = volume_with(&["00000003.mcap", "00000007.mcap", "notes.txt"]);
    let scan = scan_of(&mut volume);
    assert_eq!(scan.sessions(), 2);
    assert_eq!(
        scan.strangers(),
        1,
        "a file of another name is not a session"
    );
    assert_eq!(scan.oldest(), Some(3));
    assert_eq!(scan.next_session(), 8);
}

/// @relation(DEMO-REC-001, scope=function, role=Verifies)
#[test]
fn a_session_named_on_the_volume_is_found_by_the_next_scan() {
    let mut volume = volume_with(&[]);
    let first = scan_of(&mut volume).next_session();
    assert_eq!(first, 1, "an empty volume starts at session 1");
    let mut name = [0u8; NAME_LEN];
    let file = volume
        .open(
            format_name(first, &mut name),
            OpenOptions::new().create(true).write(true),
        )
        .expect("the session file opens");
    file.close(&mut volume).expect("the close");
    let scan = scan_of(&mut volume);
    assert_eq!((scan.newest(), scan.next_session()), (Some(1), 2));
}
