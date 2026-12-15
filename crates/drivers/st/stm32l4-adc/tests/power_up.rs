// @relation(SPH-DRV-STM32L4-061, SPH-DRV-STM32L4-062, SPH-DRV-STM32L4-063, SPH-DRV-STM32L4-065, SPH-DRV-STM32L4-066, SPH-DRV-STM32L4-067, SPH-DRV-STM32L4-068, SPH-DRV-STM32L4-069, SPH-DRV-STM32L4-070, SPH-DRV-STM32L4-071, SPH-DRV-STM32L4-072, SPH-DRV-STM32L4-076, SPH-DRV-STM32L4-077, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The power-up: its order, its waits, its refusals and its timeouts.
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

use hs_sophron_stm32l4_adc::regs::{
    CCR, CCR_CKMODE_HCLK_DIV4, CCR_VREFEN, CFGR, CFGR2, CR, CR_ADCAL, CR_ADCALDIF, CR_ADDIS,
    CR_ADEN, CR_ADSTART, CR_ADSTP, CR_ADVREGEN, CR_COMMANDS, CR_DEEPPWD, CR_JADSTART, CR_JADSTP,
    IER, ISR, ISR_ADRDY, SMPR1, SMPR2,
};
use hs_sophron_stm32l4_adc::{
    Adc, CALIBRATION_TIMEOUT_US, Config, Error, FLAG_TIMEOUT_US, POST_CALIBRATION_US,
    REGULATOR_STARTUP_US, VREFINT_BUFFER_US, Wait,
};
use model::{CAL, CCR_CKMODE_MASK, EXPECTED_CCR, Model, config, driver, handles, powered_up};

/// The index of the first write of `value` to `offset`.
fn index_of(model: &Model, offset: u32, value: u32) -> usize {
    model
        .writes
        .iter()
        .position(|(_, o, v)| *o == offset && *v == value)
        .unwrap_or_else(|| panic!("no write of 0x{value:08X} to 0x{offset:03X}"))
}

/// The ADC powers up in the order of RM0394, sections 16.4.6, 16.4.8 and 16.4.9: DEEPPWD clear,
/// ADVREGEN, the clock mode and VREFEN, ADCAL with ADEN = 0, ADRDY cleared, ADEN. The model refuses
/// each access out of order, so a driver that completes shows the order.
///
/// @relation(SPH-DRV-STM32L4-061, SPH-DRV-STM32L4-067, scope=function, role=Verifies)
#[test]
fn power_up_follows_the_order_of_the_manual() {
    let (_adc, shared) = powered_up(Model::new());
    let model = shared.borrow();
    let deeppwd_clear = index_of(&model, CR, 0);
    let regulator = index_of(&model, CR, CR_ADVREGEN);
    let clock = index_of(&model, CCR, EXPECTED_CCR);
    let calibrate = index_of(&model, CR, CR_ADVREGEN | CR_ADCAL);
    let clear_ready = index_of(&model, ISR, ISR_ADRDY);
    let enable = index_of(&model, CR, CR_ADVREGEN | CR_ADEN);
    assert!(deeppwd_clear < regulator && regulator < calibrate);
    assert!(
        clock < calibrate,
        "VREFEN and CKMODE are written with ADEN = 0"
    );
    assert!(calibrate < clear_ready && clear_ready < enable);
    assert_eq!(model.calibrations, 1);
    assert!(!model.calibrated_differential, "ADCALDIF = 0");
    assert!(model.aden, "the ADC is enabled");
}

/// The driver waits at least 20 µs between ADVREGEN and ADCAL.
///
/// @relation(SPH-DRV-STM32L4-062, scope=function, role=Verifies)
#[test]
fn waits_for_the_regulator() {
    let (_adc, shared) = powered_up(Model::new());
    let model = shared.borrow();
    let gap = model.write_time(CR, CR_ADVREGEN | CR_ADCAL) - model.write_time(CR, CR_ADVREGEN);
    assert!(gap >= 20, "{gap} µs");
    assert_eq!(REGULATOR_STARTUP_US, 20);
}

/// The driver sets ADEN no earlier than 29 µs after ADCAL clears. A model that resets an ADEN set
/// within four ADC clock cycles of the end of the calibration makes the driver fail at once, so the
/// check needs a slow ADC clock: the model panics on an early ADEN at any clock.
///
/// @relation(SPH-DRV-STM32L4-063, scope=function, role=Verifies)
#[test]
fn waits_after_the_calibration() {
    let mut slow = Model::new();
    slow.hclk_hz = 560_000;
    let (_adc, shared) = powered_up(slow);
    let model = shared.borrow();
    let gap = model.aden_set_us - model.calibration_end_us;
    assert!(gap >= 29, "{gap} µs");
    assert_eq!(POST_CALIBRATION_US, 29);
    assert_eq!(
        4_000_000_u64.div_ceil(140_000),
        29,
        "four cycles at 0.14 MHz"
    );
}

/// The driver selects HCLK/4 with no prescaler, independent mode and VREFEN, before it calibrates.
///
/// @relation(SPH-DRV-STM32L4-066, SPH-DRV-STM32L4-067, scope=function, role=Verifies)
#[test]
fn selects_the_synchronous_clock_and_vrefen() {
    let (_adc, shared) = powered_up(Model::new());
    let model = shared.borrow();
    assert_eq!(model.ccr, EXPECTED_CCR);
    assert_eq!(
        model.ccr & CCR_CKMODE_MASK,
        CCR_CKMODE_HCLK_DIV4,
        "CKMODE = 0b11"
    );
    assert_ne!(model.ccr & CCR_VREFEN, 0, "VREFEN");
    assert_eq!(model.difsel, 0, "single-ended inputs");
}

/// The driver waits at least 12 µs after ADRDY before it gives the ADC to a run.
///
/// @relation(SPH-DRV-STM32L4-068, scope=function, role=Verifies)
#[test]
fn waits_for_the_vrefint_buffer() {
    let (_adc, shared) = powered_up(Model::new());
    let model = shared.borrow();
    let waited = model.now_us - model.adrdy_set_us;
    assert!(waited >= 12, "the power-up ended {waited} µs after ADRDY");
    assert_eq!(VREFINT_BUFFER_US, 12);
}

/// The conversion mode and the sampling times are written after ADEN, with ADSTART = 0, and give
/// the times of the requirements: at least 4 µs for VREFINT and 3.1 µs for each external channel at
/// the fastest ADC clock of an AHB clock of 80 MHz, and longer at a slower clock.
///
/// @relation(SPH-DRV-STM32L4-069, SPH-DRV-STM32L4-070, SPH-DRV-STM32L4-072, scope=function, role=Verifies)
#[test]
fn configures_the_conversions_and_the_sampling_times() {
    let (_adc, shared) = powered_up(Model::new());
    let model = shared.borrow();
    let enable = index_of(&model, CR, CR_ADVREGEN | CR_ADEN);
    for offset in [CFGR, CFGR2, IER, SMPR1, SMPR2] {
        let written = model.writes.iter().position(|(_, o, _)| *o == offset);
        assert!(written.expect("written") > enable, "offset 0x{offset:03X}");
    }
    assert_eq!(
        model.cfgr, 0x8000_0000,
        "single, software trigger, 12 bits, right, OVRMOD = 0"
    );
    assert_eq!(
        (model.cfgr2, model.ier),
        (0, 0),
        "no oversampling, no interrupt"
    );
    assert!(model.sampling_ns(0) >= 4000, "{} ns", model.sampling_ns(0));
    for channel in [5, 6] {
        assert!(
            model.sampling_ns(channel) >= 3100,
            "{} ns",
            model.sampling_ns(channel)
        );
    }
}

/// The result of the check of `config`, and whether the driver touched a register.
fn refusal_of(config: Config) -> (Result<(), Error>, bool) {
    let (regs, time, shared) = handles(Model::new());
    let result = Adc::new(regs, time, config).map(|_| ());
    let model = shared.borrow();
    (result, model.reads != 0 || !model.writes.is_empty())
}

/// A calibration value of 0 or above 4095 is refused before a register access.
///
/// @relation(SPH-DRV-STM32L4-077, scope=function, role=Verifies)
#[test]
fn refuses_a_bad_calibration_value_with_no_register_access() {
    for cal in [0, 4096, u16::MAX] {
        let config = Config {
            vrefint_cal: cal,
            ..config()
        };
        assert_eq!(refusal_of(config), (Err(Error::BadCalibration(cal)), false));
    }
    let edge = Config {
        vrefint_cal: 4095,
        ..config()
    };
    assert_eq!(refusal_of(edge), (Ok(()), false), "4095 is valid");
}

/// A channel that is 0 or above 16 is refused before a register access.
///
/// @relation(SPH-DRV-STM32L4-076, scope=function, role=Verifies)
#[test]
fn refuses_a_bad_channel_with_no_register_access() {
    for channel in [0, 17, 18, 31, u8::MAX] {
        let first = Config {
            first_channel: channel,
            ..config()
        };
        let second = Config {
            second_channel: channel,
            ..config()
        };
        assert_eq!(refusal_of(first), (Err(Error::BadChannel(channel)), false));
        assert_eq!(refusal_of(second), (Err(Error::BadChannel(channel)), false));
    }
    let edge = Config {
        first_channel: 1,
        second_channel: 16,
        ..config()
    };
    assert_eq!(refusal_of(edge), (Ok(()), false), "1 and 16 are valid");
}

/// A set command bit in ADC_CR, or ADEN, refuses the power-up and no register is written.
///
/// @relation(SPH-DRV-STM32L4-065, scope=function, role=Verifies)
#[test]
fn refuses_the_power_up_when_the_adc_is_in_use() {
    for bit in [
        CR_ADCAL,
        CR_JADSTP,
        CR_ADSTP,
        CR_JADSTART,
        CR_ADSTART,
        CR_ADDIS,
        CR_ADEN,
    ] {
        let mut model = Model::new();
        model.forced_cr = bit;
        let (mut adc, shared) = driver(model);
        assert!(
            matches!(adc.power_up(), Err(Error::InUse(cr)) if cr & bit != 0),
            "bit 0x{bit:X}"
        );
        assert!(
            shared.borrow().writes.is_empty(),
            "no write for bit 0x{bit:X}"
        );
        assert!(!adc.is_ready());
    }
    assert_eq!(
        CR_COMMANDS,
        CR_ADCAL | CR_JADSTP | CR_ADSTP | CR_JADSTART | CR_ADSTART | CR_ADDIS | CR_ADEN
    );
    assert_eq!(
        CR_ADCALDIF | CR_DEEPPWD | CR_ADVREGEN,
        0xF000_0000 & !CR_ADCAL
    );
}

/// A calibration that does not end is a timeout after at most 1658 µs. The driver writes nothing
/// after it, and a run is refused.
///
/// @relation(SPH-DRV-STM32L4-071, scope=function, role=Verifies)
#[test]
fn a_calibration_that_does_not_end_is_a_timeout() {
    let mut model = Model::new();
    model.stall_calibration = true;
    let (mut adc, shared) = driver(model);
    let before = shared.borrow().now_us;
    assert_eq!(adc.power_up(), Err(Error::Timeout(Wait::CALIBRATION)));
    let model = shared.borrow();
    let waited = model.now_us - before;
    assert!(
        (CALIBRATION_TIMEOUT_US..CALIBRATION_TIMEOUT_US + 200).contains(&waited),
        "{waited} µs"
    );
    let (_, offset, value) = *model.writes.last().expect("writes");
    assert_eq!(
        (offset, value),
        (CR, CR_ADVREGEN | CR_ADCAL),
        "no write after the timeout"
    );
    drop(model);
    assert!(!adc.is_ready());
    assert_eq!(adc.run(), Err(Error::NotReady));
}

/// An ADC that does not set ADRDY is a timeout after at most 9329 µs, with no write after it.
///
/// @relation(SPH-DRV-STM32L4-071, scope=function, role=Verifies)
#[test]
fn an_adc_that_is_not_ready_is_a_timeout() {
    let mut model = Model::new();
    model.stall_ready = true;
    let (mut adc, shared) = driver(model);
    let before = shared.borrow().now_us;
    assert_eq!(adc.power_up(), Err(Error::Timeout(Wait::READY)));
    let model = shared.borrow();
    let waited = model.now_us - before;
    assert!(
        (FLAG_TIMEOUT_US..FLAG_TIMEOUT_US + 200).contains(&waited),
        "{waited} µs"
    );
    let (_, offset, value) = *model.writes.last().expect("writes");
    assert_eq!(
        (offset, value),
        (CR, CR_ADVREGEN | CR_ADEN),
        "no write after the timeout"
    );
    drop(model);
    assert_eq!(adc.run(), Err(Error::NotReady));
}

/// The bounds are two times the longest times of DS11453, table 66, at the lowest ADC clock of
/// 0.14 MHz, rounded up: 116 cycles for the calibration, 653 cycles for a conversion.
///
/// @relation(SPH-DRV-STM32L4-071, scope=function, role=Verifies)
#[test]
fn the_bounds_follow_table_66() {
    assert_eq!(
        CALIBRATION_TIMEOUT_US,
        (2 * 116 * 1_000_000_u64).div_ceil(140_000)
    );
    assert_eq!(FLAG_TIMEOUT_US, (2 * 653 * 1_000_000_u64).div_ceil(140_000));
    assert_eq!((CALIBRATION_TIMEOUT_US, FLAG_TIMEOUT_US), (1658, 9329));
    assert_eq!(CAL, 1654);
    assert_eq!(CR_ADSTART | CR_ADSTP | CR_ADDIS, 0x16);
}
