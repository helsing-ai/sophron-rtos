// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-007, SPH-LIB-DEV-087, SPH-PROC-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Fuzzes the protocol cores that take bytes from a radio or a bus: the CRSF parser and the DroneCAN
//! transfer reassembly with the request decoders of a DroneCAN node.
//!
//! A radio frame and a CAN frame come from outside the unit. Each push and each ingest must give a
//! packet, a transfer or nothing, and not panic. A reassembled payload never holds more bytes than
//! the frames gave. Each reassembled payload also goes through each request decoder of a node.
#![no_main]

use arbitrary::Arbitrary;
use hs_sophron_device_cores::crsf::CrsfParser;
use hs_sophron_device_cores::dronecan::node;
use hs_sophron_device_cores::dronecan::Reassembler;
use libfuzzer_sys::fuzz_target;

#[derive(Arbitrary, Debug)]
struct Frame {
    id: u32,
    service: bool,
    data: Vec<u8>,
}

#[derive(Arbitrary, Debug)]
struct Input {
    radio: Vec<u8>,
    frames: Vec<Frame>,
}

fuzz_target!(|input: Input| {
    let mut parser = CrsfParser::new();
    for byte in &input.radio {
        let _ = parser.push(*byte);
    }
    let _ = CrsfParser::new().push_bytes(&input.radio);
    let mut reassembler = Reassembler::new();
    let mut given = 0usize;
    for frame in &input.frames {
        let data = &frame.data[..frame.data.len().min(8)];
        given = given.saturating_add(data.len());
        let transfer = if frame.service {
            reassembler.ingest_service(frame.id, data)
        } else {
            reassembler.ingest(frame.id, data)
        };
        if let Some(transfer) = transfer {
            assert!(transfer.payload.len() <= given, "a payload longer than its frames");
            let _ = node::decode_getset_request(transfer.payload);
            let _ = node::decode_restart_request(transfer.payload);
            let _ = node::decode_begin_firmware_update(transfer.payload);
        }
    }
});
