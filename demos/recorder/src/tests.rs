// @relation(DEMO-HOST-005, DEMO-HOST-006, DEMO-HOST-007, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Runs the recorder system, and checks the volume, the recording and the trace.

use crate::{logged, run, storage};
use hs_sophron_demo_recorder_tasks::tasks::{RECORDING, SAMPLES};
use hs_sophron_exfat::file::OpenOptions;
use hs_sophron_exfat::file_system::FileSystem;
use hs_sophron_host::{FileBlockDevice, RunEnd, TraceKind};
use hs_sophron_kernel::EventKind;
use hs_sophron_task::Syscall;
use std::path::Path;

/// Reads the recording back through the key.
fn read_recording() -> Vec<u8> {
    let volume = storage::open(Path::new(storage::VOLUME_PATH));
    let mut fs: FileSystem<_, 512, 4> = FileSystem::new(volume);
    let mut file = fs
        .open(RECORDING, OpenOptions::new().read(true))
        .expect("open the recording");
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4_096];
    while let Some(count) = file.read(&mut fs, &mut chunk).expect("read") {
        bytes.extend_from_slice(&chunk[..count]);
    }
    bytes
}

/// Checks that the volume file holds no plaintext, and does not mount without the key.
fn check_encrypted() {
    let raw = std::fs::read(storage::VOLUME_PATH).expect("read the volume file");
    for plaintext in [
        &b"/estimate/attitude"[..],
        b"sequence",
        b"EXFAT",
        b"RECORDER",
    ] {
        assert!(
            !raw.windows(plaintext.len())
                .any(|window| window == plaintext),
            "the volume file holds no plaintext"
        );
    }
    let device = FileBlockDevice::open(Path::new(storage::VOLUME_PATH), storage::VOLUME_BLOCKS)
        .expect("open");
    let plain = FileSystem::<_, 512, 4>::new(device).mount();
    assert!(plain.is_err(), "without the key the volume does not mount");
}

/// Checks the recording with the reference reader, and gives its number of messages.
fn check_recording() -> i64 {
    let recording = read_recording();
    let messages: Vec<mcap::Message> = mcap::MessageStream::new(&recording)
        .expect("the reference reader accepts the recording")
        .map(|message| message.expect("each message decodes"))
        .collect();
    let sequences: Vec<u32> = messages.iter().map(|message| message.sequence).collect();
    assert!(sequences.is_sorted(), "the samples are in sequence order");
    assert_eq!(messages[0].channel.topic, "/estimate/attitude");
    let text = std::str::from_utf8(&messages[0].data).expect("JSON text");
    assert!(text.starts_with(r#"{"sequence":"#), "{text}");
    i64::try_from(messages.len()).expect("count")
}

/// Tells whether a trace record is a send of the recorder (task 3) to the block driver (task 2).
fn recorder_sends_to_storage(record: &hs_sophron_host::TraceRecord) -> bool {
    let TraceKind::Step {
        event: EventKind::Syscall { task, call },
        ..
    } = record.kind
    else {
        return false;
    };
    matches!(call, Syscall::Send { to, .. } if task.0 == 3 && to.0 == 2)
}

/// Tells whether the kernel reset the recorder (task 3) to its entry point during the run.
fn recorder_restarted(report: &hs_sophron_host::RunReport) -> bool {
    report
        .trace
        .iter()
        .any(|record| matches!(record.kind, TraceKind::Reset { task } if task.0 == 3))
}

/// @relation(DEMO-HOST-005, DEMO-HOST-006, DEMO-HOST-007, scope=function, role=Verifies)
#[test]
fn recording_is_encrypted_readable_and_accounts_for_each_sample() {
    let report = run(true);
    assert_eq!(report.end, RunEnd::TimeLimit, "no task faulted");
    assert_eq!(
        logged(&report, "recorder_closed"),
        Some(1),
        "the recorder closed the recording"
    );
    check_encrypted();
    let recorded = check_recording();
    let dropped = logged(&report, "recorder_dropped").expect("the drop count");
    assert_eq!(logged(&report, "recorder_recorded"), Some(recorded));
    if recorder_restarted(&report) {
        assert!(
            recorded + dropped <= i64::from(SAMPLES),
            "after a restart, no sample is recorded or counted twice"
        );
    } else {
        assert_eq!(
            recorded + dropped,
            i64::from(SAMPLES),
            "each published sample is recorded or counted"
        );
    }
    assert!(
        report.trace.iter().any(recorder_sends_to_storage),
        "the trace holds the requests of the recorder to the block driver task"
    );
}
