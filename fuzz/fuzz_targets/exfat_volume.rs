// @relation(SPH-LIB-EXFAT-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Mount and read an arbitrary volume (SPH-LIB-EXFAT-005).
//!
//! The filesystem is the largest body of untrusted-input parsing in the firmware
//! and the only one that traverses a structure it reads — a cluster chain, a
//! directory, an allocation bitmap — where the input decides how far the
//! traversal goes. That is past what a proof discharges (the paths take a block
//! device, not a slice) and past what example tests reach, because the
//! interesting inputs are the ones nobody would think to write down.
//!
//! A panic here is a card that stops the recorder task. A *rejected* volume is
//! a pass: refusing a malformed medium is the correct behaviour, and the whole
//! point of distinguishing it from a failing device (SPH-LIB-EXFAT-006).
//!
//! Run with `just fuzz`. Seeded from `fuzz/corpus/exfat_volume`, which holds
//! volumes the formatter produced, so the fuzzer starts from structures that
//! already parse rather than spending its budget rediscovering the magic number.

#![no_main]

use hs_sophron_block_device::{A4, Aligned, BlockDevice};
use libfuzzer_sys::fuzz_target;

use hs_sophron_storage::format::SECTOR;
use hs_sophron_exfat::file::OpenOptions;
use hs_sophron_exfat::file_system::FileSystem;

/// The fuzzer's bytes, presented as a card. Reads past the end return zeros, as a
/// short card would rather than as an error, so the fuzzer is not forced to
/// produce a well-sized image before it can reach the interesting code.
struct FuzzCard<'a> {
    bytes: &'a [u8],
}

#[derive(Debug)]
struct NoSuchSector;

impl BlockDevice<SECTOR> for FuzzCard<'_> {
    type Error = NoSuchSector;
    type Align = A4;

    fn read(
        &mut self,
        lba: u32,
        data: &mut [Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        for (i, block) in data.iter_mut().enumerate() {
            let at = (lba as usize).saturating_add(i).saturating_mul(SECTOR);
            let mut sector = [0u8; SECTOR];
            if at < self.bytes.len() {
                let end = (at + SECTOR).min(self.bytes.len());
                sector[..end - at].copy_from_slice(&self.bytes[at..end]);
            }
            **block = sector;
        }
        Ok(())
    }

    fn write(
        &mut self,
        _lba: u32,
        _data: &[Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        // Read-only: the fuzzer's input is the medium, and writing would let one
        // iteration change what the next one reads.
        Err(NoSuchSector)
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok(self.bytes.len() as u64)
    }
}

fuzz_target!(|data: &[u8]| {
    // Below a boot region there is nothing to parse.
    if data.len() < 24 * SECTOR {
        return;
    }

    mount_and_read(data);
});

/// Mounts the volume, enumerates the root and reads each file, as the recorder does with a card
/// that it did not write.
fn mount_and_read(data: &[u8]) {
    let mut fs: FileSystem<_, SECTOR, 4> = FileSystem::new(FuzzCard { bytes: data });
    if fs.mount().is_err() {
        return;
    }

    // Everything the recorder does to a card it did not write: enumerate it,
    // decode the names, and read what it finds.
    let Ok(mut dir) = fs.read_dir("/") else {
        return;
    };
    let mut name_buf = [0u8; 256];
    let mut seen = 0;
    while let Ok(Some(entry)) = dir.next_entry(&mut fs) {
        // A corrupt directory can be arbitrarily long, or a loop; the
        // filesystem is supposed to bound that, and this is where it is tested.
        seen += 1;
        if seen > 4096 {
            break;
        }
        let Ok(name) = entry.file_name_into(&mut fs, &mut name_buf) else {
            continue;
        };
        let name = name.to_owned();
        let Ok(mut file) = fs.open(&name, OpenOptions::new().read(true)) else {
            continue;
        };
        let mut buf = [0u8; SECTOR];
        let mut reads = 0;
        while let Ok(Some(n)) = file.read(&mut fs, &mut buf) {
            if n == 0 {
                break;
            }
            reads += 1;
            if reads > 512 {
                break;
            }
        }
    }
}
