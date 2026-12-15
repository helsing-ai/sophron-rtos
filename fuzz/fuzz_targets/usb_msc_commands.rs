// @relation(SPH-LIB-MSC-002, SPH-LIB-MSC-011, SPH-PROC-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Fuzzes the bulk-only transport of the USB mass storage class with arbitrary OUT packets from the
//! host.
//!
//! The host is outside the unit. Each packet must give a request, a stall or nothing, and not panic.
//! A block request never names a block outside the medium (SPH-LIB-MSC-011).
#![no_main]

use arbitrary::Arbitrary;
use hs_sophron_usbd_msc::{BlockRequest, Transport};
use libfuzzer_sys::fuzz_target;

const BLOCKS: u32 = 64;

#[derive(Arbitrary, Debug)]
struct Input {
    packets: Vec<Vec<u8>>,
    read_ok: bool,
    write_ok: bool,
}

fuzz_target!(|input: Input| {
    let mut transport = Transport::new(BLOCKS, *b"HELSING ", *b"SOPHRON FUZZ    ");
    let block = [0u8; 512];
    let mut packet_in = [0u8; 64];
    for packet in &input.packets {
        let _ = transport.take_out(&packet[..packet.len().min(512)]);
        while let Some(request) = transport.request() {
            match request {
                BlockRequest::Read(lba) => {
                    assert!(lba < BLOCKS, "a read outside the medium");
                    transport.read_done(input.read_ok.then_some(&block));
                }
                BlockRequest::Write(lba) => {
                    assert!(lba < BLOCKS, "a write outside the medium");
                    transport.write_done(input.write_ok);
                }
            }
        }
        while transport.next_in(&mut packet_in).is_some() {}
        if transport.stalled() {
            transport.reset();
        }
    }
});
