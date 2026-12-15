// @relation(SPH-LIB-DEV-081, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use support::{feed, manual_scan_frame, wire, Rng};

// The helpers that build frames with their own sum, and a pseudo-random generator.
mod support;

/// Each constant frame equals the bytes of the example of the manual, section 3.1 to 3.4.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn constant_frames_equal_the_manual_examples() {
    assert_eq!(START_SCAN, [0xAA, 0x55, 0x60, 0x00, 0x5F], "section 3.1");
    assert_eq!(STOP_SCAN, [0xAA, 0x55, 0x61, 0x00, 0x60], "section 3.2");
    assert_eq!(DEVICE_INFO, [0xAA, 0x55, 0x62, 0x00, 0x61], "section 3.3");
    assert_eq!(SELF_TEST, [0xAA, 0x55, 0x63, 0x00, 0x62], "section 3.4");
}

/// The frame of the factory reset equals the example of section 3.9, which the start sequence never
/// sends. The example fixes the checksum rule for a command byte that the sequence does not use.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn factory_reset_frame_equals_the_manual_example() {
    let mut out = [0u8; OVERHEAD_LEN];
    let len = encode(Command::FactoryReset, &[], &mut out).expect("fits");
    assert_eq!(&out[..len], [0xAA, 0x55, 0x68, 0x00, 0x67]);
}

/// The frame that sets 1000 Hz has the code 4 and the checksum 0x68:
/// 0xAA + 0x55 + 0x64 + 0x01 + 0x04 = 0x168.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn frequency_frame_for_1000_hz() {
    assert_eq!(SET_FREQUENCY_1000_HZ, [0xAA, 0x55, 0x64, 0x01, 0x04, 0x68]);
    assert_eq!(OutputFrequency::Hz1000.code(), 4, "chart 4");
}

/// Each output frequency has the code of chart 4, and its frame ends with the checksum of the five
/// earlier bytes.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn frequency_codes_follow_chart_4() {
    for (frequency, code) in [
        (OutputFrequency::Hz10, 0),
        (OutputFrequency::Hz100, 1),
        (OutputFrequency::Hz200, 2),
        (OutputFrequency::Hz500, 3),
        (OutputFrequency::Hz1000, 4),
        (OutputFrequency::Hz1800, 5),
    ] {
        assert_eq!(frequency.code(), code);
        let frame = set_frequency_frame(frequency);
        assert_eq!(frame[4], code);
        assert_eq!(frame[5], checksum(&frame[..5]));
    }
    assert_eq!(OutputFrequency::ALL.len(), 6);
}

/// Each command has the byte of chart 1.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn command_codes_follow_chart_1() {
    for command in Command::ALL {
        let expected = match command {
            Command::StartScan => 0x60,
            Command::StopScan => 0x61,
            Command::DeviceInfo => 0x62,
            Command::SelfTest => 0x63,
            Command::SetFrequency => 0x64,
            Command::SetFilter => 0x65,
            Command::SetBaudRate => 0x66,
            Command::SetFormat => 0x67,
            Command::FactoryReset => 0x68,
        };
        assert_eq!(command.code(), expected);
    }
}

/// A command that sets a value carries 1 byte; each other command carries none.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn request_length_follows_the_manual() {
    for command in Command::ALL {
        let expected = match command {
            Command::SetFrequency
            | Command::SetFilter
            | Command::SetBaudRate
            | Command::SetFormat => 1,
            Command::StartScan
            | Command::StopScan
            | Command::DeviceInfo
            | Command::SelfTest
            | Command::FactoryReset => 0,
        };
        assert_eq!(command.request_len(), expected, "{command:?}");
    }
}

/// `encode` gives the constant frame of each command, and the frame of a command with data.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn encode_gives_the_constant_frames() {
    let mut out = [0u8; 8];
    for (command, data, expected) in [
        (Command::StartScan, &[][..], &START_SCAN[..]),
        (Command::StopScan, &[][..], &STOP_SCAN[..]),
        (Command::DeviceInfo, &[][..], &DEVICE_INFO[..]),
        (Command::SelfTest, &[][..], &SELF_TEST[..]),
        (
            Command::SetFrequency,
            &[OutputFrequency::Hz1000.code()][..],
            &SET_FREQUENCY_1000_HZ[..],
        ),
    ] {
        let len = encode(command, data, &mut out).expect("fits");
        assert_eq!(&out[..len], expected, "{command:?}");
    }
}

/// `encode` refuses a data length that the command does not carry, and leaves the buffer
/// unchanged.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn encode_refuses_a_wrong_data_length() {
    let mut out = [0x11u8; 8];
    assert_eq!(
        encode(Command::StopScan, &[0], &mut out),
        None,
        "data not carried"
    );
    assert_eq!(
        encode(Command::SetFrequency, &[], &mut out),
        None,
        "data missing"
    );
    assert_eq!(
        encode(Command::SetFrequency, &[1, 2], &mut out),
        None,
        "too much data"
    );
    assert_eq!(out, [0x11; 8]);
}

/// `encode` refuses a buffer that is one byte too short, and accepts one of the exact length.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn encode_refuses_a_short_buffer() {
    let mut exact = [0u8; OVERHEAD_LEN];
    assert_eq!(
        encode(Command::StopScan, &[], &mut exact),
        Some(OVERHEAD_LEN)
    );
    let mut short = [0x11u8; OVERHEAD_LEN - 1];
    assert_eq!(encode(Command::StopScan, &[], &mut short), None);
    assert_eq!(short, [0x11; OVERHEAD_LEN - 1], "unchanged");
    let mut exact_data = [0u8; OVERHEAD_LEN + 1];
    assert_eq!(
        encode(Command::SetFrequency, &[4], &mut exact_data),
        Some(OVERHEAD_LEN + 1)
    );
    let mut short_data = [0u8; OVERHEAD_LEN];
    assert_eq!(encode(Command::SetFrequency, &[4], &mut short_data), None);
    assert_eq!(
        encode(Command::StopScan, &[], &mut []),
        None,
        "empty buffer"
    );
}

/// The checksum is the low byte of the sum: it wraps, and the empty run gives 0.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn checksum_is_the_low_byte_of_the_sum() {
    assert_eq!(checksum(&[]), 0);
    assert_eq!(checksum(&[0xAA, 0x55, 0x60, 0x00]), 0x5F, "0x15F");
    assert_eq!(checksum(&[0xFF, 0x01]), 0x00, "0x100");
    assert_eq!(checksum(&[0xFF, 0xFF, 0xFF]), 0xFD, "0x2FD");
    // The scan frame of section 3.1: data 92 06 AB 0D.
    assert_eq!(
        checksum(&[0xAA, 0x55, 0x60, 0x04, 0x92, 0x06, 0xAB, 0x0D]),
        0xB3
    );
}

/// The scan frame of the manual and the stop echo decode to their command and payload.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn decodes_the_frames_of_the_manual() {
    let mut decoder = Decoder::new();
    assert_eq!(
        feed(&mut decoder, &manual_scan_frame()),
        [(0x60, vec![0x92, 0x06, 0xAB, 0x0D])],
        "section 3.1"
    );
    assert_eq!(
        feed(&mut decoder, &[0xAA, 0x55, 0x61, 0x00, 0x60]),
        [(0x61, vec![])],
        "section 3.2"
    );
    assert_eq!(decoder.refused(), Refused::default());
}

/// The frame is given at its last byte, and not before.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn gives_the_frame_at_the_checksum_byte() {
    let mut decoder = Decoder::new();
    let bytes = manual_scan_frame();
    let (last, earlier) = bytes.split_last().expect("not empty");
    for byte in earlier {
        assert!(decoder.push(*byte).is_none());
    }
    assert!(decoder.push(*last).is_some());
}

/// The longest payload, 34 bytes, is accepted. A length of 35 is refused at the length byte.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn payload_buffer_boundary() {
    let mut decoder = Decoder::new();
    let longest = vec![0x11; MAX_PAYLOAD_LEN];
    assert_eq!(MAX_PAYLOAD_LEN, 34);
    assert_eq!(
        feed(&mut decoder, &wire(0x63, &longest)),
        [(0x63, longest.clone())]
    );
    let mut too_long = wire(0x63, &[0x11; 35]);
    too_long.truncate(4);
    assert!(feed(&mut decoder, &too_long).is_empty());
    assert_eq!(decoder.refused().length, 1, "refused at the length byte");
    assert_eq!(
        feed(&mut decoder, &[0xAA, 0x55, 0x61, 0x00, 0x60]),
        [(0x61, vec![])],
        "the decoder looks for a header at once"
    );
}

/// For each value of the length byte, the decoder gives a frame when the length fits the buffer and
/// refuses it otherwise. It finds the next frame after each one.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn each_length_byte_is_accepted_or_refused() {
    for length in 0..=255u8 {
        let mut decoder = Decoder::new();
        let mut stream = vec![0xAA, 0x55, 0x60, length];
        stream.extend(std::iter::repeat_n(0x11, usize::from(length)));
        let sum = stream.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        stream.push(sum);
        let frames = feed(&mut decoder, &stream);
        if usize::from(length) <= MAX_PAYLOAD_LEN {
            assert_eq!(
                frames,
                [(0x60, vec![0x11; usize::from(length)])],
                "{length}"
            );
            assert_eq!(decoder.refused(), Refused::default(), "{length}");
        } else {
            assert!(frames.is_empty(), "length {length} gives no frame");
            assert_eq!(decoder.refused().length, 1, "length {length}");
        }
        assert_eq!(
            feed(&mut decoder, &manual_scan_frame()),
            [(0x60, vec![0x92, 0x06, 0xAB, 0x0D])],
            "the frame after length {length}"
        );
    }
}

/// A wrong checksum refuses the frame, and the next frame decodes. One byte of the checksum is
/// wrong in turn, and each bit of it.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn bad_checksum_is_refused_and_the_next_frame_decodes() {
    for bit in 0..8 {
        let mut decoder = Decoder::new();
        let mut bad = manual_scan_frame();
        *bad.last_mut().expect("not empty") ^= 1 << bit;
        assert!(feed(&mut decoder, &bad).is_empty(), "bit {bit}");
        assert_eq!(decoder.refused().checksum, 1, "bit {bit}");
        assert_eq!(
            feed(&mut decoder, &manual_scan_frame()),
            [(0x60, vec![0x92, 0x06, 0xAB, 0x0D])],
            "bit {bit}"
        );
    }
}

/// A corrupt payload byte gives a wrong checksum, so the decoder refuses the frame.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn corrupt_payload_is_refused() {
    let mut decoder = Decoder::new();
    let mut bad = manual_scan_frame();
    bad[4] ^= 0x01;
    assert!(feed(&mut decoder, &bad).is_empty());
    assert_eq!(decoder.refused().checksum, 1);
}

/// A byte that the stream lost moves the checksum position onto the header of the next frame. The
/// decoder refuses the damaged frame, reads that byte again, and gives the next frame.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn a_lost_byte_costs_one_frame() {
    let mut decoder = Decoder::new();
    let mut stream = manual_scan_frame();
    stream.remove(6);
    let next = wire(0x60, &[0x10, 0x00, 0x50, 0x01]);
    stream.extend_from_slice(&next);
    assert_eq!(
        feed(&mut decoder, &stream),
        [(0x60, vec![0x10, 0x00, 0x50, 0x01])]
    );
    assert_eq!(decoder.refused().checksum, 1);
}

/// The stream `AA AA 55` holds a header: the second `AA` starts it. A decoder that keeps
/// only one header byte loses this frame.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn double_aa_before_the_header() {
    let mut decoder = Decoder::new();
    let mut stream = vec![0xAA];
    stream.extend_from_slice(&manual_scan_frame());
    assert_eq!(
        feed(&mut decoder, &stream),
        [(0x60, vec![0x92, 0x06, 0xAB, 0x0D])]
    );
    let mut triple = vec![0xAA, 0xAA, 0xAA];
    triple.extend_from_slice(&manual_scan_frame());
    assert_eq!(feed(&mut decoder, &triple).len(), 1);
}

/// A header needs the two bytes one after the other: `AA`, other byte, `55` is not a header.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn header_bytes_must_be_adjacent() {
    let mut decoder = Decoder::new();
    assert!(feed(&mut decoder, &[0xAA, 0x00, 0x55, 0x61, 0x00, 0x60]).is_empty());
    assert!(feed(&mut decoder, &[0x55, 0x55, 0x61, 0x00, 0x60]).is_empty());
    assert_eq!(decoder.refused(), Refused::default());
    assert_eq!(feed(&mut decoder, &manual_scan_frame()).len(), 1);
}

/// The payload bytes `AA 55` do not start a header: the length byte says where the frame ends.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn header_bytes_inside_a_payload() {
    let mut decoder = Decoder::new();
    let payload = [0xAA, 0x55, 0x61, 0x00, 0x60, 0xAA, 0x55];
    assert_eq!(
        feed(&mut decoder, &wire(0x62, &payload)),
        [(0x62, payload.to_vec())]
    );
}

/// A refused length reads its command byte and its length byte again, because each can start a
/// header: here the header of a frame follows a header.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn refused_length_reads_the_command_and_length_again() {
    let mut decoder = Decoder::new();
    // The length byte `AA` starts the next header.
    let stream = [0xAA, 0x55, 0x61, 0xAA, 0x55, 0x61, 0x00, 0x60];
    assert_eq!(feed(&mut decoder, &stream), [(0x61, vec![])]);
    assert_eq!(decoder.refused().length, 1);
    // The command byte `AA` and the length byte `55` are a header.
    let mut decoder = Decoder::new();
    let stream = [0xAA, 0x55, 0xAA, 0x55, 0x61, 0x00, 0x60];
    assert_eq!(feed(&mut decoder, &stream), [(0x61, vec![])]);
    assert_eq!(decoder.refused().length, 1);
}

/// The frames of a long stream with noise between them, with no `AA` byte in the noise, are each
/// decoded, in order, whatever their payload holds.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn finds_each_frame_in_a_noisy_stream() {
    let mut rng = Rng::new(0x5D15_0001);
    let mut decoder = Decoder::new();
    let mut stream = Vec::new();
    let mut expected = Vec::new();
    for _ in 0..2000 {
        for _ in 0..rng.below(11) {
            let byte = rng.next_byte();
            stream.push(if byte == 0xAA { 0x55 } else { byte });
        }
        let command = rng.next_byte();
        let payload: Vec<u8> = (0..rng.below(MAX_PAYLOAD_LEN + 1))
            .map(|_| rng.next_byte())
            .collect();
        stream.extend_from_slice(&wire(command, &payload));
        expected.push((command, payload));
    }
    assert_eq!(feed(&mut decoder, &stream), expected);
    assert_eq!(decoder.refused(), Refused::default());
}

/// A million pseudo-random bytes, drawn mostly from the bytes that matter to the decoder, give no
/// panic. Each frame that the decoder gives is exactly the last bytes of the stream, so the decoder
/// never invents a frame.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn a_million_random_bytes_give_no_panic_and_no_invented_frame() {
    const SPECIAL: [u8; 10] = [0xAA, 0x55, 0x60, 0x61, 0x04, 0x00, 0x14, 0x22, 0x23, 0xFF];
    let mut rng = Rng::new(0x5D15_0002);
    let mut decoder = Decoder::new();
    let mut history: Vec<u8> = Vec::with_capacity(64);
    let mut frames = 0u32;
    for _ in 0..1_000_000 {
        let byte = if rng.below(4) == 0 {
            rng.next_byte()
        } else {
            SPECIAL[rng.below(SPECIAL.len())]
        };
        history.push(byte);
        if history.len() > 64 {
            history.remove(0);
        }
        if let Some(frame) = decoder.push(byte) {
            let expected = wire(frame.command, frame.payload);
            assert!(history.ends_with(&expected), "frame {expected:02X?}");
            assert!(frame.payload.len() <= MAX_PAYLOAD_LEN);
            frames += 1;
        }
    }
    assert!(frames > 0, "the stream holds some frames");
    assert!(decoder.refused().length > 0 && decoder.refused().checksum > 0);
}

/// A million bytes of fully random data give no panic.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn a_million_uniform_random_bytes_give_no_panic() {
    let mut rng = Rng::new(0x5D15_0003);
    let mut decoder = Decoder::new();
    for _ in 0..1_000_000 {
        let _ = decoder.push(rng.next_byte());
    }
}

/// Each byte value, after each state, gives no panic and leaves the decoder able to decode.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn each_byte_in_each_state_leaves_the_decoder_usable() {
    let prefixes: [&[u8]; 6] = [
        &[],
        &[0xAA],
        &[0xAA, 0x55],
        &[0xAA, 0x55, 0x60],
        &[0xAA, 0x55, 0x60, 0x04],
        &[0xAA, 0x55, 0x60, 0x04, 0x01, 0x02, 0x03, 0x04],
    ];
    for prefix in prefixes {
        for byte in 0..=255u8 {
            let mut decoder = Decoder::new();
            let _ = feed(&mut decoder, prefix);
            let _ = decoder.push(byte);
            // The garbage cannot swallow more than one frame of 39 bytes.
            let garbage = [0x00; 40];
            let _ = feed(&mut decoder, &garbage);
            assert_eq!(
                feed(&mut decoder, &manual_scan_frame()),
                [(0x60, vec![0x92, 0x06, 0xAB, 0x0D])],
                "prefix {prefix:02X?} byte {byte:02X}"
            );
        }
    }
}

/// The distance of the example of the manual, read through the decoder: the data `92 06 AB 0D`
/// gives 0x0692 = 1682 mm, intensity 171 and disturb 13.
///
/// @relation(SPH-LIB-DEV-084, scope=function, role=Verifies)
#[test]
fn distance_of_the_manual_example() {
    let mut decoder = Decoder::new();
    let mut distance = None;
    for byte in manual_scan_frame() {
        if let Some(frame) = decoder.push(byte) {
            distance = Some(ScanSample::from_frame(frame));
        }
    }
    assert_eq!(
        distance,
        Some(Ok(ScanSample {
            distance_mm: 1682,
            intensity: 171,
            disturb: 13,
        }))
    );
}

/// The distance is the little-endian value of the first two bytes, and the intensity and the
/// disturb value are the third and the fourth byte, each at its own place.
///
/// @relation(SPH-LIB-DEV-084, scope=function, role=Verifies)
#[test]
fn distance_is_little_endian_and_fields_do_not_swap() {
    for (payload, distance_mm) in [
        ([0x00, 0x00, 1, 2], 0),
        ([0x01, 0x00, 1, 2], 1),
        ([0x00, 0x01, 1, 2], 256),
        ([0xFF, 0xFF, 1, 2], 65535),
        ([0x34, 0x12, 1, 2], 0x1234),
    ] {
        let frame = Frame {
            command: 0x60,
            payload: &payload,
        };
        assert_eq!(
            ScanSample::from_frame(frame),
            Ok(ScanSample {
                distance_mm,
                intensity: 1,
                disturb: 2,
            })
        );
    }
}

/// A distance comes only from the command 0x60 with a payload of 4 bytes: of each command byte and
/// each payload length up to the buffer, exactly one pair gives a distance.
///
/// @relation(SPH-LIB-DEV-082, SPH-LIB-DEV-084, scope=function, role=Verifies)
#[test]
fn distance_only_from_command_0x60_with_length_4() {
    let payload = [0x11; MAX_PAYLOAD_LEN];
    for command in 0..=255u8 {
        for length in 0..=MAX_PAYLOAD_LEN {
            let result = ScanSample::from_frame(Frame {
                command,
                payload: &payload[..length],
            });
            if command != 0x60 {
                assert_eq!(result, Err(FrameError::WrongCommand), "{command:02X}");
            } else if length != 4 {
                assert_eq!(result, Err(FrameError::WrongLength), "length {length}");
            } else {
                assert!(result.is_ok());
            }
        }
    }
}

/// The reply to each command other than the scan gives no distance, even with 4 payload bytes. The
/// echo of the frequency command has 1 byte, so it is no distance by its length as well.
///
/// @relation(SPH-LIB-DEV-082, SPH-LIB-DEV-084, scope=function, role=Verifies)
#[test]
fn replies_to_the_other_commands_are_no_distance() {
    let mut decoder = Decoder::new();
    let mut results = Vec::new();
    for bytes in [
        wire(0x61, &[]),
        wire(0x62, &[0x11; 4]),
        wire(0x64, &[0x04]),
        wire(0x67, &[0x11; 4]),
    ] {
        for byte in bytes {
            if let Some(frame) = decoder.push(byte) {
                results.push(ScanSample::from_frame(frame));
            }
        }
    }
    assert_eq!(results.len(), 4);
    assert!(results.iter().all(Result::is_err));
}

fn info_payload() -> [u8; DEVICE_INFO_PAYLOAD_LEN] {
    let mut payload = [0u8; DEVICE_INFO_PAYLOAD_LEN];
    payload[0] = 160;
    payload[1] = 0x11;
    payload[2] = 0x22;
    payload[3] = 0x33;
    for (offset, byte) in payload[4..].iter_mut().enumerate() {
        *byte = 0x40 + u8::try_from(offset).expect("fits");
    }
    payload
}

/// The device information has the model at byte 0, the three version bytes as they are, and the
/// serial number at bytes 4 to 19.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn device_info_layout() {
    let payload = info_payload();
    let info = DeviceInfo::from_frame(Frame {
        command: 0x62,
        payload: &payload,
    })
    .expect("20 bytes");
    assert_eq!(info.model, 160);
    assert!(info.is_sdm15());
    assert_eq!(info.version_bytes, [0x11, 0x22, 0x33]);
    let expected: Vec<u8> = (0x40..0x50).collect();
    assert_eq!(info.serial.as_slice(), expected.as_slice());
}

/// The device information needs the command 0x62 and exactly 20 bytes.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn device_info_needs_command_and_length() {
    let payload = [0x11; MAX_PAYLOAD_LEN];
    for length in 0..=MAX_PAYLOAD_LEN {
        let result = DeviceInfo::from_frame(Frame {
            command: 0x62,
            payload: &payload[..length],
        });
        if length == DEVICE_INFO_PAYLOAD_LEN {
            assert!(result.is_ok());
        } else {
            assert_eq!(result, Err(FrameError::WrongLength), "length {length}");
        }
    }
    for command in 0..=255u8 {
        let result = DeviceInfo::from_frame(Frame {
            command,
            payload: &payload[..DEVICE_INFO_PAYLOAD_LEN],
        });
        assert_eq!(result.is_ok(), command == 0x62, "{command:02X}");
    }
}

/// A model other than 160 is not the SDM15, including the neighbours of 160.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn only_model_160_is_an_sdm15() {
    let mut payload = info_payload();
    for model in 0..=255u8 {
        payload[0] = model;
        let info = DeviceInfo::from_frame(Frame {
            command: 0x62,
            payload: &payload,
        })
        .expect("20 bytes");
        assert_eq!(info.is_sdm15(), model == 160, "model {model}");
    }
}

fn self_test_payload(result: u8) -> [u8; SELF_TEST_PAYLOAD_LEN] {
    let mut payload = [0u8; SELF_TEST_PAYLOAD_LEN];
    payload[0] = result;
    payload[1] = 0x07;
    for (offset, byte) in payload[2..].iter_mut().enumerate() {
        *byte = 0x80 + u8::try_from(offset).expect("fits");
    }
    payload
}

/// The self-test result has the result at byte 0, the error code at byte 1 and 32 bytes of data.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn self_test_layout() {
    let payload = self_test_payload(1);
    let result = SelfTest::from_frame(Frame {
        command: 0x63,
        payload: &payload,
    })
    .expect("34 bytes");
    assert_eq!(result.result, 1);
    assert_eq!(result.error_code, 0x07);
    let expected: Vec<u8> = (0x80..0xA0).collect();
    assert_eq!(result.data.as_slice(), expected.as_slice());
}

/// Only the result 1 is a pass. The result 0 and each other value is not.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn only_result_1_is_a_pass() {
    for result in 0..=255u8 {
        let payload = self_test_payload(result);
        let self_test = SelfTest::from_frame(Frame {
            command: 0x63,
            payload: &payload,
        })
        .expect("34 bytes");
        assert_eq!(self_test.passed(), result == 1, "result {result}");
    }
}

/// The self-test result needs the command 0x63 and exactly 34 bytes.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn self_test_needs_command_and_length() {
    let payload = [0x01; MAX_PAYLOAD_LEN];
    for length in 0..=MAX_PAYLOAD_LEN {
        let result = SelfTest::from_frame(Frame {
            command: 0x63,
            payload: &payload[..length],
        });
        if length == SELF_TEST_PAYLOAD_LEN {
            assert!(result.is_ok());
        } else {
            assert_eq!(result, Err(FrameError::WrongLength), "length {length}");
        }
    }
    for command in 0..=255u8 {
        let result = SelfTest::from_frame(Frame {
            command,
            payload: &payload,
        });
        assert_eq!(result.is_ok(), command == 0x63, "{command:02X}");
    }
}

/// The lengths of the messages are the lengths of the manual: the scan frame has 4 bytes, the
/// device information 0x14 and the self-test 0x22.
///
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[test]
fn lengths_follow_the_manual() {
    assert_eq!(DISTANCE_PAYLOAD_LEN, 0x04);
    assert_eq!(DEVICE_INFO_PAYLOAD_LEN, 0x14);
    assert_eq!(SELF_TEST_PAYLOAD_LEN, 0x22);
    assert_eq!(
        DEVICE_INFO_PAYLOAD_LEN,
        1 + VERSION_LEN + SERIAL_LEN,
        "model, versions, serial number"
    );
    assert_eq!(SELF_TEST_PAYLOAD_LEN, 1 + 1 + SELF_TEST_DATA_LEN);
    assert_eq!(MAX_PAYLOAD_LEN, SELF_TEST_PAYLOAD_LEN, "the longest reply");
}

/// A frame as a test gives it: the command and the payload.
type Reply<'a> = (u8, &'a [u8]);

/// A function that brings a sequence to one of its waits.
type Maker = fn() -> StartSequence;

const STOP_ECHO: Reply<'static> = (0x61, &[]);
const SCAN_FRAME: Reply<'static> = (0x60, &[0x92, 0x06, 0xAB, 0x0D]);
const FREQUENCY_ECHO: Reply<'static> = (0x64, &[0x04]);

fn reply_info_payload(model: u8) -> [u8; 20] {
    let mut payload = [0x11; 20];
    payload[0] = model;
    payload
}

fn reply_self_test_payload(result: u8, error_code: u8) -> [u8; 34] {
    let mut payload = [0x22; 34];
    payload[0] = result;
    payload[1] = error_code;
    payload
}

/// One call of the sequence with an optional frame at a time.
fn step(sequence: &mut StartSequence, reply: Option<Reply<'_>>, now_ms: u64) -> Output {
    let frame = reply.map(|(command, payload)| Frame { command, payload });
    sequence.update(frame, now_ms)
}

/// A sequence that has sent the stop command at time 0 and got the echo at time 1.
fn after_stop_echo() -> StartSequence {
    let mut sequence = StartSequence::new();
    assert_eq!(step(&mut sequence, None, 0), Output::Send(&STOP_SCAN));
    assert_eq!(step(&mut sequence, Some(STOP_ECHO), 1), Output::Wait);
    sequence
}

/// A sequence that has sent the device information command at time 11.
fn after_device_info_sent() -> StartSequence {
    let mut sequence = after_stop_echo();
    assert_eq!(
        step(&mut sequence, None, 1 + STOP_SETTLE_MS),
        Output::Send(&DEVICE_INFO)
    );
    sequence
}

/// A sequence that has sent the self-test command at time 12.
fn after_self_test_sent() -> StartSequence {
    let mut sequence = after_device_info_sent();
    let payload = reply_info_payload(160);
    assert_eq!(
        step(&mut sequence, Some((0x62, &payload)), 12),
        Output::Send(&SELF_TEST)
    );
    sequence
}

/// A sequence that has sent the frequency command at time 13.
fn after_frequency_sent() -> StartSequence {
    let mut sequence = after_self_test_sent();
    let payload = reply_self_test_payload(1, 0);
    assert_eq!(
        step(&mut sequence, Some((0x63, &payload)), 13),
        Output::Send(&SET_FREQUENCY_1000_HZ)
    );
    sequence
}

/// A sequence that has sent the start command at time 14.
fn after_start_sent() -> StartSequence {
    let mut sequence = after_frequency_sent();
    assert_eq!(
        step(&mut sequence, Some(FREQUENCY_ECHO), 14),
        Output::Send(&START_SCAN)
    );
    sequence
}

/// The sequence sends the five commands in the order of the manual, each after the reply to the
/// one before, and ends in "scanning" with the first distance.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn full_sequence_sends_the_commands_in_order() {
    let mut sequence = StartSequence::new();
    let info = reply_info_payload(160);
    let test = reply_self_test_payload(1, 0);
    let script: [(Option<Reply<'_>>, u64, Output); 8] = [
        (None, 0, Output::Send(&STOP_SCAN)),
        (Some(STOP_ECHO), 2, Output::Wait),
        (None, 2 + STOP_SETTLE_MS, Output::Send(&DEVICE_INFO)),
        (Some((0x62, &info)), 13, Output::Send(&SELF_TEST)),
        (
            Some((0x63, &test)),
            40,
            Output::Send(&SET_FREQUENCY_1000_HZ),
        ),
        (Some(FREQUENCY_ECHO), 41, Output::Send(&START_SCAN)),
        (
            Some(SCAN_FRAME),
            45,
            Output::Sample(ScanSample {
                distance_mm: 1682,
                intensity: 171,
                disturb: 13,
            }),
        ),
        (None, 46, Output::Wait),
    ];
    for (index, (reply, now_ms, expected)) in script.into_iter().enumerate() {
        assert_eq!(step(&mut sequence, reply, now_ms), expected, "step {index}");
    }
    assert!(sequence.is_scanning());
}

/// A frame that arrives with the first call is older than the stop command. The sequence ignores
/// it, and sends the stop command, whatever the frame is.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn first_call_ignores_a_stale_frame_and_sends_stop() {
    for stale in [SCAN_FRAME, STOP_ECHO, FREQUENCY_ECHO] {
        let mut sequence = StartSequence::new();
        assert_eq!(
            step(&mut sequence, Some(stale), 7),
            Output::Send(&STOP_SCAN)
        );
        assert!(!sequence.is_scanning());
    }
}

/// The bytes that the sequence sends are the frames of the manual, and the frequency frame carries
/// the code 4 for 1000 Hz.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn sent_bytes_are_the_manual_frames() {
    let mut sequence = StartSequence::new();
    let Output::Send(stop) = step(&mut sequence, None, 0) else {
        panic!("the stop command");
    };
    assert_eq!(stop, [0xAA, 0x55, 0x61, 0x00, 0x60]);
    let sequence = after_frequency_sent();
    assert!(!sequence.is_scanning());
    assert_eq!(SET_FREQUENCY_1000_HZ[4], 4, "code of 1000 Hz");
}

/// An idle part gives no stop echo that the sequence can count on, so the sequence goes on when no
/// frame arrived for 200 ms. The boundary: 199 ms waits, 200 ms goes on.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn idle_part_goes_on_after_the_quiet_time() {
    let mut sequence = StartSequence::new();
    assert_eq!(step(&mut sequence, None, 1000), Output::Send(&STOP_SCAN));
    assert_eq!(
        step(&mut sequence, None, 1000 + STOP_QUIET_MS - 1),
        Output::Wait
    );
    assert_eq!(
        step(&mut sequence, None, 1000 + STOP_QUIET_MS),
        Output::Send(&DEVICE_INFO)
    );
    assert_eq!(STOP_QUIET_MS, 200);
}

/// The stop echo ends the wait and starts the settle time: 9 ms waits, 10 ms goes on.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn stop_echo_then_settle_time() {
    let mut sequence = StartSequence::new();
    assert_eq!(step(&mut sequence, None, 50), Output::Send(&STOP_SCAN));
    assert_eq!(step(&mut sequence, Some(STOP_ECHO), 60), Output::Wait);
    assert_eq!(
        step(&mut sequence, None, 60 + STOP_SETTLE_MS - 1),
        Output::Wait
    );
    assert_eq!(
        step(&mut sequence, None, 60 + STOP_SETTLE_MS),
        Output::Send(&DEVICE_INFO)
    );
    assert_eq!(STOP_SETTLE_MS, 10);
}

/// A part in scan mode sends scan frames after the stop command until it handles it. The sequence
/// sends no other command while the frames arrive, and goes on after the echo.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn scan_frames_after_stop_hold_the_sequence_until_the_echo() {
    let mut sequence = StartSequence::new();
    assert_eq!(step(&mut sequence, None, 0), Output::Send(&STOP_SCAN));
    for now_ms in 1..1000 {
        assert_eq!(step(&mut sequence, Some(SCAN_FRAME), now_ms), Output::Wait);
        assert_eq!(
            step(&mut sequence, None, now_ms),
            Output::Wait,
            "tick {now_ms}"
        );
    }
    assert_eq!(step(&mut sequence, Some(STOP_ECHO), 1000), Output::Wait);
    assert_eq!(
        step(&mut sequence, None, 1000 + STOP_SETTLE_MS),
        Output::Send(&DEVICE_INFO)
    );
}

/// The stop echo can be lost among the scan frames. The sequence then goes on after the quiet time
/// that follows the last scan frame, and not before.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn lost_echo_among_scan_frames() {
    let mut sequence = StartSequence::new();
    assert_eq!(step(&mut sequence, None, 0), Output::Send(&STOP_SCAN));
    assert_eq!(step(&mut sequence, Some(SCAN_FRAME), 30), Output::Wait);
    assert_eq!(
        step(&mut sequence, None, 30 + STOP_QUIET_MS - 1),
        Output::Wait
    );
    assert_eq!(
        step(&mut sequence, None, 30 + STOP_QUIET_MS),
        Output::Send(&DEVICE_INFO)
    );
}

/// A part that still sends scan frames 4 s after the stop command ignores it: the sequence fails.
/// The boundary: a frame just before the bound is waited for, a frame at the bound fails.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn part_that_ignores_the_stop_command() {
    let mut sequence = StartSequence::new();
    assert_eq!(step(&mut sequence, None, 0), Output::Send(&STOP_SCAN));
    for now_ms in (0..STOP_BOUND_MS).step_by(100) {
        assert_eq!(step(&mut sequence, Some(SCAN_FRAME), now_ms), Output::Wait);
    }
    assert_eq!(
        step(&mut sequence, Some(SCAN_FRAME), STOP_BOUND_MS - 1),
        Output::Wait
    );
    assert_eq!(
        step(&mut sequence, Some(SCAN_FRAME), STOP_BOUND_MS),
        Output::Failed(StartError::StopIgnored)
    );
    assert_eq!(STOP_BOUND_MS, 4000);
}

/// A part that sends a frame each 150 ms cannot hold the sequence for ever: a tick at the bound
/// with no frame waits for the quiet time, and the next frame, at or after the bound, fails.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn the_stop_bound_holds_for_a_part_that_keeps_sending() {
    let mut sequence = StartSequence::new();
    assert_eq!(step(&mut sequence, None, 0), Output::Send(&STOP_SCAN));
    let mut now_ms = 0;
    while now_ms + 150 < STOP_BOUND_MS {
        now_ms += 150;
        assert_eq!(step(&mut sequence, Some(SCAN_FRAME), now_ms), Output::Wait);
    }
    assert_eq!(step(&mut sequence, None, STOP_BOUND_MS), Output::Wait);
    assert_eq!(
        step(&mut sequence, Some(SCAN_FRAME), now_ms + 150),
        Output::Failed(StartError::StopIgnored)
    );
}

/// A frame in the 10 ms after the stop echo is dropped, as the manufacturer SDK flushes the serial
/// port after its wait. The settle time does not restart, and the sequence goes on at its end.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn frame_after_the_stop_echo_is_dropped() {
    let mut sequence = after_stop_echo();
    assert_eq!(step(&mut sequence, Some(SCAN_FRAME), 3), Output::Wait);
    assert_eq!(step(&mut sequence, Some(STOP_ECHO), 5), Output::Wait);
    assert_eq!(
        step(&mut sequence, None, STOP_SETTLE_MS),
        Output::Wait,
        "one ms before the end of the settle time"
    );
    assert_eq!(
        step(&mut sequence, None, 1 + STOP_SETTLE_MS),
        Output::Send(&DEVICE_INFO)
    );
}

/// A model other than 160 stops the sequence before the self-test, for each value of the model
/// byte. The sequence sends no self-test frame.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn wrong_model_stops_the_sequence() {
    for model in (0..=255u8).filter(|model| *model != 160) {
        let mut sequence = after_device_info_sent();
        let payload = reply_info_payload(model);
        assert_eq!(
            step(&mut sequence, Some((0x62, &payload)), 12),
            Output::Failed(StartError::WrongModel(model)),
            "model {model}"
        );
        assert_eq!(
            step(&mut sequence, None, 13),
            Output::Failed(StartError::WrongModel(model)),
            "nothing is sent after the failure"
        );
    }
}

/// A self-test result other than 1 stops the sequence before the frequency is set, for each value
/// of the result byte, with the error code of the part.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn failed_self_test_stops_the_sequence() {
    for result in (0..=255u8).filter(|result| *result != 1) {
        let mut sequence = after_self_test_sent();
        let payload = reply_self_test_payload(result, 9);
        assert_eq!(
            step(&mut sequence, Some((0x63, &payload)), 13),
            Output::Failed(StartError::SelfTestFailed {
                result,
                error_code: 9
            }),
            "result {result}"
        );
    }
}

/// The part must echo the frequency command with the code of 1000 Hz. Each other code stops the
/// sequence before the scan starts, and so does a frequency echo with no data.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn frequency_echo_must_be_1000_hz() {
    for code in (0..=255u8).filter(|code| *code != 4) {
        let mut sequence = after_frequency_sent();
        assert_eq!(
            step(&mut sequence, Some((0x64, &[code])), 14),
            Output::Failed(StartError::BadReply(Stage::SetFrequency)),
            "code {code}"
        );
    }
    let mut sequence = after_frequency_sent();
    assert_eq!(
        step(&mut sequence, Some((0x64, &[])), 14),
        Output::Failed(StartError::BadReply(Stage::SetFrequency))
    );
    let mut sequence = after_frequency_sent();
    assert_eq!(
        step(&mut sequence, Some((0x64, &[4, 4])), 14),
        Output::Failed(StartError::BadReply(Stage::SetFrequency))
    );
}

/// A frame of another command, while the sequence waits for a reply, is a failure of that stage.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn unexpected_command_fails_the_stage() {
    let payload = [0x11; MAX_PAYLOAD_LEN];
    let cases: [(Maker, Stage, u8); 4] = [
        (after_device_info_sent, Stage::DeviceInfo, 0x62),
        (after_self_test_sent, Stage::SelfTest, 0x63),
        (after_frequency_sent, Stage::SetFrequency, 0x64),
        (after_start_sent, Stage::StartScan, 0x60),
    ];
    for (make, stage, expected) in cases {
        for command in (0..=255u8).filter(|command| *command != expected) {
            let mut sequence = make();
            assert_eq!(
                step(&mut sequence, Some((command, &payload[..4])), 20),
                Output::Failed(StartError::UnexpectedFrame(stage)),
                "{stage:?} command {command:02X}"
            );
        }
    }
}

/// A reply of the right command and a wrong length is a bad reply of that stage, for each length.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn wrong_length_fails_the_stage() {
    let payload = [0x01; MAX_PAYLOAD_LEN];
    let cases: [(Maker, Stage, u8, usize); 3] = [
        (after_device_info_sent, Stage::DeviceInfo, 0x62, 20),
        (after_self_test_sent, Stage::SelfTest, 0x63, 34),
        (after_start_sent, Stage::StartScan, 0x60, 4),
    ];
    for (make, stage, command, length) in cases {
        for given in (0..=MAX_PAYLOAD_LEN).filter(|given| *given != length) {
            let mut sequence = make();
            assert_eq!(
                step(&mut sequence, Some((command, &payload[..given])), 20),
                Output::Failed(StartError::BadReply(stage)),
                "{stage:?} length {given}"
            );
        }
    }
}

/// Each wait ends in a failure of its stage at the bound: one ms before, the sequence waits.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn each_wait_has_a_bound() {
    let cases: [(Maker, Stage, u64); 4] = [
        (after_device_info_sent, Stage::DeviceInfo, 11),
        (after_self_test_sent, Stage::SelfTest, 12),
        (after_frequency_sent, Stage::SetFrequency, 13),
        (after_start_sent, Stage::StartScan, 14),
    ];
    for (make, stage, sent_ms) in cases {
        let mut sequence = make();
        assert_eq!(
            step(&mut sequence, None, sent_ms + REPLY_BOUND_MS - 1),
            Output::Wait,
            "{stage:?}"
        );
        assert_eq!(
            step(&mut sequence, None, sent_ms + REPLY_BOUND_MS),
            Output::Failed(StartError::NoReply(stage)),
            "{stage:?}"
        );
    }
    assert_eq!(REPLY_BOUND_MS, 4000);
}

/// A failure is final: a valid reply after it gives the failure again, and sends nothing.
///
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[test]
fn a_failure_is_final() {
    let mut sequence = after_device_info_sent();
    let failure = Output::Failed(StartError::NoReply(Stage::DeviceInfo));
    assert_eq!(step(&mut sequence, None, 11 + REPLY_BOUND_MS), failure);
    let payload = reply_info_payload(160);
    assert_eq!(
        step(
            &mut sequence,
            Some((0x62, &payload)),
            11 + REPLY_BOUND_MS + 1
        ),
        failure
    );
    assert!(!sequence.is_scanning());
}

/// While the part scans, each scan frame gives a sample and each other frame gives nothing. The
/// sequence has no time-out in this state.
///
/// @relation(SPH-LIB-DEV-083, SPH-LIB-DEV-084, scope=function, role=Verifies)
#[test]
fn scanning_gives_a_sample_for_each_scan_frame() {
    let mut sequence = after_start_sent();
    assert!(!sequence.is_scanning());
    assert!(matches!(
        step(&mut sequence, Some(SCAN_FRAME), 15),
        Output::Sample(_)
    ));
    assert!(sequence.is_scanning());
    for now_ms in [16, 17, 1_000_000] {
        assert_eq!(step(&mut sequence, None, now_ms), Output::Wait);
    }
    assert_eq!(step(&mut sequence, Some(STOP_ECHO), 18), Output::Wait);
    assert_eq!(
        step(&mut sequence, Some((0x60, &[1, 2, 3])), 19),
        Output::Wait,
        "a scan frame of a wrong length is no sample"
    );
    assert_eq!(
        step(&mut sequence, Some((0x60, &[0x34, 0x12, 5, 6])), 20),
        Output::Sample(ScanSample {
            distance_mm: 0x1234,
            intensity: 5,
            disturb: 6
        })
    );
}

/// Each stage is named by the error of a wait, except the stop step, whose wait ends in
/// `StopIgnored`. The exhaustive `match` fails to compile when a stage is added without a test.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn each_stage_has_a_bound_or_its_own_error() {
    for stage in Stage::ALL {
        let (make, sent_ms): (Maker, u64) = match stage {
            Stage::Stop => {
                let mut sequence = StartSequence::new();
                step(&mut sequence, None, 0);
                assert_eq!(
                    step(&mut sequence, Some(SCAN_FRAME), STOP_BOUND_MS),
                    Output::Failed(StartError::StopIgnored)
                );
                continue;
            }
            Stage::DeviceInfo => (after_device_info_sent, 11),
            Stage::SelfTest => (after_self_test_sent, 12),
            Stage::SetFrequency => (after_frequency_sent, 13),
            Stage::StartScan => (after_start_sent, 14),
        };
        let mut sequence = make();
        assert_eq!(
            step(&mut sequence, None, sent_ms + REPLY_BOUND_MS),
            Output::Failed(StartError::NoReply(stage))
        );
    }
}

/// A distance inside 50 mm to 15000 mm converts to metres, and a distance outside it, 0 included,
/// is out of range. The boundaries: 49, 50, 15000 and 15001 mm.
/// @relation(SPH-LIB-DEV-084, scope=function, role=Verifies)
#[test]
fn distance_converts_to_metres_inside_the_ranging_distance_only() {
    for (distance_mm, metres) in [(50u16, 0.05f32), (1682, 1.682), (15_000, 15.0)] {
        let sample = ScanSample {
            distance_mm,
            intensity: 1,
            disturb: 2,
        };
        let distance = sample.distance().expect("inside the ranging distance");
        assert!(
            (distance.distance_meters - metres).abs() <= 1.0e-6,
            "{distance_mm} mm"
        );
    }
    for distance_mm in [0u16, 49, 15_001, u16::MAX] {
        let sample = ScanSample {
            distance_mm,
            intensity: 1,
            disturb: 2,
        };
        assert_eq!(
            sample.distance(),
            Err(RangeError { distance_mm }),
            "{distance_mm} mm"
        );
    }
}

/// A part that stopped near the bound is quiet, not one that ignores the stop command: the quiet
/// time decides before the bound when no frame arrives. A late first tick after the stop command
/// also goes on.
///
/// @relation(SPH-LIB-DEV-085, scope=function, role=Verifies)
#[test]
fn a_quiet_part_never_fails_with_stop_ignored() {
    let mut sequence = StartSequence::new();
    assert_eq!(step(&mut sequence, None, 0), Output::Send(&STOP_SCAN));
    assert_eq!(step(&mut sequence, Some(SCAN_FRAME), 3850), Output::Wait);
    assert_eq!(
        step(&mut sequence, None, 3850 + STOP_QUIET_MS + 10),
        Output::Send(&DEVICE_INFO)
    );
    let mut late = StartSequence::new();
    assert_eq!(step(&mut late, None, 0), Output::Send(&STOP_SCAN));
    assert_eq!(
        step(&mut late, None, STOP_BOUND_MS + 1000),
        Output::Send(&DEVICE_INFO)
    );
}
