// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-004, SPH-LIB-DEV-087, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// Both identifier parsers are total (never panic) for any 29-bit-or-wider u32.
/// @relation(SPH-LIB-DEV-003, scope=function, role=Verifies)
#[kani::proof]
fn dronecan_id_parse_no_panic() {
    let id: u32 = kani::any();
    let _ = MessageId::parse(id);
    let _ = ServiceId::parse(id);
}

/// Message-identifier round-trip: encoding in-range fields then parsing recovers them.
/// @relation(SPH-LIB-DEV-003, scope=function, role=Verifies)
#[kani::proof]
fn dronecan_message_id_roundtrip() {
    let priority: u8 = kani::any();
    let data_type_id: u16 = kani::any();
    let source_node_id: u8 = kani::any();
    kani::assume(priority < 32 && source_node_id < 128);
    let m = MessageId {
        priority,
        data_type_id,
        source_node_id,
    };
    assert_eq!(MessageId::parse(m.to_raw()), Some(m));
}

/// Service-identifier round-trip.
/// @relation(SPH-LIB-DEV-003, scope=function, role=Verifies)
#[kani::proof]
fn dronecan_service_id_roundtrip() {
    let priority: u8 = kani::any();
    let data_type_id: u8 = kani::any();
    let request: bool = kani::any();
    let dest_node_id: u8 = kani::any();
    let source_node_id: u8 = kani::any();
    kani::assume(priority < 32 && dest_node_id < 128 && source_node_id < 128);
    let s = ServiceId {
        priority,
        data_type_id,
        request,
        dest_node_id,
        source_node_id,
    };
    assert_eq!(ServiceId::parse(s.to_raw()), Some(s));
}

/// The reassembler never panics / never writes out of its fixed buffer over a
/// sequence of arbitrary frames (each a 29-bit id and 0..=8 data bytes).
/// @relation(SPH-LIB-DEV-003, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(9)]
fn dronecan_ingest_no_panic() {
    let mut r = Reassembler::new();
    let step = |r: &mut Reassembler| {
        let id: u32 = kani::any();
        let data: [u8; 8] = kani::any();
        let n: usize = kani::any();
        kani::assume(n <= 8);
        let _ = r.ingest(id, &data[..n]);
    };
    step(&mut r);
    step(&mut r);
    step(&mut r);
}

/// The ESC RawCommand packer never panics / never writes past `out` for any setpoints,
/// and reports a byte count within the output buffer.
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[kani::proof]
fn dronecan_encode_esc_no_panic() {
    let cmd: [i16; 4] = kani::any();
    let mut out = [0u8; 7];
    let written = encode_esc_raw_command(&cmd, &mut out);
    assert!(written <= out.len());
}

/// The GetSet request decoder of a node is total: for any payload of up to 16 bytes it gives a
/// request or `None`, and does not index out of bounds or overflow.
/// @relation(SPH-LIB-DEV-087, scope=function, role=Verifies)
#[cfg(feature = "dronecan_node")]
#[kani::proof]
#[kani::unwind(17)]
fn dronecan_node_getset_request_no_panic() {
    let payload: [u8; 16] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= payload.len());
    let _ = node::decode_getset_request(&payload[..n]);
}

/// The RestartNode and BeginFirmwareUpdate request decoders of a node are total for any payload
/// of up to 8 bytes.
/// @relation(SPH-LIB-DEV-087, scope=function, role=Verifies)
#[cfg(feature = "dronecan_node")]
#[kani::proof]
#[kani::unwind(9)]
fn dronecan_node_restart_and_update_requests_no_panic() {
    let payload: [u8; 8] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= payload.len());
    let _ = node::decode_restart_request(&payload[..n]);
    let _ = node::decode_begin_firmware_update(&payload[..n]);
}
