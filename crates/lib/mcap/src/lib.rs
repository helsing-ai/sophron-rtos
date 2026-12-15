// @relation(SPH-LIB-MCAP-001, SPH-LIB-MCAP-002, SPH-LIB-MCAP-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Portable MCAP record writer for a flight recorder.
//!
//! MCAP is the recording container (SPH-LIB-MCAP-001): an append-only stream of opcode-length-content
//! records. An embedded writer can produce it, and a truncated file can still be read up to the cut. A
//! conversion to another format, for example a random-access database, is a host step. The card holds
//! MCAP.
//!
//! This crate is only the serialiser. It owns no buffer, allocates nothing, and knows nothing about
//! storage or the filesystem. Every record is written into a caller-supplied slice, and the recorder
//! decides where those bytes go. The wire format is host-testable against the reference implementation,
//! and the storage stack stays out of its way.
//!
//! # Use
//!
//! - Create a [`Writer`] over a slice, and write the records of a session in order: [`Writer::magic`],
//!   [`Writer::header`], then [`Writer::schema`], [`Writer::channel`] and [`Writer::metadata`] records.
//!   Session provenance goes in the metadata (SPH-LIB-MCAP-003).
//! - Write each sample with [`Writer::message`]. Size a buffer with [`MESSAGE_OVERHEAD`] and the
//!   payload length.
//! - Close the file with [`Writer::finish`].
//! - Hand [`Writer::written`] to storage, then call [`Writer::reset`] to reuse the buffer.
//!
//! Records are transactional. A write that does not fit gives [`Overflow`] and leaves the writer as it
//! was. A caller that runs out of room flushes and retries the same record, and has no half-written
//! record to discard.
//!
//! The crate implements the subset of the format that a writer needs: the data section, unchunked and
//! unindexed, which is a valid file. Chunking gives compression and seek indexes at the cost of a chunk
//! in RAM and a rewrite of its index. That cost does not suit a recorder that must survive a power
//! loss in the middle of a write. Readers scan the file linearly, as post-flight analysis does.
//!
//! # Example
//!
//! Write a small file into a buffer, and recover from a buffer that is too small.
//!
//! ```rust
//! use hs_sophron_mcap::{Channel, FLATBUFFER, MAGIC, MessageHeader, Overflow, Writer};
//!
//! fn main() -> Result<(), Overflow> {
//!     let mut buffer = [0u8; 512];
//!     let mut writer = Writer::new(&mut buffer);
//!     writer.magic()?;
//!     writer.header("", "example")?;
//!     writer.schema(1, "Imu", FLATBUFFER, &[0xAA; 4])?;
//!     let channel = Channel { id: 1, schema_id: 1, topic: "/imu", message_encoding: FLATBUFFER };
//!     writer.channel(channel, |map| map.entry("rate_hz", "200"))?;
//!     writer.metadata("build", |map| map.entry("commit", "0123abc"))?;
//!     let header = MessageHeader { channel_id: 1, sequence: 0, log_time_ns: 1_000, publish_time_ns: 1_000 };
//!     writer.message(header, &[1, 2, 3, 4])?;
//!     writer.finish()?;
//!     assert!(writer.written().starts_with(&MAGIC));
//!     assert!(writer.written().ends_with(&MAGIC));
//!
//!     // A record that does not fit leaves the writer as it was.
//!     let mut small = [0u8; 8];
//!     let mut tight = Writer::new(&mut small);
//!     let header = MessageHeader { channel_id: 1, sequence: 0, log_time_ns: 0, publish_time_ns: 0 };
//!     assert_eq!(tight.message(header, &[0; 4]), Err(Overflow));
//!     assert!(tight.is_empty());
//!     Ok(())
//! }
//! ```
//!
//! For a recorder that writes MCAP to a card, see `demos/recorder/tasks/src/tasks.rs`.
//!
//! # Requirements
//!
//! SPH-LIB-MCAP-001, SPH-LIB-MCAP-002 and SPH-LIB-MCAP-003.

#![cfg_attr(not(test), no_std)]
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
// Tests are allowed to panic — that is how they report. [lints] has no
// per-target granularity, so the exemption lives here.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

/// File magic, at the start and the end of every MCAP file. The trailing `0` is
/// the format major version.
pub const MAGIC: [u8; 8] = [0x89, b'M', b'C', b'A', b'P', b'0', b'\r', b'\n'];

/// Record opcodes. Only the ones a data-section writer emits are listed; the
/// index and summary opcodes are deliberately absent (see the module docs).
pub mod op {
    /// Header record.
    pub const HEADER: u8 = 0x01;
    /// Footer record.
    pub const FOOTER: u8 = 0x02;
    /// Schema record.
    pub const SCHEMA: u8 = 0x03;
    /// Channel record.
    pub const CHANNEL: u8 = 0x04;
    /// Message record.
    pub const MESSAGE: u8 = 0x05;
    /// Metadata record.
    pub const METADATA: u8 = 0x0C;
    /// Data End record.
    pub const DATA_END: u8 = 0x0F;
}

/// The MCAP well-known encoding name for FlatBuffers, for both a channel's
/// `message_encoding` and a schema's `encoding`. A schema's `data` under this
/// encoding is the binary schema (`flatc -b --schema`), not the `.fbs` text.
pub const FLATBUFFER: &str = "flatbuffer";

/// Bytes a Message record costs on top of its payload: the opcode, the record
/// length, and the channel/sequence/log-time/publish-time fields. Callers size
/// buffers and free-space checks with this.
pub const MESSAGE_OVERHEAD: usize = 1 + 8 + 2 + 4 + 8 + 8;

/// The only way a write can fail: the destination slice has no room for it.
/// Everything else the writer is asked to do is representable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overflow;

/// The result of a write: the value, or [`Overflow`] when the record does not fit.
pub type Result<T = ()> = core::result::Result<T, Overflow>;

/// The fields of a Channel record, except its metadata map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Channel<'s> {
    /// The identifier of the channel, which each Message record of the channel names.
    pub id: u16,
    /// The identifier of the schema that decodes the messages. Zero means the
    /// payload is opaque — the case for another node's traffic whose schema the
    /// recorder does not hold.
    pub schema_id: u16,
    /// The topic of the channel.
    pub topic: &'s str,
    /// The encoding of the messages, for example [`FLATBUFFER`].
    pub message_encoding: &'s str,
}

/// The fixed fields of a Message record, which precede its payload.
///
/// Times are nanoseconds against whatever epoch the file declares; a recorder
/// with no clock uses boot as its epoch, and scales its microsecond timestamps on
/// the way in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageHeader {
    /// The identifier of the channel that the message is on.
    pub channel_id: u16,
    /// The sequence number of the message on its channel.
    pub sequence: u32,
    /// The time at which the recorder logged the message, in nanoseconds.
    pub log_time_ns: u64,
    /// The time at which the producer published the message, in nanoseconds. It
    /// is the log time where the two are not distinguishable.
    pub publish_time_ns: u64,
}

/// Serialized length of a `String` field: a `uint32` byte count then the UTF-8.
const fn str_len(s: &str) -> usize {
    4 + s.len()
}

/// Serialized length of one `Map<string, string>` entry.
const fn entry_len(key: &str, value: &str) -> usize {
    str_len(key) + str_len(value)
}

/// Cursor writing MCAP records into a caller-supplied buffer.
///
/// The buffer is the caller's staging area, not the file: a recorder writes the
/// session preamble into one buffer and each message into another, handing the
/// bytes to storage as they are produced. Nothing here tracks a file offset,
/// because nothing here knows the buffer is not the whole file.
pub struct Writer<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> Writer<'a> {
    /// Wrap a destination buffer. Writing begins at its start.
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    /// The bytes written so far.
    pub fn written(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    /// How many bytes have been written.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether nothing has been written yet.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Room left in the destination buffer.
    pub fn remaining(&self) -> usize {
        self.buf.len() - self.len
    }

    /// Discard everything written and write from the start again.
    pub fn reset(&mut self) {
        self.len = 0;
    }

    // --- primitives ---------------------------------------------------------
    // All multi-byte integers are little-endian.

    fn raw(&mut self, bytes: &[u8]) -> Result {
        let end = self.len.checked_add(bytes.len()).ok_or(Overflow)?;
        if end > self.buf.len() {
            return Err(Overflow);
        }
        self.buf[self.len..end].copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }

    fn u16(&mut self, v: u16) -> Result {
        self.raw(&v.to_le_bytes())
    }

    fn u32(&mut self, v: u32) -> Result {
        self.raw(&v.to_le_bytes())
    }

    fn u64(&mut self, v: u64) -> Result {
        self.raw(&v.to_le_bytes())
    }

    fn string(&mut self, s: &str) -> Result {
        self.u32(u32::try_from(s.len()).map_err(|_| Overflow)?)?;
        self.raw(s.as_bytes())
    }

    /// Open a record: opcode plus its content length. Returns the offset of the
    /// length field so it can be backfilled once the content is known.
    fn open(&mut self, opcode: u8) -> Result<usize> {
        self.raw(&[opcode])?;
        let at = self.len;
        self.u64(0)?;
        Ok(at)
    }

    /// Backfill a length field opened by [`Self::open`] with the bytes written
    /// since it.
    fn close(&mut self, at: usize) {
        let content = (self.len - at - 8) as u64;
        self.buf[at..at + 8].copy_from_slice(&content.to_le_bytes());
    }

    /// Run `f`, and on failure leave the writer exactly as it was. This is what
    /// makes a record all-or-nothing: a caller that overflows can flush what it
    /// has and re-issue the same call against a fresh buffer.
    fn atomic<F>(&mut self, f: F) -> Result
    where
        F: FnOnce(&mut Self) -> Result,
    {
        let mark = self.len;
        let r = f(self);
        if r.is_err() {
            self.len = mark;
        }
        r
    }

    // --- records ------------------------------------------------------------

    /// The file magic. Written once at the start of a file and once at its end.
    pub fn magic(&mut self) -> Result {
        self.atomic(|w| w.raw(&MAGIC))
    }

    /// Header (0x01): the profile the file conforms to, and who wrote it.
    ///
    /// `library` is free-form and is the natural place for the firmware build
    /// identity, which is also captured properly as provenance (SPH-LIB-MCAP-003).
    pub fn header(&mut self, profile: &str, library: &str) -> Result {
        self.atomic(|w| {
            let at = w.open(op::HEADER)?;
            w.string(profile)?;
            w.string(library)?;
            w.close(at);
            Ok(())
        })
    }

    /// Schema (0x03): the definition a channel's messages are decoded with.
    ///
    /// Embedding these is what makes a recording readable with nothing but
    /// itself (SPH-LIB-MCAP-001). For FlatBuffers, `encoding` is [`FLATBUFFER`] and `data`
    /// is the binary schema. Ids must be non-zero — zero is the reader's sentinel
    /// for "this channel has no schema" — which is not enforced here because the
    /// channel table is a compile-time constant, not runtime input.
    pub fn schema(&mut self, id: u16, name: &str, encoding: &str, data: &[u8]) -> Result {
        self.atomic(|w| {
            let at = w.open(op::SCHEMA)?;
            w.u16(id)?;
            w.string(name)?;
            w.string(encoding)?;
            w.u32(u32::try_from(data.len()).map_err(|_| Overflow)?)?;
            w.raw(data)?;
            w.close(at);
            Ok(())
        })
    }

    /// Channel (0x04): a stream of messages on a topic, decoded by the schema of
    /// `channel`. `metadata` writes the entries of the channel metadata map.
    pub fn channel<F>(&mut self, channel: Channel<'_>, metadata: F) -> Result
    where
        F: FnOnce(&mut Map<'_, 'a>) -> Result,
    {
        self.atomic(|w| {
            let at = w.open(op::CHANNEL)?;
            w.u16(channel.id)?;
            w.u16(channel.schema_id)?;
            w.string(channel.topic)?;
            w.string(channel.message_encoding)?;
            Map::write(w, metadata)?;
            w.close(at);
            Ok(())
        })
    }

    /// Message (0x05): one timestamped payload on a channel.
    ///
    /// `header` holds the fixed fields of the record, and `data` is the payload.
    pub fn message(&mut self, header: MessageHeader, data: &[u8]) -> Result {
        self.atomic(|w| {
            let at = w.open(op::MESSAGE)?;
            w.u16(header.channel_id)?;
            w.u32(header.sequence)?;
            w.u64(header.log_time_ns)?;
            w.u64(header.publish_time_ns)?;
            // `data` runs to the end of the record: no length prefix.
            w.raw(data)?;
            w.close(at);
            Ok(())
        })
    }

    /// Metadata (0x0C): a named bag of key/value strings.
    ///
    /// This is where session provenance lives (SPH-LIB-MCAP-003) — the configuration,
    /// calibration, and build identity that were actually in force.
    pub fn metadata<F>(&mut self, name: &str, entries: F) -> Result
    where
        F: FnOnce(&mut Map<'_, 'a>) -> Result,
    {
        self.atomic(|w| {
            let at = w.open(op::METADATA)?;
            w.string(name)?;
            Map::write(w, entries)?;
            w.close(at);
            Ok(())
        })
    }

    /// Data End (0x0F): closes the data section. Must be the last record before
    /// the footer.
    ///
    /// A `data_section_crc` of zero declares the checksum unavailable, which is
    /// the honest value for a writer that does not carry a running CRC.
    pub fn data_end(&mut self, data_section_crc: u32) -> Result {
        self.atomic(|w| {
            let at = w.open(op::DATA_END)?;
            w.u32(data_section_crc)?;
            w.close(at);
            Ok(())
        })
    }

    /// Footer (0x02): the last record in the file, followed by the trailing
    /// magic.
    ///
    /// All three fields are zero: there is no summary section, so there is no
    /// offset to point at and no checksum to report.
    pub fn footer(&mut self) -> Result {
        self.atomic(|w| {
            let at = w.open(op::FOOTER)?;
            w.u64(0)?; // summary_start: no summary section
            w.u64(0)?; // summary_offset_start: no summary offset section
            w.u32(0)?; // summary_crc: not available
            w.close(at);
            Ok(())
        })
    }

    /// Write the records that close a file: Data End, Footer, trailing magic.
    pub fn finish(&mut self) -> Result {
        self.atomic(|w| {
            w.data_end(0)?;
            w.footer()?;
            w.raw(&MAGIC)
        })
    }
}

/// A `Map<string, string>` under construction, with its byte length backfilled
/// when the last entry is in.
///
/// Entries are added one at a time rather than passed as a slice because the
/// interesting ones are formatted at the point of writing — a version, a float
/// from a config struct — and with no allocator there is nowhere to hold a slice
/// of them.
pub struct Map<'w, 'a> {
    writer: &'w mut Writer<'a>,
    at: usize,
}

impl<'w, 'a> Map<'w, 'a> {
    fn write<F>(writer: &'w mut Writer<'a>, f: F) -> Result
    where
        F: FnOnce(&mut Map<'w, 'a>) -> Result,
    {
        let at = writer.len;
        writer.u32(0)?;
        let mut map = Map { writer, at };
        f(&mut map)?;
        map.finish();
        Ok(())
    }

    /// Add one key/value pair.
    pub fn entry(&mut self, key: &str, value: &str) -> Result {
        let mark = self.writer.len;
        let r = self
            .writer
            .string(key)
            .and_then(|()| self.writer.string(value));
        if r.is_err() {
            self.writer.len = mark;
        }
        r
    }

    fn finish(self) {
        let content = (self.writer.len - self.at - 4) as u32;
        self.writer.buf[self.at..self.at + 4].copy_from_slice(&content.to_le_bytes());
    }
}

/// Bytes a `Map<string, string>` of these entries will occupy, length prefix
/// included. For sizing a buffer before writing into it.
pub fn map_len(entries: &[(&str, &str)]) -> usize {
    4 + entries.iter().map(|(k, v)| entry_len(k, v)).sum::<usize>()
}

/// The fixed bytes preceding a Message record's payload.
///
/// The recorder's hot path already holds an encoded payload and a ring buffer to
/// put it in; this lets it write the prefix and the payload as two copies rather
/// than staging the whole record somewhere first. The payload follows these bytes
/// verbatim and the record ends with it.
pub fn message_prefix(header: MessageHeader, data_len: usize) -> [u8; MESSAGE_OVERHEAD] {
    let mut out = [0u8; MESSAGE_OVERHEAD];
    out[0] = op::MESSAGE;
    let content = (MESSAGE_OVERHEAD - 1 - 8 + data_len) as u64;
    out[1..9].copy_from_slice(&content.to_le_bytes());
    out[9..11].copy_from_slice(&header.channel_id.to_le_bytes());
    out[11..15].copy_from_slice(&header.sequence.to_le_bytes());
    out[15..23].copy_from_slice(&header.log_time_ns.to_le_bytes());
    out[23..31].copy_from_slice(&header.publish_time_ns.to_le_bytes());
    out
}

#[cfg(test)]
mod tests;
