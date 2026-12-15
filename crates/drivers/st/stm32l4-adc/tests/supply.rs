// @relation(SPH-DRV-STM32L4-060, SPH-DRV-STM32L4-073, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The counts of a run as the input of a supply monitor: the count of VREFINT and the calibration
//! value give the supply of the ADC, and two dividers of two give the voltages of two supplies.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    missing_docs,
    reason = "test code; the model of the ADC follows RM0394, chapter 16"
)]

mod model;

use hs_sophron_stm32l4_adc::Run;
use model::{CAL, Model, powered_up};

/// The supply of the ADC in mV from the count of VREFINT: 3000 mV × VREFINT_CAL / count (RM0394,
/// section 16.4.34).
fn supply_mv(run: Run) -> u32 {
    3000 * u32::from(CAL) / u32::from(run.vrefint)
}

/// The voltage before a divider of two, in mV, from a count and the supply of the ADC.
fn divided_mv(count: u16, supply_mv: u32) -> u32 {
    2 * u32::from(count) * supply_mv / 4095
}

/// With the ADC supply at 3.3 V and the dividers at 5.0 V and 3.3 V, the counts give each voltage
/// within 20 mV.
///
/// @relation(SPH-DRV-STM32L4-060, SPH-DRV-STM32L4-073, scope=function, role=Verifies)
#[test]
fn the_counts_give_each_voltage_within_20_mv() {
    let (mut adc, _shared) = powered_up(Model::dividers(5000, 3300));
    let run = adc.run().expect("a run");
    let supply = supply_mv(run);
    assert!(supply.abs_diff(3300) < 20, "{supply} mV");
    let first = divided_mv(run.first, supply);
    let second = divided_mv(run.second, supply);
    assert!(first.abs_diff(5000) < 20, "{first} mV");
    assert!(second.abs_diff(3300) < 20, "{second} mV");
}

/// When the ADC measures its own supply, a low supply hardly moves the count of its divider, and
/// only the count of VREFINT, with the calibration value, gives the voltage.
///
/// @relation(SPH-DRV-STM32L4-060, SPH-DRV-STM32L4-073, scope=function, role=Verifies)
#[test]
fn a_low_supply_shows_only_in_the_reference_count() {
    let (mut adc, _shared) = powered_up(Model::dividers(5000, 3000));
    let run = adc.run().expect("a run");
    assert!(
        run.second.abs_diff(2048) < 3,
        "the divider count does not follow the supply"
    );
    assert!(
        run.vrefint > 1600,
        "the reference count rises as the supply falls: {}",
        run.vrefint
    );
    let supply = supply_mv(run);
    assert!(supply.abs_diff(3000) < 20, "{supply} mV");
}

/// The calibration value that the driver gives is the one of the factory point: a conversion of the
/// reference with the supply at 3.0 V gives the calibration count.
///
/// @relation(SPH-DRV-STM32L4-060, scope=function, role=Verifies)
#[test]
fn the_reference_count_at_3v_is_the_calibration_value() {
    let (mut adc, _shared) = powered_up(Model::dividers(5000, 3000));
    let run = adc.run().expect("a run");
    assert_eq!(adc.vrefint_cal(), CAL);
    assert!(
        u32::from(run.vrefint).abs_diff(u32::from(CAL)) < 3,
        "{} against {CAL}",
        run.vrefint
    );
}
