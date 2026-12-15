#![allow(
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
    clippy::cognitive_complexity,
    reason = "test code; a test checks each field of a decoded message in sequence"
)]
use super::*;

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

/// esc.Status decodes the byte-aligned prefix and the bit-packed tail: a known
/// payload yields the expected error_count, voltage, rpm, and esc_index, and a
/// negative (reverse) rpm sign-extends.
///
/// The `int18 rpm` bytes come from the DSDL-generated encoder, not from reasoning
/// about the layout. They were hand-derived once, wrongly — a scalar wider than a
/// byte is laid out byte-wise *little*-endian even though the bits inside each byte
/// run MSB-first, and applying the second rule to the whole field read 12345 as
/// 58560. The test was rewritten to match, so it passed over the wrong answer.
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[test]
fn esc_status_decode() {
    // Encoder output for error_count=7, voltage=2.5, rpm=12345, esc_index=3.
    let mut p: [u8; 14] = [
        0x07, 0x00, 0x00, 0x00, 0x00, 0x41, 0x00, 0x00, 0x00, 0x00, 0x39, 0x30, 0x00, 0x0c,
    ];
    let s = decode_esc_status(&p).unwrap();
    assert_eq!(s.error_count, 7);
    assert!(close(s.voltage, 2.5, 0.01));
    assert_eq!(s.rpm, 12345);
    assert_eq!(s.esc_index, 3);

    // Same encoder, rpm = -12345: the int18 sign bit is bit 17, which lands in
    // byte 12 bit 7 — so a field that spans all three bytes and sign-extends.
    p[10] = 0xc7;
    p[11] = 0xcf;
    p[12] = 0xc0;
    assert_eq!(decode_esc_status(&p).unwrap().rpm, -12345);

    // The low byte alone must not be read as the whole value: 0x39 in byte 10 with
    // the rest clear is 57, not 0x39 << 10.
    p[10] = 0x39;
    p[11] = 0x00;
    p[12] = 0x00;
    assert_eq!(decode_esc_status(&p).unwrap().rpm, 57);
}

/// float16 decodes known values (incl. the example-vector encodings).
/// @relation(SPH-LIB-DEV-005, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn float16_known_values() {
    assert_eq!(f16_to_f32(0x0000), 0.0);
    assert_eq!(f16_to_f32(0x4100), 2.5);
    assert!(close(f16_to_f32(0x57D0), 125.0, 0.05));
    assert!(close(f16_to_f32(0x5C80), 288.0, 0.05));
    assert!(f16_to_f32(0x7FFF).is_nan());
}

/// f32->f16 packs the values the actuator ArrayCommand carries: the catapult
/// release (+1.0 = 0x3C00) and hold (-1.0 = 0xBC00), plus known encodings, a
/// subnormal, overflow to inf, and underflow to signed zero. Round-trips back
/// through f16_to_f32 for the exactly-representable values (SPH-LIB-DEV-004).
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[test]
fn float16_encode() {
    assert_eq!(f32_to_f16(1.0), 0x3C00); // catapult release
    assert_eq!(f32_to_f16(-1.0), 0xBC00); // catapult hold
    assert_eq!(f32_to_f16(0.5), 0x3800);
    assert_eq!(f32_to_f16(2.5), 0x4100);
    assert_eq!(f32_to_f16(0.0), 0x0000);
    assert_eq!(f32_to_f16(f32::from_bits(0x8000_0000)), 0x8000); // -0.0
    assert_eq!(f32_to_f16(2f32.powi(-16)), 0x0100); // subnormal f16
    assert_eq!(f32_to_f16(70000.0), 0x7C00); // > 65504 max -> +inf
    assert_eq!(f32_to_f16(1e-9), 0x0000); // underflow -> zero
                                          // NaN takes libcanard's pattern, not an arbitrary quiet NaN: the sensor node
                                          // fills every field it does not measure with one, so a synthesised payload is
                                          // only byte-identical to a real one if these agree.
    assert_eq!(f32_to_f16(f32::NAN), 0x7FFF);
    assert_eq!(f32_to_f16(-f32::NAN), 0x7FFF);
    assert!(f16_to_f32(f32_to_f16(f32::NAN)).is_nan());
    assert_eq!(f32_to_f16(f32::INFINITY), 0x7C00);
    assert_eq!(f32_to_f16(f32::NEG_INFINITY), 0xFC00);

    // Round-to-nearest-even, both branches (the tie decision needs a nonzero
    // remainder to exercise both operands of `> halfway || (== halfway && odd)`).
    // Normal range, around 1.0 (f16 step 2^-10):
    assert_eq!(f32_to_f16(1.0 + 3.0 * 2f32.powi(-12)), 0x3C01); // > halfway: up
    assert_eq!(f32_to_f16(1.0 + 2f32.powi(-11)), 0x3C00); // exact tie, even LSB: down
    assert_eq!(f32_to_f16(1.0 + 3.0 * 2f32.powi(-11)), 0x3C02); // exact tie, odd LSB: up
                                                                // Subnormal range (f16 step 2^-24):
    assert_eq!(f32_to_f16(1.25 * 2f32.powi(-24)), 0x0001); // < halfway: down
    assert_eq!(f32_to_f16(1.5 * 2f32.powi(-24)), 0x0002); // exact tie, odd LSB: up
    assert_eq!(f32_to_f16(1.75 * 2f32.powi(-24)), 0x0002); // > halfway: up

    for v in [1.0f32, -1.0, 0.5, 2.5, 125.0, 288.0] {
        assert!(close(f16_to_f32(f32_to_f16(v)), v, 0.05), "roundtrip {v}");
    }
}

/// range_sensor.Measurement: 2.5 m, LIDAR, VALID_RANGE, no trigger. Also decodes
/// the reading-type and trigger-fired the health stream reports (SPH-LIB-DEV-005).
/// @relation(SPH-LIB-DEV-005, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn range_measurement() {
    let p = [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // timestamp
        0x00, // sensor_id
        0x00, 0x00, // orientation
        0x00, 0x00, // field_of_view
        0x11, // MSB-first: sensor_type=2 (LIDAR) bits[7:3], reading_type=1 (VALID) bits[2:0]
        0x00, 0x41, // range float16 = 2.5
    ];
    let m = decode_range(&p).expect("range");
    assert!(close(m.range_m, 2.5, 0.01), "range={}", m.range_m);
    assert_eq!(m.sensor_type, SensorType::Lidar);
    assert_eq!(m.reading_type, ReadingType::ValidRange);
    assert!(!m.trigger_fired);

    // Trigger-fired flag lives in bit 7 of sensor_id (SPH-LIB-DEV-005).
    let mut p2 = p;
    p2[7] = 0x80;
    assert!(decode_range(&p2).unwrap().trigger_fired);

    // Reading-type distinguishes an out-of-range return from a valid distance:
    // too-far (3) is reported on the health stream (SPH-LIB-DEV-005), not published as a
    // distance (SPH-LIB-DEV-005). MSB-first, byte 12 bits [2:0] carry it.
    let mut p3 = p;
    p3[12] = 0x13; // sensor_type=2 (LIDAR) bits[7:3], reading_type=3 (TOO_FAR) bits[2:0]
    assert_eq!(decode_range(&p3).unwrap().reading_type, ReadingType::TooFar);
}

/// air_data.RawAirData: 125 Pa differential, 288 K static air temp -> ~14.85 C.
/// @relation(SPH-LIB-DEV-005, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn raw_air_data() {
    let p = [
        0x00, // flags
        0x00, 0x00, 0xC0, 0x7F, // static_pressure NaN
        0x00, 0x00, 0xFA, 0x42, // differential_pressure 125.0 Pa
        0xFF, 0x7F, // static_pressure_sensor_temp NaN
        0xFF, 0x7F, // differential_pressure_sensor_temp NaN
        0x80, 0x5C, // static_air_temperature 288.0 K
    ];
    let a = decode_raw_air_data(&p).expect("air");
    assert!(
        close(a.differential_pressure_pa, 125.0, 0.1),
        "p={}",
        a.differential_pressure_pa
    );
    assert!(
        close(a.static_air_temp_c, 14.85, 0.1),
        "t={}",
        a.static_air_temp_c
    );
}

/// MagneticFieldStrength v1: [0.20, -0.10, 0.45] gauss -> [20, -10, 45] uT.
/// @relation(SPH-LIB-DEV-005, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn magnetic_field() {
    let m = decode_magnetic_field(&[0x66, 0x32, 0x66, 0xAE, 0x33, 0x37]).expect("mag");
    assert!(close(m.field_ut[0], 20.0, 0.1), "x={}", m.field_ut[0]);
    assert!(close(m.field_ut[1], -10.0, 0.1), "y={}", m.field_ut[1]);
    assert!(close(m.field_ut[2], 45.0, 0.1), "z={}", m.field_ut[2]);
}

// gnss.Fix2 golden vectors. The encoder that dronecan_dsdlc generates from the
// DroneCAN DSDL (`uavcan_equipment_gnss_Fix2_encode`) produced them. That encoder
// uses the bit packer of libcanard, with tao=true, as AP_Periph encodes on classic
// CAN. A hand derivation of a 37-bit MSB-first packing can look right and be wrong,
// so these bytes come from the generated encoder.

/// John F. Kennedy International Airport, 3D RTK-fixed. Exercises the packed
/// coordinate block with a negative longitude, the 27-bit height with a negative
/// ellipsoid height, the 4/6/6-bit status tail, and the six-element covariance
/// diagonal AP_Periph publishes.
/// @relation(SPH-LIB-DEV-005, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn gnss_fix2_three_dimensional() {
    let p = [
        0xab, 0x89, 0x67, 0x45, 0x23, 0x01, 0x00, 0x76, 0x98, 0xba, 0xdc, 0xfe, 0x00, 0x00, 0x40,
        0x00, 0x12, 0xb0, 0x8d, 0x3f, 0x48, 0xf6, 0x85, 0x99, 0xef, 0x90, 0x12, 0x24, 0x3f, 0xfd,
        0x00, 0x78, 0x00, 0x00, 0x00, 0x48, 0x41, 0x00, 0x00, 0x50, 0xc0, 0x00, 0x00, 0x00, 0x3f,
        0x57, 0x20, 0x46, 0x80, 0x40, 0x80, 0x40, 0x80, 0x48, 0x00, 0x34, 0x00, 0x34, 0x00, 0x34,
        0x00, 0x3e,
    ];
    let f = decode_gnss_fix2(&p).expect("fix2");
    assert_eq!(f.latitude_deg_1e8, 4_064_130_000);
    assert_eq!(f.longitude_deg_1e8, -7_377_810_000);
    assert_eq!(f.height_ellipsoid_mm, -28_600);
    assert_eq!(f.height_msl_mm, 4_000);
    assert_eq!(f.ned_velocity, [12.5, -3.25, 0.5]);
    assert_eq!(f.sats_used, 21);
    assert_eq!(f.status, FixStatus::Fix3D);
    assert!(f.status.is_3d());
    assert_eq!(f.mode, GnssMode::Rtk);
    assert_eq!(f.sub_mode, 1); // RTK fixed
    assert_eq!(f.position_variance_m2, Some([2.25, 2.25, 9.0]));
    assert_eq!(f.velocity_variance_m2s2, Some([0.25, 0.25, 0.25]));
    assert!(close(f.pdop, 1.5, 0.01), "pdop={}", f.pdop);
    // The preamble the decoder skipped until it had a consumer for the time.
    assert_eq!(f.gnss_timestamp_us, 0x0000_00FE_DCBA_9876);
    assert_eq!(f.gnss_time_standard, GnssTimeStandard::Utc);
    assert_eq!(f.num_leap_seconds, 18);
    assert_eq!(f.utc_time_us(), Some(0x0000_00FE_DCBA_9876));
}

/// Southern hemisphere, eastern longitude, below-ellipsoid heights, no fix. The
/// signs are what distinguish a correct two's-complement `int37`/`int27` extraction
/// from one that happens to work on positive values.
/// @relation(SPH-LIB-DEV-005, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn gnss_fix2_negative_coordinates_and_no_fix() {
    let p = [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x40, 0x26, 0x48, 0x85, 0x1e, 0x07, 0xf9, 0xe1, 0xb7, 0xc9, 0x3e, 0xbf, 0xf9,
        0xe7, 0xb7, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x30, 0x56,
    ];
    let f = decode_gnss_fix2(&p).expect("fix2");
    assert_eq!(f.latitude_deg_1e8, -3_385_000_000);
    assert_eq!(f.longitude_deg_1e8, 15_121_000_000);
    assert_eq!(f.height_ellipsoid_mm, -1_500);
    assert_eq!(f.height_msl_mm, -2_500);
    assert_eq!(f.status, FixStatus::NoFix);
    assert!(!f.status.is_3d());
    assert_eq!(f.mode, GnssMode::Single);
    assert_eq!(f.sats_used, 0);
    assert!(close(f.pdop, 99.0, 0.1), "pdop={}", f.pdop);
    // A receiver with no fix has no time either, and says so with the DSDL's
    // UNKNOWN rather than with a zero that could be read as the Unix epoch.
    assert_eq!(f.gnss_timestamp_us, 0);
    assert_eq!(f.gnss_time_standard, GnssTimeStandard::None);
    assert_eq!(f.utc_time_us(), None);
}

/// A covariance array of a length the decoder does not interpret leaves the
/// variances unknown rather than reporting a fabricated zero, and pdop is still
/// read from its shifted position.
/// @relation(SPH-LIB-DEV-005, scope=function, role=Verifies)
#[test]
fn gnss_fix2_unknown_covariance_layout() {
    let mut p = [0u8; 52];
    p[47] = 1; // covariance.len = 1, not the six-element diagonal
    p[48..50].copy_from_slice(&0x4000u16.to_le_bytes()); // the single element
    p[50..52].copy_from_slice(&0x3C00u16.to_le_bytes()); // pdop = 1.0
    let f = decode_gnss_fix2(&p).expect("fix2");
    assert_eq!(f.position_variance_m2, None);
    assert_eq!(f.velocity_variance_m2s2, None);
    assert!(close(f.pdop, 1.0, 0.01), "pdop={}", f.pdop);
}

/// The fix time is offered as UTC only where it can be converted exactly. Every
/// other standard, and every unstated one, withholds it — a clock disciplined from
/// a guessed offset is confidently wrong, which is the failure this refuses.
/// @relation(SPH-LIB-DEV-005, scope=function, role=Verifies)
#[test]
fn gnss_time_is_offered_only_when_it_converts_exactly() {
    let at = |standard, leap, us| GnssFix2 {
        gnss_timestamp_us: us,
        gnss_time_standard: standard,
        num_leap_seconds: leap,
        ..GnssFix2::empty()
    };
    const T: u64 = 1_767_225_600_000_000;

    assert_eq!(at(GnssTimeStandard::Utc, 18, T).utc_time_us(), Some(T));
    // GPS runs ahead of UTC by the leap seconds the receiver reports.
    assert_eq!(
        at(GnssTimeStandard::Gps, 18, T).utc_time_us(),
        Some(T - 18_000_000)
    );
    // Zero leap seconds is "not reported", so GPS cannot be placed.
    assert_eq!(at(GnssTimeStandard::Gps, 0, T).utc_time_us(), None);
    // TAI's offset is not in the message at all.
    assert_eq!(at(GnssTimeStandard::Tai, 18, T).utc_time_us(), None);
    assert_eq!(at(GnssTimeStandard::None, 18, T).utc_time_us(), None);
    // The DSDL's UNKNOWN, whatever the standard claims.
    assert_eq!(at(GnssTimeStandard::Utc, 18, 0).utc_time_us(), None);
    // A leap-second count larger than the timestamp saturates rather than wrapping
    // under the release profile's overflow checks.
    assert_eq!(at(GnssTimeStandard::Gps, 255, 1).utc_time_us(), Some(0));
}

/// A truncated payload is rejected rather than read past the end. The declared
/// covariance length is attacker-controlled in the sense that matters here: a
/// corrupt length must not turn into an out-of-bounds read.
/// @relation(SPH-LIB-DEV-005, scope=function, role=Verifies)
#[test]
fn gnss_fix2_truncated_is_rejected() {
    assert!(decode_gnss_fix2(&[]).is_none());
    assert!(decode_gnss_fix2(&[0u8; 47]).is_none());
    // Full fixed part, but the declared covariance runs past the payload.
    let mut p = [0u8; 50];
    p[47] = 0x3F; // covariance.len = 63
    assert!(decode_gnss_fix2(&p).is_none());
}

/// The f16 narrowing rounds to nearest, ties to even. The three cases that decide it are a
/// remainder above the halfway point, and a remainder exactly at it with the retained mantissa
/// odd or even — the last two go opposite ways and are the reason the rule is not "round half
/// up". Values that convert exactly, which is what the cases above use, exercise none of them.
///
/// Expected results cross-checked against IEEE binary16.
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[test]
fn f16_narrowing_rounds_ties_to_even() {
    // 1.00048828125: remainder exactly halfway, retained mantissa even -> stays.
    assert_eq!(f32_to_f16(f32::from_bits(0x3F80_1000)), 0x3C00);
    // 1.00146484375: remainder exactly halfway, retained mantissa odd -> rounds away.
    assert_eq!(f32_to_f16(f32::from_bits(0x3F80_3000)), 0x3C02);
    // 1.000732421875: past halfway, so it rounds up regardless of the retained mantissa.
    assert_eq!(f32_to_f16(f32::from_bits(0x3F80_1800)), 0x3C01);
}

/// The same rounding rule on the subnormal path, which restores the implicit leading one and
/// shifts rather than taking the top bits, so it reaches the halfway decision by a different
/// route and needs its own inputs. These are the smallest magnitudes the wire can carry, where
/// a sensor reading that has decayed toward zero ends up.
///
/// Expected results cross-checked against IEEE binary16.
/// @relation(SPH-LIB-DEV-004, scope=function, role=Verifies)
#[test]
fn f16_subnormal_narrowing_rounds_ties_to_even() {
    // Halfway, retained mantissa even -> stays at zero rather than becoming the smallest subnormal.
    assert_eq!(f32_to_f16(f32::from_bits(0x3300_0000)), 0x0000);
    // Halfway, retained mantissa odd -> rounds away from zero.
    assert_eq!(f32_to_f16(f32::from_bits(0x33C0_0000)), 0x0002);
    // Past halfway -> rounds up, giving the smallest representable subnormal.
    assert_eq!(f32_to_f16(f32::from_bits(0x3300_0400)), 0x0001);
}
