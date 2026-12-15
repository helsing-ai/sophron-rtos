// @relation(SPH-LIB-DEV-027, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): a read is four bytes, so a proof ranges over every
// possible read.
use super::*;

fn any_config() -> Config {
    Config {
        address: ADDRESS_DEFAULT,
        output_type: kani::any(),
        pressure_type: kani::any(),
        range: kani::any(),
    }
}

/// The decode never panics for any four bytes, any output type and any range.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[kani::proof]
fn ms4525do_decode_no_panic() {
    let bytes: [u8; READ_BYTES] = kani::any();
    let _ = decode(&any_config(), &bytes);
}

/// The status is the two top bits of the first byte, and it is one of four values.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[kani::proof]
fn ms4525do_status_is_one_of_four_values() {
    let bytes: [u8; READ_BYTES] = kani::any();
    let d = decode(&any_config(), &bytes);
    let bits = d.status.bits();
    assert!(bits <= 3);
    assert_eq!(bits, bytes[0] >> 6);
    assert_eq!(Status::from_bits(bits), d.status);
}

/// A status other than 0 never gives a sample.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[kani::proof]
fn ms4525do_stale_or_fault_is_never_fresh() {
    let bytes: [u8; READ_BYTES] = kani::any();
    let d = decode(&any_config(), &bytes);
    let r = classify(d);
    if d.status.bits() >= 1 {
        assert!(!matches!(r, Ok(Some(_))));
    }
    if matches!(r, Ok(Some(_))) {
        assert_eq!(bytes[0] >> 6, 0);
    }
}

/// The temperature count is 11 bits, so the temperature stays in range.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[kani::proof]
fn ms4525do_temperature_in_range() {
    let bytes: [u8; READ_BYTES] = kani::any();
    let d = decode(&any_config(), &bytes);
    assert!(
        d.sample.sensor_temperature_celsius >= -50.0
            && d.sample.sensor_temperature_celsius <= 150.0
    );
}

/// The saturation mask names the pressure exactly when its count is 0 or 16383, and the
/// temperature exactly when its count is 0 or 2047.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn ms4525do_saturation_mask_names_each_limit() {
    let bytes: [u8; READ_BYTES] = kani::any();
    let d = decode(&any_config(), &bytes);
    let mask = saturated_channels_of(&d);
    assert_eq!(
        mask & 0b01 != 0,
        d.raw_pressure == 0 || d.raw_pressure == 16_383
    );
    assert_eq!(
        mask & 0b10 != 0,
        d.raw_temperature == 0 || d.raw_temperature == 2_047
    );
    assert_eq!(mask & !0b11, 0);
}

/// The range check never panics for any four bytes, any output type and any range.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[kani::proof]
fn ms4525do_range_check_no_panic() {
    let bytes: [u8; READ_BYTES] = kani::any();
    let config = any_config();
    let _ = is_in_range(&config, &decode(&config, &bytes));
}
