// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal_mock::eh1::delay::{CheckedDelay, NoopDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::spi::{Mock as SpiMock, Transaction as SpiTx};

/// The expected accel value of a 20-bit count, from the formula of the specification of the
/// conversion, in f64.
fn accel_of(raw: i32) -> f32 {
    (f64::from(raw) * 9.806_65 / 32768.0) as f32
}

/// The expected gyro value of a 20-bit count, in rad/s.
fn gyro_of(raw: i32) -> f32 {
    (f64::from(raw) * 2000.0 / 16.0 / 32768.0 * core::f64::consts::PI / 180.0) as f32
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

/// The packet of the C++ `SampleParsing` test: header 0x80, distinct data in each byte.
fn sample_parsing_packet() -> [u8; FIFO_PACKET_LEN] {
    [
        0x80, 0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0, 0x11, 0x22, 0x33, 0x44, 0x00, 0x64,
        0x01, 0x00, 0x12, 0x34, 0x56,
    ]
}

/// A packet with the header 0x68 (accel, gyro and timestamp), the accel and gyro words of each
/// axis, the temperature and the timestamp. The extension bytes are zero.
fn packet(accel: [u16; 3], gyro: [u16; 3], temp: i16, ts: u16) -> [u8; FIFO_PACKET_LEN] {
    let mut p = [0u8; FIFO_PACKET_LEN];
    p[0] = 0x68;
    for axis in 0..3 {
        p[1 + 2 * axis..3 + 2 * axis].copy_from_slice(&accel[axis].to_be_bytes());
        p[7 + 2 * axis..9 + 2 * axis].copy_from_slice(&gyro[axis].to_be_bytes());
    }
    p[13..15].copy_from_slice(&temp.to_be_bytes());
    p[15..17].copy_from_slice(&ts.to_be_bytes());
    p
}

/// Each byte of the packet goes to its axis: bits 19:12, bits 11:4, and the nibble of the
/// extension byte, high nibble for accel and low nibble for gyro. A set bit 7 gives a negative
/// count.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn convert_assembles_each_20_bit_axis_from_three_bytes() {
    let s = convert(Part::Icm42688p, &sample_parsing_packet());
    assert_sample(
        &s,
        [0x12341, 0x56783, 0x9ABC5 - 0x10_0000],
        [0xDEF02 - 0x10_0000, 0x11224, 0x33446],
    );
    assert!(s.acceleration_m_s2[2] < 0.0 && s.rotation_rad_s[0] < 0.0);
}

/// A count of one full-scale step decodes into the shared [`Imu`] type in its units: 32768
/// accel counts are 1 g, 9.806 65 m/s², and 32768 gyro counts are 125 dps, in rad/s.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn a_packet_decodes_into_the_shared_imu_type_in_si_units() {
    let p = packet([0x0800, 0xF800, 0], [0x0800, 0, 0xF800], 0, 0);
    let imu: Imu = parse_fifo_packet(Part::Icm42688p, &p)
        .expect("no axis at a rail")
        .expect("valid header")
        .imu;
    assert!(close(imu.acceleration_m_s2[0], 9.806_65));
    assert!(close(imu.acceleration_m_s2[1], -9.806_65));
    assert!(close(imu.rotation_rad_s[0], 125.0_f32.to_radians()));
    assert!(close(imu.rotation_rad_s[2], -125.0_f32.to_radians()));
    assert_eq!(imu.acceleration_m_s2[2], 0.0);
    assert_eq!(imu.rotation_rad_s[1], 0.0);
}

/// Each axis keeps its place and its sign: X, Y and Z of the part in the packet order, with no
/// rotation and no change of sign.
/// @relation(SPH-LIB-DEV-041, scope=function, role=Verifies)
#[test]
fn the_axes_of_the_part_keep_their_order_and_sign() {
    let p = packet([0x0100, 0xFE00, 0x0300], [0xFF00, 0x0200, 0xFD00], 0, 0);
    assert_sample(
        &convert(Part::Icm42688p, &p),
        [0x01000, -0x02000, 0x03000],
        [-0x01000, 0x02000, -0x03000],
    );
}

/// The C++ `SampleParsing` packet has the header 0x80, which marks an empty FIFO, so the parse
/// gives no packet. The temperature and the timestamp still decode from their fields.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn a_packet_with_the_empty_fifo_header_does_not_parse() {
    let p = sample_parsing_packet();
    assert_eq!(parse_fifo_packet(Part::Icm42688p, &p), Ok(None));
    assert!(close(die_temperature_celsius(&p), 100.0 / 132.48 + 25.0));
    assert_eq!(timestamp_us(&p), 0x0100);
    assert_eq!(
        parse_fifo_packet(Part::Icm42688p, &[0xFF; FIFO_PACKET_LEN]),
        Ok(None)
    );
}

/// A packet with the header 0x68 and the 20-bit value of each axis: bits 19:4 in the words, and
/// bits 3:0 in the extension bytes, accel in the high nibble and gyro in the low nibble.
fn packet20(accel: [i32; 3], gyro: [i32; 3]) -> [u8; FIFO_PACKET_LEN] {
    let mut p = [0u8; FIFO_PACKET_LEN];
    p[0] = 0x68;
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

/// The read path refuses a packet with an axis outside the valid range of the 20-bit format of
/// section 12.8: the invalid-sample code -524288, and a value beyond the positive end. The value
/// next to each end passes.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_packet_with_an_axis_outside_the_valid_range_is_refused() {
    for axis in 0..3 {
        for bad in [-524_288, 524_285] {
            let mut accel = [0x1000; 3];
            accel[axis] = bad;
            assert_eq!(
                parse_fifo_packet(Part::Icm42688p, &packet20(accel, [0x1000; 3])),
                Err(IntegrityError::AccelOutOfRange),
                "accel {axis} at {bad}"
            );
        }
        for bad in [-524_288, 524_287] {
            let mut gyro = [0x1000; 3];
            gyro[axis] = bad;
            assert_eq!(
                parse_fifo_packet(Part::Icm42688p, &packet20([0x1000; 3], gyro)),
                Err(IntegrityError::GyroOutOfRange),
                "gyro {axis} at {bad}"
            );
        }
    }
    let inside = packet20([524_280, -524_252, 0], [524_284, -524_254, 0]);
    assert!(matches!(
        parse_fifo_packet(Part::Icm42688p, &inside),
        Ok(Some(_))
    ));
}

/// A value at an end of the valid range gives the saturation error with the bit of each such
/// axis: bits 0 to 2 for accel X, Y and Z, bits 3 to 5 for gyro X, Y and Z.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_packet_with_an_axis_at_an_end_of_the_range_names_the_axis() {
    for axis in 0..3 {
        for end in [-524_256, 524_284] {
            let mut accel = [0x1000; 3];
            accel[axis] = end;
            assert_eq!(
                parse_fifo_packet(Part::Icm42688p, &packet20(accel, [0x1000; 3])),
                Err(IntegrityError::Saturated {
                    channels: 1 << axis
                }),
                "accel {axis} at {end}"
            );
        }
        for end in [-524_256, 524_286] {
            let mut gyro = [0x1000; 3];
            gyro[axis] = end;
            assert_eq!(
                parse_fifo_packet(Part::Icm42688p, &packet20([0x1000; 3], gyro)),
                Err(IntegrityError::Saturated {
                    channels: 1 << (axis + 3)
                }),
                "gyro {axis} at {end}"
            );
        }
    }
    let both = packet20([524_284, 0, 0], [0, 0, -524_256]);
    assert_eq!(
        parse_fifo_packet(Part::Icm42688p, &both),
        Err(IntegrityError::Saturated {
            channels: 0b10_0001
        })
    );
}

/// An axis outside the valid range wins over a saturated axis.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn an_axis_outside_the_range_wins_over_a_saturated_axis() {
    let p = packet20([524_284, 0, 0], [-524_288, 0, 0]);
    assert_eq!(
        parse_fifo_packet(Part::Icm42688p, &p),
        Err(IntegrityError::GyroOutOfRange)
    );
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
    p[0] = 0x60;
    p[13..15].copy_from_slice(&3312i16.to_be_bytes());
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    assert_eq!(
        checker.validate_packet(&p),
        Err(IntegrityError::Saturated { channels: 1 })
    );
    assert_eq!(checker.statistics().saturation_errors, 1);
    assert_eq!(checker.statistics().range_errors, 0);
}

/// A packet with the header 0x68 and no extension parses to the accel, gyro, temperature and
/// timestamp of its fields (C++ `ParseSampleFunction`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn a_valid_packet_parses_to_si_units() {
    let p = packet(
        [0x1234, 0x5678, 0x9ABC],
        [0x2211, 0x4433, 0x6655],
        128,
        0x0550,
    );
    let parsed = parse_fifo_packet(Part::Icm42688p, &p)
        .expect("no axis at a rail")
        .expect("header 0x68 marks accel and gyro data");
    assert_sample(
        &parsed.imu,
        [0x12340, 0x56780, 0x9ABC0 - 0x10_0000],
        [0x22110, 0x44330, 0x66550],
    );
    assert!(close(parsed.die_temperature_celsius, 128.0 / 132.48 + 25.0));
    assert_eq!(parsed.dt_us, 0x0550);
}

/// A header with neither the accel bit nor the gyro bit is a corrupt packet, also when the data
/// are zero (C++ `ParseSampleZeroValues`). The conversion of zero data is zero, 25 °C and 0.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn a_packet_without_accel_or_gyro_data_does_not_parse() {
    let zero = [0u8; FIFO_PACKET_LEN];
    assert_eq!(
        parse_fifo_packet(Part::Icm42688p, &zero),
        Err(IntegrityError::InvalidHeader)
    );
    assert_eq!(convert(Part::Icm42688p, &zero), Imu::default());
    assert_eq!(die_temperature_celsius(&zero), 25.0);
    assert_eq!(timestamp_us(&zero), 0);
    let mut accel_only = zero;
    accel_only[0] = 0x40;
    assert!(matches!(
        parse_fifo_packet(Part::Icm42688p, &accel_only),
        Ok(Some(_))
    ));
    let mut gyro_only = zero;
    gyro_only[0] = 0x20;
    assert!(matches!(
        parse_fifo_packet(Part::Icm42688p, &gyro_only),
        Ok(Some(_))
    ));
}

/// The largest and the smallest counts stay inside ±16 g and ±2000 dps (C++
/// `ParseSampleMaxValues` and `ParseSampleNegativeValues`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn full_scale_counts_stay_inside_the_ranges() {
    let max = packet([0x7FFF, 0, 0], [0x7FFF, 0, 0], 0x00FF, 0xFFFF);
    let s = convert(Part::Icm42688p, &max);
    assert_sample(&s, [0x7FFF0, 0, 0], [0x7FFF0, 0, 0]);
    assert!(s.acceleration_m_s2[0] > 0.0 && s.acceleration_m_s2[0] < 160.0);
    assert!(s.rotation_rad_s[0] > 0.0 && s.rotation_rad_s[0] < 35.0);
    assert_eq!(timestamp_us(&max), 0xFFFF);

    let min = packet([0x8000, 0x8001, 0xFFFF], [0x8000, 0x8001, 0xFFFF], 0, 0);
    let s = convert(Part::Icm42688p, &min);
    assert_sample(&s, [-0x80000, -0x7FFF0, -0x10], [-0x80000, -0x7FFF0, -0x10]);
    assert!(close(s.acceleration_m_s2[0], -16.0 * 9.806_65));
    assert!(close(s.rotation_rad_s[0], -2000.0_f32.to_radians()));
    assert!(s
        .acceleration_m_s2
        .iter()
        .chain(&s.rotation_rad_s)
        .all(|v| *v < 0.0));
}

/// All bytes 0xFF give a count of -1 on each axis, so each value is near zero (C++
/// `DataRangesAndScaling`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn all_bits_set_decode_to_a_count_of_minus_one() {
    let p = [0xFF; FIFO_PACKET_LEN];
    assert_sample(&convert(Part::Icm42688p, &p), [-1; 3], [-1; 3]);
    assert!(close(die_temperature_celsius(&p), -1.0 / 132.48 + 25.0));
}

/// The low four bits come from the extension bytes only: accel from the high nibble, gyro from
/// the low nibble (C++ `TwentyBitDataConversion` and `ParseSampleBoundaryValues`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn the_extension_nibbles_give_the_low_four_bits() {
    let mut p = [0u8; FIFO_PACKET_LEN];
    p[0] = 0x80;
    p[1] = 0xFF;
    p[2] = 0xFF;
    p[17] = 0x7F;
    p[18] = 0x80;
    let s = convert(Part::Icm42688p, &p);
    // Accel X: -16 + 7. Accel Y: 8. Gyro X: the low nibble 0xF of byte 17.
    assert_sample(&s, [-9, 8, 0], [0xF, 0, 0]);

    let boundary = packet([0x0001, 0xFFFF, 0], [0x0001, 0xFFFF, 0], 0x0080, 1);
    assert_sample(
        &convert(Part::Icm42688p, &boundary),
        [16, -16, 0],
        [16, -16, 0],
    );
    assert_eq!(timestamp_us(&boundary), 1);
}

/// The temperature is the signed 16-bit field divided by 132.48, plus 25 °C (C++
/// `ParseSampleTemperatureRange`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn temperature_decodes_from_the_signed_16_bit_field() {
    for (raw, expected) in [(0i16, 25.0f32), (1024, 32.729), (-1024, 17.271)] {
        let p = packet([0; 3], [0; 3], raw, 0);
        let t = die_temperature_celsius(&p);
        assert!((t - expected).abs() < 0.001, "raw {raw}: {t}");
    }
}

/// The timestamp is the big-endian 16-bit field, with no scale (C++ `ParsedTimestampOrdering`
/// and `TimestampConsistency`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn timestamp_is_the_raw_big_endian_field() {
    for i in 1..=5u16 {
        let p = packet([0x1000, 0, 0], [0; 3], 100, 100 * i);
        assert_eq!(
            parse_fifo_packet(Part::Icm42688p, &p).map(|x| x.map(|x| x.dt_us)),
            Ok(Some(100 * i))
        );
    }
    let mut p = [0x42; FIFO_PACKET_LEN];
    p[0] = 0x80;
    assert_eq!(timestamp_us(&p), 0x4242);
}

/// A 16-bit word is big-endian and signed (C++ `CombineHelper`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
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

/// The C++ `createValidSample`: accel and gyro data, a timestamp and a temperature of 50 °C.
fn valid_packet(ts: u16) -> [u8; FIFO_PACKET_LEN] {
    let mut p = packet([0x1000, 0x2000, 0x3000], [0x0500, 0x0600, 0x0700], 3312, ts);
    p[0] = 0x60;
    p
}

/// A packet with data, a temperature in range and plausible axes passes.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_accepts_a_valid_packet() {
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    assert_eq!(checker.validate_packet(&valid_packet(1000)), Ok(()));
}

/// Header bit 7 marks an empty FIFO; a header without the accel and gyro bits is invalid.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_rejects_an_empty_or_an_invalid_header() {
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    let mut p = valid_packet(1000);
    p[0] = 0x80;
    assert_eq!(checker.validate_packet(&p), Err(IntegrityError::FifoEmpty));
    p[0] = 0x00;
    assert_eq!(
        checker.validate_packet(&p),
        Err(IntegrityError::InvalidHeader)
    );
}

/// A temperature below -40 °C or above 85 °C fails.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_rejects_a_temperature_out_of_range() {
    for celsius in [-50.0, 100.0] {
        let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
        let raw = ((celsius - 25.0) * 132.48) as i16;
        let mut p = valid_packet(1000);
        p[13..15].copy_from_slice(&raw.to_be_bytes());
        assert_eq!(
            checker.validate_packet(&p),
            Err(IntegrityError::TemperatureOutOfRange),
            "{celsius} °C"
        );
    }
}

/// The integer limits of the temperature check give the same result as the formula
/// `raw / 132.48 + 25` in f64, for each 16-bit value.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_temperature_limits_match_the_formula_for_each_value() {
    for raw in i16::MIN..=i16::MAX {
        let celsius = f64::from(raw) / 132.48 + 25.0;
        let in_range = (-40.0..=85.0).contains(&celsius);
        assert_eq!(
            (TEMP_RAW_MIN..=TEMP_RAW_MAX_85_C).contains(&raw),
            in_range,
            "{raw}"
        );
    }
}

/// A timestamp jump of more than 1000 fails; a wrap of the 16-bit field passes.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_rejects_a_timestamp_jump_and_accepts_a_wrap() {
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    assert_eq!(checker.validate_packet(&valid_packet(1000)), Ok(()));
    assert_eq!(
        checker.validate_packet(&valid_packet(5000)),
        Err(IntegrityError::TimestampDiscontinuity)
    );

    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    assert_eq!(checker.validate_packet(&valid_packet(65530)), Ok(()));
    assert_eq!(checker.validate_packet(&valid_packet(10)), Ok(()));
}

/// A timestamp that fails does not replace the previous one, so the next good packet passes.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_keeps_the_last_good_timestamp_after_a_jump() {
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    assert_eq!(checker.validate_packet(&valid_packet(1000)), Ok(()));
    assert!(checker.validate_packet(&valid_packet(5000)).is_err());
    assert_eq!(checker.validate_packet(&valid_packet(1010)), Ok(()));
}

/// Nine identical packets pass; the tenth fails as stuck.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_rejects_the_tenth_identical_packet_as_stuck() {
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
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

/// The stuck check counts the equal packets among the last ten, not in a run. Two different
/// packets in each ten keep the count below nine; one is not sufficient.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_counts_equal_packets_among_the_last_ten() {
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    let mut p = valid_packet(1000);
    for i in 0..30u8 {
        p[16] = i;
        p[2] = if i % 5 == 4 { 0x01 } else { 0x00 };
        assert_eq!(checker.validate_packet(&p), Ok(()), "packet {i}");
    }

    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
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

/// An accel axis outside the valid range fails as an accel error; a gyro axis that holds the
/// invalid code fails as a gyro error.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_rejects_an_axis_outside_the_valid_range() {
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    let mut p = valid_packet(1000);
    p[1] = 0x7F;
    p[2] = 0xFF;
    p[17] = 0xD0;
    assert_eq!(
        checker.validate_packet(&p),
        Err(IntegrityError::AccelOutOfRange)
    );

    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    let mut p = valid_packet(1000);
    p[11] = 0x80;
    p[12] = 0x00;
    assert_eq!(
        checker.validate_packet(&p),
        Err(IntegrityError::GyroOutOfRange)
    );
}

/// A batch of good packets passes; a batch with a bad packet gives the index of that packet.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_batch_gives_the_index_of_the_first_bad_packet() {
    let batch: std::vec::Vec<_> = (0..5).map(|i| valid_packet(1000 + i * 10)).collect();
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    assert_eq!(checker.validate_batch(&batch), Ok(()));

    let mut bad = batch.clone();
    bad[2][0] = 0x80;
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    assert_eq!(
        checker.validate_batch(&bad),
        Err((2, IntegrityError::FifoEmpty))
    );
}

/// A reset forgets the last timestamp, so a jump after it passes.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_reset_forgets_the_last_timestamp() {
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    assert_eq!(checker.validate_packet(&valid_packet(1000)), Ok(()));
    checker.reset();
    assert_eq!(checker.validate_packet(&valid_packet(5000)), Ok(()));
}

/// The statistics count each packet and each failure, and each kind of failure.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn integrity_statistics_count_packets_and_failures() {
    let mut checker = FifoIntegrityChecker::new(Part::Icm42688p);
    assert_eq!(checker.statistics(), IntegrityStatistics::default());
    assert_eq!(checker.validate_packet(&valid_packet(1000)), Ok(()));
    let mut empty = valid_packet(1010);
    empty[0] = 0x80;
    assert!(checker.validate_packet(&empty).is_err());
    assert!(checker.validate_packet(&valid_packet(9000)).is_err());
    let stats = checker.statistics();
    assert_eq!(stats.total_packets_checked, 3);
    assert_eq!(stats.packets_failed, 2);
    assert_eq!(stats.timestamp_errors, 1);
    assert_eq!(stats.temperature_errors, 0);
}

/// One step of a scripted bus: a register write with its settle wait, a register read with its
/// answer, a bulk read of the FIFO, or a wait.
#[derive(Clone)]
enum Step {
    Write(u8, u8),
    Read(u8, u8),
    Bulk(std::vec::Vec<u8>),
    Wait(u32),
}

/// Give the SPI and the delay expectations of a script.
fn expectations(steps: &[Step]) -> (std::vec::Vec<SpiTx<u8>>, std::vec::Vec<DelayTx>) {
    let mut spi = std::vec::Vec::new();
    let mut delay = std::vec::Vec::new();
    for step in steps {
        match step {
            Step::Write(reg, val) => {
                spi.push(SpiTx::transaction_start());
                spi.push(SpiTx::write_vec(vec![*reg, *val]));
                spi.push(SpiTx::transaction_end());
                delay.push(DelayTx::delay_ms(WRITE_SETTLE_MS));
            }
            Step::Read(reg, answer) => {
                spi.push(SpiTx::transaction_start());
                spi.push(SpiTx::write_vec(vec![*reg | READ]));
                spi.push(SpiTx::read_vec(vec![*answer]));
                spi.push(SpiTx::transaction_end());
            }
            Step::Bulk(bytes) => {
                spi.push(SpiTx::transaction_start());
                spi.push(SpiTx::write_vec(vec![REG_FIFO_DATA | READ]));
                spi.push(SpiTx::read_vec(bytes.clone()));
                spi.push(SpiTx::transaction_end());
            }
            Step::Wait(ms) => delay.push(DelayTx::delay_ms(*ms)),
        }
    }
    (spi, delay)
}

/// The parts that a driver of the ICM-42688-P accepts.
const ICM42688P_ONLY: &[Part] = &[Part::Icm42688p];

/// The WHO_AM_I value of the ICM-42688-P.
const WHO_AM_I_VALUE: u8 = 0x47;

/// Run `f` on a driver of the ICM-42688-P over a mock that expects `steps`, and check that each
/// step happened.
fn run<T>(
    steps: &[Step],
    f: impl FnOnce(&mut Icm42688p<SpiMock<u8>>, &mut CheckedDelay) -> T,
) -> T {
    run_accepting(ICM42688P_ONLY, steps, f)
}

/// Run `f` on a driver that accepts the parts `accepted`, over a mock that expects `steps`, and
/// check that each step happened.
fn run_accepting<T>(
    accepted: &'static [Part],
    steps: &[Step],
    f: impl FnOnce(&mut Icm42688p<SpiMock<u8>>, &mut CheckedDelay) -> T,
) -> T {
    let (spi, delay) = expectations(steps);
    let mut imu = Icm42688p::new(SpiMock::new(&spi), accepted);
    let mut delay = CheckedDelay::new(&delay);
    let result = f(&mut imu, &mut delay);
    imu.release().done();
    delay.done();
    result
}

/// The full bring-up of the ICM-42688-P, register by register and wait by wait.
fn bring_up(watermark_low: u8, watermark_high: u8) -> std::vec::Vec<Step> {
    bring_up_part(WHO_AM_I_VALUE, &[], watermark_low, watermark_high)
}

/// The reset value of INTF_CONFIG1 (DS-000440).
const INTF_CONFIG1_RESET: u8 = 0x91;
/// INTF_CONFIG1 with bits 7 and 6 at 0b01 (AFSR off) and the low bits of the reset value.
const INTF_CONFIG1_AFSR_OFF: u8 = 0x51;

/// The steps that turn AFSR off on a part that has the defect: read INTF_CONFIG1, write it with
/// bits 7:6 = 0b01, and read it back (SPH-LIB-DEV-048). None on the IIM-42653.
fn afsr_steps(who: u8) -> std::vec::Vec<Step> {
    use Step::{Read, Write};
    if who == WHO_AM_I_IIM42653 {
        return vec![];
    }
    vec![
        Read(REG_INTF_CONFIG1, INTF_CONFIG1_RESET),
        Write(REG_INTF_CONFIG1, INTF_CONFIG1_AFSR_OFF),
        Read(REG_INTF_CONFIG1, INTF_CONFIG1_AFSR_OFF),
    ]
}

/// The full bring-up of a part with the WHO_AM_I value `who` and the extra bank 2 registers
/// `bank2_extra`, register by register and wait by wait.
fn bring_up_part(
    who: u8,
    bank2_extra: &[(u8, u8)],
    watermark_low: u8,
    watermark_high: u8,
) -> std::vec::Vec<Step> {
    use Step::{Read, Wait, Write};
    let mut steps = vec![
        // Identity before the first write, then soft reset and identity.
        Read(REG_WHO_AM_I, who),
        Write(REG_DEVICE_CONFIG, 0x01),
        Wait(100),
        Read(REG_WHO_AM_I, who),
        // Sensors off, anti-alias filters in banks 1 and 2, UI filter in bank 0.
        Write(REG_BANK_SEL, 0x00),
        Write(REG_PWR_MGMT0, 0x00),
        Wait(20),
        Write(REG_BANK_SEL, 0x01),
        Write(0x0B, 0xA0),
        Write(0x0C, 0x0D),
        Write(0x0D, 0xAA),
        Write(0x0E, 0x80),
        Wait(20),
        Read(REG_BANK_SEL, 0x01),
        Read(0x0B, 0xA0),
        Read(0x0C, 0x0D),
        Read(0x0D, 0xAA),
        Read(0x0E, 0x80),
        Write(REG_BANK_SEL, 0x02),
        Write(0x03, 0x1A),
        Write(0x04, 0xAA),
        Write(0x05, 0x80),
    ];
    steps.extend(bank2_extra.iter().map(|&(reg, val)| Write(reg, val)));
    steps.extend([
        Wait(20),
        Read(REG_BANK_SEL, 0x02),
        Read(0x03, 0x1A),
        Read(0x04, 0xAA),
        Read(0x05, 0x80),
    ]);
    steps.extend(bank2_extra.iter().map(|&(reg, val)| Read(reg, val)));
    steps.extend([
        Write(REG_BANK_SEL, 0x00),
        Write(REG_GYRO_ACCEL_CONFIG0, 0xFF),
        Wait(20),
        // Interrupt pin, clear options, and each source off.
        Write(REG_INT_CONFIG, 0x03),
        Write(REG_INT_CONFIG0, 0x0C),
        Write(REG_INT_CONFIG1, 0x00),
        Write(REG_INT_SOURCE0, 0x00),
        Write(REG_INT_SOURCE1, 0x00),
        // FIFO mode, timestamp, watermark, content; then the threshold to INT1.
        Write(REG_FIFO_CONFIG, 0x80),
        Write(REG_TMST_CONFIG, 0x25),
        Write(REG_FIFO_CONFIG2, watermark_low),
        Write(REG_FIFO_CONFIG3, watermark_high),
        Write(REG_FIFO_CONFIG1, 0x17),
        Wait(5),
        Write(REG_INT_SOURCE0, 0x04),
        Read(REG_INT_STATUS, 0x10),
    ]);
    // AFSR off before the sensors turn on (SPH-LIB-DEV-048).
    steps.extend(afsr_steps(who));
    steps.extend(sensors_on());
    // Read-back of bank 0.
    steps.extend(bank0_reads(watermark_low, watermark_high));
    steps
}

/// The sensors on in low-noise mode, then the range and the data rate of each.
fn sensors_on() -> [Step; 6] {
    use Step::{Wait, Write};
    [
        Write(REG_PWR_MGMT0, 0x0F),
        Wait(20),
        Write(REG_GYRO_CONFIG0, 0x05),
        Wait(20),
        Write(REG_ACCEL_CONFIG0, 0x05),
        Wait(20),
    ]
}

/// The reads of the bank 0 configuration, each with the value that `configure` wrote. The
/// read-back of `configure` and `health` both give them.
fn bank0_reads(watermark_low: u8, watermark_high: u8) -> std::vec::Vec<Step> {
    use Step::Read;
    vec![
        Read(REG_BANK_SEL, 0x00),
        Read(REG_PWR_MGMT0, 0x0F),
        Read(REG_GYRO_CONFIG0, 0x05),
        Read(REG_ACCEL_CONFIG0, 0x05),
        Read(REG_GYRO_ACCEL_CONFIG0, 0xFF),
        Read(REG_INT_CONFIG, 0x03),
        Read(REG_INT_CONFIG0, 0x0C),
        Read(REG_INT_CONFIG1, 0x00),
        Read(REG_INT_SOURCE0, 0x04),
        Read(REG_INT_SOURCE1, 0x00),
        Read(REG_FIFO_CONFIG, 0x80),
        Read(REG_FIFO_CONFIG1, 0x17),
        Read(REG_FIFO_CONFIG2, watermark_low),
        Read(REG_FIFO_CONFIG3, watermark_high),
    ]
}

/// The probe reads WHO_AM_I in one transaction: the read address, then one data byte.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn probe_reads_who_am_i() {
    let id = run(&[Step::Read(0x75, 0x47)], |imu, _| imu.probe());
    assert_eq!(id, Ok(WHO_AM_I_VALUE));
}

/// The reset writes DEVICE_CONFIG, waits, and fails on a wrong identity.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn reset_fails_on_a_wrong_identity() {
    let steps = [
        Step::Write(REG_DEVICE_CONFIG, 0x01),
        Step::Wait(100),
        Step::Read(REG_WHO_AM_I, 0xFF),
    ];
    assert_eq!(
        run(&steps, |imu, delay| imu.reset(delay)),
        Err(Error::Identity(0xFF))
    );
}

/// `configure` gives the full bring-up: the identity, each register value in order, each wait
/// from the delay of the caller, the default watermark of 10 packets, and the read-back of each
/// register that it wrote.
/// @relation(SPH-LIB-DEV-018, SPH-LIB-DEV-014, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_writes_each_register_in_order_with_its_wait() {
    let result = run(&bring_up(200, 0), |imu, delay| imu.configure(delay));
    assert_eq!(result, Ok(()));
}

/// The watermark in packets becomes a threshold in bytes, low byte first and then bits 11:8.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn the_watermark_is_written_in_bytes() {
    assert_eq!(watermark_registers(1), Some([20, 0]));
    assert_eq!(watermark_registers(10), Some([0xC8, 0x00]));
    assert_eq!(watermark_registers(13), Some([0x04, 0x01]));
    assert_eq!(watermark_registers(MAX_WATERMARK), Some([0xD0, 0x07]));
    let result = run(&bring_up(0xD0, 0x07), |imu, delay| {
        imu.configure_fifo(delay, MAX_WATERMARK)
    });
    assert_eq!(result, Ok(()));
}

/// A watermark of zero or above the limit fails before any bus traffic.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn a_watermark_out_of_range_fails_with_no_bus_traffic() {
    for watermark in [0, MAX_WATERMARK + 1, u16::MAX] {
        assert_eq!(watermark_registers(watermark), None);
        let result = run(&[], |imu, delay| imu.configure_fifo(delay, watermark));
        assert_eq!(result, Err(Error::Watermark(watermark)));
    }
}

/// The FIFO count reads FIFO_COUNTL first, because that read latches both bytes, and then the
/// latched FIFO_COUNTH. The two bytes therefore come from one count.
/// @relation(SPH-LIB-DEV-018, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn fifo_count_reads_the_latching_low_byte_first() {
    for (high, low, expected) in [
        (0x01, 0x40, 320),
        (0, 0, 0),
        (0x01, 0x23, 0x0123),
        (0xFF, 0xFF, 0xFFFF),
    ] {
        let steps = [Step::Read(0x2F, low), Step::Read(0x2E, high)];
        assert_eq!(run(&steps, |imu, _| imu.fifo_count()), Ok(expected));
    }
}

/// `read_fifo` reads the whole packets that are in the FIFO and that fit in the buffer, in one
/// transaction.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn read_fifo_reads_only_whole_packets_that_fit() {
    let data: std::vec::Vec<u8> = (0..60).collect();
    let steps = [
        Step::Read(REG_FIFO_COUNTL, 0x40),
        Step::Read(REG_FIFO_COUNTH, 0x01),
        Step::Bulk(data.clone()),
    ];
    let mut out = [0u8; 3 * FIFO_PACKET_LEN + 7];
    assert_eq!(run(&steps, |imu, _| imu.read_fifo(&mut out)), Ok(3));
    assert_eq!(&out[..60], &data[..]);
    assert_eq!(&out[60..], &[0u8; 7]);

    let steps = [
        Step::Read(REG_FIFO_COUNTL, 41),
        Step::Read(REG_FIFO_COUNTH, 0x00),
        Step::Bulk(data[..40].to_vec()),
    ];
    assert_eq!(run(&steps, |imu, _| imu.read_fifo(&mut out)), Ok(2));
}

/// An empty FIFO, a part of a packet, or a buffer smaller than a packet reads no data (C++
/// `FIFODataReading` and `InvalidFIFODataHandling`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn read_fifo_reads_nothing_without_a_whole_packet() {
    let mut out = [0u8; 2 * FIFO_PACKET_LEN];
    for low in [0, 19] {
        let steps = [
            Step::Read(REG_FIFO_COUNTL, low),
            Step::Read(REG_FIFO_COUNTH, 0),
        ];
        assert_eq!(run(&steps, |imu, _| imu.read_fifo(&mut out)), Ok(0));
    }
    let mut small = [0u8; 10];
    let steps = [
        Step::Read(REG_FIFO_COUNTL, 0),
        Step::Read(REG_FIFO_COUNTH, 1),
    ];
    assert_eq!(run(&steps, |imu, _| imu.read_fifo(&mut small)), Ok(0));
}

/// The flush writes FIFO_FLUSH, waits, and checks the count (C++ `FifoFlushOperation`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn flush_fifo_checks_the_count_after_the_flush() {
    let flush = |high, low| {
        vec![
            Step::Write(REG_SIGNAL_PATH_RESET, 0x02),
            Step::Wait(1),
            Step::Read(REG_FIFO_COUNTL, low),
            Step::Read(REG_FIFO_COUNTH, high),
        ]
    };
    assert_eq!(run(&flush(0, 0), |imu, d| imu.flush_fifo(d)), Ok(()));
    assert_eq!(run(&flush(0x01, 0xF4), |imu, d| imu.flush_fifo(d)), Ok(()));
    assert_eq!(
        run(&flush(0x01, 0xF5), |imu, d| imu.flush_fifo(d)),
        Err(Error::FlushIncomplete(501))
    );
}

/// INT_STATUS bit 1 reports a FIFO overflow; the reset-done bit does not.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn fifo_overflowed_reads_the_full_bit_of_int_status() {
    let check = |status| run(&[Step::Read(0x2D, status)], |imu, _| imu.fifo_overflowed());
    assert_eq!(check(0x02), Ok(true));
    assert_eq!(check(0x16), Ok(true));
    assert_eq!(check(0x10), Ok(false));
}

/// The self-test runs each step also after a wrong identity, and gives the first failure (C++
/// `SelfTestScenarios`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn self_test_runs_each_step_and_gives_the_first_failure() {
    let script = |id| {
        vec![
            Step::Read(REG_WHO_AM_I, id),
            Step::Read(REG_FIFO_COUNTL, 0),
            Step::Read(REG_FIFO_COUNTH, 0),
            Step::Write(REG_SIGNAL_PATH_RESET, 0x02),
            Step::Wait(1),
            Step::Read(REG_FIFO_COUNTL, 0),
            Step::Read(REG_FIFO_COUNTH, 0),
        ]
    };
    assert_eq!(run(&script(0x47), |imu, d| imu.self_test(d)), Ok(()));
    assert_eq!(
        run(&script(0xFF), |imu, d| imu.self_test(d)),
        Err(Error::Identity(0xFF))
    );
}

/// A model of the part on the bus. It fails the transaction with the index `fail_at`. It keeps
/// each register that a write sets, in its bank, and answers a read of such a register with the
/// value. It answers a read of each other register with `answer`. A write of REG_BANK_SEL selects
/// the bank. The register `frozen` (bank, address) does not take a write. It counts the
/// transactions.
struct FailingDevice {
    count: usize,
    fail_at: usize,
    answer: u8,
    bank: usize,
    registers: [[Option<u8>; 128]; 3],
    frozen: Option<(usize, u8)>,
}

impl FailingDevice {
    fn new(fail_at: usize, answer: u8) -> Self {
        Self {
            count: 0,
            fail_at,
            answer,
            bank: 0,
            registers: [[None; 128]; 3],
            frozen: None,
        }
    }

    /// A part that answers WHO_AM_I correctly and keeps each register, except `frozen`.
    fn part(frozen: Option<(usize, u8)>) -> Self {
        Self {
            frozen,
            ..Self::new(usize::MAX, WHO_AM_I_VALUE)
        }
    }

    /// A part with the WHO_AM_I value of `part` that keeps each register.
    fn of(part: Part) -> Self {
        let mut device = Self::new(usize::MAX, part.who_am_i());
        device.registers[0][usize::from(REG_WHO_AM_I)] = Some(part.who_am_i());
        device
    }

    fn store(&mut self, reg: u8, val: u8) {
        if reg == REG_BANK_SEL {
            self.bank = usize::from(val);
        } else if self.frozen != Some((self.bank, reg)) {
            self.registers[self.bank][usize::from(reg & 0x7F)] = Some(val);
        }
    }

    fn load(&self, reg: u8) -> u8 {
        if reg == REG_BANK_SEL {
            return self.bank as u8;
        }
        self.registers[self.bank][usize::from(reg & 0x7F)].unwrap_or(self.answer)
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
        let mut address = 0;
        for operation in operations {
            match operation {
                Operation::Write(&[reg, val]) if reg & READ == 0 => self.store(reg, val),
                Operation::Write(&[reg]) => address = reg & !READ,
                Operation::Read(bytes) => bytes.fill(self.load(address)),
                _ => panic!("the driver sends no other operation"),
            }
        }
        Ok(())
    }
}

const BUS_ERROR: Error<embedded_hal::spi::ErrorKind> =
    Error::Bus(embedded_hal::spi::ErrorKind::Other);

/// A bus error in any transaction of the bring-up stops it at once, and the error reaches the
/// caller (C++ `ConfigurationFailures` and `ConfigurationWithSPIErrors`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn a_bus_error_stops_the_bring_up() {
    let transactions = bring_up(200, 0)
        .iter()
        .filter(|step| !matches!(step, Step::Wait(_)))
        .count();
    for fail_at in 0..transactions {
        let mut imu = Icm42688p::new(FailingDevice::new(fail_at, WHO_AM_I_VALUE), ICM42688P_ONLY);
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
    let mut imu = Icm42688p::new(
        FailingDevice::new(usize::MAX, WHO_AM_I_VALUE),
        ICM42688P_ONLY,
    );
    assert_eq!(imu.configure(&mut NoopDelay::new()), Ok(()));
    assert_eq!(imu.release().count, transactions);
}

/// A bus error on a read of the identity, of the count or of the FIFO gives an error, never a
/// value (C++ `SensorIdCheckError` and `FifoReadWithSPIErrors`).
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[test]
fn a_bus_error_on_a_read_gives_an_error_not_a_value() {
    let mut imu = Icm42688p::new(FailingDevice::new(0, 0), ICM42688P_ONLY);
    assert_eq!(imu.probe(), Err(BUS_ERROR));
    for fail_at in [0, 1] {
        let mut imu = Icm42688p::new(FailingDevice::new(fail_at, 0x40), ICM42688P_ONLY);
        assert_eq!(imu.fifo_count(), Err(BUS_ERROR), "{fail_at}");
    }
    let mut out = [0u8; FIFO_PACKET_LEN];
    let mut imu = Icm42688p::new(FailingDevice::new(2, 0x40), ICM42688P_ONLY);
    assert_eq!(imu.read_fifo(&mut out), Err(BUS_ERROR));
    let mut imu = Icm42688p::new(FailingDevice::new(0, 0), ICM42688P_ONLY);
    assert_eq!(imu.fifo_overflowed(), Err(BUS_ERROR));
}

/// `configure` reads WHO_AM_I before its first write, and refuses a different part with
/// `Error::Identity`. It writes nothing to that part.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_different_part_before_any_write() {
    for id in [0x00, 0x67, 0xFF] {
        let result = run(&[Step::Read(REG_WHO_AM_I, id)], |imu, delay| {
            imu.configure(delay)
        });
        assert_eq!(result, Err(Error::Identity(id)));
    }
}

/// A part that does not take the write of one register fails `configure` with
/// `Error::Readback`, which names the bank, the register, the value written and the value read.
/// Each register of the read-back in banks 0, 1 and 2 is checked.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_register_that_does_not_read_back_fails_configure() {
    let watermark = watermark_registers(DEFAULT_WATERMARK).expect("default is valid");
    let banks = [
        (0usize, bank0_configuration(watermark).to_vec()),
        (1, BANK_1_CONFIGURATION.to_vec()),
        (2, BANK_2_CONFIGURATION.to_vec()),
    ];
    for (bank, registers) in banks {
        for (register, expected) in registers {
            if register == REG_BANK_SEL {
                continue;
            }
            let answer = !expected;
            let mut imu = Icm42688p::new(
                FailingDevice {
                    answer,
                    ..FailingDevice::part(Some((bank, register)))
                },
                ICM42688P_ONLY,
            );
            // The frozen register answers `answer`. The driver never writes WHO_AM_I, so the
            // model holds its value.
            imu.spi.registers[0][usize::from(REG_WHO_AM_I)] = Some(WHO_AM_I_VALUE);
            assert_eq!(
                imu.configure(&mut NoopDelay::new()),
                Err(Error::Readback {
                    bank: bank as u8,
                    register,
                    expected,
                    actual: answer,
                }),
                "bank {bank} register {register:#04x}"
            );
            assert_eq!(imu.health(), Err(Error::NotConfigured));
        }
    }
}

/// `health` reads REG_BANK_SEL and the bank 0 configuration, in reads only, with no wait: the
/// script holds no write and no wait after `configure`. On the ICM-42688-P, the configuration
/// includes INTF_CONFIG1 with AFSR off.
/// @relation(SPH-LIB-DEV-033, SPH-LIB-DEV-048, scope=function, role=Verifies)
#[test]
fn health_reads_the_bank_0_configuration_only() {
    let mut steps = bring_up(200, 0);
    steps.extend(bank0_reads(200, 0));
    steps.push(Step::Read(REG_INTF_CONFIG1, INTF_CONFIG1_AFSR_OFF));
    let result = run(&steps, |imu, delay| {
        imu.configure(delay)?;
        imu.health()
    });
    assert_eq!(result, Ok(()));
}

/// `health` finds a part that lost its configuration, such as a part that reset: each bank 0
/// register of the configuration, with another value, gives `Error::ConfigurationLost`. Before a `configure` that
/// succeeded, it gives `Error::NotConfigured` with no bus traffic.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_register() {
    assert_eq!(run(&[], |imu, _| imu.health()), Err(Error::NotConfigured));

    let mut imu = Icm42688p::new(FailingDevice::part(None), ICM42688P_ONLY);
    assert_eq!(imu.configure(&mut NoopDelay::new()), Ok(()));
    assert_eq!(imu.health(), Ok(()));
    let watermark = watermark_registers(DEFAULT_WATERMARK).expect("default is valid");
    for (register, expected) in bank0_configuration(watermark) {
        let mut imu = Icm42688p::new(FailingDevice::part(None), ICM42688P_ONLY);
        assert_eq!(imu.configure(&mut NoopDelay::new()), Ok(()));
        let changed = if register == REG_BANK_SEL {
            imu.spi.bank = 1;
            1
        } else {
            let changed = !expected;
            imu.spi.registers[0][usize::from(register)] = Some(changed);
            changed
        };
        assert_eq!(
            imu.health(),
            Err(Error::ConfigurationLost {
                register,
                expected,
                actual: changed,
            }),
            "register {register:#04x}"
        );
    }
}

/// A read with no new sample is not an error: an empty FIFO gives no packet, and a packet with the
/// empty-FIFO header parses to `None`.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_read_with_no_new_sample_gives_none() {
    let mut out = [0u8; FIFO_PACKET_LEN];
    let steps = [
        Step::Read(REG_FIFO_COUNTL, 0),
        Step::Read(REG_FIFO_COUNTH, 0),
    ];
    assert_eq!(run(&steps, |imu, _| imu.read_fifo(&mut out)), Ok(0));
    assert_eq!(
        parse_fifo_packet(Part::Icm42688p, &[0xFF; FIFO_PACKET_LEN]),
        Ok(None)
    );
}

/// The bring-up blocks for the time that the module documentation states: 390 ms of waits from
/// the delay of the caller, and 57 SPI transfers of at most 2 bytes. `health` makes 15 transfers
/// and no wait: the bank 0 configuration and INTF_CONFIG1.
/// @relation(SPH-LIB-DEV-037, scope=function, role=Verifies)
#[test]
fn the_bring_up_blocks_for_the_documented_time() {
    let steps = bring_up(200, 0);
    let waits_ms: u32 = steps
        .iter()
        .map(|step| match step {
            Step::Write(..) => WRITE_SETTLE_MS,
            Step::Wait(ms) => *ms,
            Step::Read(..) | Step::Bulk(_) => 0,
        })
        .sum();
    assert_eq!(waits_ms, 390);
    let transfers = steps
        .iter()
        .filter(|step| !matches!(step, Step::Wait(_)))
        .count();
    assert_eq!(transfers, 57);
    assert_eq!(bank0_reads(200, 0).len(), 14);
}

/// The extra bank 2 writes of the IIM-42653: AUX1_SPI_REG1 to AUX1_SPI_REG3 = 01.
const IIM42653_AUX1: [(u8, u8); 3] = [(0x71, 0x01), (0x72, 0x01), (0x73, 0x01)];

/// The WHO_AM_I value of each part, from the data sheet of the part.
const PART_IDENTITIES: [(Part, u8); 3] = [
    (Part::Icm42688p, 0x47),
    (Part::Iim42652, 0x6F),
    (Part::Iim42653, 0x56),
];

/// Each part has the WHO_AM_I value of its data sheet, and `identify` gives a part only when the
/// caller accepts it.
/// @relation(SPH-LIB-DEV-045, scope=function, role=Verifies)
#[test]
fn identify_gives_the_accepted_part_of_each_who_am_i_value() {
    for (part, who) in PART_IDENTITIES {
        assert_eq!(part.who_am_i(), who, "{part:?}");
        assert_eq!(identify(&Part::ALL, who), Some(part), "{who:#04x}");
        assert_eq!(identify(&[part], who), Some(part), "{who:#04x}");
        let others: std::vec::Vec<Part> = Part::ALL.into_iter().filter(|p| *p != part).collect();
        assert_eq!(identify(&others, who), None, "{who:#04x}");
    }
    assert_eq!(identify(&Part::ALL, 0x00), None);
    assert_eq!(identify(&Part::ALL, 0xFF), None);
    assert_eq!(identify(&[], 0x47), None);
}

/// A driver that accepts each part identifies the part at bring-up from WHO_AM_I. The bring-up of
/// the IIM-42652 is the bring-up of the ICM-42688-P. The bring-up of the IIM-42653 adds the three
/// AUX1 registers in bank 2, with their read-back.
/// @relation(SPH-LIB-DEV-045, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_identifies_each_part_by_who_am_i() {
    for (part, who) in PART_IDENTITIES {
        let extra: &[(u8, u8)] = if part == Part::Iim42653 {
            &IIM42653_AUX1
        } else {
            &[]
        };
        let identified = run_accepting(
            &Part::ALL,
            &bring_up_part(who, extra, 200, 0),
            |imu, delay| {
                assert_eq!(imu.part(), None, "no part before configure");
                imu.configure(delay).map(|()| imu.part())
            },
        );
        assert_eq!(identified, Ok(Some(part)), "{part:?}");
    }
}

/// On a model of each part, `configure` succeeds, `part` gives the part, and `health` passes.
/// @relation(SPH-LIB-DEV-045, SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn each_part_configures_on_a_model_and_passes_health() {
    for part in Part::ALL {
        let mut imu = Icm42688p::new(FailingDevice::of(part), &Part::ALL);
        assert_eq!(imu.configure(&mut NoopDelay::new()), Ok(()), "{part:?}");
        assert_eq!(imu.part(), Some(part));
        assert_eq!(imu.health(), Ok(()), "{part:?}");
    }
}

/// `configure` refuses a part that the caller does not accept, before any write, also when the
/// part is of the same family. A failed `configure` leaves no part.
/// @relation(SPH-LIB-DEV-045, SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_part_that_the_caller_does_not_accept() {
    const IIM_ONLY: &[Part] = &[Part::Iim42652, Part::Iim42653];
    let result = run_accepting(IIM_ONLY, &[Step::Read(REG_WHO_AM_I, 0x47)], |imu, delay| {
        imu.configure(delay).map_err(|e| (e, imu.part()))
    });
    assert_eq!(result, Err((Error::Identity(0x47), None)));
    for who in [0x6F, 0x56] {
        let result = run(&[Step::Read(REG_WHO_AM_I, who)], |imu, delay| {
            imu.configure(delay)
        });
        assert_eq!(result, Err(Error::Identity(who)), "{who:#04x}");
    }
}

/// A part whose WHO_AM_I changes in the soft reset fails `configure`, also when the caller
/// accepts both values: the driver does not configure one part with the scale of another.
/// @relation(SPH-LIB-DEV-045, SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_part_whose_identity_changes_in_the_reset() {
    let steps = [
        Step::Read(REG_WHO_AM_I, 0x6F),
        Step::Write(REG_DEVICE_CONFIG, 0x01),
        Step::Wait(100),
        Step::Read(REG_WHO_AM_I, 0x56),
    ];
    let result = run_accepting(&Part::ALL, &steps, |imu, delay| {
        imu.configure(delay).map_err(|e| (e, imu.part()))
    });
    assert_eq!(result, Err((Error::Identity(0x56), None)));
}

/// An AUX1 register of the IIM-42653 that does not take its write fails `configure` with
/// `Error::Readback` in bank 2.
/// @relation(SPH-LIB-DEV-045, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn an_aux1_register_of_the_iim42653_that_does_not_read_back_fails_configure() {
    for (register, expected) in IIM42653_AUX1 {
        let mut imu = Icm42688p::new(
            FailingDevice {
                frozen: Some((2, register)),
                ..FailingDevice::of(Part::Iim42653)
            },
            &Part::ALL,
        );
        assert_eq!(
            imu.configure(&mut NoopDelay::new()),
            Err(Error::Readback {
                bank: 2,
                register,
                expected,
                actual: Part::Iim42653.who_am_i(),
            }),
            "register {register:#04x}"
        );
        assert_eq!(imu.part(), None);
    }
}

/// The full scale of each part, in m/s² and rad/s.
fn full_scale(part: Part) -> (f32, f32) {
    match part {
        Part::Icm42688p | Part::Iim42652 => (16.0 * 9.806_65, 2000.0_f32.to_radians()),
        Part::Iim42653 => (32.0 * 9.806_65, 4000.0_f32.to_radians()),
    }
}

/// The scale of a count is a function of the part: the same packet decodes to 1 g and 125 dps on
/// the ICM-42688-P and the IIM-42652, and to 2 g and 250 dps on the IIM-42653. The most negative
/// count decodes to the full scale of the part.
/// @relation(SPH-LIB-DEV-045, SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn the_scale_of_a_count_is_a_function_of_the_part() {
    let p = packet([0x0800, 0xF800, 0], [0x0800, 0, 0xF800], 0, 0);
    for (part, g, dps) in [
        (Part::Icm42688p, 1.0, 125.0_f32),
        (Part::Iim42652, 1.0, 125.0),
        (Part::Iim42653, 2.0, 250.0),
    ] {
        let imu = parse_fifo_packet(part, &p)
            .expect("no axis at a rail")
            .expect("valid header")
            .imu;
        assert!(close(imu.acceleration_m_s2[0], g * 9.806_65), "{part:?}");
        assert!(close(imu.acceleration_m_s2[1], -g * 9.806_65), "{part:?}");
        assert!(close(imu.rotation_rad_s[0], dps.to_radians()), "{part:?}");
        assert!(close(imu.rotation_rad_s[2], -dps.to_radians()), "{part:?}");

        let min = convert(part, &packet([0x8000; 3], [0x8000; 3], 0, 0));
        let (accel_fs, gyro_fs) = full_scale(part);
        assert!(close(min.acceleration_m_s2[0], -accel_fs), "{part:?}");
        assert!(close(min.rotation_rad_s[0], -gyro_fs), "{part:?}");
    }
}

/// Each part has the valid range of section 12.8 of its data sheet: it refuses a count outside the
/// range, refuses a count at an end of it as a saturation, and gives each value of an accepted
/// packet strictly inside the full scale of the part.
/// @relation(SPH-LIB-DEV-045, SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn each_part_refuses_a_count_outside_the_valid_range_and_stays_inside_its_full_scale() {
    for part in Part::ALL {
        for bad in [-524_288, 524_285] {
            assert_eq!(
                parse_fifo_packet(part, &packet20([bad, 0, 0], [0; 3])),
                Err(IntegrityError::AccelOutOfRange),
                "{part:?} accel {bad}"
            );
        }
        for bad in [-524_288, 524_287] {
            assert_eq!(
                parse_fifo_packet(part, &packet20([0; 3], [0, 0, bad])),
                Err(IntegrityError::GyroOutOfRange),
                "{part:?} gyro {bad}"
            );
        }
        for end in [-524_256, 524_284] {
            assert_eq!(
                parse_fifo_packet(part, &packet20([end, 0, 0], [0; 3])),
                Err(IntegrityError::Saturated { channels: 0b1 }),
                "{part:?} accel {end}"
            );
        }
        for end in [-524_256, 524_286] {
            assert_eq!(
                parse_fifo_packet(part, &packet20([0; 3], [end, 0, 0])),
                Err(IntegrityError::Saturated { channels: 0b1000 }),
                "{part:?} gyro {end}"
            );
        }
        let inside = packet20([524_280, -524_252, 0], [524_284, -524_254, 0]);
        let imu = parse_fifo_packet(part, &inside)
            .expect("each count inside the valid range")
            .expect("valid header")
            .imu;
        let (accel_fs, gyro_fs) = full_scale(part);
        for v in imu.acceleration_m_s2 {
            assert!(v.is_finite() && v.abs() < accel_fs, "{part:?} accel {v}");
        }
        for v in imu.rotation_rad_s {
            assert!(v.is_finite() && v.abs() < gyro_fs, "{part:?} gyro {v}");
        }
    }
}

/// The temperature check of the integrity checker uses the operating range of the part: up to
/// 85 °C on the ICM-42688-P, and up to 105 °C on the IIM-42652 and the IIM-42653.
/// @relation(SPH-LIB-DEV-045, scope=function, role=Verifies)
#[test]
fn the_temperature_range_of_the_integrity_check_follows_the_part() {
    let at = |celsius: f64| {
        let mut p = valid_packet(1000);
        p[13..15].copy_from_slice(&(((celsius - 25.0) * 132.48) as i16).to_be_bytes());
        p
    };
    for (part, hot_ok) in [
        (Part::Icm42688p, false),
        (Part::Iim42652, true),
        (Part::Iim42653, true),
    ] {
        let mut checker = FifoIntegrityChecker::new(part);
        let expected = if hot_ok {
            Ok(())
        } else {
            Err(IntegrityError::TemperatureOutOfRange)
        };
        assert_eq!(checker.validate_packet(&at(100.0)), expected, "{part:?}");
        let mut checker = FifoIntegrityChecker::new(part);
        assert_eq!(
            checker.validate_packet(&at(106.0)),
            Err(IntegrityError::TemperatureOutOfRange),
            "{part:?}"
        );
    }
    for raw in i16::MIN..=i16::MAX {
        let in_range = (-40.0..=105.0).contains(&(f64::from(raw) / 132.48 + 25.0));
        assert_eq!(
            (TEMP_RAW_MIN..=TEMP_RAW_MAX_105_C).contains(&raw),
            in_range,
            "{raw}"
        );
    }
}

/// The bring-up of the IIM-42653 blocks for the time that the module documentation states:
/// 400 ms of waits from the delay of the caller, and 60 SPI transfers of at most 2 bytes.
/// @relation(SPH-LIB-DEV-045, SPH-LIB-DEV-037, scope=function, role=Verifies)
#[test]
fn the_iim42653_bring_up_blocks_for_the_documented_time() {
    let steps = bring_up_part(0x56, &IIM42653_AUX1, 200, 0);
    let waits_ms: u32 = steps
        .iter()
        .map(|step| match step {
            Step::Write(..) => WRITE_SETTLE_MS,
            Step::Wait(ms) => *ms,
            Step::Read(..) | Step::Bulk(_) => 0,
        })
        .sum();
    assert_eq!(waits_ms, 400);
    let transfers = steps
        .iter()
        .filter(|step| !matches!(step, Step::Wait(_)))
        .count();
    assert_eq!(transfers, 60);
}

/// The ICM-42688-P and the IIM-42652 get AFSR off: bits 7:6 of INTF_CONFIG1 become 0b01, the low bits
/// keep their value, and the read-back checks it. The IIM-42653 keeps INTF_CONFIG1 as it is.
/// @relation(SPH-LIB-DEV-048, scope=function, role=Verifies)
#[test]
fn configure_turns_afsr_off_on_the_parts_with_the_defect() {
    for part in Part::ALL {
        let mut device = FailingDevice::of(part);
        device.registers[0][usize::from(REG_INTF_CONFIG1)] = Some(INTF_CONFIG1_RESET);
        let mut imu = Icm42688p::new(device, &Part::ALL);
        assert_eq!(imu.configure(&mut NoopDelay::new()), Ok(()), "{part:?}");
        let after = imu.release().registers[0][usize::from(REG_INTF_CONFIG1)];
        let expected = match part {
            Part::Icm42688p | Part::Iim42652 => INTF_CONFIG1_AFSR_OFF,
            Part::Iim42653 => INTF_CONFIG1_RESET,
        };
        assert_eq!(after, Some(expected), "{part:?}");
    }
}

/// The value that turns AFSR off keeps the low six bits of the value that the part gives.
/// @relation(SPH-LIB-DEV-048, scope=function, role=Verifies)
#[test]
fn the_afsr_value_keeps_the_low_bits() {
    assert_eq!(afsr_off(INTF_CONFIG1_RESET), INTF_CONFIG1_AFSR_OFF);
    assert_eq!(afsr_off(0x00), 0x40);
    assert_eq!(afsr_off(0xFF), 0x7F);
}

/// A part that does not keep the AFSR bits fails the read-back of `configure`.
/// @relation(SPH-LIB-DEV-048, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_part_that_does_not_keep_afsr_off_fails_the_read_back() {
    // The register keeps the reset value: a write does not change it.
    let mut device = FailingDevice {
        frozen: Some((0, REG_INTF_CONFIG1)),
        ..FailingDevice::of(Part::Iim42652)
    };
    device.registers[0][usize::from(REG_INTF_CONFIG1)] = Some(INTF_CONFIG1_RESET);
    let mut imu = Icm42688p::new(device, &Part::ALL);
    let result = imu.configure(&mut NoopDelay::new());
    assert!(
        matches!(
            result,
            Err(Error::Readback {
                bank: 0,
                register: REG_INTF_CONFIG1,
                ..
            })
        ),
        "{result:?}"
    );
}

/// On a part with the AFSR defect, `health` finds a part that turned AFSR on again, such as a part
/// that reset its INTF_CONFIG1 only. On the IIM-42653, `health` does not read INTF_CONFIG1.
/// @relation(SPH-LIB-DEV-048, SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_afsr_on_again() {
    for part in Part::ALL {
        let mut device = FailingDevice::of(part);
        device.registers[0][usize::from(REG_INTF_CONFIG1)] = Some(INTF_CONFIG1_RESET);
        let mut imu = Icm42688p::new(device, &Part::ALL);
        assert_eq!(imu.configure(&mut NoopDelay::new()), Ok(()), "{part:?}");
        assert_eq!(imu.health(), Ok(()), "{part:?}");
        imu.spi.registers[0][usize::from(REG_INTF_CONFIG1)] = Some(INTF_CONFIG1_RESET);
        let expected = match part {
            Part::Icm42688p | Part::Iim42652 => Err(Error::ConfigurationLost {
                register: REG_INTF_CONFIG1,
                expected: INTF_CONFIG1_AFSR_OFF,
                actual: INTF_CONFIG1_RESET,
            }),
            Part::Iim42653 => Ok(()),
        };
        assert_eq!(imu.health(), expected, "{part:?}");
    }
}

/// `configure` sets INT1 to pulsed mode, push-pull and active high, and routes the FIFO threshold
/// to it (data sheet sections 14.3 and 14.51).
/// @relation(SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn configure_puts_the_fifo_threshold_on_int1_as_an_active_high_push_pull_pulse() {
    let mut imu = Icm42688p::new(FailingDevice::part(None), ICM42688P_ONLY);
    imu.configure(&mut NoopDelay::new()).expect("configure");
    let int_config = imu.spi.registers[0][usize::from(REG_INT_CONFIG)].expect("written");
    assert_eq!(int_config & 0x04, 0, "INT1_MODE: pulsed");
    assert_eq!(int_config & 0x02, 0x02, "INT1_DRIVE_CIRCUIT: push-pull");
    assert_eq!(int_config & 0x01, 0x01, "INT1_POLARITY: active high");
    let source = imu.spi.registers[0][usize::from(REG_INT_SOURCE0)].expect("written");
    assert_eq!(source, 0x04, "FIFO_THS_INT1_EN only");
}

/// On each part, each register that `configure`, `flush_fifo` and `self_test` write is one that
/// the data sheet documents as writable in its bank, and each reserved bit keeps its reset value.
/// The exception is bits 7 and 6 of INTF_CONFIG1, whose value SPH-LIB-DEV-048 states.
/// @relation(SPH-LIB-DEV-063, SPH-LIB-DEV-048, SPH-LIB-DEV-045, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_reserved_bits() {
    // (bank, register, reserved mask, value of the reserved bits), from the register descriptions
    // of the data sheets. Where the parts differ, the mask holds the reserved bits of each part.
    let writable: [(usize, u8, u8, u8); 21] = [
        (0, REG_DEVICE_CONFIG, 0xEE, 0x00),
        (0, REG_INT_CONFIG, 0xC0, 0x00),
        (0, REG_FIFO_CONFIG, 0x3F, 0x00),
        (0, REG_SIGNAL_PATH_RESET, 0x91, 0x00),
        (0, REG_PWR_MGMT0, 0xC0, 0x00),
        (0, REG_GYRO_CONFIG0, 0x10, 0x00),
        (0, REG_ACCEL_CONFIG0, 0x10, 0x00),
        (0, REG_GYRO_ACCEL_CONFIG0, 0x00, 0x00),
        (0, REG_TMST_CONFIG, 0xE0, 0x20),
        (0, REG_FIFO_CONFIG1, 0x80, 0x00),
        (0, REG_FIFO_CONFIG2, 0x00, 0x00),
        (0, REG_FIFO_CONFIG3, 0xF0, 0x00),
        (0, REG_INT_CONFIG0, 0xC0, 0x00),
        (0, REG_INT_CONFIG1, 0x8F, 0x00),
        (0, REG_INT_SOURCE0, 0x80, 0x00),
        (0, REG_INT_SOURCE1, 0xB0, 0x00),
        (1, REG_GYRO_CONFIG_STATIC2, 0xFC, 0xA0),
        (1, REG_GYRO_CONFIG_STATIC3, 0xC0, 0x00),
        (1, REG_GYRO_CONFIG_STATIC4, 0x00, 0x00),
        (1, REG_GYRO_CONFIG_STATIC5, 0x00, 0x00),
        (2, REG_ACCEL_CONFIG_STATIC2, 0x80, 0x00),
    ];
    let more: [(usize, u8, u8, u8); 6] = [
        (2, REG_ACCEL_CONFIG_STATIC3, 0x00, 0x00),
        (2, REG_ACCEL_CONFIG_STATIC4, 0x00, 0x00),
        // Bits 7:6 at 0b01 (SPH-LIB-DEV-048), and bits 5:4 at their reset value 0b01.
        (0, REG_INTF_CONFIG1, 0xF0, 0x50),
        (2, REG_AUX1_SPI_REG1, 0xFC, 0x00),
        (2, REG_AUX1_SPI_REG2, 0xFC, 0x00),
        (2, REG_AUX1_SPI_REG3, 0xFC, 0x00),
    ];
    // 28 writes of the bring-up and the write of the flush, with the AFSR write or the three AUX1
    // writes of the part.
    for (part, count) in [
        (Part::Icm42688p, 30),
        (Part::Iim42652, 30),
        (Part::Iim42653, 32),
    ] {
        let mut device = FailingDevice::of(part);
        device.registers[0][usize::from(REG_INTF_CONFIG1)] = Some(INTF_CONFIG1_RESET);
        let mut imu = Icm42688p::new(crate::test_bus::RecordingSpi::new(device), &Part::ALL);
        imu.configure(&mut NoopDelay::new()).expect("configure");
        let _ = imu.self_test(&mut NoopDelay::new());
        let bus = imu.release();
        let writes = bus.register_writes(READ);
        assert_eq!(writes.len(), count, "{part:?}");
        let mut bank = 0usize;
        for (register, value) in writes {
            if register == REG_BANK_SEL {
                assert!(value <= 2, "bank {value}");
                bank = usize::from(value);
                continue;
            }
            let entry = writable
                .iter()
                .chain(more.iter())
                .find(|(b, r, _, _)| *b == bank && *r == register);
            let Some((_, _, mask, fixed)) = entry else {
                panic!("{part:?}: write of {value:#04x} to bank {bank} register {register:#04x}, not writable");
            };
            assert_eq!(
                value & mask,
                *fixed,
                "{part:?}: bank {bank} register {register:#04x} = {value:#04x}"
            );
        }
    }
}
