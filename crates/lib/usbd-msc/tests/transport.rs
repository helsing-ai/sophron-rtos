// @relation(SPH-LIB-MSC-001, SPH-LIB-MSC-002, SPH-LIB-MSC-003, SPH-LIB-MSC-010, SPH-LIB-MSC-011, SPH-LIB-MSC-012, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the Bulk-Only Transport as a host drives it: a command block wrapper in, the data stage
//! and the command status wrapper out, with a medium in memory that answers each block request.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_usbd_msc::{BLOCK, BlockRequest, CSW_LEN, InPacket, Transport};

const BLOCKS: u32 = 64;

/// A host, a transport and a medium.
struct Bench {
    transport: Transport,
    medium: Vec<[u8; BLOCK]>,
    tag: u32,
    fail_reads: bool,
    fail_writes: bool,
    fail_write_at: Option<u32>,
}

/// What the host saw of one command.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    data: Vec<u8>,
    stalled_in: bool,
    residue: u32,
    status: u8,
}

impl Bench {
    fn new() -> Bench {
        Bench {
            transport: Transport::new(BLOCKS, *b"HELSING ", *b"SOPHRON CARD    "),
            medium: (0..BLOCKS).map(|block| [block as u8; BLOCK]).collect(),
            tag: 0,
            fail_reads: false,
            fail_writes: false,
            fail_write_at: None,
        }
    }

    fn cbw(&mut self, length: u32, host_reads: bool, cdb: &[u8]) -> Vec<u8> {
        self.tag += 1;
        let mut cbw = vec![0u8; 31];
        cbw[0..4].copy_from_slice(&0x4342_5355u32.to_le_bytes());
        cbw[4..8].copy_from_slice(&self.tag.to_le_bytes());
        cbw[8..12].copy_from_slice(&length.to_le_bytes());
        cbw[12] = if host_reads { 0x80 } else { 0 };
        cbw[14] = cdb.len() as u8;
        cbw[15..15 + cdb.len()].copy_from_slice(cdb);
        cbw
    }

    /// Answers each block request of the transport from the medium.
    fn serve(&mut self) {
        while let Some(request) = self.transport.request() {
            match request {
                BlockRequest::Read(address) => self.read(address),
                BlockRequest::Write(address) => self.write(address),
            }
        }
    }

    /// Answers a block read, or fails it when the bench fails reads.
    fn read(&mut self, address: u32) {
        let block = self.medium[address as usize];
        let answer = if self.fail_reads { None } else { Some(&block) };
        self.transport.read_done(answer);
    }

    /// Answers a block write, or fails it when the bench fails that write.
    fn write(&mut self, address: u32) {
        if self.fail_writes || self.fail_write_at == Some(address) {
            self.transport.write_done(false);
            return;
        }
        self.medium[address as usize] = *self.transport.block();
        self.transport.write_done(true);
    }

    /// Runs one command: the wrapper, the data that the host sends, then each IN packet.
    fn run(&mut self, length: u32, host_reads: bool, cdb: &[u8], out: &[u8]) -> Seen {
        let cbw = self.cbw(length, host_reads, cdb);
        assert!(self.transport.take_out(&cbw));
        for packet in out.chunks(64) {
            self.serve();
            assert!(
                self.transport.take_out(packet),
                "the transport takes the data"
            );
        }
        let mut seen = Seen {
            data: Vec::new(),
            stalled_in: false,
            residue: 0,
            status: 0xFF,
        };
        loop {
            self.serve();
            let mut packet = [0u8; 64];
            let Some(next) = self.transport.next_in(&mut packet) else {
                panic!("the transport stopped before its status")
            };
            match next {
                InPacket::Stall => seen.stalled_in = true,
                InPacket::Data(CSW_LEN) if packet[0..4] == 0x5342_5355u32.to_le_bytes() => {
                    assert_eq!(
                        u32::from_le_bytes(packet[4..8].try_into().unwrap()),
                        self.tag
                    );
                    seen.residue = u32::from_le_bytes(packet[8..12].try_into().unwrap());
                    seen.status = packet[12];
                    return seen;
                }
                InPacket::Data(len) => seen.data.extend_from_slice(&packet[..len]),
            }
        }
    }
}

fn read10(address: u32, count: u16) -> Vec<u8> {
    let mut cdb = vec![0x28, 0];
    cdb.extend_from_slice(&address.to_be_bytes());
    cdb.push(0);
    cdb.extend_from_slice(&count.to_be_bytes());
    cdb.push(0);
    cdb
}

fn write10(address: u32, count: u16) -> Vec<u8> {
    let mut cdb = read10(address, count);
    cdb[0] = 0x2A;
    cdb
}

/// @relation(SPH-LIB-MSC-010, scope=function, role=Verifies)
#[test]
fn inquiry_and_capacity_describe_a_removable_disk_of_the_medium() {
    let mut bench = Bench::new();
    let inquiry = bench.run(36, true, &[0x12, 0, 0, 0, 36, 0], &[]);
    assert_eq!(inquiry.status, 0);
    assert_eq!(inquiry.data[0], 0x00, "a direct-access block device");
    assert_eq!(inquiry.data[1], 0x80, "removable");
    assert_eq!(&inquiry.data[8..16], b"HELSING ");
    let capacity = bench.run(8, true, &[0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0], &[]);
    assert_eq!(
        capacity.data,
        [0, 0, 0, 63, 0, 0, 2, 0],
        "last block 63, 512 bytes"
    );
    let ready = bench.run(0, false, &[0x00, 0, 0, 0, 0, 0], &[]);
    assert_eq!((ready.status, ready.residue), (0, 0));
    let mode = bench.run(192, true, &[0x1A, 0, 0x3F, 0, 192, 0], &[]);
    assert_eq!(mode.data, [3, 0, 0, 0]);
    assert!(
        mode.stalled_in,
        "less data than the host expects ends with a stall"
    );
    assert_eq!(mode.residue, 188);
}

/// @relation(SPH-LIB-MSC-012, scope=function, role=Verifies)
#[test]
fn a_read_asks_for_each_block_and_gives_its_bytes() {
    let mut bench = Bench::new();
    let seen = bench.run(3 * 512, true, &read10(10, 3), &[]);
    assert_eq!(seen.status, 0);
    assert_eq!(seen.residue, 0);
    assert_eq!(seen.data.len(), 3 * 512);
    assert!(seen.data[..512].iter().all(|byte| *byte == 10));
    assert!(seen.data[1024..].iter().all(|byte| *byte == 12));
}

/// @relation(SPH-LIB-MSC-012, scope=function, role=Verifies)
#[test]
fn a_write_asks_to_write_each_block() {
    let mut bench = Bench::new();
    let data: Vec<u8> = (0..2 * 512).map(|index| (index % 251) as u8).collect();
    let seen = bench.run(2 * 512, false, &write10(5, 2), &data);
    assert_eq!((seen.status, seen.residue), (0, 0));
    assert_eq!(bench.medium[5][..], data[..512]);
    assert_eq!(bench.medium[6][..], data[512..]);
}

/// @relation(SPH-LIB-MSC-011, scope=function, role=Verifies)
#[test]
fn a_block_outside_the_medium_is_refused_with_its_sense() {
    let mut bench = Bench::new();
    let seen = bench.run(2 * 512, true, &read10(63, 2), &[]);
    assert_eq!(seen.status, 1, "command failed");
    assert!(seen.data.is_empty(), "no block moves");
    assert!(seen.stalled_in);
    let sense = bench.run(18, true, &[0x03, 0, 0, 0, 18, 0], &[]);
    assert_eq!(
        (sense.data[2], sense.data[12]),
        (0x05, 0x21),
        "ILLEGAL REQUEST, LBA OUT OF RANGE"
    );
}

/// @relation(SPH-LIB-MSC-010, scope=function, role=Verifies)
#[test]
fn an_unknown_command_fails_with_invalid_command_operation_code() {
    let mut bench = Bench::new();
    let seen = bench.run(0, false, &[0xC1, 0, 0, 0, 0, 0], &[]);
    assert_eq!(seen.status, 1);
    let sense = bench.run(18, true, &[0x03, 0, 0, 0, 18, 0], &[]);
    assert_eq!((sense.data[2], sense.data[12]), (0x05, 0x20));
    let cleared = bench.run(18, true, &[0x03, 0, 0, 0, 18, 0], &[]);
    assert_eq!(cleared.data[2], 0, "REQUEST SENSE clears the sense");
}

/// @relation(SPH-LIB-MSC-012, scope=function, role=Verifies)
#[test]
fn a_failed_block_read_ends_with_medium_error() {
    let mut bench = Bench::new();
    bench.fail_reads = true;
    let seen = bench.run(512, true, &read10(1, 1), &[]);
    assert_eq!(seen.status, 1);
    bench.fail_reads = false;
    let sense = bench.run(18, true, &[0x03, 0, 0, 0, 18, 0], &[]);
    assert_eq!(sense.data[2], 0x03, "MEDIUM ERROR");
}

/// @relation(SPH-LIB-MSC-003, SPH-LIB-MSC-012, scope=function, role=Verifies)
#[test]
fn a_failed_single_block_write_ends_with_medium_error() {
    let mut bench = Bench::new();
    bench.fail_writes = true;
    let seen = bench.run(512, false, &write10(1, 1), &[0xAA; 512]);
    assert_eq!(seen.status, 1, "command failed");
    assert_eq!(seen.residue, 512, "failed block is reported in residue");
    assert!(!seen.stalled_in, "OUT failure does not stall bulk IN");
    bench.fail_writes = false;
    let sense = bench.run(18, true, &[0x03, 0, 0, 0, 18, 0], &[]);
    assert_eq!(sense.data[2], 0x03, "MEDIUM ERROR");
}

/// @relation(SPH-LIB-MSC-003, SPH-LIB-MSC-012, scope=function, role=Verifies)
#[test]
fn a_failed_multi_block_write_discards_remaining_blocks_and_returns_status() {
    let mut bench = Bench::new();
    bench.fail_writes = true;
    let seen = bench.run(1024, false, &write10(1, 2), &[0xBB; 1024]);
    assert_eq!(seen.status, 1, "command failed");
    assert_eq!(
        seen.residue, 1024,
        "failed and discarded blocks are reported in residue"
    );
    assert!(!seen.stalled_in, "OUT failure does not stall bulk IN");
    bench.fail_writes = false;
    let sense = bench.run(18, true, &[0x03, 0, 0, 0, 18, 0], &[]);
    assert_eq!(sense.data[2], 0x03, "MEDIUM ERROR");
}

/// @relation(SPH-LIB-MSC-003, SPH-LIB-MSC-012, scope=function, role=Verifies)
#[test]
fn a_mid_transfer_write_failure_reports_only_unwritten_blocks_in_residue() {
    let mut bench = Bench::new();
    bench.fail_write_at = Some(2);
    let mut payload = vec![0xCC; 3 * BLOCK];
    payload[0..BLOCK].fill(0x11);
    payload[BLOCK..2 * BLOCK].fill(0x22);
    payload[2 * BLOCK..3 * BLOCK].fill(0x33);

    let seen = bench.run(3 * BLOCK as u32, false, &write10(1, 3), &payload);
    assert_eq!(seen.status, 1, "command failed");
    assert_eq!(
        seen.residue,
        2 * BLOCK as u32,
        "one block written, two blocks remain in residue"
    );
    assert_eq!(bench.medium[1], [0x11; BLOCK], "first block was written");
    assert_eq!(bench.medium[2], [2; BLOCK], "failed block was not written");
    assert_eq!(
        bench.medium[3], [3; BLOCK],
        "block after failure was discarded"
    );

    bench.fail_write_at = None;
    let sense = bench.run(18, true, &[0x03, 0, 0, 0, 18, 0], &[]);
    assert_eq!(sense.data[2], 0x03, "MEDIUM ERROR");
}

/// @relation(SPH-LIB-MSC-003, scope=function, role=Verifies)
#[test]
fn a_direction_that_differs_from_the_command_is_a_phase_error() {
    let mut bench = Bench::new();
    let seen = bench.run(512, false, &read10(1, 1), &[0u8; 512]);
    assert_eq!(seen.status, 2, "phase error");
}

/// @relation(SPH-LIB-MSC-002, scope=function, role=Verifies)
#[test]
fn an_invalid_wrapper_stalls_until_a_reset() {
    let mut bench = Bench::new();
    assert!(bench.transport.take_out(&[0u8; 10]));
    assert!(bench.transport.stalled());
    let mut packet = [0u8; 64];
    assert_eq!(bench.transport.next_in(&mut packet), None);
    let cbw = bench.cbw(0, false, &[0, 0, 0, 0, 0, 0]);
    assert!(!bench.transport.take_out(&cbw), "stalled");
    bench.transport.reset();
    assert!(!bench.transport.stalled());
    let ready = bench.run(0, false, &[0x00, 0, 0, 0, 0, 0], &[]);
    assert_eq!(ready.status, 0);
}

/// @relation(SPH-LIB-MSC-001, scope=function, role=Verifies)
#[test]
fn a_host_mount_sequence_passes() {
    // The sequence that macOS sends to mount a drive, before it reads the partition table.
    let mut bench = Bench::new();
    let steps: [(u32, bool, Vec<u8>); 6] = [
        (36, true, vec![0x12, 0, 0, 0, 36, 0]),
        (0, false, vec![0x00, 0, 0, 0, 0, 0]),
        (8, true, vec![0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        (252, true, vec![0x23, 0, 0, 0, 0, 0, 0, 0, 252, 0]),
        (0, false, vec![0x1E, 0, 0, 0, 1, 0]),
        (512, true, read10(0, 1)),
    ];
    for (length, reads, cdb) in steps {
        let seen = bench.run(length, reads, &cdb, &[]);
        assert_eq!(seen.status, 0, "{cdb:02x?}");
    }
}
