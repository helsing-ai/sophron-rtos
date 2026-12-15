// @relation(SPH-LIB-DEV-010, SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani, META-044): a FIFO packet is a fixed-size flat byte
// structure, so a proof ranges over every possible one. The FIFO is the path a framing error
// corrupts, and a mis-framed packet is arbitrary bytes.
use super::*;

/// Parsing any sixteen bytes never panics. It accepts a packet exactly when the header is the
/// accel, gyro and timestamp header and each axis is strictly inside the valid range, and an
/// accepted packet decodes to finite values inside ±32 g and ±4000 dps.
/// @relation(SPH-LIB-DEV-010, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn icm45686_parse_fifo_packet_no_panic() {
    let p: [u8; FIFO_PACKET_LEN] = kani::any();
    let parsed = parse_fifo_packet(&p);
    let counts = packet_counts(&p);
    let mut inside = true;
    let mut i = 0;
    while i < 6 {
        if counts[i] <= COUNT_VALID_MIN || counts[i] >= COUNT_MAX {
            inside = false;
        }
        i += 1;
    }
    assert_eq!(parsed.is_ok(), p[0] & 0xFC == 0x68 && inside);
    if let Ok(packet) = parsed {
        let accel_limit = 32.0 * 9.806_65;
        let gyro_limit = 4000.0 * DEG_TO_RAD;
        for v in packet.imu.acceleration_m_s2 {
            assert!(v.is_finite() && v.abs() <= accel_limit);
        }
        for v in packet.imu.rotation_rad_s {
            assert!(v.is_finite() && v.abs() <= gyro_limit);
        }
    }
}

/// The saturation mask names the accel X axis exactly when its count is an end of the valid
/// range, names the gyro X axis at bit 3, and sets no bit above bit 5.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn icm45686_saturation_mask_names_each_limit() {
    let counts: [i16; 6] = kani::any();
    let mask = saturated_axes(&counts);
    let at_limit = |c: i16| c == COUNT_VALID_MIN || c == COUNT_MAX;
    assert_eq!(mask & 0b00_0001 != 0, at_limit(counts[0]));
    assert_eq!(mask & 0b00_1000 != 0, at_limit(counts[3]));
    assert_eq!(mask & !0b11_1111, 0);
}
