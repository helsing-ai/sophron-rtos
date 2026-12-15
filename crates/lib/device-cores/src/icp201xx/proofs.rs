// @relation(SPH-LIB-DEV-013, SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani, META-044): a FIFO packet is a fixed-size flat byte
// structure, so a proof ranges over every possible one rather than sampling.
use super::*;

/// Decoding any packet never panics, each count is inside the 20-bit format, and the sign of the
/// pressure count is bit 3 of its third byte.
/// @relation(SPH-LIB-DEV-013, scope=function, role=Verifies)
#[kani::proof]
fn icp201xx_convert_no_panic() {
    let raw: [u8; FIFO_BYTES_PER_PACKET] = kani::any();
    let [press, temp] = packet_counts(&raw);
    assert!((COUNT_MIN..=COUNT_MAX).contains(&press));
    assert!((COUNT_MIN..=COUNT_MAX).contains(&temp));
    assert_eq!(press < 0, raw[2] & 0x08 != 0);
    let _ = convert(&raw);
}

/// A packet that the check accepts is inside the range of the part, and no channel of it is
/// saturated.
/// @relation(SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn icp201xx_accepted_packet_is_in_range() {
    let raw: [u8; FIFO_BYTES_PER_PACKET] = kani::any();
    if let Ok(s) = check_packet::<()>(&raw) {
        let (p_low, p_high) = PRESSURE_RANGE_PASCALS;
        let (t_low, t_high) = TEMPERATURE_RANGE_CELSIUS;
        assert!(s.pressure_pascals >= p_low && s.pressure_pascals <= p_high);
        assert!(s.sensor_temperature_celsius >= t_low && s.sensor_temperature_celsius <= t_high);
        assert_eq!(saturated_channels_of(&raw), 0);
    }
}

/// The saturation mask names the pressure exactly when its count is a limit of the format, and
/// sets no bit above bit 1.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn icp201xx_saturation_mask_names_each_limit() {
    let raw: [u8; FIFO_BYTES_PER_PACKET] = kani::any();
    let [press, _] = packet_counts(&raw);
    let mask = saturated_channels_of(&raw);
    assert_eq!(mask & 0b01 != 0, press == COUNT_MIN || press == COUNT_MAX);
    assert_eq!(mask & !0b11, 0);
}
