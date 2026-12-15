#![allow(
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
    clippy::cognitive_complexity,
    reason = "test code; a test checks each axis of a decoded sample in sequence"
)]
use super::*;
use embedded_hal_mock::eh1::delay::{CheckedDelay, NoopDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::spi::{Mock as SpiMock, Transaction as SpiTx};

/// The expected accel value of a 20-bit count, from the C++ formula, in f64.
fn accel_of(raw: i32) -> f32 {
    (f64::from(raw) * 9.806_65 * 16.0 / 524_288.0) as f32
}

/// The expected gyro value of a 20-bit count, in rad/s.
fn gyro_of(raw: i32) -> f32 {
    (f64::from(raw) * 2000.0 / 524_288.0 * core::f64::consts::PI / 180.0) as f32
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-5 * b.abs().max(1.0)
}

fn assert_sample(s: &Imu, accel: [i32; 3], gyro: [i32; 3]) {
    for axis in 0..3 {
        assert!(
            close(s.acceleration_m_s2[axis], accel_of(accel[axis])),
            "accel {axis}: {} for count {}",
            s.acceleration_m_s2[axis],
            accel[axis]
        );
        assert!(
            close(s.rotation_rad_s[axis], gyro_of(gyro[axis])),
            "gyro {axis}: {} for count {}",
            s.rotation_rad_s[axis],
            gyro[axis]
        );
    }
}

/// The packet of the C++ `SampleParsing` test: header 0x80, then 0x12, 0x34, 0x56, 0x78, 0x9A,
/// 0xBC, 0xDE, 0xF0, and the index of each later byte.
fn sample_parsing_packet() -> [u8; FIFO_PACKET_LEN] {
    let mut p = [0u8; FIFO_PACKET_LEN];
    p[..9].copy_from_slice(&[0x80, 0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0]);
    for (i, byte) in p.iter_mut().enumerate().skip(9) {
        *byte = i as u8;
    }
    p
}

/// A packet with the given header, the accel and gyro words of each axis, the temperature and
/// the timestamp. The extension bytes are zero.
fn packet(
    header: u8,
    accel: [u16; 3],
    gyro: [u16; 3],
    temp: i16,
    ts: u16,
) -> [u8; FIFO_PACKET_LEN] {
    let mut p = [0u8; FIFO_PACKET_LEN];
    p[0] = header;
    for axis in 0..3 {
        p[1 + 2 * axis..3 + 2 * axis].copy_from_slice(&accel[axis].to_be_bytes());
        p[7 + 2 * axis..9 + 2 * axis].copy_from_slice(&gyro[axis].to_be_bytes());
    }
    p[13..15].copy_from_slice(&temp.to_be_bytes());
    p[15..17].copy_from_slice(&ts.to_be_bytes());
    p
}

/// The header of a full packet 4 with an ODR timestamp: accel, gyro, 20-bit data and bits 3:2 =
/// 10.
const PACKET_4_HEADER: u8 = 0x78;

/// Each byte of the packet goes to its axis: bits 19:12, bits 11:4, and the nibble of the
/// extension byte, high nibble for accel and low nibble for gyro. A set bit 7 gives a negative
/// count (C++ `SampleParsing`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn convert_assembles_each_20_bit_axis_from_three_bytes() {
    let p = sample_parsing_packet();
    let s = convert(&p);
    // Bytes 17, 18 and 19 are 0x11, 0x12 and 0x13.
    assert_sample(
        &s,
        [0x12341, 0x56781, 0x9ABC1 - 0x10_0000],
        [0xDEF01 - 0x10_0000, 0x090A2, 0x0B0C3],
    );
    assert!(s.acceleration_m_s2[2] < 0.0 && s.rotation_rad_s[0] < 0.0);
    assert!(close(
        temperature_c(&p),
        f32::from(0x0D0Ei16) / 128.0 + 25.0
    ));
    assert_eq!(timestamp_us(&p), 0x0F10);
}

/// A packet decodes into the shared IMU type, in its units: 32768 counts of the 20-bit value are
/// 1 g = 9.806 65 m/s², and 262144 counts are 1000 dps = 17.453 rad/s.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn a_packet_decodes_into_the_shared_imu_type_in_si_units() {
    // Word 0x0800 is the 20-bit count 0x08000 = 32768; word 0x4000 is 0x40000 = 262144.
    let p = packet(PACKET_4_HEADER, [0x0800, 0, 0], [0x4000, 0, 0], 0, 625);
    let parsed = parse_fifo_packet(&p)
        .expect("the packet is in range")
        .expect("header 0x78 marks a full packet 4");
    let imu: Imu = parsed.sample;
    assert!(close(imu.acceleration_m_s2[0], 9.806_65));
    assert!(close(imu.rotation_rad_s[0], 1000.0_f32.to_radians()));
    assert_eq!(&imu.acceleration_m_s2[1..], &[0.0, 0.0]);
    assert_eq!(&imu.rotation_rad_s[1..], &[0.0, 0.0]);
    assert_eq!(parsed.temp_c, 25.0);
    assert_eq!(parsed.dt_us, 625);
    assert_eq!(timestamp_us(&p), 625);
}

/// Each axis keeps the position and the sign that the packet gives: X, Y, Z of the part, with no
/// rotation and no change of sign.
/// @relation(SPH-LIB-DEV-041, scope=function, role=Verifies)
#[test]
fn each_axis_keeps_the_order_and_the_sign_of_the_part() {
    // Accel +1 g, -1 g, +2 g; gyro +1000 dps, -1000 dps, +500 dps.
    let p = packet(
        PACKET_4_HEADER,
        [0x0800, 0xF800, 0x1000],
        [0x4000, 0xC000, 0x2000],
        0,
        0,
    );
    let imu = convert(&p);
    let g = 9.806_65;
    for (axis, expected) in [g, -g, 2.0 * g].into_iter().enumerate() {
        assert!(close(imu.acceleration_m_s2[axis], expected), "accel {axis}");
    }
    let dps = |d: f32| d.to_radians();
    for (axis, expected) in [dps(1000.0), dps(-1000.0), dps(500.0)]
        .into_iter()
        .enumerate()
    {
        assert!(close(imu.rotation_rad_s[axis], expected), "gyro {axis}");
    }
}

/// The C++ `SampleParsing` packet has the header 0x80, which marks an empty FIFO: the part has
/// no new sample, so the parse gives `None` and no error. A read of an empty FIFO gives 0xFF
/// bytes, and gives `None` too.
/// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_packet_with_the_empty_fifo_header_gives_no_sample() {
    assert_eq!(parse_fifo_packet(&sample_parsing_packet()), Ok(None));
    assert_eq!(parse_fifo_packet(&[0xFF; FIFO_PACKET_LEN]), Ok(None));
}

/// A full packet 4 parses to the accel, gyro, temperature and timestamp of its fields. The data
/// are those of the C++ `ParseSampleFunction`: the temperature 128 gives 26 °C.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn a_valid_packet_parses_to_si_units() {
    let p = packet(
        PACKET_4_HEADER,
        [0x1234, 0x5678, 0x9ABC],
        [0x2211, 0x4433, 0x6655],
        128,
        0x0550,
    );
    let parsed = parse_fifo_packet(&p)
        .expect("the packet is in range")
        .expect("header 0x78 marks a full packet 4");
    assert_sample(
        &parsed.sample,
        [0x12340, 0x56780, 0x9ABC0 - 0x10_0000],
        [0x22110, 0x44330, 0x66550],
    );
    assert_eq!(parsed.temp_c, 26.0);
    assert_eq!(parsed.dt_us, 0x0550);
}

/// A header without one of the accel, gyro and 20-bit bits gives an invalid-header error. The
/// C++ test vectors use the header 0x68, which has no 20-bit bit, so they do not parse; their
/// fields still convert (C++ `ParseSampleFunction` and `ParseSampleZeroValues`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn a_packet_without_accel_gyro_and_20_bit_data_does_not_parse() {
    let zero = [0u8; FIFO_PACKET_LEN];
    assert_eq!(parse_fifo_packet(&zero), Err(IntegrityError::InvalidHeader));
    assert_eq!(convert(&zero), Imu::default());
    assert_eq!(temperature_c(&zero), 25.0);
    assert_eq!(timestamp_us(&zero), 0);
    for header in [0x68, 0x60, 0x50, 0x30, 0x40, 0x20, 0x10] {
        let p = packet(header, [0x1234, 0, 0], [0; 3], 128, 0x0550);
        assert_eq!(
            parse_fifo_packet(&p),
            Err(IntegrityError::InvalidHeader),
            "header {header:#04x}"
        );
    }
    let p = packet(0xF8, [0x1234, 0, 0], [0; 3], 128, 0x0550);
    assert_eq!(parse_fifo_packet(&p), Ok(None));
    let cpp = packet(
        0x68,
        [0x1234, 0x5678, 0x9ABC],
        [0x2211, 0x4433, 0x6655],
        128,
        0x0550,
    );
    assert_eq!(temperature_c(&cpp), 26.0);
    assert_eq!(timestamp_us(&cpp), 0x0550);
    assert!(convert(&cpp).acceleration_m_s2.iter().all(|v| *v != 0.0));
    for header in [0x70, 0x78, 0x7F] {
        let p = packet(header, [0; 3], [0; 3], 0, 0);
        assert!(
            matches!(parse_fifo_packet(&p), Ok(Some(_))),
            "header {header:#04x}"
        );
    }
}

/// The largest and the smallest counts stay inside ±16 g and ±2000 dps (C++
/// `ParseSampleMaxValues`, `ParseSampleNegativeValues` and `SixteenBitDataConversion`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn full_scale_counts_stay_inside_the_ranges() {
    let max = packet(0, [0x7FFF, 0, 0], [0x7FFF, 0, 0], -64, 0xFFFF);
    let s = convert(&max);
    assert_sample(&s, [0x7FFF0, 0, 0], [0x7FFF0, 0, 0]);
    assert!(s.acceleration_m_s2[0] > 0.0 && s.acceleration_m_s2[0] < 160.0);
    assert!(s.rotation_rad_s[0] > 0.0 && s.rotation_rad_s[0] < 35.0);
    assert_eq!(timestamp_us(&max), 0xFFFF);
    assert_eq!(temperature_c(&max), 24.5);

    let min = packet(
        0x68,
        [0x8000, 0x8001, 0xFFFF],
        [0x8000, 0x8001, 0xFFFF],
        0,
        0,
    );
    let s = convert(&min);
    assert_sample(&s, [-0x80000, -0x7FFF0, -0x10], [-0x80000, -0x7FFF0, -0x10]);
    assert!(close(s.acceleration_m_s2[0], -16.0 * 9.806_65));
    assert!(close(s.rotation_rad_s[0], -2000.0_f32.to_radians()));
    assert!(s
        .acceleration_m_s2
        .iter()
        .chain(&s.rotation_rad_s)
        .all(|v| *v < 0.0));
}

/// All bytes 0xFF give a count of -1 on each axis, so each value is near zero; all bytes 0x42
/// give a timestamp of 0x4242 (C++ `DataRangesAndScaling` and `SampleParsingEdgeCases`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn all_bits_set_decode_to_a_count_of_minus_one() {
    let p = [0xFF; FIFO_PACKET_LEN];
    assert_sample(&convert(&p), [-1; 3], [-1; 3]);
    assert_eq!(temperature_c(&p), -1.0 / 128.0 + 25.0);
    assert_eq!(timestamp_us(&[0x42; FIFO_PACKET_LEN]), 0x4242);
}

/// The low four bits come from the extension bytes only: accel from the high nibble, gyro from
/// the low nibble (C++ `ParseSampleBoundaryValues`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn the_extension_nibbles_give_the_low_four_bits() {
    let mut p = [0u8; FIFO_PACKET_LEN];
    p[1] = 0xFF;
    p[2] = 0xFF;
    p[17] = 0x7F;
    p[18] = 0x80;
    // Accel X: -16 + 7. Accel Y: 8. Gyro X: the low nibble 0xF of byte 17.
    assert_sample(&convert(&p), [-9, 8, 0], [0xF, 0, 0]);

    let boundary = packet(0x68, [0x0001, 0xFFFF, 0], [0x0001, 0xFFFF, 0], 128, 1);
    let s = convert(&boundary);
    assert_sample(&s, [16, -16, 0], [16, -16, 0]);
    assert_eq!((s.acceleration_m_s2[2], s.rotation_rad_s[2]), (0.0, 0.0));
    assert_eq!(timestamp_us(&boundary), 1);
}

/// The temperature is the signed 16-bit field divided by 128, plus 25 °C (C++
/// `ParseSampleTemperatureRange`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn temperature_decodes_from_the_signed_16_bit_field() {
    for (raw, expected) in [
        (0i16, 25.0f32),
        (128, 26.0),
        (256, 27.0),
        (-256, 23.0),
        (-64, 24.5),
        (-8192, -39.0),
    ] {
        let p = packet(0x68, [0; 3], [0; 3], raw, 0);
        assert_eq!(temperature_c(&p), expected, "raw {raw}");
    }
}

/// The timestamp is the big-endian 16-bit field, with no scale (C++ `ParsedTimestampOrdering`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn timestamp_is_the_raw_big_endian_field() {
    for i in 1..=5u16 {
        let p = packet(PACKET_4_HEADER, [0x1000, 0, 0], [0; 3], 0, 100 * i);
        let parsed = parse_fifo_packet(&p).map(|x| x.map(|x| x.dt_us));
        assert_eq!(parsed, Ok(Some(100 * i)));
    }
}

/// A packet with the header of packet 4 and the 20-bit value of each axis: bits 19:4 in the
/// words, and bits 3:0 in the extension bytes, accel in the high nibble and gyro in the low nibble.
fn packet20(accel: [i32; 3], gyro: [i32; 3]) -> [u8; FIFO_PACKET_LEN] {
    let mut p = [0u8; FIFO_PACKET_LEN];
    p[0] = PACKET_4_HEADER;
    for axis in 0..3 {
        let a = (accel[axis] as u32) & 0xF_FFFF;
        let g = (gyro[axis] as u32) & 0xF_FFFF;
        p[1 + 2 * axis] = (a >> 12) as u8;
        p[2 + 2 * axis] = (a >> 4) as u8;
        p[7 + 2 * axis] = (g >> 12) as u8;
        p[8 + 2 * axis] = (g >> 4) as u8;
        p[17 + axis] = (((a & 0x0F) << 4) | (g & 0x0F)) as u8;
    }
    p
}

/// A value at a limit of its 20-bit format gives the saturation error with the bit of each such
/// axis: accel -524288 and +524284 (18 data bits), gyro -524288 and +524286 (19 data bits).
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_packet_with_an_axis_at_a_format_limit_names_the_axis() {
    for axis in 0..3 {
        for limit in [-524_288, 524_284] {
            let mut accel = [0x1000; 3];
            accel[axis] = limit;
            assert_eq!(
                parse_fifo_packet(&packet20(accel, [0x1000; 3])),
                Err(IntegrityError::Saturated {
                    channels: 1 << axis
                }),
                "accel {axis} at {limit}"
            );
        }
        for limit in [-524_288, 524_286] {
            let mut gyro = [0x1000; 3];
            gyro[axis] = limit;
            assert_eq!(
                parse_fifo_packet(&packet20([0x1000; 3], gyro)),
                Err(IntegrityError::Saturated {
                    channels: 1 << (axis + 3)
                }),
                "gyro {axis} at {limit}"
            );
        }
    }
    let inside = packet20([524_280, -524_284, 0], [524_284, -524_286, 0]);
    assert!(matches!(parse_fifo_packet(&inside), Ok(Some(_))));
}

/// The saturation error differs from each other error of the packet checks, and the integrity
/// checker counts it in its own statistic.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated = IntegrityError::Saturated { channels: 1 };
    for other in [
        IntegrityError::FifoEmpty,
        IntegrityError::TemperatureOutOfRange,
        IntegrityError::TimestampDiscontinuity,
        IntegrityError::StuckValues,
        IntegrityError::AccelOutOfRange,
        IntegrityError::GyroOutOfRange,
        IntegrityError::InvalidHeader,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            IntegrityError::FifoEmpty
            | IntegrityError::TemperatureOutOfRange
            | IntegrityError::TimestampDiscontinuity
            | IntegrityError::StuckValues
            | IntegrityError::AccelOutOfRange
            | IntegrityError::GyroOutOfRange
            | IntegrityError::InvalidHeader => assert_ne!(saturated, other),
            IntegrityError::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
    let mut p = packet20([524_284, 0x1000, 0x1000], [0x1000; 3]);
    p[13..15].copy_from_slice(&3200i16.to_be_bytes());
    let mut checker = FifoIntegrityChecker::new();
    assert_eq!(
        checker.validate_packet(&p),
        Err(IntegrityError::Saturated { channels: 1 })
    );
    assert_eq!(checker.statistics().saturation_errors, 1);
    assert_eq!(checker.statistics().range_errors, 0);
}

/// The parse refuses a packet with an accel or a gyro value above the top of its format, which
/// holds a low bit that the format keeps at 0, and a temperature outside -40 °C to 85 °C.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn the_parse_refuses_a_sample_out_of_range() {
    for axis in 0..3 {
        let mut accel = [0x1000; 3];
        accel[axis] = 524_285;
        assert_eq!(
            parse_fifo_packet(&packet20(accel, [0x1000; 3])),
            Err(IntegrityError::AccelOutOfRange),
            "accel {axis}"
        );
        let mut gyro = [0x1000; 3];
        gyro[axis] = 524_287;
        assert_eq!(
            parse_fifo_packet(&packet20([0x1000; 3], gyro)),
            Err(IntegrityError::GyroOutOfRange),
            "gyro {axis}"
        );
    }
    for raw in [-8321i16, 7681] {
        let p = packet(PACKET_4_HEADER, [0; 3], [0; 3], raw, 0);
        assert_eq!(
            parse_fifo_packet(&p),
            Err(IntegrityError::TemperatureOutOfRange),
            "{raw}"
        );
    }
    let p = packet(
        PACKET_4_HEADER,
        [0x7FFE, 0x8001, 0],
        [0x7FFE, 0x8001, 0],
        7680,
        0,
    );
    assert!(matches!(parse_fifo_packet(&p), Ok(Some(_))));
}

/// A 16-bit word is big-endian and signed.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn a_word_is_big_endian_and_signed() {
    let mut p = [0u8; FIFO_PACKET_LEN];
    for ((msb, lsb), expected) in [
        ((0x12, 0x34), 0x1234),
        ((0xFF, 0xFF), -1),
        ((0x00, 0x00), 0),
        ((0x80, 0x00), i16::MIN),
        ((0x7F, 0xFF), i16::MAX),
    ] {
        p[1] = msb;
        p[2] = lsb;
        assert_eq!(word(&p, 1), expected);
    }
}

/// A full packet 4 with accel and gyro data, a timestamp and a temperature of 50 °C.
fn valid_packet(ts: u16) -> [u8; FIFO_PACKET_LEN] {
    packet(
        PACKET_4_HEADER,
        [0x1000, 0x2000, 0x3000],
        [0x0500, 0x0600, 0x0700],
        3200,
        ts,
    )
}

/// A packet with data, a temperature in range and plausible axes passes.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_accepts_a_valid_packet() {
    let mut checker = FifoIntegrityChecker::new();
    assert_eq!(checker.validate_packet(&valid_packet(1000)), Ok(()));
}

/// Header bit 7 marks an empty FIFO. A header without all of the accel, gyro and 20-bit bits is
/// invalid, so the header 0x68 of the 16-bit packet fails.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_rejects_an_empty_or_an_invalid_header() {
    let mut checker = FifoIntegrityChecker::new();
    let mut p = valid_packet(1000);
    p[0] = 0x80;
    assert_eq!(checker.validate_packet(&p), Err(IntegrityError::FifoEmpty));
    p[0] = 0xF8;
    assert_eq!(checker.validate_packet(&p), Err(IntegrityError::FifoEmpty));
    for header in [0x00, 0x68, 0x60, 0x58, 0x38] {
        p[0] = header;
        assert_eq!(
            checker.validate_packet(&p),
            Err(IntegrityError::InvalidHeader),
            "header {header:#04x}"
        );
    }
}

/// A temperature below -40 °C or above 85 °C fails.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_rejects_a_temperature_out_of_range() {
    for (raw, ok) in [
        (-8321i16, false),
        (-8320, true),
        (7680, true),
        (7681, false),
        (i16::MIN, false),
        (i16::MAX, false),
    ] {
        let mut checker = FifoIntegrityChecker::new();
        let mut p = valid_packet(1000);
        p[13..15].copy_from_slice(&raw.to_be_bytes());
        let expected = if ok {
            Ok(())
        } else {
            Err(IntegrityError::TemperatureOutOfRange)
        };
        assert_eq!(checker.validate_packet(&p), expected, "raw {raw}");
    }
}

/// The integer limits of the temperature check give the same result as the formula
/// `raw / 128 + 25` in f64, for each 16-bit value.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_temperature_limits_match_the_formula_for_each_value() {
    for raw in i16::MIN..=i16::MAX {
        let celsius = f64::from(raw) / 128.0 + 25.0;
        let in_range = (-40.0..=85.0).contains(&celsius);
        assert_eq!(
            (TEMP_RAW_MIN..=TEMP_RAW_MAX).contains(&raw),
            in_range,
            "{raw}"
        );
    }
}

/// The C++ timestamp check: the signed step, folded into -32768 to 32768, must be 0 to 1000.
fn cpp_timestamp_ok(last: u16, current: u16) -> bool {
    let mut delta = i32::from(current) - i32::from(last);
    if delta < -32768 {
        delta += 65536;
    } else if delta > 32768 {
        delta -= 65536;
    }
    (0..=i32::from(MAX_TIMESTAMP_DELTA)).contains(&delta)
}

/// A forward step of more than 1000 fails, a backward step fails, and a forward wrap of the
/// 16-bit field passes.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_rejects_a_timestamp_jump_and_accepts_a_wrap() {
    for (first, second, ok) in [
        (1000, 1000, true),
        (1000, 2000, true),
        (1000, 2001, false),
        (1000, 5000, false),
        (1000, 999, false),
        (65530, 10, true),
        (65000, 464, true),
        (65000, 465, false),
        (10, 65530, false),
    ] {
        let mut checker = FifoIntegrityChecker::new();
        assert_eq!(checker.validate_packet(&valid_packet(first)), Ok(()));
        let expected = if ok {
            Ok(())
        } else {
            Err(IntegrityError::TimestampDiscontinuity)
        };
        assert_eq!(
            checker.validate_packet(&valid_packet(second)),
            expected,
            "{first} -> {second}"
        );
    }
}

/// The modulo step check gives the same result as the signed C++ check, for each previous
/// timestamp in a sample and each current timestamp.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_timestamp_check_matches_the_cpp_check() {
    for last in [0u16, 1, 999, 1000, 32767, 32768, 64535, 65535] {
        for current in 0..=u16::MAX {
            let mut checker = FifoIntegrityChecker::new();
            checker.first_packet = false;
            checker.last_timestamp = last;
            assert_eq!(
                checker.check_timestamp(current).is_ok(),
                cpp_timestamp_ok(last, current),
                "{last} -> {current}"
            );
        }
    }
}

/// A timestamp that fails does not replace the previous one, so the next good packet passes.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_keeps_the_last_good_timestamp_after_a_jump() {
    let mut checker = FifoIntegrityChecker::new();
    assert_eq!(checker.validate_packet(&valid_packet(1000)), Ok(()));
    assert!(checker.validate_packet(&valid_packet(5000)).is_err());
    assert_eq!(checker.validate_packet(&valid_packet(1010)), Ok(()));
}

/// Nine identical packets pass; the tenth fails as stuck.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_rejects_the_tenth_identical_packet_as_stuck() {
    let mut checker = FifoIntegrityChecker::new();
    let mut p = valid_packet(1000);
    for i in 0..STUCK_SAMPLE_THRESHOLD - 1 {
        p[16] = i as u8;
        assert_eq!(checker.validate_packet(&p), Ok(()), "packet {i}");
    }
    p[16] = STUCK_SAMPLE_THRESHOLD as u8;
    assert_eq!(
        checker.validate_packet(&p),
        Err(IntegrityError::StuckValues)
    );
}

/// The stuck check compares the full 16-bit temperature: a change of the high byte alone keeps
/// the packets apart.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_stuck_check_compares_the_16_bit_temperature() {
    let mut checker = FifoIntegrityChecker::new();
    let mut p = valid_packet(1000);
    for i in 0..30u8 {
        p[16] = i;
        p[13] = if i % 2 == 0 { 0x0C } else { 0x0D };
        assert_eq!(checker.validate_packet(&p), Ok(()), "packet {i}");
    }
}

/// The stuck check counts the equal packets among the last ten, not in a run. Two different
/// packets in each ten keep the count below nine; one is not sufficient.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_counts_equal_packets_among_the_last_ten() {
    let mut checker = FifoIntegrityChecker::new();
    let mut p = valid_packet(1000);
    for i in 0..30u8 {
        p[16] = i;
        p[2] = if i % 5 == 4 { 0x01 } else { 0x00 };
        assert_eq!(checker.validate_packet(&p), Ok(()), "packet {i}");
    }

    let mut checker = FifoIntegrityChecker::new();
    let mut p = valid_packet(1000);
    for i in 0..10u8 {
        p[16] = i;
        p[2] = if i == 8 { 0x01 } else { 0x00 };
        assert_eq!(checker.validate_packet(&p), Ok(()), "packet {i}");
    }
    p[16] = 10;
    p[2] = 0x00;
    assert_eq!(
        checker.validate_packet(&p),
        Err(IntegrityError::StuckValues)
    );
}

/// An accel value above the top of its format fails as an accel error, and a gyro value as a
/// gyro error. The range check runs before the stuck check, so ten such packets give ten range
/// errors.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_rejects_an_axis_above_its_format() {
    let mut checker = FifoIntegrityChecker::new();
    let mut p = valid_packet(1000);
    p[1] = 0x7F;
    p[2] = 0xFF;
    p[17] = 0xD0;
    for i in 0..12u8 {
        p[16] = i;
        assert_eq!(
            checker.validate_packet(&p),
            Err(IntegrityError::AccelOutOfRange),
            "packet {i}"
        );
    }
    assert_eq!(checker.statistics().range_errors, 12);
    assert_eq!(checker.statistics().stuck_value_errors, 0);

    let mut checker = FifoIntegrityChecker::new();
    let mut p = valid_packet(1000);
    p[11] = 0x7F;
    p[12] = 0xFF;
    p[19] = 0x0F;
    assert_eq!(
        checker.validate_packet(&p),
        Err(IntegrityError::GyroOutOfRange)
    );
}

/// A batch of good packets passes; a batch with a bad packet gives the index of that packet.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_batch_gives_the_index_of_the_first_bad_packet() {
    let batch: std::vec::Vec<_> = (0..5).map(|i| valid_packet(1000 + i * 625)).collect();
    let mut checker = FifoIntegrityChecker::new();
    assert_eq!(checker.validate_batch(&batch), Ok(()));

    let mut bad = batch.clone();
    bad[2][0] = 0x80;
    let mut checker = FifoIntegrityChecker::new();
    assert_eq!(
        checker.validate_batch(&bad),
        Err((2, IntegrityError::FifoEmpty))
    );
}

/// A reset forgets the last timestamp and the history, so a jump after it passes. The statistics
/// stay.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_reset_forgets_the_last_timestamp() {
    let mut checker = FifoIntegrityChecker::new();
    assert_eq!(checker.validate_packet(&valid_packet(1000)), Ok(()));
    checker.reset();
    assert_eq!(checker.validate_packet(&valid_packet(5000)), Ok(()));
    assert_eq!(checker.statistics().total_packets_checked, 2);
}

/// The statistics count each packet and each failure, and each kind of failure.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn integrity_statistics_count_packets_and_failures() {
    let mut checker = FifoIntegrityChecker::default();
    assert_eq!(checker.statistics(), IntegrityStatistics::default());
    assert_eq!(checker.validate_packet(&valid_packet(1000)), Ok(()));
    let mut empty = valid_packet(1010);
    empty[0] = 0x80;
    assert!(checker.validate_packet(&empty).is_err());
    assert!(checker.validate_packet(&valid_packet(9000)).is_err());
    let mut hot = valid_packet(1020);
    hot[13..15].copy_from_slice(&8000i16.to_be_bytes());
    assert!(checker.validate_packet(&hot).is_err());
    let stats = checker.statistics();
    assert_eq!(stats.total_packets_checked, 4);
    assert_eq!(stats.packets_failed, 3);
    assert_eq!(stats.timestamp_errors, 1);
    assert_eq!(stats.temperature_errors, 1);
    assert_eq!(stats.range_errors, 0);
}

/// One step of a scripted bus: a register write, a register read with its answer, an MREG1
/// write with its wait, an MREG1 read with its answer and its waits, a bulk read of the FIFO, or
/// a wait.
#[derive(Clone)]
enum Step {
    Write(u8, u8),
    Read(u8, u8),
    Mreg1(u8, u8),
    Mreg1Read(u8, u8),
    Bulk(std::vec::Vec<u8>),
    WaitMs(u32),
    WaitUs(u32),
}

fn push_write(spi: &mut std::vec::Vec<SpiTx<u8>>, reg: u8, val: u8) {
    spi.push(SpiTx::transaction_start());
    spi.push(SpiTx::write_vec(vec![reg, val]));
    spi.push(SpiTx::transaction_end());
}

/// Give the SPI and the delay expectations of a script.
fn expectations(steps: &[Step]) -> (std::vec::Vec<SpiTx<u8>>, std::vec::Vec<DelayTx>) {
    let mut spi = std::vec::Vec::new();
    let mut delay = std::vec::Vec::new();
    for step in steps {
        match step {
            Step::Write(reg, val) => push_write(&mut spi, *reg, *val),
            Step::Read(reg, answer) => {
                spi.push(SpiTx::transaction_start());
                spi.push(SpiTx::write_vec(vec![*reg | READ]));
                spi.push(SpiTx::read_vec(vec![*answer]));
                spi.push(SpiTx::transaction_end());
            }
            Step::Mreg1(reg, val) => {
                push_write(&mut spi, 0x79, 0x00);
                push_write(&mut spi, 0x7A, *reg);
                push_write(&mut spi, 0x7B, *val);
                delay.push(DelayTx::delay_us(10));
            }
            Step::Mreg1Read(reg, answer) => {
                push_write(&mut spi, 0x7C, 0x00);
                push_write(&mut spi, 0x7D, *reg);
                delay.push(DelayTx::delay_us(10));
                spi.push(SpiTx::transaction_start());
                spi.push(SpiTx::write_vec(vec![0x7E | READ]));
                spi.push(SpiTx::read_vec(vec![*answer]));
                spi.push(SpiTx::transaction_end());
                delay.push(DelayTx::delay_us(10));
            }
            Step::Bulk(bytes) => {
                spi.push(SpiTx::transaction_start());
                spi.push(SpiTx::write_vec(vec![REG_FIFO_DATA | READ]));
                spi.push(SpiTx::read_vec(bytes.clone()));
                spi.push(SpiTx::transaction_end());
            }
            Step::WaitMs(ms) => delay.push(DelayTx::delay_ms(*ms)),
            Step::WaitUs(us) => delay.push(DelayTx::delay_us(*us)),
        }
    }
    (spi, delay)
}

/// Run `f` on a driver over a mock that expects `steps`, and check that each step happened.
fn run<T>(
    steps: &[Step],
    f: impl FnOnce(&mut Icm42670p<SpiMock<u8>>, &mut CheckedDelay) -> T,
) -> T {
    let (spi, delay) = expectations(steps);
    let mut imu = Icm42670p::new(SpiMock::new(&spi));
    let mut delay = CheckedDelay::new(&delay);
    let result = f(&mut imu, &mut delay);
    imu.release().done();
    delay.done();
    result
}

/// One attempt of the reset poll: WHO_AM_I, INT_STATUS and SIGNAL_PATH_RESET.
fn reset_poll(who: u8, status: u8, reset_reg: u8) -> [Step; 3] {
    [
        Step::Read(0x75, who),
        Step::Read(0x3A, status),
        Step::Read(0x02, reset_reg),
    ]
}

/// The soft reset, and one poll attempt that sees the end of the reset.
fn reset_ok() -> std::vec::Vec<Step> {
    let mut steps = vec![Step::Write(0x02, 0x10), Step::WaitMs(1)];
    steps.extend(reset_poll(0x67, 0x10, 0x00));
    steps
}

/// The writes of the bring-up with a FIFO watermark in packets, register by register and wait by
/// wait, with the register addresses and values of the C++ driver. The read-back does not follow.
fn bring_up_writes(watermark_low: u8, watermark_high: u8) -> std::vec::Vec<Step> {
    use Step::{Mreg1, Read, WaitMs, Write};
    // The identity check comes before the first write.
    let mut steps = vec![Read(0x75, 0x67)];
    steps.extend(reset_ok());
    steps.extend([
        // Sensors on in low-noise mode, INT1 pin, range, data rate and UI filters.
        Write(0x1F, 0x0F),
        WaitMs(30),
        Write(0x06, 0x03),
        Write(0x20, 0x05),
        Write(0x21, 0x05),
        Write(0x23, 0x30),
        Write(0x24, 0x00),
        // FIFO mode, count in records, watermark; then the threshold to INT1.
        Write(0x28, 0x02),
        Write(0x35, 0x70),
        Write(0x29, watermark_low),
        Write(0x2A, watermark_high),
        Write(0x2B, 0x04),
        Read(0x3A, 0x10),
        // MREG1: delta timestamp, 20-bit FIFO content, clear on status read.
        Mreg1(0x00, 0x05),
        Mreg1(0x01, 0x0B),
        Mreg1(0x04, 0x00),
        WaitMs(10),
    ]);
    steps
}

/// The read-back of each register that the bring-up wrote and that keeps its value, each with
/// the answer of a part that took each write. `GYRO_CONFIG1`, `ACCEL_CONFIG1` and
/// `SIGNAL_PATH_RESET` are not read back.
fn read_back(watermark_low: u8, watermark_high: u8) -> std::vec::Vec<Step> {
    use Step::{Mreg1Read, Read};
    vec![
        Read(0x1F, 0x0F),
        Read(0x06, 0x03),
        Read(0x20, 0x05),
        Read(0x21, 0x05),
        Read(0x28, 0x02),
        Read(0x35, 0x70),
        Read(0x29, watermark_low),
        Read(0x2A, watermark_high),
        Read(0x2B, 0x04),
        Mreg1Read(0x00, 0x05),
        Mreg1Read(0x01, 0x0B),
        Mreg1Read(0x04, 0x00),
    ]
}

/// The full bring-up of a part that takes each write: the writes, then the read-back.
fn bring_up(watermark_low: u8, watermark_high: u8) -> std::vec::Vec<Step> {
    let mut steps = bring_up_writes(watermark_low, watermark_high);
    steps.extend(read_back(watermark_low, watermark_high));
    steps
}

/// The probe reads WHO_AM_I in one transaction: the read address, then one data byte (C++
/// `WhoAmICheck` and `SensorIdCheck`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn probe_reads_who_am_i() {
    let id = run(&[Step::Read(0x75, 0x67)], |imu, _| imu.probe());
    assert_eq!(id, Ok(WHO_AM_I_VALUE));
    let id = run(&[Step::Read(0x75, 0x42)], |imu, _| imu.probe());
    assert_eq!(id, Ok(0x42));
}

/// The reset writes the soft reset bit, waits 1 ms, and ends when the identity is correct, the
/// reset bit is clear and the reset-done status is set (C++ `SensorReset`).
/// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn reset_ends_when_the_reset_done_status_is_set() {
    assert_eq!(run(&reset_ok(), |imu, d| imu.reset(d)), Ok(()));

    let mut steps = vec![Step::Write(0x02, 0x10), Step::WaitMs(1)];
    steps.extend(reset_poll(0x67, 0x00, 0x10));
    steps.push(Step::WaitMs(10));
    steps.extend(reset_poll(0x67, 0x00, 0x00));
    steps.push(Step::WaitMs(10));
    steps.extend(reset_poll(0x67, 0x10, 0x00));
    assert_eq!(run(&steps, |imu, d| imu.reset(d)), Ok(()));
}

/// The reset poll makes five attempts, 10 ms apart, and then fails. A wrong identity in the last
/// attempt gives the identity error (C++ `SensorReset`, reset completion timeout).
/// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn reset_poll_is_bounded_to_five_attempts() {
    let script = |who: u8| {
        let mut steps = vec![Step::Write(0x02, 0x10), Step::WaitMs(1)];
        for _ in 0..5 {
            steps.extend(reset_poll(who, 0x00, 0x10));
            steps.push(Step::WaitMs(10));
        }
        steps
    };
    assert_eq!(
        run(&script(0x67), |imu, d| imu.reset(d)),
        Err(Error::ResetIncomplete)
    );
    assert_eq!(
        run(&script(0x00), |imu, d| imu.reset(d)),
        Err(Error::Identity(0x00))
    );
}

/// `configure` gives the full bring-up: each register value in order, the three MREG1 writes
/// through BLK_SEL_W, MADDR_W and M_W with their 10 µs waits, each wait from the delay of the
/// caller, and the default watermark of 8 packets (C++ `SensorConfiguration`).
/// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_writes_each_register_in_order_with_its_wait() {
    let result = run(&bring_up(8, 0), |imu, delay| imu.configure(delay));
    assert_eq!(result, Ok(()));
}

/// `configure` reads back each bank 0 register that it wrote, and refuses the first one that
/// differs. A part in its reset state gives `PWR_MGMT0` = 0x00, so the sensors are off.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_bank0_register_that_does_not_read_back() {
    let mut steps = bring_up_writes(8, 0);
    steps.push(Step::Read(0x1F, 0x00));
    let result = run(&steps, |imu, delay| imu.configure(delay));
    assert_eq!(
        result,
        Err(Error::ReadBack {
            register: Register::Bank0(0x1F),
            wrote: 0x0F,
            read: 0x00,
        })
    );

    // The watermark is in the compare too.
    let mut steps = bring_up_writes(8, 0);
    steps.extend(read_back(8, 0).into_iter().take(6));
    steps.push(Step::Read(0x29, 0x01));
    let result = run(&steps, |imu, delay| imu.configure(delay));
    assert_eq!(
        result,
        Err(Error::ReadBack {
            register: Register::Bank0(0x29),
            wrote: 8,
            read: 1,
        })
    );
}

/// `configure` reads back each MREG1 register through BLK_SEL_R, MADDR_R and M_R, with a 10 µs
/// wait after the address and after the value, and refuses one that differs. A `FIFO_CONFIG5`
/// at its reset value 0x20 gives 16-bit FIFO data.
/// @relation(SPH-LIB-DEV-032, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_refuses_an_mreg1_register_that_does_not_read_back() {
    let mut steps = bring_up_writes(8, 0);
    steps.extend(read_back(8, 0).into_iter().take(10));
    steps.push(Step::Mreg1Read(0x01, 0x20));
    let result = run(&steps, |imu, delay| imu.configure(delay));
    assert_eq!(
        result,
        Err(Error::ReadBack {
            register: Register::Mreg1(0x01),
            wrote: 0x0B,
            read: 0x20,
        })
    );
}

/// After a `configure` that read back, `health` reads the bank 0 registers of the configuration
/// once each, writes nothing and does not wait. The mock fails the test on a write or a wait.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_reads_the_bank0_configuration_only() {
    let mut steps = bring_up(8, 0);
    steps.extend(read_back(8, 0).into_iter().take(9));
    let result = run(&steps, |imu, delay| {
        imu.configure(delay).expect("the part takes each write");
        imu.health()
    });
    assert_eq!(result, Ok(()));
}

/// `health` finds a part that lost its configuration: after a reset of the part, `PWR_MGMT0`
/// reads 0x00, and the watermark reads its reset value 0.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_register_that_changed() {
    let mut steps = bring_up(8, 0);
    steps.push(Step::Read(0x1F, 0x00));
    let result = run(&steps, |imu, delay| {
        imu.configure(delay).expect("the part takes each write");
        imu.health()
    });
    assert_eq!(
        result,
        Err(Error::ConfigurationLost {
            register: Register::Bank0(0x1F),
            wrote: 0x0F,
            read: 0x00,
        })
    );

    let mut steps = bring_up(8, 0);
    steps.extend(read_back(8, 0).into_iter().take(6));
    steps.push(Step::Read(0x29, 0x00));
    let result = run(&steps, |imu, delay| {
        imu.configure(delay).expect("the part takes each write");
        imu.health()
    });
    assert_eq!(
        result,
        Err(Error::ConfigurationLost {
            register: Register::Bank0(0x29),
            wrote: 8,
            read: 0,
        })
    );
}

/// `health` before `configure`, or after a `configure` that failed, has no configuration to
/// compare, and gives an error with no bus traffic.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_without_a_configuration_fails_with_no_bus_traffic() {
    assert_eq!(run(&[], |imu, _| imu.health()), Err(Error::NotConfigured));
    let mut steps = bring_up_writes(8, 0);
    steps.push(Step::Read(0x1F, 0x00));
    let result = run(&steps, |imu, delay| {
        assert!(imu.configure(delay).is_err());
        imu.health()
    });
    assert_eq!(result, Err(Error::NotConfigured));
}

/// A bus error in the health check gives the bus error.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_gives_a_bus_error() {
    let mut imu = Icm42670p::new(FailingDevice::new(usize::MAX));
    imu.configure(&mut NoopDelay::new())
        .expect("the model takes each write");
    let configure_transactions = imu.release().count;
    let mut imu = Icm42670p::new(FailingDevice::new(configure_transactions));
    imu.configure(&mut NoopDelay::new())
        .expect("the model takes each write");
    assert_eq!(imu.health(), Err(BUS_ERROR));
    assert_eq!(imu.health(), Ok(()));
}

/// `configure` reads WHO_AM_I before its first write, and refuses a part with a different
/// identity with no write. The value 0x47 is the identity of the ICM-42688-P.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_wrong_identity_with_no_write() {
    for who in [0x47, 0x00, 0xFF] {
        let result = run(&[Step::Read(0x75, who)], |imu, delay| imu.configure(delay));
        assert_eq!(result, Err(Error::Identity(who)), "{who:#04x}");
    }
}

/// The total wait of the slowest `configure` that succeeds is the 81.09 ms that the module
/// documentation states: a reset that ends at the fifth poll, then each wait of the bring-up and
/// of the read-back.
/// @relation(SPH-LIB-DEV-037, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn the_worst_case_wait_of_configure_is_81_09_ms() {
    let mut steps = vec![
        Step::Read(0x75, 0x67),
        Step::Write(0x02, 0x10),
        Step::WaitMs(1),
    ];
    for _ in 0..4 {
        steps.extend(reset_poll(0x67, 0x00, 0x10));
        steps.push(Step::WaitMs(10));
    }
    steps.extend(reset_poll(0x67, 0x10, 0x00));
    // The bring-up without its identity read and its reset, which the lines above give.
    steps.extend(bring_up(8, 0).into_iter().skip(1 + reset_ok().len()));
    let total_us: u64 = steps
        .iter()
        .map(|step| match step {
            Step::WaitMs(ms) => u64::from(*ms) * 1000,
            Step::WaitUs(us) => u64::from(*us),
            Step::Mreg1(..) => 10,
            Step::Mreg1Read(..) => 20,
            _ => 0,
        })
        .sum();
    assert_eq!(total_us, 81_090);
    assert_eq!(run(&steps, |imu, delay| imu.configure(delay)), Ok(()));
}

/// The watermark is in packets, low byte first and then bits 11:8 (C++
/// `FIFOWatermarkConfiguration`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn the_watermark_is_written_in_packets() {
    assert_eq!(watermark_registers(1), Some([1, 0]));
    assert_eq!(watermark_registers(8), Some([8, 0]));
    assert_eq!(watermark_registers(32), Some([32, 0]));
    assert_eq!(watermark_registers(MAX_WATERMARK), Some([50, 0]));
    for watermark in [1, 32, MAX_WATERMARK] {
        let result = run(&bring_up(watermark as u8, 0), |imu, delay| {
            imu.configure_fifo(delay, watermark)
        });
        assert_eq!(result, Ok(()), "{watermark}");
    }
}

/// A watermark of zero or above the FIFO capacity of 50 packets fails before any bus traffic.
/// The C++ schema limit 100, the C++ value 255 and the value 256, which the C++ `uint8_t`
/// parameter truncates to 0, each fail.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn a_watermark_out_of_range_fails_with_no_bus_traffic() {
    assert_eq!(MAX_WATERMARK, 50);
    for watermark in [0, MAX_WATERMARK + 1, 100, 255, 256, u16::MAX] {
        assert_eq!(watermark_registers(watermark), None);
        let result = run(&[], |imu, delay| imu.configure_fifo(delay, watermark));
        assert_eq!(result, Err(Error::Watermark(watermark)));
    }
}

/// The FIFO count reads FIFO_COUNTL first, because that read latches both bytes, and then
/// FIFO_COUNTH. The values are those of the C++ `FIFOCountReading`, `FIFOCountErrorHandling`,
/// `FifoCountValidation` and `FifoCountMaximum`. The mock fails the test if the order differs.
/// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn fifo_count_reads_the_latching_low_byte_first() {
    for (high, low, expected) in [
        (0x01, 0x40, 0x0140),
        (0, 0, 0),
        (0x01, 0x23, 0x0123),
        (0xFF, 0xFF, 0xFFFF),
    ] {
        let steps = [Step::Read(0x3E, low), Step::Read(0x3D, high)];
        assert_eq!(run(&steps, |imu, _| imu.fifo_count()), Ok(expected));
    }
}

/// `read_fifo` reads the packets that the count gives and that fit in the buffer, in one
/// transaction. The count is in packets.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn read_fifo_reads_only_the_packets_that_fit() {
    let data: std::vec::Vec<u8> = (0..60).collect();
    let steps = [
        Step::Read(REG_FIFO_COUNTL, 0x10),
        Step::Read(REG_FIFO_COUNTH, 0x00),
        Step::Bulk(data.clone()),
    ];
    let mut out = [0u8; 3 * FIFO_PACKET_LEN + 7];
    assert_eq!(run(&steps, |imu, _| imu.read_fifo(&mut out)), Ok(3));
    assert_eq!(&out[..60], &data[..]);
    assert_eq!(&out[60..], &[0u8; 7]);

    let steps = [
        Step::Read(REG_FIFO_COUNTL, 2),
        Step::Read(REG_FIFO_COUNTH, 0x00),
        Step::Bulk(data[..40].to_vec()),
    ];
    assert_eq!(run(&steps, |imu, _| imu.read_fifo(&mut out)), Ok(2));
}

/// An empty FIFO, or a buffer smaller than a packet, reads no data and gives no error (C++
/// `FIFODataReading` and `InvalidFIFODataHandling`, where the C++ code throws). A read is one
/// check of the FIFO count, and no wait: with no new packet, it gives 0 packets.
/// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_fifo_reads_nothing_without_a_packet_that_fits() {
    let mut out = [0u8; 2 * FIFO_PACKET_LEN];
    let steps = [
        Step::Read(REG_FIFO_COUNTL, 0),
        Step::Read(REG_FIFO_COUNTH, 0),
    ];
    assert_eq!(run(&steps, |imu, _| imu.read_fifo(&mut out)), Ok(0));
    let mut small = [0u8; 10];
    let steps = [
        Step::Read(REG_FIFO_COUNTL, 1),
        Step::Read(REG_FIFO_COUNTH, 0),
    ];
    assert_eq!(run(&steps, |imu, _| imu.read_fifo(&mut small)), Ok(0));
}

/// The flush writes FIFO_FLUSH, waits 2 µs, and reads the flush bit until it is clear (C++
/// `FifoFlushOperation` and `FIFOFlushReturnValues`).
/// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn flush_fifo_waits_for_the_flush_bit_to_clear() {
    let steps = [
        Step::Write(0x02, 0x04),
        Step::WaitUs(2),
        Step::Read(0x02, 0x00),
    ];
    assert_eq!(run(&steps, |imu, d| imu.flush_fifo(d)), Ok(()));
    let steps = [
        Step::Write(0x02, 0x04),
        Step::WaitUs(2),
        Step::Read(0x02, 0x04),
        Step::WaitUs(2),
        Step::Read(0x02, 0x10),
    ];
    assert_eq!(run(&steps, |imu, d| imu.flush_fifo(d)), Ok(()));
}

/// A flush bit that stays set fails after five reads, with no reset and no new configuration
/// (C++ `FIFOFlushRecoveryScenarios`, where the C++ code configures the device again).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn flush_fifo_poll_is_bounded_to_five_attempts() {
    let mut steps = vec![Step::Write(0x02, 0x04)];
    for _ in 0..5 {
        steps.push(Step::WaitUs(2));
        steps.push(Step::Read(0x02, 0x04));
    }
    assert_eq!(
        run(&steps, |imu, d| imu.flush_fifo(d)),
        Err(Error::FlushIncomplete)
    );
}

/// INT_STATUS bit 1 reports a FIFO overflow; the reset-done and threshold bits do not.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn fifo_overflowed_reads_the_full_bit_of_int_status() {
    let check = |status| run(&[Step::Read(0x3A, status)], |imu, _| imu.fifo_overflowed());
    assert_eq!(check(0x02), Ok(true));
    assert_eq!(check(0x16), Ok(true));
    assert_eq!(check(0x14), Ok(false));
    let status = run(&[Step::Read(0x3A, 0x14)], |imu, _| imu.interrupt_status());
    assert_eq!(status, Ok(0x14));
}

/// The self-test runs each step also after a wrong identity, and gives the first failure (C++
/// `SelfTestScenarios`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn self_test_runs_each_step_and_gives_the_first_failure() {
    let script = |id, flush| {
        vec![
            Step::Read(0x75, id),
            Step::Read(0x3E, 0),
            Step::Read(0x3D, 0),
            Step::Write(0x02, 0x04),
            Step::WaitUs(2),
            Step::Read(0x02, flush),
        ]
    };
    assert_eq!(run(&script(0x67, 0), |imu, d| imu.self_test(d)), Ok(()));
    assert_eq!(
        run(&script(0xFF, 0), |imu, d| imu.self_test(d)),
        Err(Error::Identity(0xFF))
    );
    let mut stuck = script(0x67, 0x04);
    for _ in 0..4 {
        stuck.push(Step::WaitUs(2));
        stuck.push(Step::Read(0x02, 0x04));
    }
    assert_eq!(
        run(&stuck, |imu, d| imu.self_test(d)),
        Err(Error::FlushIncomplete)
    );
}

/// A model of a healthy device that ends its reset at once, and that fails the transaction with
/// the index `fail_at`. Each register holds the last value written to it, MREG1 included. It
/// counts the transactions.
struct FailingDevice {
    count: usize,
    fail_at: usize,
    bank0: [u8; 128],
    mreg1: [u8; 256],
}

impl FailingDevice {
    fn new(fail_at: usize) -> Self {
        Self {
            count: 0,
            fail_at,
            bank0: [0; 128],
            mreg1: [0; 256],
        }
    }

    /// Store a register write. A write of `M_W` goes to the MREG1 register that `MADDR_W` names.
    fn write(&mut self, reg: u8, value: u8) {
        self.bank0[usize::from(reg)] = value;
        if reg == REG_M_W {
            self.mreg1[usize::from(self.bank0[usize::from(REG_MADDR_W)])] = value;
        }
    }

    /// The answer to a register read: the identity, the reset-done status, a clear reset bit,
    /// the MREG1 register that `MADDR_R` names, or the stored value.
    fn answer(&self, reg: u8) -> u8 {
        match reg {
            REG_WHO_AM_I => WHO_AM_I_VALUE,
            REG_INT_STATUS => INT_STATUS_RESET_DONE,
            REG_SIGNAL_PATH_RESET => 0,
            REG_M_R => self.mreg1[usize::from(self.bank0[usize::from(REG_MADDR_R)])],
            _ => self.bank0[usize::from(reg)],
        }
    }
}

impl embedded_hal::spi::ErrorType for FailingDevice {
    type Error = embedded_hal::spi::ErrorKind;
}

impl SpiDevice for FailingDevice {
    fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), Self::Error> {
        let index = self.count;
        self.count += 1;
        if index == self.fail_at {
            return Err(embedded_hal::spi::ErrorKind::Other);
        }
        let mut reg = 0;
        for operation in operations {
            match operation {
                Operation::Write([address, value]) => self.write(*address, *value),
                Operation::Write(bytes) => reg = bytes[0] & !READ,
                Operation::Read(bytes) => bytes.fill(self.answer(reg)),
                _ => {}
            }
        }
        Ok(())
    }
}

const BUS_ERROR: Error<embedded_hal::spi::ErrorKind> =
    Error::Bus(embedded_hal::spi::ErrorKind::Other);

/// A bus error in any transaction of the bring-up, the MREG1 writes included, stops it at once,
/// and the error reaches the caller (C++ `ConfigurationFailures`, `ConfigurationWithSPIErrors`
/// and `ConfigurationWithMRegErrors`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn a_bus_error_stops_the_bring_up() {
    let transactions: usize = bring_up(8, 0)
        .iter()
        .map(|step| match step {
            Step::WaitMs(_) | Step::WaitUs(_) => 0,
            Step::Mreg1(..) | Step::Mreg1Read(..) => 3,
            _ => 1,
        })
        .sum();
    for fail_at in 0..transactions {
        let mut imu = Icm42670p::new(FailingDevice::new(fail_at));
        assert_eq!(
            imu.configure(&mut NoopDelay::new()),
            Err(BUS_ERROR),
            "{fail_at}"
        );
        assert_eq!(
            imu.release().count,
            fail_at + 1,
            "no transaction after the error"
        );
    }
    let mut imu = Icm42670p::new(FailingDevice::new(usize::MAX));
    assert_eq!(imu.configure(&mut NoopDelay::new()), Ok(()));
    assert_eq!(imu.release().count, transactions);
}

/// A bus error on a read of the identity, of the count, of the FIFO, of the status or of the
/// flush bit gives an error, never a value (C++ `SensorIdCheckError`, `FifoReadWithSPIErrors`
/// and `SensorInitializeWithSPIErrors`).
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[test]
fn a_bus_error_on_a_read_gives_an_error_not_a_value() {
    let mut imu = Icm42670p::new(FailingDevice::new(0));
    assert_eq!(imu.probe(), Err(BUS_ERROR));
    for fail_at in [0, 1] {
        let mut imu = Icm42670p::new(FailingDevice::new(fail_at));
        assert_eq!(imu.fifo_count(), Err(BUS_ERROR), "{fail_at}");
    }
    let mut out = [0u8; FIFO_PACKET_LEN];
    let mut imu = Icm42670p::new(FailingDevice::new(0));
    assert_eq!(imu.read_fifo(&mut out), Err(BUS_ERROR));
    let mut imu = Icm42670p::new(FailingDevice::new(0));
    assert_eq!(imu.fifo_overflowed(), Err(BUS_ERROR));
    let mut imu = Icm42670p::new(FailingDevice::new(0));
    assert_eq!(imu.interrupt_status(), Err(BUS_ERROR));
    for fail_at in [0, 1] {
        let mut imu = Icm42670p::new(FailingDevice::new(fail_at));
        assert_eq!(imu.flush_fifo(&mut NoopDelay::new()), Err(BUS_ERROR));
    }
    // The reset is one write and one poll attempt of three reads.
    for fail_at in 0..4 {
        let mut imu = Icm42670p::new(FailingDevice::new(fail_at));
        assert_eq!(
            imu.reset(&mut NoopDelay::new()),
            Err(BUS_ERROR),
            "{fail_at}"
        );
    }
}

/// Each register that `configure`, `flush_fifo` and `self_test` write, directly in bank 0 or
/// through `M_W` in MREG1, is one that the data sheet documents as writable, and each reserved
/// field keeps its reset value (DS-000451, the note before the register descriptions).
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_reserved_bits() {
    // (register, reserved mask, reset value of the reserved bits).
    let bank0: [(u8, u8, u8); 14] = [
        (REG_SIGNAL_PATH_RESET, 0xEB, 0x00),
        (REG_INT_CONFIG, 0xC0, 0x00),
        (REG_PWR_MGMT0, 0x60, 0x00),
        (REG_GYRO_CONFIG0, 0x90, 0x00),
        (REG_ACCEL_CONFIG0, 0x90, 0x00),
        (REG_GYRO_CONFIG1, 0xF8, 0x30),
        (REG_ACCEL_CONFIG1, 0x88, 0x00),
        (REG_FIFO_CONFIG1, 0xFC, 0x00),
        (REG_FIFO_CONFIG2, 0x00, 0x00),
        (REG_FIFO_CONFIG3, 0xF0, 0x00),
        (REG_INT_SOURCE0, 0x00, 0x00),
        (REG_INTF_CONFIG0, 0x8F, 0x00),
        (REG_BLK_SEL_W, 0x00, 0x00),
        (REG_MADDR_W, 0x00, 0x00),
    ];
    let mreg1: [(u8, u8, u8); 3] = [
        (MREG1_TMST_CONFIG1, 0xE0, 0x00),
        (MREG1_FIFO_CONFIG5, 0xC0, 0x00),
        (MREG1_INT_CONFIG0, 0xC0, 0x00),
    ];
    let mut imu = Icm42670p::new(crate::test_bus::RecordingSpi::new(FailingDevice::new(
        usize::MAX,
    )));
    imu.configure(&mut NoopDelay::new()).expect("configure");
    let _ = imu.self_test(&mut NoopDelay::new());
    let bus = imu.release();
    let writes = bus.register_writes(READ);
    assert!(!writes.is_empty(), "the bring-up writes");
    let mut mreg_address = 0u8;
    for (register, value) in writes {
        let (list, target): (&[(u8, u8, u8)], u8) = match register {
            REG_M_W => (&mreg1, mreg_address),
            REG_BLK_SEL_R | REG_MADDR_R => continue,
            _ => (&bank0, register),
        };
        if register == REG_MADDR_W {
            mreg_address = value;
        }
        let Some((_, mask, fixed)) = list.iter().find(|(r, _, _)| *r == target) else {
            panic!("write of {value:#04x} to {register:#04x} ({target:#04x}), not writable");
        };
        assert_eq!(
            value & mask,
            *fixed,
            "register {target:#04x} = {value:#04x}"
        );
    }
}

/// `configure` sets INT1 to pulsed mode, push-pull and active high, and routes the FIFO threshold
/// to it (DS-000451, INT_CONFIG and INT_SOURCE0).
/// @relation(SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn configure_puts_the_fifo_threshold_on_int1_as_an_active_high_push_pull_pulse() {
    let mut imu = Icm42670p::new(FailingDevice::new(usize::MAX));
    imu.configure(&mut NoopDelay::new()).expect("configure");
    let int_config = imu.spi.bank0[usize::from(REG_INT_CONFIG)];
    assert_eq!(int_config & 0x04, 0, "INT1_MODE: pulsed");
    assert_eq!(int_config & 0x02, 0x02, "INT1_DRIVE_CIRCUIT: push-pull");
    assert_eq!(int_config & 0x01, 0x01, "INT1_POLARITY: active high");
    assert_eq!(imu.spi.bank0[usize::from(REG_INT_SOURCE0)], 0x04);
}
