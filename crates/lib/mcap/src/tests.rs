// @relation(SPH-LIB-MCAP-001, SPH-LIB-MCAP-002, SPH-LIB-MCAP-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The reference MCAP implementation is the oracle: every test here writes with
//! this crate and reads back with Foxglove's `mcap`, so a framing mistake fails on
//! the host instead of on a card after a flight.
#![allow(
    clippy::cognitive_complexity,
    reason = "test code compares each record that the reference reader gives, one assertion for each field"
)]

use super::*;

use mcap::read::LinearReader;
use mcap::records::Record;

/// A schema payload standing in for a compiled `.bfbs`; its bytes are opaque to
/// the writer, so any distinguishable blob exercises the same path.
const BFBS: &[u8] = b"\x18\x00\x00\x00BFBS-not-really-but-opaque";

/// The channel that the test files write their messages on.
const ACCELEROMETER: Channel<'static> = Channel {
    id: 1,
    schema_id: 1,
    topic: "serial.uuid.accelerometer",
    message_encoding: FLATBUFFER,
};

/// The fixed fields of a Message record.
fn header(channel_id: u16, sequence: u32, log_time_ns: u64, publish_time_ns: u64) -> MessageHeader {
    MessageHeader {
        channel_id,
        sequence,
        log_time_ns,
        publish_time_ns,
    }
}

/// Write a complete, minimal file into `buf` and return the bytes.
fn session(buf: &mut [u8]) -> &[u8] {
    let mut w = Writer::new(buf);
    w.magic().unwrap();
    w.header("sophron", "mcap/test").unwrap();
    w.schema(1, "Example.Accelerometer", FLATBUFFER, BFBS)
        .unwrap();
    w.channel(ACCELEROMETER, |_| Ok(())).unwrap();
    w.message(header(1, 0, 1_000, 1_000), b"payload-0").unwrap();
    w.message(header(1, 1, 2_000, 2_000), b"payload-1").unwrap();
    w.finish().unwrap();
    let len = w.len();
    &buf[..len]
}

/// The reference reader accepts a file written by this crate, and the records it
/// reads back carry the fields that were written.
/// @relation(SPH-LIB-MCAP-001, scope=function, role=Verifies)
#[test]
fn reference_reader_accepts_the_file() {
    let mut buf = [0u8; 1024];
    let bytes = session(&mut buf);

    let records: Vec<Record> = LinearReader::new(bytes)
        .expect("leading magic and structure accepted by the reference reader")
        .map(|r| r.expect("every record parses"))
        .collect();

    assert!(matches!(&records[0], Record::Header(h)
        if h.profile == "sophron" && h.library == "mcap/test"));
    assert!(matches!(&records[1], Record::Schema { header, data }
        if header.id == 1
            && header.name == "Example.Accelerometer"
            && header.encoding == FLATBUFFER
            && data.as_ref() == BFBS));
    assert!(matches!(&records[2], Record::Channel(c)
        if c.id == 1
            && c.schema_id == 1
            && c.topic == "serial.uuid.accelerometer"
            && c.message_encoding == FLATBUFFER
            && c.metadata.is_empty()));
    assert!(matches!(&records[3], Record::Message { header, data }
        if header.channel_id == 1
            && header.sequence == 0
            && header.log_time == 1_000
            && header.publish_time == 1_000
            && data.as_ref() == b"payload-0"));
    assert!(matches!(&records[5], Record::DataEnd(d) if d.data_section_crc == 0));
    assert!(matches!(&records[6], Record::Footer(f)
        if f.summary_start == 0 && f.summary_offset_start == 0 && f.summary_crc == 0));
    assert_eq!(records.len(), 7);
    assert_eq!(&bytes[bytes.len() - 8..], &MAGIC);
}

/// Messages resolve against their channel and schema, which is what makes the
/// recording readable with nothing but itself.
/// @relation(SPH-LIB-MCAP-001, scope=function, role=Verifies)
#[test]
fn messages_resolve_through_channel_to_schema() {
    let mut buf = [0u8; 1024];
    let bytes = session(&mut buf);

    let messages: Vec<mcap::Message> = mcap::MessageStream::new(bytes)
        .unwrap()
        .map(|m| m.unwrap())
        .collect();

    assert_eq!(messages.len(), 2);
    let schema = messages[0]
        .channel
        .schema
        .as_ref()
        .expect("schema resolved");
    assert_eq!(schema.name, "Example.Accelerometer");
    assert_eq!(schema.encoding, FLATBUFFER);
    assert_eq!(schema.data.as_ref(), BFBS);
    assert_eq!(messages[0].channel.topic, "serial.uuid.accelerometer");
    assert_eq!(messages[1].data.as_ref(), b"payload-1");
    assert_eq!(messages[1].log_time, 2_000);
}

/// Session provenance is carried as Metadata records, and every key/value written
/// comes back intact (SPH-LIB-MCAP-003).
/// @relation(SPH-LIB-MCAP-003, scope=function, role=Verifies)
#[test]
fn metadata_round_trips() {
    let mut buf = [0u8; 512];
    let mut w = Writer::new(&mut buf);
    w.magic().unwrap();
    w.header("sophron", "mcap/test").unwrap();
    w.metadata("firmware", |m| {
        m.entry("version", "v0.1.0-3-gdeadbee-dirty")?;
        m.entry("profile", "release")?;
        m.entry("features", "rc-uart1")
    })
    .unwrap();
    w.finish().unwrap();
    let len = w.len();

    let records: Vec<Record> = LinearReader::new(&buf[..len])
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let Record::Metadata(meta) = &records[1] else {
        panic!("expected a Metadata record, got {:?}", records[1]);
    };
    assert_eq!(meta.name, "firmware");
    assert_eq!(meta.metadata.len(), 3);
    assert_eq!(meta.metadata["version"], "v0.1.0-3-gdeadbee-dirty");
    assert_eq!(meta.metadata["profile"], "release");
    assert_eq!(meta.metadata["features"], "rc-uart1");
}

/// A channel's own metadata map round-trips, and an empty map is written as a
/// zero-length map rather than omitted.
/// @relation(SPH-LIB-MCAP-001, scope=function, role=Verifies)
#[test]
fn channel_metadata_round_trips() {
    let mut buf = [0u8; 512];
    let mut w = Writer::new(&mut buf);
    w.magic().unwrap();
    w.header("", "").unwrap();
    let foreign = Channel {
        id: 7,
        schema_id: 0,
        topic: "foreign.subject",
        message_encoding: FLATBUFFER,
    };
    w.channel(foreign, |m| m.entry("source", "bus")).unwrap();
    w.finish().unwrap();
    let len = w.len();

    let records: Vec<Record> = LinearReader::new(&buf[..len])
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let Record::Channel(c) = &records[1] else {
        panic!("expected a Channel record, got {:?}", records[1]);
    };
    assert_eq!(c.schema_id, 0, "a channel with no schema is legal");
    assert_eq!(c.metadata["source"], "bus");
}

/// The prefix helper produces the same bytes as the full-record writer, so the
/// recorder's two-copy hot path and the buffered path cannot drift.
/// @relation(SPH-LIB-MCAP-001, scope=function, role=Verifies)
#[test]
fn message_prefix_matches_the_record_writer() {
    let payload = b"the-payload";
    let mut buf = [0u8; 128];
    let mut w = Writer::new(&mut buf);
    w.message(header(3, 42, 123_456, 123_457), payload).unwrap();
    let len = w.len();

    let prefix = message_prefix(header(3, 42, 123_456, 123_457), payload.len());
    assert_eq!(&buf[..MESSAGE_OVERHEAD], &prefix);
    assert_eq!(len, MESSAGE_OVERHEAD + payload.len());
    assert_eq!(&buf[MESSAGE_OVERHEAD..len], payload);
}

/// A record that does not fit leaves the writer exactly as it was, so the caller
/// can flush and re-issue the same record instead of having to discard a partial
/// one (SPH-LIB-MCAP-002 depends on this to drop cleanly rather than corrupt the file).
/// @relation(SPH-LIB-MCAP-002, scope=function, role=Verifies)
#[test]
fn an_overflowing_record_writes_nothing() {
    let mut buf = [0u8; 64];
    let mut w = Writer::new(&mut buf);
    w.magic().unwrap();
    let before = w.len();

    // Far larger than the 56 bytes left.
    assert_eq!(w.message(header(1, 0, 0, 0), &[0u8; 128]), Err(Overflow));
    assert_eq!(w.len(), before, "a failed record leaves no bytes behind");

    // The same writer still accepts a record that does fit.
    w.message(header(1, 0, 0, 0), b"ok").unwrap();
    assert_eq!(w.len(), before + MESSAGE_OVERHEAD + 2);
}

/// A map entry that does not fit leaves the map as it was, so a truncated
/// provenance record is never emitted mid-key.
/// @relation(SPH-LIB-MCAP-002, scope=function, role=Verifies)
#[test]
fn an_overflowing_metadata_entry_writes_nothing() {
    let mut buf = [0u8; 48];
    let mut w = Writer::new(&mut buf);
    assert_eq!(
        w.metadata("provenance", |m| {
            m.entry("k", "v")?;
            m.entry("too", core::str::from_utf8(&[b'x'; 64]).unwrap())
        }),
        Err(Overflow)
    );
    assert!(
        w.is_empty(),
        "the whole record rolled back, not just the entry"
    );
}

/// Reported sizes match what is written, so a recorder can decide whether a
/// record fits before it attempts one.
/// @relation(SPH-LIB-MCAP-001, scope=function, role=Verifies)
#[test]
fn sizes_are_predictable() {
    let mut buf = [0u8; 256];
    let mut w = Writer::new(&mut buf);
    w.message(header(1, 0, 0, 0), &[0u8; 17]).unwrap();
    assert_eq!(w.len(), MESSAGE_OVERHEAD + 17);
    assert_eq!(w.remaining(), 256 - MESSAGE_OVERHEAD - 17);

    let entries = [("a", "bb"), ("ccc", "dddd")];
    let mut mbuf = [0u8; 64];
    let mut mw = Writer::new(&mut mbuf);
    mw.metadata("n", |m| {
        for (k, v) in entries {
            m.entry(k, v)?;
        }
        Ok(())
    })
    .unwrap();
    // opcode + record length + name string + the map
    assert_eq!(mw.len(), 1 + 8 + (4 + 1) + map_len(&entries));
}

/// Reset lets one buffer serve record after record, which is how the recorder
/// reuses a single staging buffer for the whole session.
/// @relation(SPH-LIB-MCAP-002, scope=function, role=Verifies)
#[test]
fn reset_reuses_the_buffer() {
    let mut buf = [0u8; 64];
    let mut w = Writer::new(&mut buf);
    w.message(header(1, 0, 0, 0), b"first").unwrap();
    let first = w.len();
    w.reset();
    assert!(w.is_empty());
    w.message(header(1, 1, 0, 0), b"second").unwrap();
    assert_eq!(w.len(), first + 1);
}

/// A session that was never finished, as one cut off by a card loss looks.
fn unfinished(buf: &mut [u8]) -> &[u8] {
    let mut w = Writer::new(buf);
    w.magic().unwrap();
    w.header("sophron", "mcap/test").unwrap();
    w.schema(1, "Example.Accelerometer", FLATBUFFER, BFBS)
        .unwrap();
    w.channel(ACCELEROMETER, |_| Ok(())).unwrap();
    w.message(header(1, 0, 1_000, 1_000), b"payload-0").unwrap();
    let len = w.len();
    &buf[..len]
}

/// The reference reader rejects a file that was never finished, and this is why
/// finishing one is not optional.
///
/// Every other test here finishes the file it builds, so the shape a writer
/// produces when it stops early is the one shape none of them looks at — which is
/// exactly the shape a recorder produces if it closes the file and never writes the
/// closing records. Pinning the rejection here is what makes the difference between
/// the two endings a checked fact rather than an assumption about the format.
///
/// @relation(DEMO-REC-005, scope=function, role=Verifies)
#[test]
fn the_reference_reader_rejects_an_unfinished_file() {
    let mut buf = [0u8; 1024];
    let bytes = unfinished(&mut buf);

    // The leading magic is accepted and the records that were written do come back,
    // so the file is not malformed. It is incomplete, and the reader discovers that
    // only when it runs out of file: the walk ends in an error rather than at a
    // footer.
    let mut reader = LinearReader::new(bytes).expect("leading magic accepted");
    let mut messages = 0usize;
    let mut ended_in_error = false;
    for r in reader.by_ref() {
        match r {
            Ok(Record::Message { .. }) => messages += 1,
            Ok(_) => {}
            Err(_) => {
                ended_in_error = true;
                break;
            }
        }
    }
    assert!(messages > 0, "no message survived the truncated read");
    assert!(
        ended_in_error,
        "the reference reader walked an unfinished file to a clean end"
    );

    // The message stream is worse than a refusal, and worth pinning precisely: it
    // opens without complaint and only fails partway through iterating. A consumer
    // that opens a recording, takes the messages it gets and does not check the
    // error on the way out receives a silently short recording — which is the
    // failure this rule exists to make impossible, so the recorder writes the
    // closing records rather than relying on readers to notice their absence.
    let outcomes: Vec<_> = mcap::MessageStream::new(bytes)
        .expect("the stream opens on an unfinished file")
        .collect();
    assert!(
        outcomes.iter().any(|m| m.is_err()),
        "iterating an unfinished file produced no error at all"
    );
}
