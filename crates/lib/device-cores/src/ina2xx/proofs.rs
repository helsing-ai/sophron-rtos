// @relation(SPH-LIB-DEV-028, SPH-LIB-DEV-036, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani, META-044): the register extraction and the identity
// match are integer functions of a 32-bit or 16-bit raw value, so a proof ranges over every
// raw value. The conversion into volts, amperes and watts is floating point and stays out of
// scope for CBMC.
use super::*;

/// The extraction of a register never panics for any format and any raw value: each shift and
/// each mask works on a fixed-width integer.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[kani::proof]
fn ina2xx_extract_no_panic() {
    let format: Format = kani::any();
    let raw: u32 = kani::any();
    let _ = format.extract(raw);
}

/// The value of a register stays inside the range of its width: a 12-bit value in 12 bits, a
/// 20-bit value in 20 bits, and an unsigned value in its unsigned width.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[kani::proof]
fn ina2xx_extract_is_within_the_width_of_the_format() {
    let raw: u32 = kani::any();
    assert!((-2048..=2047).contains(&Format::I12Hi16.extract(raw)));
    assert!((-524_288..=524_287).contains(&Format::I20Hi24.extract(raw)));
    assert!((0..=1_048_575).contains(&Format::U20Hi24.extract(raw)));
    assert!((-32_768..=32_767).contains(&Format::I16.extract(raw)));
    assert!((0..=65_535).contains(&Format::U16.extract(raw)));
    assert!((0..=32_767).contains(&Format::U15.extract(raw)));
    assert!((0..=16_777_215).contains(&Format::U24.extract(raw)));
}

/// A device ID is the identity of a part when the die ID in bits 15 to 4 equals the part number,
/// for any revision in bits 3 to 0. The INA237 has no device ID register and accepts none.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[kani::proof]
fn ina2xx_device_id_match_is_the_die_id() {
    let id: u16 = kani::any();
    assert_eq!(Part::Ina226.matches_device_id(id), id >> 4 == 0x226);
    assert_eq!(Part::Ina228.matches_device_id(id), id >> 4 == 0x228);
    assert_eq!(Part::Ina238.matches_device_id(id), id >> 4 == 0x238);
    assert!(!Part::Ina237.matches_device_id(id));
}

/// Each part gives its table without a panic, and a part that matches a device ID has a device
/// ID register to read it from.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[kani::proof]
fn ina2xx_part_tables_are_total_and_consistent() {
    let part: Part = kani::any();
    let id: u16 = kani::any();
    let _ = part.shunt_field();
    let _ = part.bus_field();
    let _ = part.current_field();
    let _ = part.power_field();
    let _ = part.temperature_field();
    let _ = part.calibration_register();
    let _ = part.model();
    if part.matches_device_id(id) {
        assert!(part.device_id_register().is_some());
    }
}

/// The saturation mask never panics for any calibration and any raw sample, and sets only the bits
/// of the voltage and the current.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn ina2xx_saturation_mask_has_two_bits() {
    let calibration: Calibration = kani::any();
    let raw: RawSample = kani::any();
    assert_eq!(calibration.saturated_channels(&raw) & !0b11, 0);
}

/// The range check never panics for any calibration and any raw sample: each compare works on
/// fixed-width integers, and the absolute value is taken in 64 bits.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn ina2xx_check_range_no_panic() {
    let calibration: Calibration = kani::any();
    let raw: RawSample = kani::any();
    let _ = calibration.check_range(&raw);
}
