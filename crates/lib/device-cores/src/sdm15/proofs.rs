// @relation(SPH-LIB-DEV-082, SPH-LIB-DEV-083, SPH-LIB-DEV-084, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the decoder takes one byte at a time, so a proof gives it
// each possible byte in each state that holds its invariant, and the messages take a frame of at
// most 34 bytes.
use super::*;

/// The invariant of the decoder between two bytes: the length of a frame fits the buffer, and in a
/// frame body the position is at most the position of the checksum byte.
fn decoder_invariant(decoder: &Decoder) -> bool {
    if decoder.length > MAX_PAYLOAD_LEN {
        return false;
    }
    let checksum_position = POSITION_PAYLOAD + decoder.length;
    decoder.state != DecoderState::Body || decoder.position <= checksum_position
}

/// A decoder in any state that holds the invariant, with any content of its buffer, takes one byte
/// of any value with no panic, holds the invariant after it, and gives only a frame with a payload
/// of at most 34 bytes. The new decoder holds the invariant, so by induction this holds for each
/// stream of bytes, at each length of payload up to 34 bytes.
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[kani::proof]
fn sdm15_decoder_push_keeps_its_invariant() {
    assert!(decoder_invariant(&Decoder::new()));
    let mut decoder = Decoder {
        state: kani::any(),
        position: kani::any(),
        command: kani::any(),
        length: kani::any(),
        sum: kani::any(),
        payload: kani::any(),
        refused: Refused {
            length: kani::any(),
            checksum: kani::any(),
        },
    };
    kani::assume(decoder_invariant(&decoder));
    let returned = decoder.push(kani::any()).map(|frame| frame.payload.len());
    if let Some(len) = returned {
        assert!(len <= MAX_PAYLOAD_LEN);
    }
    assert!(decoder_invariant(&decoder));
}

/// The decoder never gives a frame whose length byte is above the buffer: a header and any length
/// byte above 34 give no frame and count one refused length.
/// @relation(SPH-LIB-DEV-082, scope=function, role=Verifies)
#[kani::proof]
fn sdm15_decoder_refuses_a_long_length() {
    let mut decoder = Decoder::new();
    let command: u8 = kani::any();
    let length: u8 = kani::any();
    kani::assume(usize::from(length) > MAX_PAYLOAD_LEN);
    assert!(decoder.push(HEADER_FIRST).is_none());
    assert!(decoder.push(HEADER_SECOND).is_none());
    assert!(decoder.push(command).is_none());
    assert!(decoder.push(length).is_none());
    assert_eq!(decoder.refused().length, 1);
}

/// A scan sample comes only from the command 0x60 with four payload bytes, for any frame of up to
/// 34 bytes.
/// @relation(SPH-LIB-DEV-084, scope=function, role=Verifies)
#[kani::proof]
fn sdm15_scan_sample_only_from_its_frame() {
    let payload: [u8; MAX_PAYLOAD_LEN] = kani::any();
    let length: usize = kani::any();
    kani::assume(length <= MAX_PAYLOAD_LEN);
    let command: u8 = kani::any();
    let frame = Frame {
        command,
        payload: &payload[..length],
    };
    if ScanSample::from_frame(frame).is_ok() {
        assert_eq!(command, Command::StartScan.code());
        assert_eq!(length, DISTANCE_PAYLOAD_LEN);
    }
}

/// The device information and the self-test result never panic for any frame of up to 34 bytes.
/// @relation(SPH-LIB-DEV-083, scope=function, role=Verifies)
#[kani::proof]
fn sdm15_messages_no_panic() {
    let payload: [u8; MAX_PAYLOAD_LEN] = kani::any();
    let length: usize = kani::any();
    kani::assume(length <= MAX_PAYLOAD_LEN);
    let frame = Frame {
        command: kani::any(),
        payload: &payload[..length],
    };
    let _ = DeviceInfo::from_frame(frame);
    let _ = SelfTest::from_frame(frame);
}

/// The conversion to metres never panics, and a distance that it gives is finite and inside the
/// ranging distance of the part.
/// @relation(SPH-LIB-DEV-084, scope=function, role=Verifies)
#[kani::proof]
fn sdm15_distance_inside_the_ranging_distance() {
    let sample = ScanSample {
        distance_mm: kani::any(),
        intensity: kani::any(),
        disturb: kani::any(),
    };
    if let Ok(distance) = sample.distance() {
        assert!(distance.distance_meters.is_finite());
        assert!(distance.distance_meters >= 0.05 && distance.distance_meters <= 15.0);
    }
}
