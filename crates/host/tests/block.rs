// @relation(SPH-LIB-BLK-001, SPH-LIB-BLK-002, SPH-HOST-010, SPH-LIB-EXFAT-001, SPH-LIB-EXFAT-003, SPH-LIB-MCAP-004, SPH-LIB-XTS-002, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the file block device, with the blocking formatter and file system on it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_block_device::{A4, Aligned, BlockDevice};
use hs_sophron_exfat::file::OpenOptions;
use hs_sophron_exfat::file_system::FileSystem;
use hs_sophron_host::{BLOCK_BYTES, FileBlockDevice, FileBlockError};
use std::path::PathBuf;

/// 32 MiB: the smallest card that the formatter plans comfortably.
const CARD_BLOCKS: u64 = 65_536;

fn scratch(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_file(&path);
    path
}

/// @relation(SPH-HOST-010, scope=function, role=Verifies)
#[test]
fn file_is_created_at_its_size_and_refuses_access_past_the_end() {
    let path = scratch("blocks.img");
    let mut device = FileBlockDevice::open(&path, 8).expect("create");
    assert_eq!(device.size().unwrap(), 8 * BLOCK_BYTES as u64);
    assert_eq!(
        std::fs::metadata(&path).unwrap().len(),
        8 * BLOCK_BYTES as u64
    );
    let block: [Aligned<A4, [u8; BLOCK_BYTES]>; 2] =
        [Aligned([7; BLOCK_BYTES]), Aligned([9; BLOCK_BYTES])];
    device.write(6, &block).expect("the last two blocks");
    let mut back = [Aligned([0; BLOCK_BYTES]); 2];
    device.read(6, &mut back).expect("read back");
    assert_eq!(back[0][0], 7);
    assert_eq!(back[1][511], 9);
    let Err(FileBlockError::OutOfRange { block: 7, count: 2 }) = device.write(7, &block) else {
        panic!("a write past the end is refused");
    };
    let mut one = [Aligned([0; BLOCK_BYTES]); 1];
    assert!(
        device.read(8, &mut one).is_err(),
        "a read past the end is refused"
    );
    drop(device);
    let reopened = FileBlockDevice::open(&path, 1_000).expect("reopen");
    assert_eq!(reopened.blocks(), 8, "an existing file keeps its size");
}

/// @relation(SPH-HOST-010, scope=function, role=Verifies)
#[test]
fn a_size_of_zero_blocks_is_refused_and_creates_no_file() {
    let path = scratch("zero.img");
    let Err(FileBlockError::NoBlocks) = FileBlockDevice::open(&path, 0) else {
        panic!("a device of no blocks is refused");
    };
    assert!(!path.exists(), "a refused size leaves no file");
}

/// @relation(SPH-HOST-010, scope=function, role=Verifies)
#[test]
fn an_existing_file_with_no_whole_block_is_refused() {
    let path = scratch("short.img");
    std::fs::write(&path, [0u8; BLOCK_BYTES - 1]).expect("write a short file");
    let Err(FileBlockError::NoBlocks) = FileBlockDevice::open(&path, 8) else {
        panic!("a file that holds no whole block is refused");
    };
    std::fs::write(&path, []).expect("write an empty file");
    let Err(FileBlockError::NoBlocks) = FileBlockDevice::open(&path, 8) else {
        panic!("an empty file is refused");
    };
}

/// Gives the size of each file that appears at `path` until `done` is set.
fn watch_sizes(path: &std::path::Path, done: &std::sync::atomic::AtomicBool) -> Vec<u64> {
    let mut sizes = Vec::new();
    while !done.load(std::sync::atomic::Ordering::SeqCst) {
        let Ok(metadata) = std::fs::metadata(path) else {
            continue;
        };
        sizes.push(metadata.len());
    }
    sizes
}

/// While a thread creates the file, a thread that watches the path sees no file or a file of the
/// full size, never a file that is partly made.
/// @relation(SPH-HOST-010, scope=function, role=Verifies)
#[test]
fn a_file_appears_only_at_its_full_size() {
    let full = CARD_BLOCKS * BLOCK_BYTES as u64;
    for round in 0..20 {
        let path = scratch(&format!("whole-{round}.img"));
        let watched = path.clone();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watcher_done = std::sync::Arc::clone(&done);
        let watcher = std::thread::spawn(move || watch_sizes(&watched, &watcher_done));
        let device = FileBlockDevice::open(&path, CARD_BLOCKS).expect("create");
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        let sizes = watcher.join().expect("the watcher ends");
        assert_eq!(device.blocks(), CARD_BLOCKS);
        assert!(
            sizes.iter().all(|size| *size == full),
            "round {round}: the path showed a file of {sizes:?} bytes"
        );
        let _ = std::fs::remove_file(&path);
    }
}

/// @relation(SPH-LIB-EXFAT-001, SPH-LIB-EXFAT-003, scope=function, role=Verifies)
#[test]
fn formatted_file_holds_a_recording_across_a_remount() {
    let path = scratch("card.img");
    let mut device = FileBlockDevice::open(&path, CARD_BLOCKS).expect("create");
    hs_sophron_storage::format::format(&mut device, CARD_BLOCKS, 0x0E5E_0001, "Sophron")
        .expect("format");
    let mut fs: FileSystem<_, BLOCK_BYTES, 4> = FileSystem::new(device);
    fs.mount().expect("mount");
    let mut file = fs
        .open(
            "FLIGHT01.MCAP",
            OpenOptions::new().create(true).write(true).append(true),
        )
        .expect("create the recording");
    let chunk = [0x5Au8; 3_000];
    for _ in 0..20 {
        file.write(&mut fs, &chunk).expect("append");
    }
    file.flush(&mut fs).expect("flush");
    file.close(&mut fs).expect("close");
    drop(fs);

    let device = FileBlockDevice::open(&path, CARD_BLOCKS).expect("reopen");
    let mut fs: FileSystem<_, BLOCK_BYTES, 4> = FileSystem::new(device);
    fs.mount().expect("mount again");
    let mut file = fs
        .open("FLIGHT01.MCAP", OpenOptions::new().read(true))
        .expect("open the recording");
    let mut total = 0usize;
    let mut buffer = [0u8; 4_096];
    while let Some(count) = file.read(&mut fs, &mut buffer).expect("read") {
        assert!(buffer[..count].iter().all(|byte| *byte == 0x5A));
        total += count;
    }
    assert_eq!(total, 60_000);
}

/// The JSON schema of the demonstration channel: an attitude quaternion with its time.
const ATTITUDE_SCHEMA: &[u8] = br#"{"type":"object","properties":{"time_us":{"type":"integer"},"w":{"type":"number"},"x":{"type":"number"},"y":{"type":"number"},"z":{"type":"number"}}}"#;

/// Writes an MCAP recording of `messages` attitude messages into the buffer of `writer`.
fn attitude_recording(writer: &mut hs_sophron_mcap::Writer<'_>, messages: u32) {
    writer.magic().expect("magic");
    writer
        .header("sophron", "sophron/host-test")
        .expect("header");
    writer
        .metadata("provenance", |map| {
            map.entry("software", "hs-sophron-host test")?;
            map.entry("card", "file block device")
        })
        .expect("metadata");
    writer
        .schema(1, "Attitude", "jsonschema", ATTITUDE_SCHEMA)
        .expect("schema");
    writer
        .channel(
            hs_sophron_mcap::Channel {
                id: 1,
                schema_id: 1,
                topic: "/estimate/attitude",
                message_encoding: "json",
            },
            |_| Ok(()),
        )
        .expect("channel");
    for sequence in 0..messages {
        let time_ns = u64::from(sequence) * 10_000_000;
        let payload = format!(
            r#"{{"time_us":{},"w":1.0,"x":0.0,"y":0.0,"z":{}}}"#,
            time_ns / 1_000,
            f64::from(sequence) / 1_000.0
        );
        let header = hs_sophron_mcap::MessageHeader {
            channel_id: 1,
            sequence,
            log_time_ns: time_ns,
            publish_time_ns: time_ns,
        };
        writer.message(header, payload.as_bytes()).expect("message");
    }
    writer.finish().expect("finish");
}

/// @relation(SPH-LIB-MCAP-004, scope=function, role=Verifies)
#[test]
fn mcap_recording_on_the_file_is_readable_by_the_reference_reader() {
    let path = scratch("recording.img");
    let mut device = FileBlockDevice::open(&path, CARD_BLOCKS).expect("create");
    hs_sophron_storage::format::format(&mut device, CARD_BLOCKS, 0x0E5E_0002, "Sophron")
        .expect("format");
    let mut fs: FileSystem<_, BLOCK_BYTES, 4> = FileSystem::new(device);
    let mut buffer = vec![0u8; 64 * 1024];
    let mut writer = hs_sophron_mcap::Writer::new(&mut buffer);
    attitude_recording(&mut writer, 200);
    let recording = writer.written().to_vec();
    let mut file = fs
        .open(
            "SESSION1.MCAP",
            OpenOptions::new().create(true).write(true).append(true),
        )
        .expect("create the recording");
    for piece in recording.chunks(4_096) {
        file.write(&mut fs, piece).expect("append");
    }
    file.flush(&mut fs).expect("flush");
    file.close(&mut fs).expect("close");
    drop(fs);

    let device = FileBlockDevice::open(&path, CARD_BLOCKS).expect("reopen");
    let mut fs: FileSystem<_, BLOCK_BYTES, 4> = FileSystem::new(device);
    let mut file = fs
        .open("SESSION1.MCAP", OpenOptions::new().read(true))
        .expect("open the recording");
    let mut read_back = Vec::new();
    let mut chunk = [0u8; 4_096];
    while let Some(count) = file.read(&mut fs, &mut chunk).expect("read") {
        read_back.extend_from_slice(&chunk[..count]);
    }
    assert_eq!(
        read_back, recording,
        "the file holds the recording byte for byte"
    );
    let messages: Vec<mcap::Message> = mcap::MessageStream::new(&read_back)
        .expect("the reference reader accepts the file")
        .map(|message| message.expect("each message decodes"))
        .collect();
    assert_eq!(messages.len(), 200);
    assert_eq!(messages[0].channel.topic, "/estimate/attitude");
    let schema = messages[0]
        .channel
        .schema
        .as_ref()
        .expect("the channel has its schema");
    assert_eq!(schema.name, "Attitude");
    assert_eq!(schema.data.as_ref(), ATTITUDE_SCHEMA);
    assert_eq!(messages[199].sequence, 199);
    assert_eq!(messages[199].log_time, 1_990_000_000);
}

/// @relation(SPH-LIB-XTS-002, scope=function, role=Verifies)
#[test]
fn encrypted_volume_holds_no_plaintext_and_reads_back_through_the_wrapper() {
    let key: [u8; 64] = core::array::from_fn(|index| u8::try_from(index).unwrap().wrapping_mul(5));
    let path = scratch("encrypted.img");
    let device = FileBlockDevice::open(&path, CARD_BLOCKS).expect("create");
    let mut encrypted = hs_sophron_device_cores::fde::EncryptedDevice::new(
        device,
        hs_sophron_device_cores::fde::xts_aes256(&key),
    );
    hs_sophron_storage::format::format(&mut encrypted, CARD_BLOCKS, 0x0E5E_0003, "SECRET")
        .expect("format");
    let mut fs: FileSystem<_, BLOCK_BYTES, 4> = FileSystem::new(encrypted);
    let mut file = fs
        .open(
            "PLAIN.TXT",
            OpenOptions::new().create(true).write(true).append(true),
        )
        .expect("create");
    let marker = b"SOPHRON-PLAINTEXT-MARKER-";
    for _ in 0..100 {
        file.write(&mut fs, marker).expect("append");
    }
    file.flush(&mut fs).expect("flush");
    file.close(&mut fs).expect("close");
    drop(fs);

    let raw = std::fs::read(&path).expect("read the raw file");
    let found = raw.windows(marker.len()).any(|window| window == marker);
    assert!(!found, "the file holds no plaintext of the recording");
    assert!(
        !raw.windows(6).any(|window| window == b"SECRET"),
        "nor the volume label"
    );
    assert!(
        !raw.windows(5).any(|window| window == b"EXFAT"),
        "nor the file system name"
    );

    let device = FileBlockDevice::open(&path, CARD_BLOCKS).expect("reopen");
    let plain_mount = FileSystem::<_, BLOCK_BYTES, 4>::new(device).mount();
    assert!(
        plain_mount.is_err(),
        "without the key the volume does not mount"
    );
    let device = FileBlockDevice::open(&path, CARD_BLOCKS).expect("reopen");
    let encrypted = hs_sophron_device_cores::fde::EncryptedDevice::new(
        device,
        hs_sophron_device_cores::fde::xts_aes256(&key),
    );
    let mut fs: FileSystem<_, BLOCK_BYTES, 4> = FileSystem::new(encrypted);
    let mut file = fs
        .open("PLAIN.TXT", OpenOptions::new().read(true))
        .expect("open");
    let mut read_back = Vec::new();
    let mut buffer = [0u8; 4_096];
    while let Some(count) = file.read(&mut fs, &mut buffer).expect("read") {
        read_back.extend_from_slice(&buffer[..count]);
    }
    assert_eq!(read_back.len(), marker.len() * 100);
    assert!(read_back.chunks(marker.len()).all(|chunk| chunk == marker));
}
