// @relation(SPH-DRV-STM32L4-060, SPH-DRV-STM32L4-061, SPH-DRV-STM32L4-071, SPH-DRV-STM32L4-072, SPH-DRV-STM32L4-073, SPH-DRV-STM32L4-074, SPH-DRV-STM32L4-075, SPH-DRV-STM32L4-078, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The run of conversions: the sequence, the three counts, the overrun, a bad result and the waits.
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

use hs_sophron_stm32l4_adc::regs::{CR, CR_ADCAL, CR_ADVREGEN, ISR_CLEAR};
use hs_sophron_stm32l4_adc::{Error, FLAG_TIMEOUT_US, Run, Wait};
use model::{CAL, GARBAGE_COUNT, Model, powered_up};

/// A run converts channel 0, channel 0, channel 5 and channel 6 in this order, each with its own
/// ADSTART, and gives the counts of the last three. The first result is not in the answer.
///
/// @relation(SPH-DRV-STM32L4-073, scope=function, role=Verifies)
#[test]
fn a_run_converts_four_times_and_gives_three_counts() {
    let (mut adc, shared) = powered_up(Model::new());
    let run = adc.run().expect("a run");
    let model = shared.borrow();
    assert_eq!(model.converted, vec![0, 0, 5, 6]);
    assert_eq!(model.adstart_writes, 4, "one ADSTART for each conversion");
    assert_eq!(model.adstp_writes, 0);
    let counts = |channel| u16::try_from(model.count_of(channel)).expect("12 bits");
    assert_eq!(
        run,
        Run {
            vrefint: counts(0),
            first: counts(5),
            second: counts(6),
        }
    );
}

/// The counts follow a model with dividers of 5.0 V and 3.3 V and a supply of 3.3 V: the reference
/// count is about 1212 mV / 3300 mV of full scale, and each divider channel is about half its
/// supply over 3300 mV.
///
/// @relation(SPH-DRV-STM32L4-072, SPH-DRV-STM32L4-073, scope=function, role=Verifies)
#[test]
fn counts_follow_the_model() {
    let (mut adc, _shared) = powered_up(Model::dividers(5000, 3300));
    let run = adc.run().expect("a run");
    assert_eq!(run.vrefint, 1504);
    assert_eq!(run.first, 3102);
    assert_eq!(run.second, 2048);
}

/// A conversion after more than 1 ms of rest gives a wrong first result (ES0318, section 2.7.9).
/// The run converts channel 0 twice and rejects the first, so the answer holds no wrong count, at a
/// run each 100 ms as at a run each 5 s.
///
/// @relation(SPH-DRV-STM32L4-073, scope=function, role=Verifies)
#[test]
fn the_first_result_after_a_rest_is_rejected() {
    let (mut adc, shared) = powered_up(Model::new());
    for rest_us in [100_000, 5_000_000] {
        shared.borrow_mut().advance(rest_us);
        let before = shared.borrow().garbage_results;
        let run = adc.run().expect("a run");
        assert_eq!(
            shared.borrow().garbage_results,
            before + 1,
            "the model gave a wrong first result"
        );
        assert_ne!(u32::from(run.vrefint), GARBAGE_COUNT);
        assert_eq!(u32::from(run.vrefint), shared.borrow().count_of(0));
    }
}

/// Before each conversion the driver clears EOC, EOS, OVR and EOSMP, so a stale flag of an earlier
/// conversion does not end the wait for the next one.
///
/// @relation(SPH-DRV-STM32L4-074, scope=function, role=Verifies)
#[test]
fn stale_flags_are_cleared_before_each_conversion() {
    let (mut adc, shared) = powered_up(Model::new());
    shared.borrow_mut().isr |= ISR_CLEAR;
    let run = adc.run().expect("a run with stale flags");
    let model = shared.borrow();
    assert_eq!(u32::from(run.first), model.count_of(5));
    let clears = model
        .writes
        .iter()
        .filter(|(_, _, v)| *v == ISR_CLEAR)
        .count();
    assert!(clears >= 4, "{clears} clears for four conversions");
}

/// The driver starts no conversion while ADC_CR shows a command in progress, and writes no register
/// for it.
///
/// @relation(SPH-DRV-STM32L4-074, scope=function, role=Verifies)
#[test]
fn a_busy_adc_starts_no_conversion() {
    let (mut adc, shared) = powered_up(Model::new());
    let writes = shared.borrow().writes.len();
    shared.borrow_mut().forced_cr = CR_ADCAL;
    assert!(matches!(adc.run(), Err(Error::NotIdle(cr)) if cr & CR_ADCAL != 0));
    assert_eq!(shared.borrow().writes.len(), writes, "no register write");
    shared.borrow_mut().forced_cr = 0;
    assert!(adc.run().is_ok(), "the next run works");
}

/// An overrun in any of the four conversions is a failure with no counts, with the flags cleared
/// and the ADC enabled and idle, and the next run works. The driver writes no ADSTP.
///
/// @relation(SPH-DRV-STM32L4-075, scope=function, role=Verifies)
#[test]
fn an_overrun_fails_the_run_and_leaves_the_adc_idle() {
    for conversion in 0..4 {
        let mut model = Model::new();
        model.overrun_at = Some(conversion + 4);
        let (mut adc, shared) = powered_up(model);
        assert!(adc.run().is_ok());
        assert_eq!(adc.run(), Err(Error::Overrun), "conversion {conversion}");
        let model = shared.borrow();
        assert_eq!(model.isr & ISR_CLEAR, 0, "the flags are cleared");
        assert!(model.aden && !model.adstart);
        assert_eq!(model.adstp_writes, 0, "no ADSTP");
        drop(model);
        assert!(adc.run().is_ok(), "the next run works");
    }
}

/// A result above 4095 is a failure with no counts, with the flags cleared.
///
/// @relation(SPH-DRV-STM32L4-078, scope=function, role=Verifies)
#[test]
fn a_result_above_4095_fails_the_run() {
    for value in [4096, 0x8000, 0xFFFF, 0x1_0000, u32::MAX] {
        let (mut adc, shared) = powered_up(Model::new());
        shared.borrow_mut().dr_override = Some(value);
        assert_eq!(adc.run(), Err(Error::BadResult(value)));
        assert_eq!(shared.borrow().isr & ISR_CLEAR, 0);
    }
    let (mut adc, shared) = powered_up(Model::new());
    shared.borrow_mut().dr_override = Some(4095);
    assert!(adc.run().is_ok(), "4095 is a valid count");
}

/// A conversion that does not end is a timeout after at most 9329 µs, and the next run is refused.
///
/// @relation(SPH-DRV-STM32L4-071, scope=function, role=Verifies)
#[test]
fn a_conversion_that_does_not_end_is_a_timeout() {
    let (mut adc, shared) = powered_up(Model::new());
    shared.borrow_mut().stall_conversion = true;
    let before = shared.borrow().now_us;
    assert_eq!(adc.run(), Err(Error::Timeout(Wait::END_OF_SEQUENCE)));
    let waited = shared.borrow().now_us - before;
    assert!(
        (FLAG_TIMEOUT_US..FLAG_TIMEOUT_US + 200).contains(&waited),
        "{waited} µs"
    );
    assert!(!adc.is_ready());
    assert_eq!(adc.run(), Err(Error::NotReady));
}

/// A task that another task preempts for longer than the bound, between the read of a flag and the
/// next read of the clock, does not see a timeout when the flag has set in the meantime: the driver
/// reads the flag once more after the time check, and ends the wait when the flag is right.
///
/// @relation(SPH-DRV-STM32L4-071, scope=function, role=Verifies)
#[test]
fn a_preempted_wait_still_sees_a_flag_that_set() {
    let (mut adc, shared) = powered_up(Model::new());
    shared.borrow_mut().preempt_us = Some(3 * FLAG_TIMEOUT_US);
    let run = adc.run();
    assert!(run.is_ok(), "{run:?}");
    assert!(adc.is_ready());
    assert!(
        shared.borrow().preempt_us.is_none(),
        "the preemption happened"
    );
}

/// An ADSTART that does not clear after the end of the sequence is a timeout after at most 9329 µs.
///
/// @relation(SPH-DRV-STM32L4-071, scope=function, role=Verifies)
#[test]
fn an_adstart_that_does_not_clear_is_a_timeout() {
    let (mut adc, shared) = powered_up(Model::new());
    shared.borrow_mut().stall_adstart = true;
    assert_eq!(adc.run(), Err(Error::Timeout(Wait::IDLE)));
    assert_eq!(adc.run(), Err(Error::NotReady));
}

/// The driver writes no register after a timeout: the last write is the ADSTART of the conversion
/// that did not end.
///
/// @relation(SPH-DRV-STM32L4-071, scope=function, role=Verifies)
#[test]
fn no_write_follows_a_timeout() {
    let (mut adc, shared) = powered_up(Model::new());
    shared.borrow_mut().stall_conversion = true;
    let _ = adc.run();
    let model = shared.borrow();
    let (_, offset, value) = *model.writes.last().expect("writes");
    assert_eq!(
        (offset, value),
        (CR, CR_ADVREGEN | hs_sophron_stm32l4_adc::regs::CR_ADSTART)
    );
}

/// A run of a driver that was not powered up is refused, with no register access.
///
/// @relation(SPH-DRV-STM32L4-061, scope=function, role=Verifies)
#[test]
fn a_run_needs_a_power_up() {
    let (mut adc, shared) = model::driver(Model::new());
    assert_eq!(adc.run(), Err(Error::NotReady));
    assert_eq!(shared.borrow().reads, 0);
    assert!(shared.borrow().writes.is_empty());
}

/// The driver gives back the calibration value that it checked, for the scale of a count.
///
/// @relation(SPH-DRV-STM32L4-060, scope=function, role=Verifies)
#[test]
fn the_driver_gives_the_calibration_value_to_the_scale() {
    let (adc, _shared) = powered_up(Model::new());
    assert_eq!(adc.vrefint_cal(), CAL);
}
