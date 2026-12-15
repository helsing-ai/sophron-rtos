#![allow(
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::excessive_nesting,
    reason = "test code; a test feeds each frame of a transfer and checks each step in sequence"
)]
use super::*;

/// The message identifier of `data_type_id` from `source_node_id` at `priority`.
fn msg(priority: u8, data_type_id: u16, source_node_id: u8) -> MessageId {
    MessageId {
        priority,
        data_type_id,
        source_node_id,
    }
}

/// esc.RawCommand packs 14-bit setpoints in libcanard's layout: [8191,0,0,0] -> 7
/// bytes carrying the setpoint's low byte first and its high six bits after, and
/// four zeros -> all zero.
///
/// The expected bytes are derived from the DSDL layout, not read back off the
/// encoder. Taken from the encoder they would agree with whatever it happened to
/// do — and for a while they did.
///
/// @relation(SPH-LIB-DEV-004, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn esc_raw_command_pack() {
    let mut buf = [0u8; 8];
    let n = encode_esc_raw_command(&[8191, 0, 0, 0], &mut buf);
    assert_eq!(n, 7);
    // 8191 is thirteen ones: low byte 0xFF, then 0b011111 left-aligned.
    assert_eq!(&buf[..7], &[0xFF, 0x7C, 0x00, 0x00, 0x00, 0x00, 0x00]);
    let n0 = encode_esc_raw_command(&[0, 0, 0, 0], &mut buf);
    assert_eq!(n0, 7);
    assert_eq!(&buf[..7], &[0; 7]);

    // A single ESC is 14 bits: one whole byte plus a trailing partial byte, so the
    // trailing-byte path runs — the 4-ESC case above ends byte-aligned (56 bits)
    // and never exercises it.
    let n1 = encode_esc_raw_command(&[8191], &mut buf);
    assert_eq!(n1, 2);
    assert_eq!(&buf[..2], &[0xFF, 0x7C]);
    // Out too small to hold the setpoint: the write is dropped rather than
    // truncated, since half a setpoint is a different setpoint.
    let mut tiny = [0u8; 1];
    let nt = encode_esc_raw_command(&[8191], &mut tiny);
    assert_eq!(nt, 1);
    assert_eq!(&tiny, &[0x00]);
}

/// ArmingStatus encodes the single-byte FULLY_ARMED / DISARMED sentinels.
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[test]
fn arming_status_encode() {
    assert_eq!(encode_arming_status(true), [255]);
    assert_eq!(encode_arming_status(false), [0]);
}

/// ArrayCommand payload: actuator_id, UNITLESS command_type, then the
/// command_value as little-endian float16 — release (+1.0 = 0x3C00) and hold
/// (-1.0 = 0xBC00) on index 16. Four bytes, single-frame (SPH-LIB-DEV-004).
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[test]
fn array_command_encode() {
    let mut buf = [0u8; 8];
    let n = encode_array_command(16, 1.0, &mut buf);
    assert_eq!(n, 4);
    assert_eq!(&buf[..4], &[16, 0, 0x00, 0x3C]); // id 16, UNITLESS, +1.0
    let n = encode_array_command(16, -1.0, &mut buf);
    assert_eq!(&buf[..n], &[16, 0, 0x00, 0xBC]); // -1.0
                                                 // Fits a single frame (<= 7 payload bytes, no transfer CRC).
    let mut frames = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 1];
    let nf = encode_transfer(
        msg(16, ARRAY_COMMAND_ID, 10),
        0,
        ARRAY_COMMAND_SIGNATURE,
        &buf[..n],
        &mut frames,
    );
    assert_eq!(nf, 1);
    assert_eq!(&frames[0].payload()[..4], &[16, 0, 0x00, 0xBC]);
}

/// NodeStatus payload: uptime little-endian, health/mode packed LSB-first.
/// @relation(SPH-LIB-DEV-004, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn node_status_encode() {
    let p = encode_node_status(0x1234_5678, NodeHealth::Ok, NodeMode::Operational);
    assert_eq!(&p[0..4], &[0x78, 0x56, 0x34, 0x12]);
    assert_eq!(p[4], 0x00); // OK + OPERATIONAL + sub_mode 0
    assert_eq!(&p[5..7], &[0x00, 0x00]);
    // Warning (1) + Maintenance (2), MSB-first: (1 << 6) | (2 << 3) = 0x50.
    let q = encode_node_status(0, NodeHealth::Warning, NodeMode::Maintenance);
    assert_eq!(q[4], 0x50);
}

/// Service identifier round-trips; message/service frames are distinguished by
/// bit 7.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn service_id_roundtrip() {
    let s = ServiceId {
        priority: 16,
        data_type_id: GETSET_SERVICE_ID,
        request: true,
        dest_node_id: 124,
        source_node_id: 10,
    };
    assert_eq!(ServiceId::parse(s.to_raw()), Some(s));
    // A service frame is not a message frame, and vice versa.
    assert_eq!(MessageId::parse(s.to_raw()), None);
    let m = MessageId {
        priority: 16,
        data_type_id: 1050,
        source_node_id: 124,
    };
    assert_eq!(ServiceId::parse(m.to_raw()), None);
}

/// A single-frame service request reassembles through the service path.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn service_request_roundtrip() {
    // index 300: low 8 bits in byte 0, high 5 bits << 3 in byte 1 (MSB-first).
    let req = encode_getset_request_by_index(300);
    assert_eq!(req, [0x2C, 0x08]);
    let id = ServiceId {
        priority: 16,
        data_type_id: GETSET_SERVICE_ID,
        request: true,
        dest_node_id: 124,
        source_node_id: 10,
    };
    let fb = encode_service_request(id, 3, &req).expect("frame");
    let mut re = Reassembler::new();
    let t = re.ingest_service(fb.id, fb.payload()).expect("transfer");
    assert_eq!(t.data_type_id, GETSET_SERVICE_ID as u16);
    assert_eq!(t.source_node_id, 10);
    assert_eq!(t.transfer_id, 3);
    assert_eq!(t.payload, &req);
    assert_eq!(t.crc, None);
}

/// GetSet.Response decodes byte-aligned: an int value + name; a real value;
/// and the empty (no-such-parameter) terminator.
/// @relation(SPH-LIB-DEV-004, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn getset_response_decode() {
    // Byte vectors are the dronecan-encoded wire bytes (MSB-first union tags).
    // value=int64(7), default=empty, max=empty, min=empty, name="FOO".
    let p = [
        0x01, 7, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x00, 0x00, b'F', b'O', b'O',
    ];
    let r = decode_getset_response(&p).expect("decode");
    assert_eq!(r.value, ParamValue::Int(7));
    assert_eq!(r.name, b"FOO".as_slice());

    // value=float32(1.5), name="X".
    let q = [0x02, 0x00, 0x00, 0xC0, 0x3F, 0x00, 0x00, 0x00, b'X'];
    let r = decode_getset_response(&q).expect("decode");
    assert_eq!(r.value, ParamValue::Real(1.5));
    assert_eq!(r.name, b"X".as_slice());

    // no such parameter: empty value, empty name.
    let e = [0x00, 0x00, 0x00, 0x00];
    let r = decode_getset_response(&e).expect("decode");
    assert_eq!(r.value, ParamValue::Empty);
    assert!(r.name.is_empty());
}

/// A set-by-name request packs index+tag in the first two bytes, the value
/// byte-aligned after them, then the name as the tail array — and with an empty
/// value + empty name it reduces to the read-by-index encoding.
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[test]
fn getset_request_set_encode() {
    let mut buf = [0u8; 32];

    // Real(1.5) named "X": [index=0][tag=2] + f32 LE (00 00 C0 3F) + b"X".
    let n = encode_getset_request_set(0, ParamValue::Real(1.5), b"X", &mut buf).expect("set");
    assert_eq!(&buf[..n], &[0x00, 0x02, 0x00, 0x00, 0xC0, 0x3F, b'X']);

    // Int(7) named "FOO": [0][tag=1] + i64 LE + name.
    let n = encode_getset_request_set(0, ParamValue::Int(7), b"FOO", &mut buf).expect("set");
    assert_eq!(
        &buf[..n],
        &[0x00, 0x01, 7, 0, 0, 0, 0, 0, 0, 0, b'F', b'O', b'O']
    );

    // Bool(true) named "A": [0][tag=3] + 1 byte + name.
    let n = encode_getset_request_set(0, ParamValue::Bool(true), b"A", &mut buf).expect("set");
    assert_eq!(&buf[..n], &[0x00, 0x03, 0x01, b'A']);

    // Empty value + empty name at index 300 matches read-by-index (high index
    // bits in byte 1 [7:3], union tag 0 in [2:0]).
    let n = encode_getset_request_set(300, ParamValue::Empty, b"", &mut buf).expect("set");
    assert_eq!(&buf[..n], &encode_getset_request_by_index(300));
}

/// A set-by-name payload longer than 7 bytes splits into a multi-frame service
/// transfer whose frames reassemble (via the service path) back to the exact
/// payload, with a transfer CRC matching the GetSet signature seed.
/// @relation(SPH-LIB-DEV-004, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn service_transfer_multiframe_roundtrip() {
    let mut payload = [0u8; 64];
    let plen =
        encode_getset_request_set(0, ParamValue::Real(2.5), b"RNGFND_TRIG_DIST", &mut payload)
            .expect("set");
    assert!(
        plen > 7,
        "payload must be multi-frame to exercise the split"
    );

    let mut frames = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 8];
    let id = ServiceId {
        priority: 16,
        data_type_id: GETSET_SERVICE_ID,
        request: true,
        dest_node_id: 124,
        source_node_id: 10,
    };
    let nframes = encode_service_transfer(id, 5, GETSET_SIGNATURE, &payload[..plen], &mut frames);
    assert!(nframes > 1, "expected a multi-frame transfer");

    // The frames are service-request frames addressed 10 -> 124.
    let svc = ServiceId::parse(frames[0].id).expect("service frame");
    assert!(svc.request);
    assert_eq!(svc.dest_node_id, 124);
    assert_eq!(svc.source_node_id, 10);
    assert_eq!(svc.data_type_id, GETSET_SERVICE_ID);

    let expected_crc = transfer_crc(GETSET_SIGNATURE, &payload[..plen]);
    let mut re = Reassembler::new();
    let mut completed = false;
    for (k, f) in frames[..nframes].iter().enumerate() {
        if let Some(t) = re.ingest_service(f.id, f.payload()) {
            assert_eq!(k, nframes - 1, "completed before the last frame");
            assert_eq!(t.payload, &payload[..plen]);
            assert_eq!(t.transfer_id, 5);
            assert_eq!(t.crc, Some(expected_crc));
            completed = true;
        }
    }
    assert!(completed, "transfer never reassembled");
}

/// CRC-16/CCITT-FALSE check value for "123456789" is 0x29B1.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn crc_check_value() {
    assert_eq!(crc_add(0xFFFF, b"123456789"), 0x29B1);
}

/// Message identifier round-trips through parse/to_raw.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn id_roundtrip() {
    let m = MessageId {
        priority: 16,
        data_type_id: 1050,
        source_node_id: 124,
    };
    assert_eq!(MessageId::parse(m.to_raw()), Some(m));
    // A service frame (bit 7 set) is rejected.
    assert_eq!(MessageId::parse(m.to_raw() | (1 << 7)), None);
}

/// A single-frame transfer reassembles with no CRC.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn single_frame() {
    let payload = [1u8, 2, 3, 4, 5, 6, 7];
    let mut out = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 1];
    let n = encode_transfer(msg(16, 341, 10), 3, 0, &payload, &mut out);
    assert_eq!(n, 1);
    let mut re = Reassembler::new();
    let t = re.ingest(out[0].id, out[0].payload()).expect("transfer");
    assert_eq!(t.data_type_id, 341);
    assert_eq!(t.source_node_id, 10);
    assert_eq!(t.payload, &payload);
    assert_eq!(t.crc, None);
}

/// A multi-frame transfer reassembles and its CRC matches the data-type CRC.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn multi_frame_with_crc() {
    const SIG: u64 = 0x68FF_FE70_FC77_1952;
    let payload: [u8; 20] = core::array::from_fn(|i| (i as u8) * 3 + 1);
    let mut out = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 8];
    let n = encode_transfer(msg(16, 1050, 124), 7, SIG, &payload, &mut out);
    assert!(n >= 3, "expected multiple frames, got {n}");

    let mut re = Reassembler::new();
    let mut completed = None;
    for f in &out[..n] {
        if let Some(t) = re.ingest(f.id, f.payload()) {
            completed = Some((t.payload.to_vec(), t.crc));
        }
    }
    let (got, crc) = completed.expect("transfer");
    assert_eq!(got, payload);
    assert_eq!(crc, Some(transfer_crc(SIG, &payload)));
}

/// A wrong toggle bit on a continuation frame aborts the transfer.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn toggle_error_aborts() {
    const SIG: u64 = 0x1234;
    let payload: [u8; 16] = core::array::from_fn(|i| i as u8);
    let mut out = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 8];
    let n = encode_transfer(msg(16, 1050, 124), 1, SIG, &payload, &mut out);
    // Corrupt the toggle bit on the second frame.
    let last = out[1].len as usize - 1;
    out[1].data[last] ^= 0x20;
    let mut re = Reassembler::new();
    let mut completed = false;
    for f in &out[..n] {
        if re.ingest(f.id, f.payload()).is_some() {
            completed = true;
        }
    }
    assert!(!completed, "toggle error should abort reassembly");
}

/// A continuation frame that does not belong to an in-progress transfer is
/// rejected rather than mis-reassembled: an orphan continuation with no active
/// transfer (the not-active operand), and a continuation whose transfer-id does
/// not match the one in progress (the transfer-id operand) — SPH-LIB-DEV-003.
/// @relation(SPH-LIB-DEV-003, scope=function, role=Verifies)
#[test]
fn continuation_without_matching_transfer_aborts() {
    const SIG: u64 = 0x1234;
    let payload: [u8; 16] = core::array::from_fn(|i| i as u8);
    let mut a = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 8];
    // Transfer A (transfer-id 1) and transfer B (transfer-id 2), same node/type.
    let na = encode_transfer(msg(16, 1050, 124), 1, SIG, &payload, &mut a);
    assert!(na >= 2);
    let mut b = a;
    let nb = encode_transfer(msg(16, 1050, 124), 2, SIG, &payload, &mut b);
    assert!(nb >= 2);

    // An orphan continuation (frame 1, not start-of-transfer) with no active
    // transfer: `!self.active` rejects it.
    let mut re = Reassembler::new();
    assert!(
        re.ingest(a[1].id, a[1].payload()).is_none(),
        "orphan continuation must be dropped"
    );

    // Start transfer A, then feed a continuation from transfer B: the transfer-id
    // mismatch aborts reassembly.
    let mut re2 = Reassembler::new();
    assert!(re2.ingest(a[0].id, a[0].payload()).is_none()); // multi-frame: not complete yet
    assert!(
        re2.ingest(b[1].id, b[1].payload()).is_none(),
        "transfer-id-mismatched continuation must abort"
    );
}

/// Two nodes broadcasting multi-frame transfers at the same time — a ten-frame
/// gnss.Fix2 from the GNSS module and three-frame esc.Status transfers from an ESC,
/// whose frames land in the middle of it. Both must be delivered.
///
/// Nothing on a real bus takes turns: the ESCs and the GNSS arbitrate per frame, so
/// a long transfer is routinely split by another node's frames. Reassembly that
/// tracks only one transfer at a time loses whichever transfer is longer, every
/// time — the GNSS is starved while the short ESC transfers get through.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn concurrent_transfers_from_two_nodes_both_complete() {
    const GNSS_SIG: u64 = 0xCA41_E700_0F37_435F;
    const ESC_SIG: u64 = 0xA9AF_28AE_A2FB_B254;

    let gnss_payload: [u8; 62] =
        core::array::from_fn(|i| (i as u8).wrapping_mul(7).wrapping_add(3));
    let esc_payload: [u8; 14] = core::array::from_fn(|i| (i as u8).wrapping_mul(11));

    let mut gnss = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 12];
    let mut esc = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 4];
    let ng = encode_transfer(msg(16, 1063, 126), 3, GNSS_SIG, &gnss_payload, &mut gnss);
    let ne = encode_transfer(msg(16, 1034, 61), 5, ESC_SIG, &esc_payload, &mut esc);
    assert_eq!(ng, 10, "62-byte Fix2 should take ten frames");
    assert_eq!(ne, 3, "14-byte esc.Status should take three frames");

    // Interleave: the ESC's whole transfer lands between the GNSS's frames 1 and 2,
    // which is the mildest realistic case — one interruption, cleanly nested.
    let mut order: Vec<&FrameBuf> = vec![&gnss[0]];
    order.extend(&esc[..ne]);
    order.extend(&gnss[1..ng]);

    let mut re = Reassembler::new();
    let mut got_gnss = None;
    let mut got_esc = None;
    for f in order {
        if let Some(t) = re.ingest(f.id, f.payload()) {
            match t.data_type_id {
                1063 => got_gnss = Some(t.payload.to_vec()),
                1034 => got_esc = Some(t.payload.to_vec()),
                other => panic!("unexpected data type {other}"),
            }
        }
    }

    assert_eq!(
        got_esc.as_deref(),
        Some(&esc_payload[..]),
        "the short transfer must survive"
    );
    assert_eq!(
        got_gnss.as_deref(),
        Some(&gnss_payload[..]),
        "the long transfer must survive being split by another node's frames"
    );
}

/// The bench bus: four ESCs and a GNSS module all mid-transfer, their frames
/// round-robined one at a time. Every transfer must be delivered intact.
///
/// This is the shape that actually occurs. The ten-frame Fix2 spans far more bus
/// time than a three-frame esc.Status, so it is the transfer most likely to be
/// interrupted and the one whose loss is silent — it never completes, so it is
/// never CRC-checked and never counted as an error.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-005, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn a_long_transfer_survives_continuous_interleaving() {
    const GNSS_SIG: u64 = 0xCA41_E700_0F37_435F;
    const ESC_SIG: u64 = 0xA9AF_28AE_A2FB_B254;
    const ESC_NODES: [u8; 4] = [61, 62, 63, 64];

    let gnss_payload: [u8; 62] =
        core::array::from_fn(|i| (i as u8).wrapping_mul(7).wrapping_add(3));
    let mut gnss = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 12];
    let ng = encode_transfer(msg(16, 1063, 126), 3, GNSS_SIG, &gnss_payload, &mut gnss);

    // One esc.Status per ESC, each with a distinct payload so a slot mix-up shows up
    // as wrong bytes rather than merely a missing transfer.
    let esc_payloads: [[u8; 14]; 4] =
        core::array::from_fn(|n| core::array::from_fn(|i| (n as u8 + 1).wrapping_mul(i as u8 + 1)));
    let mut escs = [[FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 4]; 4];
    for (n, frames) in escs.iter_mut().enumerate() {
        let ne = encode_transfer(
            msg(16, 1034, ESC_NODES[n]),
            5,
            ESC_SIG,
            &esc_payloads[n],
            frames,
        );
        assert_eq!(ne, 3);
    }

    // Round-robin: GNSS frame, then one frame from each ESC, repeat.
    let mut order: Vec<&FrameBuf> = Vec::new();
    for (step, gnss_frame) in gnss.iter().enumerate().take(ng) {
        order.push(gnss_frame);
        for frames in &escs {
            if let Some(f) = frames.get(step) {
                if f.len > 0 {
                    order.push(f);
                }
            }
        }
    }

    let mut re = Reassembler::new();
    let mut got_gnss = None;
    let mut got_esc: [Option<Vec<u8>>; 4] = [None, None, None, None];
    for f in order {
        if let Some(t) = re.ingest(f.id, f.payload()) {
            match t.data_type_id {
                1063 => got_gnss = Some(t.payload.to_vec()),
                1034 => {
                    let n = ESC_NODES
                        .iter()
                        .position(|&n| n == t.source_node_id)
                        .unwrap();
                    got_esc[n] = Some(t.payload.to_vec());
                }
                other => panic!("unexpected data type {other}"),
            }
        }
    }

    assert_eq!(
        got_gnss.as_deref(),
        Some(&gnss_payload[..]),
        "gnss.Fix2 lost"
    );
    for (n, got) in got_esc.iter().enumerate() {
        assert_eq!(
            got.as_deref(),
            Some(&esc_payloads[n][..]),
            "esc.Status from node {} lost or mixed up",
            ESC_NODES[n]
        );
    }
    assert_eq!(re.evictions(), 0, "five senders must fit the slot pool");
}

/// More concurrent senders than slots: the excess is evicted and counted, never
/// silently merged into another sender's transfer.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn slot_exhaustion_is_counted_not_silent() {
    const SIG: u64 = 0xA9AF_28AE_A2FB_B254;
    let payload: [u8; 14] = core::array::from_fn(|i| i as u8);

    // One more sender than there are slots, all opening a transfer before any closes.
    let senders = REASSEMBLY_SLOTS + 1;
    let mut all = Vec::new();
    for node in 0..senders {
        let mut frames = [FrameBuf {
            id: 0,
            data: [0; 8],
            len: 0,
        }; 4];
        let n = encode_transfer(
            msg(16, 1034, 20 + node as u8),
            5,
            SIG,
            &payload,
            &mut frames,
        );
        all.push((frames, n));
    }

    let mut re = Reassembler::new();
    let mut completed = 0;
    for step in 0..3 {
        for (frames, n) in &all {
            if step < *n {
                if let Some(t) = re.ingest(frames[step].id, frames[step].payload()) {
                    assert_eq!(t.payload, &payload[..], "a transfer must never be spliced");
                    completed += 1;
                }
            }
        }
    }

    assert!(re.evictions() > 0, "overflowing the pool must be visible");
    assert_eq!(
        completed,
        senders - re.evictions() as usize,
        "every sender not evicted must complete"
    );
}

/// A node that abandons a transfer and starts another reuses its slot.
///
/// Nothing announces an abandoned transfer — a node that resets, or drops a frame
/// on a busy bus, simply starts a new one. If each attempt took a fresh slot the
/// pool would drain to a single misbehaving sender and starve every other node,
/// which is the failure the pool exists to prevent.
/// @relation(SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn a_restarted_transfer_reuses_its_senders_slot() {
    const SIG: u64 = 0xA9AF_28AE_A2FB_B254;
    let payload: [u8; 14] = core::array::from_fn(|i| i as u8);

    let mut re = Reassembler::new();
    // Abandon a transfer after its first frame, over and over. Far more attempts
    // than there are slots, so a leak shows up as an eviction.
    for tid in 0..(REASSEMBLY_SLOTS as u8 * 3) {
        let mut frames = [FrameBuf {
            id: 0,
            data: [0; 8],
            len: 0,
        }; 4];
        let n = encode_transfer(msg(16, 1034, 61), tid & 0x1F, SIG, &payload, &mut frames);
        assert!(
            n > 1,
            "must be multi-frame for the abandonment to mean anything"
        );
        assert!(re.ingest(frames[0].id, frames[0].payload()).is_none());
    }
    assert_eq!(
        re.evictions(),
        0,
        "one sender restarting must not consume the pool"
    );

    // And the slot is still that sender's to finish with: a complete transfer
    // straight after the abandoned ones goes through.
    let mut frames = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 4];
    let n = encode_transfer(msg(16, 1034, 61), 30, SIG, &payload, &mut frames);
    let mut got = None;
    for f in &frames[..n] {
        if let Some(t) = re.ingest(f.id, f.payload()) {
            got = Some(t.payload.to_vec());
        }
    }
    assert_eq!(got.as_deref(), Some(&payload[..]));
}

/// Every setpoint the host node can command survives the trip to an ESC.
///
/// `esc.RawCommand` is the one message the host node *transmits* with a sub-byte field,
/// and a sub-byte field is where a bit layout can be wrong without anything else
/// noticing. The check is a round trip against [`signed_at`] — the reader that
/// decodes `gnss.Fix2`'s non-aligned fields off real hardware, so it is the layout
/// the bus actually speaks rather than a second opinion written here.
///
/// A value that does not survive is not a value that arrives late or rounded. It
/// arrives as a different number, frequently a negative one, and the ESC obeys it.
///
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[test]
fn every_esc_setpoint_survives_the_round_trip() {
    use super::messages::signed_at;

    for raw in [
        -8192i16, -4096, -1487, -1, 0, 1, 1638, 2457, 2866, 3194, 3276, 8191,
    ] {
        let mut buf = [0u8; 8];
        let n = encode_esc_raw_command(&[raw, 0, 0, 0], &mut buf);
        assert_eq!(n, 7);
        let got = signed_at(&buf[..n], 0, 14).expect("payload is long enough");
        assert_eq!(
            got,
            raw as i64,
            "setpoint {raw} was delivered as {got}: packed {:02X?}",
            &buf[..n]
        );
    }

    // Every element, not just the first: an offset that is right for the leading
    // setpoint and wrong further along would drive one motor and mis-drive three.
    let cmd = [1234i16, -2345, 3456, -4567];
    let mut buf = [0u8; 8];
    let n = encode_esc_raw_command(&cmd, &mut buf);
    for (i, &want) in cmd.iter().enumerate() {
        let got = signed_at(&buf[..n], i * 14, 14).expect("payload is long enough");
        assert_eq!(got, want as i64, "setpoint {i} was delivered as {got}");
    }
}

/// The bytes DroneCAN requires, for a setpoint whose bit pattern is asymmetric.
///
/// 8191 and 0 cannot distinguish one bit layout from another, so a test built only
/// from them passes whatever the encoder does. 2457 is the 30% setpoint that reached
/// an ESC as 79%.
///
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[test]
fn an_asymmetric_setpoint_packs_to_the_dsdl_layout() {
    let mut buf = [0u8; 8];
    let n = encode_esc_raw_command(&[2457, 0, 0, 0], &mut buf);
    assert_eq!(n, 7);
    // int14 2457: low eight bits 0x99 first, then the high six left-aligned.
    assert_eq!(&buf[..7], &[0x99, 0x24, 0x00, 0x00, 0x00, 0x00, 0x00]);
}
