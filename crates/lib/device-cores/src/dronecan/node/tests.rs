// @relation(SPH-LIB-DEV-086, SPH-LIB-DEV-087, SPH-LIB-DEV-088, SPH-LIB-DEV-089, SPH-LIB-DEV-090, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Each expected payload and frame is the output of the DroneCAN reference serialiser (pydronecan)
//! for the same field values, with the tail array optimisation of classic CAN. A payload derived
//! by hand from the DSDL can agree with a wrong encoder.
#![allow(
    clippy::cognitive_complexity,
    reason = "test code; a test feeds each frame of a transfer and checks each step in sequence"
)]
use super::super::messages::{
    decode_magnetic_field, decode_range, decode_raw_air_data, MagneticField, RangeMeasurement,
    RawAirData, ReadingType, SensorType,
};
use super::super::{
    decode_getset_response, encode_getset_request_by_index, encode_getset_request_set,
    encode_service_transfer, encode_transfer, FrameBuf, MessageId, GETSET_SERVICE_ID,
    GETSET_SIGNATURE, NODE_STATUS_ID,
};
use super::*;

/// Parse a hex string into bytes.
fn hex(text: &str) -> std::vec::Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

/// Run an encoder into a buffer of the largest payload, and give the bytes that it wrote.
fn encoded(encode: impl FnOnce(&mut [u8]) -> Option<usize>) -> std::vec::Vec<u8> {
    let mut buf = [0u8; MAX_NODE_PAYLOAD];
    let length = encode(&mut buf).expect("the payload fits");
    buf[..length].to_vec()
}

const EMPTY_FRAME: FrameBuf = FrameBuf {
    id: 0,
    data: [0; 8],
    len: 0,
};

/// A neutral node name, of the reversed domain form that the DSDL recommends.
const NAME: &[u8] = b"org.example.node";

fn node_info() -> NodeInfo<'static> {
    let mut unique_id = [0u8; 16];
    for (i, byte) in unique_id.iter_mut().take(12).enumerate() {
        *byte = 0x10 + i as u8;
    }
    NodeInfo {
        status: NodeStatus {
            uptime_sec: 42,
            health: NodeHealth::Ok,
            mode: NodeMode::Operational,
            vendor_specific_status_code: 0,
        },
        software_major: 1,
        software_minor: 7,
        optional_field_flags: SOFTWARE_VCS_COMMIT | SOFTWARE_IMAGE_CRC,
        vcs_commit: 0x89ab_cdef,
        image_crc: 0x1122_3344_5566_7788,
        hardware_major: 29,
        hardware_minor: 77,
        unique_id,
        name: NAME,
    }
}

/// The node status carries the vendor code after the health and mode byte, little-endian.
/// @relation(SPH-LIB-DEV-086, scope=function, role=Verifies)
#[test]
fn node_status_carries_the_vendor_code() {
    let status = NodeStatus {
        uptime_sec: 0x0102_0304,
        health: NodeHealth::Warning,
        mode: NodeMode::Initialization,
        vendor_specific_status_code: 0xBEEF,
    };
    assert_eq!(status.encode().to_vec(), hex("0403020148efbe"));
}

/// The raw air data matches the reference, with NaN in each float field that the node does not
/// measure, and decodes back through the client decoder.
/// @relation(SPH-LIB-DEV-086, scope=function, role=Verifies)
#[test]
fn raw_air_data_matches_the_reference() {
    let air = RawAirData {
        differential_pressure_pa: 123.5,
        static_air_temp_c: 293.15 - 273.15,
    };
    let bytes = encoded(|b| encode_raw_air_data(&air, b));
    assert_eq!(bytes, hex("000000c07f0000f742ff7fff7f955cff7f"));
    assert_eq!(bytes.len(), RAW_AIR_DATA_LEN);
    let back = decode_raw_air_data(&bytes).expect("decode");
    assert_eq!(back.differential_pressure_pa, 123.5);
    // binary16 has a step of 0.25 between 256 and 512, so 293.15 K goes out as 293.25 K.
    assert!((back.static_air_temp_c - 20.0).abs() <= 0.25);
}

/// The magnetic field goes out in gauss and matches the reference.
/// @relation(SPH-LIB-DEV-086, scope=function, role=Verifies)
#[test]
fn magnetic_field_matches_the_reference() {
    let field = MagneticField {
        field_ut: [25.0, -12.5, 40.0],
    };
    let bytes = encoded(|b| encode_magnetic_field(&field, b));
    assert_eq!(bytes, hex("003400b06636"));
    assert_eq!(bytes.len(), MAGNETIC_FIELD_LEN);
    let back = decode_magnetic_field(&bytes).expect("decode");
    assert!((back.field_ut[2] - 40.0).abs() < 0.1);
}

/// The range measurement packs the sensor type in the high five bits and the reading type in the
/// low three bits of one byte, and the trigger flag in bit 7 of the sensor ID.
/// @relation(SPH-LIB-DEV-086, scope=function, role=Verifies)
#[test]
fn range_measurement_matches_the_reference() {
    let valid = RangeMeasurement {
        range_m: 1.25,
        sensor_type: SensorType::Lidar,
        reading_type: ReadingType::ValidRange,
        trigger_fired: true,
    };
    let bytes = encoded(|b| encode_range(&valid, 0, b));
    assert_eq!(bytes, hex("00000000000000800000000011003d"));
    assert_eq!(bytes.len(), RANGE_LEN);
    assert_eq!(decode_range(&bytes), Some(valid));

    let far = RangeMeasurement {
        range_m: 6.0,
        sensor_type: SensorType::Lidar,
        reading_type: ReadingType::TooFar,
        trigger_fired: false,
    };
    let bytes = encoded(|b| encode_range(&far, 0, b));
    assert_eq!(bytes, hex("000000000000000000000000130046"));
}

/// A broadcast that does not fit the buffer gives no payload.
/// @relation(SPH-LIB-DEV-086, scope=function, role=Verifies)
#[test]
fn a_broadcast_that_does_not_fit_gives_none() {
    let mut short = [0u8; RAW_AIR_DATA_LEN - 1];
    let air = RawAirData {
        differential_pressure_pa: 1.0,
        static_air_temp_c: 1.0,
    };
    assert_eq!(encode_raw_air_data(&air, &mut short), None);
    let mut short = [0u8; MAGNETIC_FIELD_LEN - 1];
    let field = MagneticField { field_ut: [0.0; 3] };
    assert_eq!(encode_magnetic_field(&field, &mut short), None);
}

/// A multi-frame broadcast carries the transfer CRC of the signature and the toggle sequence of
/// the reference.
/// @relation(SPH-LIB-DEV-086, scope=function, role=Verifies)
#[test]
fn raw_air_data_broadcast_matches_the_reference_frames() {
    let air = RawAirData {
        differential_pressure_pa: 123.5,
        static_air_temp_c: 293.15 - 273.15,
    };
    let payload = encoded(|b| encode_raw_air_data(&air, b));
    let mut out = [EMPTY_FRAME; 4];
    let id = MessageId {
        priority: 24,
        data_type_id: super::super::messages::RAW_AIR_DATA_ID,
        source_node_id: 42,
    };
    let n = encode_transfer(
        id,
        31,
        super::super::messages::RAW_AIR_DATA_SIGNATURE,
        &payload,
        &mut out,
    );
    let frames: std::vec::Vec<_> = out[..n]
        .iter()
        .map(|f| (f.id, f.payload().to_vec()))
        .collect();
    assert_eq!(
        frames,
        vec![
            (0x1804_032a, hex("9c74000000c07f9f")),
            (0x1804_032a, hex("0000f742ff7fff3f")),
            (0x1804_032a, hex("7f955cff7f5f")),
        ]
    );
}

/// The GetSet request decoder reads each value kind, by name and by index, and agrees with the
/// request encoder of the client side.
/// @relation(SPH-LIB-DEV-087, scope=function, role=Verifies)
#[test]
fn getset_requests_decode() {
    let name = b"org.example.p";
    let cases = [
        (
            "fff9feffffffffffffff6f72672e6578616d706c652e70",
            8191,
            ParamValue::Int(-2),
            &name[..],
        ),
        (
            "00020000c03f6f72672e6578616d706c652e70",
            0,
            ParamValue::Real(1.5),
            &name[..],
        ),
        (
            "0003016f72672e6578616d706c652e70",
            0,
            ParamValue::Bool(true),
            &name[..],
        ),
        ("000402616270", 0, ParamValue::Str(b"ab"), &b"p"[..]),
        (
            "00006f72672e6578616d706c652e70",
            0,
            ParamValue::Empty,
            &name[..],
        ),
        ("0500", 5, ParamValue::Empty, &b""[..]),
    ];
    for (wire, index, value, name) in cases {
        let bytes = hex(wire);
        let request = decode_getset_request(&bytes).expect(wire);
        assert_eq!(request, GetSetRequest { index, value, name }, "{wire}");
        let mut buf = [0u8; 64];
        let n = encode_getset_request_set(index, value, name, &mut buf).expect("encode");
        assert_eq!(&buf[..n], bytes.as_slice(), "client encoder {wire}");
    }
    assert_eq!(
        decode_getset_request(&encode_getset_request_by_index(300))
            .expect("decode")
            .index,
        300
    );
}

/// A truncated or malformed GetSet request gives no request.
/// @relation(SPH-LIB-DEV-087, scope=function, role=Verifies)
#[test]
fn getset_request_rejects_malformed_payloads() {
    assert_eq!(decode_getset_request(&[]), None);
    assert_eq!(decode_getset_request(&[0x00]), None);
    // An integer value with one of its eight bytes.
    assert_eq!(decode_getset_request(&hex("000101")), None);
    // Union tags 5 to 7 do not exist.
    for tag in 5..8u8 {
        assert_eq!(decode_getset_request(&[0x00, tag]), None, "tag {tag}");
    }
    // A string value longer than the payload.
    assert_eq!(decode_getset_request(&hex("0004ff")), None);
    // A string value longer than its DSDL bound of 128 bytes.
    let mut long_string = vec![0x00, 0x04, 129];
    long_string.extend(std::iter::repeat_n(b'a', 129));
    assert_eq!(decode_getset_request(&long_string), None);
    // A name longer than its DSDL bound of 92 bytes; 92 is accepted.
    let mut name = vec![0x00, 0x00];
    name.extend(std::iter::repeat_n(b'A', MAX_PARAM_NAME));
    assert!(decode_getset_request(&name).is_some());
    name.push(b'A');
    assert_eq!(decode_getset_request(&name), None);
}

/// The RestartNode request gives its `uint40` magic number.
/// @relation(SPH-LIB-DEV-087, scope=function, role=Verifies)
#[test]
fn restart_request_decodes_the_magic_number() {
    assert_eq!(
        decode_restart_request(&hex("1e1b55ceac")),
        Some(RESTART_MAGIC)
    );
    assert_eq!(decode_restart_request(&hex("1e1b55")), None);
}

/// The BeginFirmwareUpdate request gives the source node and the path, and refuses an empty
/// payload and a path longer than its DSDL bound.
/// @relation(SPH-LIB-DEV-087, scope=function, role=Verifies)
#[test]
fn begin_firmware_update_request_decodes() {
    assert_eq!(
        decode_begin_firmware_update(&hex("6f2f66772f696d6167652e62696e")),
        Some(BeginFirmwareUpdate {
            source_node_id: 111,
            path: b"/fw/image.bin"
        })
    );
    assert_eq!(decode_begin_firmware_update(&[]), None);
    let mut long = vec![0u8; 1 + MAX_PATH];
    assert!(decode_begin_firmware_update(&long).is_some());
    long.push(b'a');
    assert_eq!(decode_begin_firmware_update(&long), None);
}

/// The node information response matches the reference, with an empty certificate of
/// authenticity and the name as the tail array.
/// @relation(SPH-LIB-DEV-088, scope=function, role=Verifies)
#[test]
fn node_info_matches_the_reference() {
    assert_eq!(
        encoded(|b| encode_node_info(&node_info(), b)),
        hex(
            "2a000000000000010703efcdab8988776655443322111d4d101112131415161718191a1b00000000006f72672e6578616d706c652e6e6f6465"
        )
    );
}

/// A node name longer than its DSDL bound, and a buffer too small for the response, give no
/// payload. The longest name fits [`NODE_INFO_RESPONSE_MAX`].
/// @relation(SPH-LIB-DEV-088, scope=function, role=Verifies)
#[test]
fn node_info_refuses_a_long_name_and_a_short_buffer() {
    let long = [b'a'; MAX_NODE_NAME + 1];
    let info = NodeInfo {
        name: &long,
        ..node_info()
    };
    let mut buf = [0u8; NODE_INFO_RESPONSE_MAX + 1];
    assert_eq!(encode_node_info(&info, &mut buf), None);
    let info = NodeInfo {
        name: &long[..MAX_NODE_NAME],
        ..node_info()
    };
    assert_eq!(
        encode_node_info(&info, &mut buf),
        Some(NODE_INFO_RESPONSE_MAX)
    );
    let mut short = [0u8; 20];
    assert_eq!(encode_node_info(&node_info(), &mut short), None);
}

/// The GetSet response matches the reference for each value kind, and the client decoder reads
/// back its value and name.
/// @relation(SPH-LIB-DEV-088, scope=function, role=Verifies)
#[test]
fn getset_responses_match_the_reference() {
    let cases = [
        (
            GetSetResponse {
                value: ParamValue::Int(1000),
                default_value: ParamValue::Int(1000),
                max_value: NumericValue::Int(2000),
                min_value: NumericValue::Int(0),
                name: b"org.example.p",
            },
            "01e80300000000000001e80300000000000001d0070000000000000100000000000000006f72672e6578616d706c652e70",
        ),
        (
            GetSetResponse {
                value: ParamValue::Real(1.5),
                default_value: ParamValue::Real(0.25),
                max_value: NumericValue::Real(10.0),
                min_value: NumericValue::Empty,
                name: b"org.example.r",
            },
            "020000c03f020000803e0200002041006f72672e6578616d706c652e72",
        ),
        (
            GetSetResponse {
                value: ParamValue::Bool(true),
                default_value: ParamValue::Bool(false),
                max_value: NumericValue::Empty,
                min_value: NumericValue::Empty,
                name: b"b",
            },
            "03010300000062",
        ),
        (
            GetSetResponse {
                value: ParamValue::Str(b"ab"),
                default_value: ParamValue::Empty,
                max_value: NumericValue::Empty,
                min_value: NumericValue::Empty,
                name: b"s",
            },
            "0402616200000073",
        ),
        (GetSetResponse::UNKNOWN, "00000000"),
    ];
    for (response, wire) in cases {
        let bytes = encoded(|b| encode_getset_response(&response, b));
        assert_eq!(bytes, hex(wire), "{wire}");
        let back = decode_getset_response(&bytes).expect("client decode");
        assert_eq!(back.value, response.value);
        assert_eq!(back.name, response.name);
    }
}

/// A GetSet response with a name or a string value longer than its DSDL bound gives no payload.
/// @relation(SPH-LIB-DEV-088, scope=function, role=Verifies)
#[test]
fn getset_response_refuses_a_long_name_or_string() {
    let long = [b'a'; MAX_STRING_VALUE + 1];
    let mut buf = [0u8; 256];
    let name = GetSetResponse {
        name: &long[..MAX_PARAM_NAME + 1],
        ..GetSetResponse::UNKNOWN
    };
    assert_eq!(encode_getset_response(&name, &mut buf), None);
    let string = GetSetResponse {
        value: ParamValue::Str(&long),
        ..GetSetResponse::UNKNOWN
    };
    assert_eq!(encode_getset_response(&string, &mut buf), None);
}

/// The RestartNode response puts `ok` in the most significant bit, and the BeginFirmwareUpdate
/// response gives the error code and the message as the tail array.
/// @relation(SPH-LIB-DEV-088, scope=function, role=Verifies)
#[test]
fn restart_and_firmware_update_responses_match_the_reference() {
    assert_eq!(encode_restart_response(true), [0x80]);
    assert_eq!(encode_restart_response(false), [0x00]);
    assert_eq!(
        encoded(|b| encode_begin_firmware_update_response(FIRMWARE_UPDATE_OK, b"", b)),
        hex("00")
    );
    assert_eq!(
        encoded(|b| encode_begin_firmware_update_response(1, b"busy", b)),
        hex("0162757379")
    );
    let long = [b'a'; MAX_ERROR_MESSAGE + 1];
    let mut buf = [0u8; 256];
    assert_eq!(
        encode_begin_firmware_update_response(1, &long, &mut buf),
        None
    );
}

/// The response to a request goes to its sender with the priority and the transfer ID of the
/// request, and its frames match the reference.
/// @relation(SPH-LIB-DEV-089, SPH-LIB-DEV-088, scope=function, role=Verifies)
#[test]
fn node_info_response_matches_the_reference_frames() {
    let payload = encoded(|b| encode_node_info(&node_info(), b));
    let request = ServiceRequest {
        data_type_id: GET_NODE_INFO_ID,
        source_node_id: 111,
        transfer_id: 7,
        priority: 30,
        payload: &[],
    };
    let mut out = [EMPTY_FRAME; 12];
    let n = encode_service_transfer(
        request.response_id(124),
        request.transfer_id,
        GET_NODE_INFO_SIGNATURE,
        &payload,
        &mut out,
    );
    let expected = [
        "8ec72a0000000087",
        "0000010703efcd27",
        "ab89887766554407",
        "3322111d4d101127",
        "1213141516171807",
        "191a1b0000000027",
        "006f72672e657807",
        "616d706c652e6e27",
        "6f646547",
    ];
    assert_eq!(n, expected.len());
    for (frame, want) in out[..n].iter().zip(expected) {
        assert_eq!(frame.id, 0x1e01_6ffc);
        assert_eq!(frame.payload(), hex(want).as_slice());
    }
}

fn getset_signature(id: u8) -> Option<u64> {
    if id == GETSET_SERVICE_ID {
        Some(GETSET_SIGNATURE)
    } else {
        None
    }
}

/// The frames of a GetSet request from node 10 to `dest`.
fn getset_request_frames(dest: u8, payload: &[u8], transfer_id: u8) -> std::vec::Vec<FrameBuf> {
    let id = ServiceId {
        priority: 16,
        data_type_id: GETSET_SERVICE_ID,
        request: true,
        dest_node_id: dest,
        source_node_id: 10,
    };
    let mut out = [EMPTY_FRAME; 8];
    let count = encode_service_transfer(id, transfer_id, GETSET_SIGNATURE, payload, &mut out);
    out[..count].to_vec()
}

/// A multi-frame request to this node with a valid CRC is given once, at its last frame, with its
/// sender, transfer ID and priority.
/// @relation(SPH-LIB-DEV-089, scope=function, role=Verifies)
#[test]
fn a_request_to_this_node_is_reassembled() {
    let payload = hex("fff9feffffffffffffff6f72672e6578616d706c652e70");
    let frames = getset_request_frames(124, &payload, 3);
    assert!(frames.len() > 1);
    let mut receiver = NodeReceiver::new(124);
    assert_eq!(receiver.node_id(), 124);
    let mut given = 0;
    for (i, frame) in frames.iter().enumerate() {
        let request = receiver.ingest(frame.id, frame.payload(), getset_signature);
        if i + 1 == frames.len() {
            let request = request.expect("the last frame completes the request");
            assert_eq!(request.payload, payload.as_slice());
            assert_eq!(request.data_type_id, GETSET_SERVICE_ID);
            assert_eq!(request.source_node_id, 10);
            assert_eq!(request.transfer_id, 3);
            assert_eq!(request.priority, 16);
            given += 1;
        } else {
            assert!(request.is_none());
        }
    }
    assert_eq!(given, 1);
}

/// A request to another node, a response, a message and a service that the node does not serve
/// give no request.
/// @relation(SPH-LIB-DEV-089, scope=function, role=Verifies)
#[test]
fn other_frames_give_no_request() {
    let mut receiver = NodeReceiver::new(124);
    for frame in getset_request_frames(125, &hex("0500"), 0) {
        assert!(receiver
            .ingest(frame.id, frame.payload(), getset_signature)
            .is_none());
    }
    let response = ServiceId {
        priority: 16,
        data_type_id: GETSET_SERVICE_ID,
        request: false,
        dest_node_id: 124,
        source_node_id: 10,
    };
    assert!(receiver
        .ingest(response.to_raw(), &[0x00, 0xC0], getset_signature)
        .is_none());
    let message = MessageId {
        priority: 24,
        data_type_id: NODE_STATUS_ID,
        source_node_id: 10,
    };
    assert!(receiver
        .ingest(
            message.to_raw(),
            &[0, 0, 0, 0, 0, 0, 0, 0xC0],
            getset_signature
        )
        .is_none());
    let unknown = ServiceId {
        priority: 16,
        data_type_id: 99,
        request: true,
        dest_node_id: 124,
        source_node_id: 10,
    };
    assert!(receiver
        .ingest(unknown.to_raw(), &[0x00, 0xC0], getset_signature)
        .is_none());
    // The same single-frame request to this node is given.
    for frame in getset_request_frames(124, &hex("0500"), 0) {
        assert!(receiver
            .ingest(frame.id, frame.payload(), getset_signature)
            .is_some());
    }
}

/// A multi-frame request with a wrong transfer CRC gives no request.
/// @relation(SPH-LIB-DEV-089, scope=function, role=Verifies)
#[test]
fn a_request_with_a_bad_crc_gives_no_request() {
    let payload = hex("fff9feffffffffffffff6f72672e6578616d706c652e70");
    let mut frames = getset_request_frames(124, &payload, 3);
    frames[0].data[0] ^= 0xFF;
    let mut receiver = NodeReceiver::new(124);
    for frame in &frames {
        assert!(receiver
            .ingest(frame.id, frame.payload(), getset_signature)
            .is_none());
    }
}

/// No sequence of frames to the node panics the receiver.
/// @relation(SPH-LIB-DEV-089, scope=function, role=Verifies)
#[test]
fn arbitrary_frames_do_not_panic() {
    let mut receiver = NodeReceiver::new(124);
    let mut state = 0x1234_5678u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    for _ in 0..200_000 {
        let id = (next() & 0x1FFF_FFFF) | 0x80 | (124u32 << 8) | (1 << 15);
        let length = (next() % 9) as usize;
        let mut data = [0u8; 8];
        for byte in data.iter_mut() {
            *byte = next() as u8;
        }
        if let Some(request) = receiver.ingest(id, &data[..length], |_| Some(GETSET_SIGNATURE)) {
            let _ = decode_getset_request(request.payload);
            let _ = decode_restart_request(request.payload);
            let _ = decode_begin_firmware_update(request.payload);
        }
    }
}

/// The transfer ID counter starts at zero and counts modulo 32.
/// @relation(SPH-LIB-DEV-090, scope=function, role=Verifies)
#[test]
fn transfer_id_counts_modulo_32() {
    let mut tid = TransferIdCounter::default();
    for expected in (0..32).chain(0..3) {
        assert_eq!(tid.take(), expected);
    }
}

/// Each response at its DSDL maximum fits a buffer of exactly its stated maximum, and not a byte
/// less. [`MAX_NODE_PAYLOAD`] is the largest of them.
/// @relation(SPH-LIB-DEV-088, scope=function, role=Verifies)
#[test]
fn each_response_at_its_maximum_fits_its_stated_size() {
    let name = [b'a'; MAX_NODE_NAME];
    let info = NodeInfo {
        name: &name,
        ..node_info()
    };
    let mut buf = [0u8; NODE_INFO_RESPONSE_MAX];
    assert_eq!(
        encode_node_info(&info, &mut buf),
        Some(NODE_INFO_RESPONSE_MAX)
    );
    assert_eq!(
        encode_node_info(&info, &mut buf[..NODE_INFO_RESPONSE_MAX - 1]),
        None
    );

    let string = [b's'; MAX_STRING_VALUE];
    let param_name = [b'p'; MAX_PARAM_NAME];
    let getset = GetSetResponse {
        value: ParamValue::Str(&string),
        default_value: ParamValue::Str(&string),
        max_value: NumericValue::Int(i64::MAX),
        min_value: NumericValue::Int(i64::MIN),
        name: &param_name,
    };
    let mut buf = [0u8; GETSET_RESPONSE_MAX];
    assert_eq!(
        encode_getset_response(&getset, &mut buf),
        Some(GETSET_RESPONSE_MAX)
    );
    assert_eq!(
        encode_getset_response(&getset, &mut buf[..GETSET_RESPONSE_MAX - 1]),
        None
    );

    let message = [b'm'; MAX_ERROR_MESSAGE];
    let mut buf = [0u8; BEGIN_FIRMWARE_UPDATE_RESPONSE_MAX];
    assert_eq!(
        encode_begin_firmware_update_response(1, &message, &mut buf),
        Some(BEGIN_FIRMWARE_UPDATE_RESPONSE_MAX)
    );
    assert_eq!(
        encode_begin_firmware_update_response(
            1,
            &message,
            &mut buf[..BEGIN_FIRMWARE_UPDATE_RESPONSE_MAX - 1]
        ),
        None
    );

    for size in [
        NODE_INFO_RESPONSE_MAX,
        GETSET_RESPONSE_MAX,
        BEGIN_FIRMWARE_UPDATE_RESPONSE_MAX,
    ] {
        assert!(size <= MAX_NODE_PAYLOAD);
    }
    assert_eq!(MAX_NODE_PAYLOAD, GETSET_RESPONSE_MAX);
}

/// Frame a request of `payload` from node 10 to node 124 for `service` with `signature`, feed it
/// to a receiver, and give the payload that the receiver gives.
fn receive_request(service: u8, signature: u64, payload: &[u8]) -> Option<std::vec::Vec<u8>> {
    let id = ServiceId {
        priority: 16,
        data_type_id: service,
        request: true,
        dest_node_id: 124,
        source_node_id: 10,
    };
    let mut frames = [EMPTY_FRAME; 40];
    let count = encode_service_transfer(id, 1, signature, payload, &mut frames);
    assert!(count > 0, "the frames hold the request");
    let mut receiver = NodeReceiver::new(124);
    let mut given = None;
    for frame in &frames[..count] {
        let served = |s: u8| (s == service).then_some(signature);
        if let Some(request) = receiver.ingest(frame.id, frame.payload(), served) {
            given = Some(request.payload.to_vec());
        }
    }
    given
}

/// A GetSet request and a BeginFirmwareUpdate request at their DSDL maximum reach the node whole,
/// and decode.
/// @relation(SPH-LIB-DEV-089, SPH-LIB-DEV-087, scope=function, role=Verifies)
#[test]
fn a_request_at_its_dsdl_maximum_is_given_whole() {
    let mut getset = vec![0x00, 0x04, MAX_STRING_VALUE as u8];
    getset.extend(std::iter::repeat_n(b's', MAX_STRING_VALUE));
    getset.extend(std::iter::repeat_n(b'p', MAX_PARAM_NAME));
    assert_eq!(getset.len(), GETSET_REQUEST_MAX);
    let given = receive_request(GETSET_SERVICE_ID, GETSET_SIGNATURE, &getset).expect("getset");
    assert_eq!(given, getset);
    let request = decode_getset_request(&given).expect("decode");
    assert_eq!(request.name.len(), MAX_PARAM_NAME);

    let mut update = vec![111u8];
    update.extend(std::iter::repeat_n(b'/', MAX_PATH));
    assert_eq!(update.len(), BEGIN_FIRMWARE_UPDATE_REQUEST_MAX);
    let given = receive_request(
        BEGIN_FIRMWARE_UPDATE_ID,
        BEGIN_FIRMWARE_UPDATE_SIGNATURE,
        &update,
    )
    .expect("update");
    assert_eq!(given, update);
    assert_eq!(
        decode_begin_firmware_update(&given)
            .expect("decode")
            .path
            .len(),
        MAX_PATH
    );
    const {
        assert!(NODE_REQUEST_MAX >= GETSET_REQUEST_MAX);
        assert!(NODE_REQUEST_MAX >= BEGIN_FIRMWARE_UPDATE_REQUEST_MAX);
    }
}
