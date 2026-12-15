// @relation(SPH-LIB-DEV-018, SPH-LIB-DEV-045, SPH-LIB-DEV-048, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani, META-044): a FIFO packet is a fixed-size flat byte
// structure, so a proof ranges over every possible one. The FIFO is the path a framing error
// corrupts, and a mis-framed packet is arbitrary bytes.
use super::*;

/// Converting the data of any 20-byte packet of any part never panics, and each value is finite
/// and inside the full scale of the part in the 20-bit format: ±16 g and ±2000 dps, or ±32 g and
/// ±4000 dps on the IIM-42653.
/// @relation(SPH-LIB-DEV-018, SPH-LIB-DEV-045, scope=function, role=Verifies)
#[kani::proof]
fn icm42688p_convert_no_panic_and_in_range() {
    let part: Part = kani::any();
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    let s = convert(part, &p);
    let accel_limit = part.accel_full_scale_g() * 9.806_65 * 1.0001;
    let gyro_limit = part.gyro_full_scale_dps() * DEG_TO_RAD * 1.0001;
    for v in s.acceleration_m_s2 {
        assert!(v.is_finite() && v.abs() <= accel_limit);
    }
    for v in s.rotation_rad_s {
        assert!(v.is_finite() && v.abs() <= gyro_limit);
    }
}

/// The 20-bit assembly never panics and gives a value in the 20-bit two's-complement range.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[kani::proof]
fn icm42688p_raw20_in_range() {
    let msb: u8 = kani::any();
    let lsb: u8 = kani::any();
    let nibble: u8 = kani::any();
    let v = raw20(msb, lsb, nibble);
    assert!((-0x8_0000..=0x7_FFFF).contains(&v));
    assert_eq!(v < 0, msb & 0x80 != 0);
}

/// Parsing any 20-byte packet of any part never panics. It gives no packet exactly when the header
/// marks an empty FIFO (bit 7), and it gives a packet only when the header marks sensor data (bit
/// 6 or bit 5 set).
/// @relation(SPH-LIB-DEV-018, SPH-LIB-DEV-045, SPH-LIB-DEV-034, scope=function, role=Verifies)
#[kani::proof]
fn icm42688p_parse_fifo_packet_no_panic() {
    let part: Part = kani::any();
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    match parse_fifo_packet(part, &p) {
        Ok(None) => assert!(p[0] & 0x80 != 0),
        Ok(Some(_)) => assert!(p[0] & 0x80 == 0 && p[0] & 0x60 != 0),
        Err(_) => assert!(p[0] & 0x80 == 0),
    }
}

/// The range check never panics for any packet, and a packet that it accepts decodes, for any
/// part, to finite values strictly inside the full scale of the part.
/// @relation(SPH-LIB-DEV-036, SPH-LIB-DEV-045, scope=function, role=Verifies)
#[kani::proof]
fn icm42688p_check_range_no_panic() {
    let part: Part = kani::any();
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    if check_range(&p).is_ok() {
        let imu = convert(part, &p);
        let accel_limit = part.accel_full_scale_g() * 9.806_65;
        let gyro_limit = part.gyro_full_scale_dps() * DEG_TO_RAD;
        for v in imu.acceleration_m_s2 {
            assert!(v.is_finite() && v.abs() < accel_limit);
        }
        for v in imu.rotation_rad_s {
            assert!(v.is_finite() && v.abs() < gyro_limit);
        }
    }
}

/// The saturation mask names accel X exactly when its 20-bit value is an end of the valid range,
/// and sets no bit above gyro Z.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn icm42688p_saturation_mask_names_each_end() {
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    let values = axes(&p);
    let mask = saturated_axes(&values);
    let [ax, _, _, _, _, _] = values;
    assert_eq!(
        mask & 0b1 != 0,
        ax == ACCEL_VALID_MIN || ax == ACCEL_VALID_MAX
    );
    assert_eq!(mask & !0b11_1111, 0);
}

/// The watermark registers hold the threshold in bytes for each accepted watermark, and the
/// function refuses each other watermark.
/// @relation(SPH-LIB-DEV-018, scope=function, role=Verifies)
#[kani::proof]
fn icm42688p_watermark_registers_exact() {
    let watermark: u16 = kani::any();
    match watermark_registers(watermark) {
        Some([low, high]) => {
            assert!(watermark >= 1 && watermark <= MAX_WATERMARK);
            assert!(high <= 0x0F);
            assert_eq!(
                u32::from(high) << 8 | u32::from(low),
                u32::from(watermark) * 20
            );
        }
        None => assert!(watermark == 0 || watermark > MAX_WATERMARK),
    }
}

/// The integrity check of one packet of any part never panics on a fresh checker, and a packet
/// that it accepts also parses.
/// @relation(SPH-LIB-DEV-018, SPH-LIB-DEV-045, scope=function, role=Verifies)
#[kani::proof]
fn icm42688p_validate_packet_no_panic() {
    let part: Part = kani::any();
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    let mut checker = FifoIntegrityChecker::new(part);
    if checker.validate_packet(&p).is_ok() {
        assert!(matches!(parse_fifo_packet(part, &p), Ok(Some(_))));
    }
    let stats = checker.statistics();
    assert_eq!(stats.total_packets_checked, 1);
}

/// `identify` never panics, and gives a part only when the caller accepts it and its WHO_AM_I value
/// is the value read. The WHO_AM_I values of the parts differ, so each value gives at most one
/// part.
/// @relation(SPH-LIB-DEV-045, SPH-LIB-DEV-031, scope=function, role=Verifies)
#[kani::proof]
fn icm42688p_identify_exact() {
    let accepted: [Part; 2] = kani::any();
    let who: u8 = kani::any();
    match identify(&accepted, who) {
        Some(part) => assert!(part.who_am_i() == who && accepted.contains(&part)),
        None => assert!(accepted.iter().all(|part| part.who_am_i() != who)),
    }
    let a: Part = kani::any();
    let b: Part = kani::any();
    assert_eq!(a.who_am_i() == b.who_am_i(), a == b);
}

/// For any value of INTF_CONFIG1, `afsr_off` gives bits 7:6 = 0b01, which turns AFSR off, and keeps
/// bits 5:0 as the part gave them.
/// @relation(SPH-LIB-DEV-048, scope=function, role=Verifies)
#[kani::proof]
fn icm42688p_afsr_off_keeps_the_low_bits() {
    let value: u8 = kani::any();
    let written = afsr_off(value);
    assert_eq!(written & INTF_CONFIG1_AFSR_MASK, INTF_CONFIG1_AFSR_OFF);
    assert_eq!(
        written & !INTF_CONFIG1_AFSR_MASK,
        value & !INTF_CONFIG1_AFSR_MASK
    );
}
