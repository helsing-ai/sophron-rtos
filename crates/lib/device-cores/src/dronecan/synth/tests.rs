#![allow(
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "test code; a test encodes each message and checks each field of its decode in sequence"
)]
use super::super::messages::*;
use super::*;

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

// Golden payloads from the encoder that dronecan_dsdlc generates from the DroneCAN DSDL.
// That encoder uses the bit packer of libcanard, with tao=true, as AP_Periph encodes on
// classic CAN. A synthesiser checked only against its own decoder would agree with a
// wrong layout; these anchor both to the wire.

/// esc.Status: error_count 7, voltage 2.5 V, rpm 12345, esc_index 3.
const GOLDEN_ESC: [u8; 14] = [
    0x07, 0x00, 0x00, 0x00, 0x00, 0x41, 0x00, 0x00, 0x00, 0x00, 0x39, 0x30, 0x00, 0x0c,
];
/// range_sensor.Measurement: 2.5 m, LIDAR, VALID_RANGE, sensor_id 1.
const GOLDEN_RANGE: [u8; 15] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x11, 0x00, 0x41,
];
/// ahrs.MagneticFieldStrength: [0.20, -0.10, 0.45] gauss.
const GOLDEN_MAG: [u8; 6] = [0x66, 0x32, 0x66, 0xae, 0x33, 0x37];
/// air_data.RawAirData: 125 Pa differential, 288 K static air temperature, with each
/// float field the node does not measure NaN, the pitot temperature included.
const GOLDEN_AIR: [u8; 17] = [
    0x00, 0x00, 0x00, 0xc0, 0x7f, 0x00, 0x00, 0xfa, 0x42, 0xff, 0x7f, 0xff, 0x7f, 0x80, 0x5c, 0xff,
    0x7f,
];

/// The synthesised bytes match what the generated encoder emits, field for field.
/// Only the fields the host node decodes are compared — the synthesiser leaves
/// timestamps zero and unpopulated analogue fields NaN, where the node may put
/// something else, and neither is read.
/// @relation(SPH-LIB-DEV-006, scope=function, role=Verifies)
#[test]
fn synthesised_payloads_match_the_generated_encoder() {
    let mut buf = [0u8; MAX_SYNTH_LEN];

    let esc = EscStatus {
        error_count: 7,
        voltage: 2.5,
        current: 0.0,
        temperature_c: -273.15,
        rpm: 12345,
        esc_index: 3,
    };
    let n = encode_esc_status(&esc, &mut buf).expect("esc");
    assert_eq!(n, GOLDEN_ESC.len());
    assert_eq!(&buf[..n], &GOLDEN_ESC, "esc.Status bytes");

    let range = RangeMeasurement {
        range_m: 2.5,
        sensor_type: SensorType::Lidar,
        reading_type: ReadingType::ValidRange,
        trigger_fired: false,
    };
    let n = encode_range(&range, 1, &mut buf).expect("range");
    assert_eq!(&buf[..n], &GOLDEN_RANGE, "range bytes");

    let mag = MagneticField {
        field_ut: [20.0, -10.0, 45.0],
    };
    let n = encode_magnetic_field(&mag, &mut buf).expect("mag");
    assert_eq!(&buf[..n], &GOLDEN_MAG, "magnetic field bytes");

    let air = RawAirData {
        differential_pressure_pa: 125.0,
        static_air_temp_c: 288.0 - 273.15,
    };
    let n = encode_raw_air_data(&air, &mut buf).expect("air");
    assert_eq!(&buf[..n], &GOLDEN_AIR, "raw air data bytes");
}

/// Every decoder agrees with the wire, not merely with its own encoder. Feeding the
/// golden payloads straight to the decoders is the check that would have caught the
/// `esc.Status` rpm regression on the day it was made: the round-trip above passes
/// happily when an encoder and a decoder are wrong in mirrored ways, and the
/// hand-written vector that was supposed to catch it had been rewritten to match the
/// broken decode.
/// @relation(SPH-LIB-DEV-005, SPH-LIB-DEV-004, SPH-LIB-DEV-006, scope=function, role=Verifies)
#[test]
fn every_decoder_agrees_with_the_generated_encoder() {
    let esc = decode_esc_status(&GOLDEN_ESC).expect("esc");
    assert_eq!(esc.rpm, 12345);
    assert_eq!(esc.esc_index, 3);
    assert_eq!(esc.error_count, 7);
    assert!(close(esc.voltage, 2.5, 0.01));

    let range = decode_range(&GOLDEN_RANGE).expect("range");
    assert!(close(range.range_m, 2.5, 0.01));
    assert_eq!(range.sensor_type, SensorType::Lidar);
    assert_eq!(range.reading_type, ReadingType::ValidRange);
    assert!(!range.trigger_fired);

    let mag = decode_magnetic_field(&GOLDEN_MAG).expect("mag");
    assert!(close(mag.field_ut[0], 20.0, 0.1));
    assert!(close(mag.field_ut[1], -10.0, 0.1));
    assert!(close(mag.field_ut[2], 45.0, 0.1));

    let air = decode_raw_air_data(&GOLDEN_AIR).expect("air");
    assert!(close(air.differential_pressure_pa, 125.0, 0.1));
    assert!(close(air.static_air_temp_c, 14.85, 0.1));
}

/// Every synthesiser round-trips through its own decoder. Catches a field written
/// at the wrong offset or width that happens to be absent from a golden vector.
/// @relation(SPH-LIB-DEV-006, scope=function, role=Verifies)
#[test]
fn every_message_round_trips() {
    let mut buf = [0u8; MAX_SYNTH_LEN];

    let fix = GnssFix2 {
        gnss_timestamp_us: 1_767_225_600_000_000,
        gnss_time_standard: GnssTimeStandard::Utc,
        num_leap_seconds: 18,
        latitude_deg_1e8: 4_064_130_000,
        longitude_deg_1e8: -7_377_810_000,
        height_ellipsoid_mm: -28_600,
        height_msl_mm: 4_000,
        ned_velocity: [12.5, -3.25, 0.5],
        sats_used: 21,
        status: FixStatus::Fix3D,
        mode: GnssMode::Rtk,
        sub_mode: 1,
        position_variance_m2: Some([2.25, 2.25, 9.0]),
        velocity_variance_m2s2: Some([0.25, 0.25, 0.25]),
        pdop: 1.5,
    };
    let n = encode_gnss_fix2(&fix, &mut buf).expect("fix2");
    assert_eq!(n, GNSS_FIX2_LEN);
    assert_eq!(decode_gnss_fix2(&buf[..n]).expect("decode"), fix);

    // Southern hemisphere, eastern longitude, below-ellipsoid heights: the signs
    // are what a two's-complement int37/int27 writer gets wrong.
    let southern = GnssFix2 {
        // A receiver with no position may still hold time, and this one reports it
        // on the GPS standard — the round trip has to carry the leap seconds that
        // make it convertible, not just the count of microseconds.
        gnss_timestamp_us: 1_767_225_600_000_000,
        gnss_time_standard: GnssTimeStandard::Gps,
        num_leap_seconds: 18,
        latitude_deg_1e8: -3_385_000_000,
        longitude_deg_1e8: 15_121_000_000,
        height_ellipsoid_mm: -1_500,
        height_msl_mm: -2_500,
        ned_velocity: [0.0, 0.0, 0.0],
        sats_used: 0,
        status: FixStatus::NoFix,
        mode: GnssMode::Single,
        sub_mode: 0,
        position_variance_m2: Some([0.0, 0.0, 0.0]),
        velocity_variance_m2s2: Some([0.0, 0.0, 0.0]),
        pdop: 99.0,
    };
    let n = encode_gnss_fix2(&southern, &mut buf).expect("fix2");
    assert_eq!(decode_gnss_fix2(&buf[..n]).expect("decode"), southern);

    // A fix with no interpretable covariance: the array is declared empty, and the
    // decoder reports the variances as unknown rather than zero (SPH-LIB-DEV-005).
    let uncertain = GnssFix2 {
        position_variance_m2: None,
        velocity_variance_m2s2: None,
        ..fix
    };
    let n = encode_gnss_fix2(&uncertain, &mut buf).expect("fix2");
    let back = decode_gnss_fix2(&buf[..n]).expect("decode");
    assert_eq!(back.position_variance_m2, None);
    assert_eq!(back.velocity_variance_m2s2, None);
    assert_eq!(back.latitude_deg_1e8, fix.latitude_deg_1e8);
    assert!(close(back.pdop, 1.5, 0.01));

    let air = RawAirData {
        differential_pressure_pa: 125.0,
        static_air_temp_c: 14.85,
    };
    let n = encode_raw_air_data(&air, &mut buf).expect("air");
    let back = decode_raw_air_data(&buf[..n]).expect("decode");
    assert!(close(back.differential_pressure_pa, 125.0, 0.1));
    assert!(close(back.static_air_temp_c, 14.85, 0.1));

    for rpm in [0, 1, -1, 12345, -12345, 131_071, -131_072] {
        let esc = EscStatus {
            error_count: 3,
            voltage: 24.0,
            current: 1.5,
            temperature_c: 47.0,
            rpm,
            esc_index: 2,
        };
        let n = encode_esc_status(&esc, &mut buf).expect("esc");
        let back = decode_esc_status(&buf[..n]).expect("decode");
        assert_eq!(back.rpm, rpm, "rpm {rpm} did not round-trip");
        assert_eq!(back.esc_index, 2);
    }

    for reading in [
        ReadingType::ValidRange,
        ReadingType::TooClose,
        ReadingType::TooFar,
    ] {
        let m = RangeMeasurement {
            range_m: 12.5,
            sensor_type: SensorType::Lidar,
            reading_type: reading,
            trigger_fired: true,
        };
        let n = encode_range(&m, 1, &mut buf).expect("range");
        assert_eq!(decode_range(&buf[..n]).expect("decode"), m);
    }
}

/// A buffer too small for the message is refused rather than written past.
/// @relation(SPH-LIB-DEV-006, scope=function, role=Verifies)
#[test]
fn a_short_buffer_is_refused() {
    let mut small = [0u8; 8];
    let fix = GnssFix2::empty();
    assert!(encode_gnss_fix2(&fix, &mut small).is_none());
    assert!(encode_range(
        &RangeMeasurement {
            range_m: 1.0,
            sensor_type: SensorType::Lidar,
            reading_type: ReadingType::ValidRange,
            trigger_fired: false,
        },
        1,
        &mut small
    )
    .is_none());
    assert!(encode_esc_status(
        &EscStatus {
            error_count: 0,
            voltage: 0.0,
            current: 0.0,
            temperature_c: 0.0,
            rpm: 0,
            esc_index: 0,
        },
        &mut small
    )
    .is_none());
}

use crate::dronecan::{encode_transfer, transfer_crc, FrameBuf, MessageId, Reassembler};

const SIG: u64 = crate::dronecan::messages::GNSS_FIX2_SIGNATURE;
const DTID: u16 = crate::dronecan::messages::GNSS_FIX2_ID;

/// The message identifier of `data_type_id` from `source_node_id` at `priority`.
fn msg(priority: u8, data_type_id: u16, source_node_id: u8) -> MessageId {
    MessageId {
        priority,
        data_type_id,
        source_node_id,
    }
}

/// Frame a synthesised Fix2, apply `fault`, and feed the result to a fresh
/// reassembler. Returns the completed payload when one completed.
#[allow(
    clippy::unwrap_in_result,
    reason = "a test helper: an encoding failure is a test failure"
)]
fn ingest_with(fault: Fault) -> Option<(std::vec::Vec<u8>, Option<u16>)> {
    let mut payload = [0u8; MAX_SYNTH_LEN];
    let fix = GnssFix2 {
        gnss_timestamp_us: 1_767_225_600_000_000,
        gnss_time_standard: GnssTimeStandard::Utc,
        num_leap_seconds: 18,
        latitude_deg_1e8: 4_064_130_000,
        longitude_deg_1e8: -7_377_810_000,
        height_ellipsoid_mm: -28_600,
        height_msl_mm: 4_000,
        ned_velocity: [1.0, 2.0, 3.0],
        sats_used: 12,
        status: FixStatus::Fix3D,
        mode: GnssMode::Single,
        sub_mode: 0,
        position_variance_m2: Some([1.0, 1.0, 4.0]),
        velocity_variance_m2s2: Some([0.1, 0.1, 0.1]),
        pdop: 1.2,
    };
    let len = encode_gnss_fix2(&fix, &mut payload).expect("encode");

    let mut frames = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 16];
    let n = encode_transfer(msg(16, DTID, 124), 5, SIG, &payload[..len], &mut frames);
    assert!(n > 1, "a 62-byte payload must span frames, got {n}");
    let n = apply_fault(&mut frames, n, fault)?;

    let mut re = Reassembler::new();
    let mut done = None;
    for f in &frames[..n] {
        if let Some(t) = re.ingest(f.id, f.payload()) {
            done = Some((t.payload.to_vec(), t.crc));
        }
    }
    done
}

/// A clean injection reassembles into exactly the synthesised payload, with a CRC
/// the receiver will accept. This is the control: without it, every fault below
/// would "pass" simply because nothing ever completes.
/// @relation(SPH-LIB-DEV-006, scope=function, role=Verifies)
#[test]
fn a_clean_injection_reassembles_and_decodes() {
    let (payload, crc) = ingest_with(Fault::None).expect("transfer should complete");
    assert_eq!(crc, Some(transfer_crc(SIG, &payload)));
    let f = decode_gnss_fix2(&payload).expect("decode");
    assert_eq!(f.latitude_deg_1e8, 4_064_130_000);
    assert_eq!(f.sats_used, 12);
    assert!(f.status.is_3d());
}

/// Each transfer-layer fault reaches the failure it is meant to: a corrupt CRC
/// completes but fails the signature check the caller makes, and a broken frame
/// sequence never completes at all.
/// @relation(SPH-LIB-DEV-006, scope=function, role=Verifies)
#[test]
fn each_fault_reaches_its_failure() {
    // A corrupted CRC still reassembles — the reassembler does not check it, the
    // consumer does — but no longer matches the payload's true CRC.
    let (payload, crc) = ingest_with(Fault::CorruptCrc).expect("still reassembles");
    assert_ne!(
        crc,
        Some(transfer_crc(SIG, &payload)),
        "a corrupted CRC must not still match"
    );

    // A hole in the sequence, a wrong toggle, and a missing tail each abort the
    // transfer: nothing is handed to the consumer.
    assert!(ingest_with(Fault::DropFrame(1)).is_none(), "dropped frame");
    assert!(ingest_with(Fault::FlipToggle(1)).is_none(), "wrong toggle");
    assert!(ingest_with(Fault::DropLast).is_none(), "missing last frame");
}

/// A fault that cannot be applied is refused, not quietly downgraded to a clean
/// injection — "the fault did not happen" and "the fault was tolerated" must not
/// look the same on a bench.
/// @relation(SPH-LIB-DEV-006, scope=function, role=Verifies)
#[test]
fn an_inapplicable_fault_is_refused() {
    let mut frames = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 4];
    // Single-frame transfer: no CRC to corrupt, no frame to drop.
    let n = encode_transfer(msg(16, DTID, 124), 5, SIG, &[1, 2, 3], &mut frames);
    assert_eq!(n, 1);
    assert_eq!(apply_fault(&mut frames, n, Fault::CorruptCrc), None);
    assert_eq!(apply_fault(&mut frames, n, Fault::DropFrame(0)), None);
    assert_eq!(apply_fault(&mut frames, n, Fault::DropLast), None);
    // Out-of-range frame indices are refused too.
    assert_eq!(apply_fault(&mut frames, n, Fault::FlipToggle(9)), None);
    // The one fault that does apply to a single frame.
    assert_eq!(apply_fault(&mut frames, n, Fault::FlipToggle(0)), Some(1));
    assert_eq!(apply_fault(&mut frames, n, Fault::None), Some(1));
}

/// The two ways a caller can name a transfer that is not there are refused separately: an empty
/// one, and a count claiming more frames than the buffer holds. Both would otherwise index past
/// what was encoded. A bench that mistook either for a clean injection would record a tolerated
/// fault where no fault was ever applied.
/// @relation(SPH-LIB-DEV-006, scope=function, role=Verifies)
#[test]
fn a_transfer_that_is_not_there_is_refused() {
    let mut frames = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 16];
    let n = encode_transfer(msg(16, DTID, 124), 5, SIG, &[9u8; 40], &mut frames);
    assert!(n >= 2, "expected a multi-frame transfer, got {n}");

    // No frames at all.
    assert_eq!(apply_fault(&mut frames, 0, Fault::None), None);
    // More frames claimed than the buffer holds.
    let too_many = frames.len() + 1;
    assert_eq!(apply_fault(&mut frames, too_many, Fault::None), None);
    // In range, so the same fault applies.
    assert_eq!(apply_fault(&mut frames, n, Fault::None), Some(n));
}

/// Dropping a frame is refused for a frame that is not in the transfer, and for a transfer with
/// nothing to drop — two independent reasons, and the second cannot be reached by asking for an
/// out-of-range index on a multi-frame transfer.
/// @relation(SPH-LIB-DEV-006, scope=function, role=Verifies)
#[test]
fn dropping_a_frame_is_refused_for_each_reason_on_its_own() {
    let mut frames = [FrameBuf {
        id: 0,
        data: [0; 8],
        len: 0,
    }; 16];

    // Multi-frame, index past the end: refused on the index alone.
    let many = encode_transfer(msg(16, DTID, 124), 5, SIG, &[9u8; 40], &mut frames);
    assert!(many >= 2);
    assert_eq!(apply_fault(&mut frames, many, Fault::DropFrame(many)), None);
    // ...and a valid index on the same transfer is applied, so the refusal was the index.
    assert_eq!(
        apply_fault(&mut frames, many, Fault::DropFrame(0)),
        Some(many - 1)
    );

    // Single-frame, index zero and so in range: refused because there is nothing to drop.
    let one = encode_transfer(msg(16, DTID, 124), 6, SIG, &[1, 2, 3], &mut frames);
    assert_eq!(one, 1);
    assert_eq!(apply_fault(&mut frames, one, Fault::DropFrame(0)), None);
}

/// The bench synthesises the range, raw air data and magnetic field broadcasts with the bytes
/// that a node sends for the same values.
/// @relation(SPH-LIB-DEV-006, SPH-LIB-DEV-086, scope=function, role=Verifies)
#[cfg(feature = "dronecan_node")]
#[test]
fn the_bench_sends_the_bytes_of_a_node() {
    use super::super::node;
    let mut bench = [0u8; MAX_SYNTH_LEN];
    let mut sent = [0u8; MAX_SYNTH_LEN];
    let air = RawAirData {
        differential_pressure_pa: 125.0,
        static_air_temp_c: 14.85,
    };
    let n = encode_raw_air_data(&air, &mut bench).expect("bench");
    let m = node::encode_raw_air_data(&air, &mut sent).expect("node");
    assert_eq!(&bench[..n], &sent[..m]);
    let mag = MagneticField {
        field_ut: [20.0, -10.0, 45.0],
    };
    let n = encode_magnetic_field(&mag, &mut bench).expect("bench");
    let m = node::encode_magnetic_field(&mag, &mut sent).expect("node");
    assert_eq!(&bench[..n], &sent[..m]);
    let range = RangeMeasurement {
        range_m: 2.5,
        sensor_type: SensorType::Lidar,
        reading_type: ReadingType::TooFar,
        trigger_fired: true,
    };
    let n = encode_range(&range, 3, &mut bench).expect("bench");
    let m = node::encode_range(&range, 3, &mut sent).expect("node");
    assert_eq!(&bench[..n], &sent[..m]);
}
