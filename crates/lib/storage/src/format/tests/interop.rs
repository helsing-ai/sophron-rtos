// @relation(SPH-LIB-EXFAT-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Does anything other than us accept what we wrote (SPH-LIB-EXFAT-004)?
//!
//! Every other test in this crate checks the storage stack against itself and
//! against the specification. That is necessary and it is not sufficient: the
//! reason to write exFAT at all is that a card can be pulled and read on a
//! laptop, and a volume that only this code understands fails at the one job
//! SPH-LIB-EXFAT-004 exists for.
//!
//! So these write a volume to a file and hand it to whatever the host has —
//! `fsck.exfat` on Linux, `fsck_exfat` on macOS, and on macOS an actual mount
//! through the kernel's own driver. No card and no board required, which is the
//! point: this catches a malformed volume at the desk rather than in a field.
//!
//! Skipped, loudly, when the tool is absent. A test that silently passes because
//! it did nothing is worse than no test — it reads as evidence.
//!
//! To diff a volume against one the host formatted, write `populated_image()` to
//! a file and compare it with the output of `newfs_exfat` on an image of the same
//! size.
//!

#![allow(
    clippy::too_many_lines,
    reason = "test code runs one host tool scenario from start to end in one test"
)]

use super::*;

use std::io::Write;
use std::process::Command;

use hs_sophron_exfat::file::OpenOptions;
use hs_sophron_exfat::file_system::FileSystem;

/// A card in memory, dense so it can be written out as a disk image.
struct ImageCard {
    bytes: Vec<u8>,
}

impl ImageCard {
    fn new(sectors: u64) -> Self {
        Self {
            bytes: vec![0u8; sectors as usize * SECTOR],
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct OutOfRange;

impl BlockDevice<SECTOR> for ImageCard {
    type Error = OutOfRange;
    type Align = A4;

    fn read(
        &mut self,
        lba: u32,
        data: &mut [Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        for (i, block) in data.iter_mut().enumerate() {
            let at = (lba as usize + i) * SECTOR;
            let end = at + SECTOR;
            if end > self.bytes.len() {
                return Err(OutOfRange);
            }
            block.copy_from_slice(&self.bytes[at..end]);
        }
        Ok(())
    }

    fn write(
        &mut self,
        lba: u32,
        data: &[Aligned<Self::Align, [u8; SECTOR]>],
    ) -> Result<(), Self::Error> {
        for (i, block) in data.iter().enumerate() {
            let at = (lba as usize + i) * SECTOR;
            let end = at + SECTOR;
            if end > self.bytes.len() {
                return Err(OutOfRange);
            }
            self.bytes[at..end].copy_from_slice(&**block);
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        Ok(self.bytes.len() as u64)
    }
}

/// Gives the value of a blocking call. The calls were futures in the async version of the
/// crate; the helper keeps the call sites of the tests unchanged.
fn block_on<T>(value: T) -> T {
    value
}

/// 48 MB, which lands on 4 KB clusters — the small-cluster layout, where the
/// metadata is proportionally largest and a sizing mistake shows up soonest.
const CARD: u64 = 48 * 1024 * 1024 / SECTOR as u64;

/// Format a volume and put a couple of plausible recordings on it, exactly as the
/// recorder would: created, appended to in chunks, flushed, closed.
fn populated_image() -> Vec<u8> {
    let mut card = ImageCard::new(CARD);
    block_on(format(&mut card, CARD, 0xB7B0_1234, "BTBLOG")).expect("format");

    let mut fs: FileSystem<_, SECTOR, 4> = FileSystem::new(card);
    block_on(fs.mount()).expect("mount");

    for session in 1..=3u32 {
        let mut name = [0u8; super::NAME_LEN];
        let name = super::file_name(session, &mut name).to_owned();
        let mut file = block_on(fs.open(
            &name,
            OpenOptions::new().create(true).write(true).append(true),
        ))
        .expect("create");
        // A plausible recording: MCAP magic, then a few chunks of content.
        for piece in expected_content(session) {
            block_on(file.write(&mut fs, &piece)).expect("write");
        }
        block_on(file.flush(&mut fs)).expect("flush");
        block_on(file.close(&mut fs)).expect("close");
    }

    fs.unmount().bytes
}

/// What one recording contains: the MCAP magic, then chunks whose byte varies so
/// a read that returns the right length from the wrong clusters is still caught.
///
/// Shared between writing the image and checking it, so the expectation cannot
/// drift from what was written — the first version of this test asserted a
/// content the image never had, and reported the filesystem as broken.
fn expected_content(session: u32) -> Vec<Vec<u8>> {
    let mut pieces: Vec<Vec<u8>> = vec![b"\x89MCAP0\r\n".to_vec()];
    for chunk in 0..session * 4 {
        pieces.push(vec![b'a' + (chunk % 26) as u8; 3000]);
    }
    pieces
}

/// The same content, flat. Only the mount test uses it, and that test runs only on macOS.
#[cfg(target_os = "macos")]
fn expected_bytes(session: u32) -> Vec<u8> {
    expected_content(session).concat()
}

/// Write an image to a temporary file and return its path.
fn write_image(name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(name);
    let mut f = std::fs::File::create(&path).expect("create image");
    f.write_all(bytes).expect("write image");
    f.sync_all().expect("sync image");
    path
}

/// Whether a program is on PATH.
fn have(program: &str) -> bool {
    Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {program}"))
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// The host's own exFAT checker accepts a volume this stack formatted and wrote.
///
/// The checker is a third party with no stake in our interpretation of the
/// format, which is what makes it worth more than any assertion this crate can
/// make about itself. It is also the tool someone will reach for when a card
/// misbehaves in the field, so it needs to be quiet on a healthy one.
///
/// macOS's `fsck_exfat` needs a block device — handed a plain file it reports
/// both boot regions invalid, and it does that for volumes the operating system
/// formatted itself, so a failure against a file says nothing about the volume.
/// The image is attached without mounting to get a device node. Linux's
/// `fsck.exfat` reads a file directly.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
fn the_host_exfat_checker_accepts_our_volume() {
    let Some(tool) = ["fsck.exfat", "fsck_exfat"].into_iter().find(|t| have(t)) else {
        eprintln!(
            "SKIPPED: no host exFAT checker (fsck.exfat / fsck_exfat) on PATH. \
             This is one of only two checks that anything but us can read what we \
             write (SPH-LIB-EXFAT-004); install exfatprogs, or run it where one exists."
        );
        return;
    };

    let path = write_image("storage-interop-fsck.img", &populated_image());
    let attached = attach_without_mounting(&path);
    let target = attached
        .clone()
        .unwrap_or_else(|| path.display().to_string());

    let out = Command::new(tool)
        .arg(&target)
        .output()
        .expect("run the checker");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();

    if let Some(device) = &attached {
        let _ = Command::new("hdiutil")
            .args(["detach", "-quiet", device])
            .output();
    }
    let _ = std::fs::remove_file(&path);

    if attached.is_none() && cfg!(target_os = "macos") {
        eprintln!("SKIPPED: could not attach the image as a device, and this checker needs one");
        return;
    }

    assert!(
        out.status.success() && !stdout.contains("invalid"),
        "{tool} rejected a volume we formatted and wrote.\n\
         This is the case SPH-LIB-EXFAT-004 exists to prevent: a card only we can read.\n\
         --- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"
    );
}

/// Attach an image as a block device without mounting it, returning the device
/// node. `None` where that is not possible, which is everywhere but macOS.
fn attach_without_mounting(path: &std::path::Path) -> Option<String> {
    if !cfg!(target_os = "macos") || !have("hdiutil") {
        return None;
    }
    let out = Command::new("hdiutil")
        .args([
            "attach",
            "-nomount",
            "-imagekey",
            "diskimage-class=CRawDiskImage",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .find(|s| s.starts_with("/dev/disk"))
        .map(|s| s.to_owned())
}

/// The operating system mounts the volume through its own driver, and the
/// recordings are there with the sizes and contents we wrote.
///
/// A checker validates structure; a mount validates that the structure means what
/// we think it means. Only run where the host can mount a disk image without
/// privileges — macOS can, so this runs on the bench machines and skips in CI.
/// @relation(SPH-LIB-EXFAT-004, scope=function, role=Verifies)
#[test]
#[cfg(target_os = "macos")]
fn the_operating_system_mounts_our_volume_and_reads_it_back() {
    if !have("hdiutil") {
        eprintln!("SKIPPED: no hdiutil");
        return;
    }

    let path = write_image("storage-interop-mount.img", &populated_image());

    let attach = Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-plist"])
        .arg(&path)
        .output()
        .expect("hdiutil attach");
    let plist = String::from_utf8_lossy(&attach.stdout).to_string();
    if !attach.status.success() {
        let _ = std::fs::remove_file(&path);
        panic!(
            "the operating system refused to attach a volume we wrote.\n{}",
            String::from_utf8_lossy(&attach.stderr)
        );
    }

    // The plist names the device node and, if it mounted, the mount point.
    let mount_point = plist
        .split("<string>")
        .filter_map(|s| s.split("</string>").next())
        .find(|s| s.starts_with("/Volumes/"))
        .map(|s| s.to_owned());
    let device = plist
        .split("<string>")
        .filter_map(|s| s.split("</string>").next())
        .find(|s| s.starts_with("/dev/disk"))
        .map(|s| s.trim().to_owned());

    let result = (|| -> Result<(), String> {
        let mount_point = mount_point.ok_or_else(|| {
            format!("attached but the operating system did not mount it as exFAT.\n{plist}")
        })?;

        let mut seen = Vec::new();
        for entry in std::fs::read_dir(&mount_point).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().to_string();
            // The operating system leaves its own bookkeeping on a mounted volume.
            if name.starts_with('.') {
                continue;
            }
            let len = entry.metadata().map_err(|e| e.to_string())?.len();
            seen.push((name, len));
        }
        seen.sort();

        let expected: Vec<(String, u64)> = (1..=3u32)
            .map(|s| {
                let mut buf = [0u8; super::NAME_LEN];
                let name = super::file_name(s, &mut buf).to_owned();
                (name, expected_bytes(s).len() as u64)
            })
            .collect();
        if seen != expected {
            return Err(format!("expected {expected:?}, the host saw {seen:?}"));
        }

        // And the content, byte for byte, not just the length: a directory entry
        // can be right while the cluster chain it points at is not, and a wrong
        // chain most often yields the right number of the wrong bytes.
        for session in 1..=3u32 {
            let mut buf = [0u8; super::NAME_LEN];
            let name = super::file_name(session, &mut buf).to_owned();
            let got = std::fs::read(std::path::Path::new(&mount_point).join(&name))
                .map_err(|e| e.to_string())?;
            let want = expected_bytes(session);
            if got != want {
                let at = got
                    .iter()
                    .zip(&want)
                    .position(|(a, b)| a != b)
                    .map(|i| format!("first differing byte at {i}"))
                    .unwrap_or_else(|| format!("length {} vs {}", got.len(), want.len()));
                return Err(format!("{name} came back altered: {at}"));
            }
        }
        Ok(())
    })();

    if let Some(device) = device {
        let _ = Command::new("hdiutil")
            .args(["detach", "-quiet", &device])
            .output();
    }
    let _ = std::fs::remove_file(&path);

    if let Err(e) = result {
        panic!("the operating system read our volume back wrongly: {e}");
    }
}

/// Write formatter-produced volumes into the corpus of the `exfat_volume` fuzz target.
///
/// Ignored: it is a tool, not a check. Seeding matters because a fuzzer starting
/// from random bytes spends its whole budget rediscovering the magic number and
/// never reaches the traversals that are the point of fuzzing this at all.
#[test]
#[ignore = "corpus seeding tool: run via `just fuzz-seed`"]
fn seed_the_fuzz_corpus() {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fuzz/corpus/exfat_volume"
    ));
    std::fs::create_dir_all(dir).expect("create the corpus directory");

    // Deliberately the smallest volumes that still parse. A fuzzer mutates one
    // byte at a time, so a large seed is a large surface it will never cover and
    // a slow iteration it pays for every time — the structures worth mutating are
    // all in the first megabyte.
    // Under libFuzzer's default one-megabyte input ceiling, or the seeds are
    // truncated into volumes that do not mount and the fuzzer spends its whole
    // budget on the boot sector.
    let small = 768 * 1024 / SECTOR as u64;

    let mut card = ImageCard::new(small);
    block_on(format(&mut card, small, 1, "BTBLOG")).expect("format");
    std::fs::write(dir.join("empty"), &card.bytes).expect("write");

    // And one with a recording on it, so the directory and a cluster chain are
    // there to be mutated rather than only the metadata.
    let mut card = ImageCard::new(small);
    block_on(format(&mut card, small, 1, "BTBLOG")).expect("format");
    let mut fs: FileSystem<_, SECTOR, 4> = FileSystem::new(card);
    block_on(fs.mount()).expect("mount");
    let mut file = block_on(fs.open(
        "00000001.mcap",
        OpenOptions::new().create(true).write(true).append(true),
    ))
    .expect("create");
    block_on(file.write(&mut fs, &[0x42u8; 9000])).expect("write");
    block_on(file.flush(&mut fs)).expect("flush");
    block_on(file.close(&mut fs)).expect("close");
    std::fs::write(dir.join("populated"), &fs.unmount().bytes).expect("write");

    let total: u64 = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .sum();
    eprintln!("seeded {} ({total} bytes)", dir.display());
}
