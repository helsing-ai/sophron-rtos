// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani, META-044): a FIFO packet is a fixed-size flat byte
// structure, so a proof ranges over every possible one. The FIFO is the path a framing error
// corrupts, and a mis-framed packet is arbitrary bytes.
use super::*;

/// Converting the data of any 20-byte packet never panics, and each value is finite and inside
/// the full scale of the 20-bit format: ±16 g and ±2000 dps.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[kani::proof]
fn icm42670p_convert_no_panic_and_in_range() {
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    let s = convert(&p);
    let accel_limit = 16.0 * 9.806_65 * 1.0001;
    let gyro_limit = 2000.0 * DEG_TO_RAD * 1.0001;
    for v in s.acceleration_m_s2 {
        assert!(v.is_finite() && v.abs() <= accel_limit);
    }
    for v in s.rotation_rad_s {
        assert!(v.is_finite() && v.abs() <= gyro_limit);
    }
}

/// The 20-bit assembly never panics and gives a value in the 20-bit two's-complement range.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[kani::proof]
fn icm42670p_raw20_in_range() {
    let msb: u8 = kani::any();
    let lsb: u8 = kani::any();
    let nibble: u8 = kani::any();
    let v = raw20(msb, lsb, nibble);
    assert!((-0x8_0000..=0x7_FFFF).contains(&v));
    assert_eq!(v < 0, msb & 0x80 != 0);
}

/// The temperature of any packet is finite and inside the range of the 16-bit field: -231 °C to
/// 281 °C.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[kani::proof]
fn icm42670p_temperature_no_panic_and_in_range() {
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    let t = temperature_c(&p);
    assert!(t.is_finite() && (-231.0..=281.0).contains(&t));
}

/// Parsing any 20-byte packet never panics. It gives `None` exactly when the header marks an
/// empty FIFO, and a packet only when the header marks a full packet 4: bit 7 clear, and bits 6,
/// 5 and 4 set.
/// @relation(SPH-LIB-DEV-019, SPH-LIB-DEV-034, scope=function, role=Verifies)
#[kani::proof]
fn icm42670p_parse_fifo_packet_no_panic() {
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    let parsed = parse_fifo_packet(&p);
    assert_eq!(matches!(parsed, Ok(None)), p[0] & 0x80 != 0);
    if let Ok(Some(packet)) = parsed {
        assert!(p[0] & 0x80 == 0 && p[0] & 0x70 == 0x70);
        assert_eq!(packet.dt_us, timestamp_us(&p));
    }
}

/// The range check never panics for any packet. A packet that it accepts has each axis strictly
/// inside the limits of its format and a temperature count inside the counts of -40 °C to 85 °C.
/// The proof keeps to the integer counts: the harnesses of `convert` and `temperature_c` prove
/// that each value is finite.
/// @relation(SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn icm42670p_check_range_no_panic() {
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    if check_range(&p).is_ok() {
        assert!((TEMP_RAW_MIN..=TEMP_RAW_MAX).contains(&word(&p, 13)));
        let [ax, ay, az, gx, gy, gz] = axes(&p);
        let accel_inside = |v: i32| v > ACCEL_FORMAT_MIN && v < ACCEL_FORMAT_MAX;
        let gyro_inside = |v: i32| v > GYRO_FORMAT_MIN && v < GYRO_FORMAT_MAX;
        assert!(accel_inside(ax) && accel_inside(ay) && accel_inside(az));
        assert!(gyro_inside(gx) && gyro_inside(gy) && gyro_inside(gz));
    }
}

/// The watermark registers hold the watermark in packets for each accepted watermark, and the
/// function refuses each other watermark.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[kani::proof]
fn icm42670p_watermark_registers_exact() {
    let watermark: u16 = kani::any();
    match watermark_registers(watermark) {
        Some([low, high]) => {
            assert!(watermark >= 1 && watermark <= MAX_WATERMARK);
            assert!(high <= 0x0F);
            assert_eq!(u16::from(high) << 8 | u16::from(low), watermark);
        }
        None => assert!(watermark == 0 || watermark > MAX_WATERMARK),
    }
}

/// The integrity check of one packet never panics on a fresh checker, and a packet that it
/// accepts also parses.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[kani::proof]
fn icm42670p_validate_packet_no_panic() {
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    let mut checker = FifoIntegrityChecker::new();
    if checker.validate_packet(&p).is_ok() {
        assert!(matches!(parse_fifo_packet(&p), Ok(Some(_))));
    }
    let stats = checker.statistics();
    assert_eq!(stats.total_packets_checked, 1);
}

/// The timestamp check accepts a step from any previous timestamp exactly when the forward step,
/// modulo 2^16, is at most [`MAX_TIMESTAMP_DELTA`]. It stores the timestamp only when it accepts
/// it.
/// @relation(SPH-LIB-DEV-019, scope=function, role=Verifies)
#[kani::proof]
fn icm42670p_check_timestamp_exact() {
    let last: u16 = kani::any();
    let current: u16 = kani::any();
    let mut checker = FifoIntegrityChecker::new();
    checker.first_packet = false;
    checker.last_timestamp = last;
    let accepted = checker.check_timestamp(current).is_ok();
    let step = (u32::from(current) + 0x1_0000 - u32::from(last)) % 0x1_0000;
    assert_eq!(accepted, step <= u32::from(MAX_TIMESTAMP_DELTA));
    let stored = if accepted { current } else { last };
    assert_eq!(checker.last_timestamp, stored);
}
