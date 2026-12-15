// @relation(SPH-DRV-STM32L4-061, SPH-DRV-STM32L4-062, SPH-DRV-STM32L4-063, SPH-DRV-STM32L4-064, SPH-DRV-STM32L4-066, SPH-DRV-STM32L4-067, SPH-DRV-STM32L4-068, SPH-DRV-STM32L4-069, SPH-DRV-STM32L4-070, SPH-DRV-STM32L4-074, SPH-DRV-STM32L4-075, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The model refuses each access that RM0394, section 16.4.10, and the notes of the registers
//! forbid. A driver test passes only against a model that refuses them, so these tests show that
//! the model does.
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
    CCR, CCR_CKMODE_HCLK_DIV4, CFGR, CR, CR_ADCAL, CR_ADDIS, CR_ADEN, CR_ADSTART, CR_ADSTP,
    CR_ADVREGEN, CR_DEEPPWD, DIFSEL, ISR, ISR_EOC, SMP_92_5, SMP_FIELD_BITS, SMPR1, SMPR2, SQR1,
    SQR1_SQ1_SHIFT,
};
use hs_sophron_stm32l4_adc::{Clock, Registers};
use model::{EXPECTED_CCR, Model, Regs, Shared, Time, handles, powered_up};

/// The registers of a model whose regulator is on and whose start-up time has passed.
fn regulator_on() -> (Regs, Time, Shared) {
    let (mut regs, mut time, shared) = handles(Model::new());
    regs.write(CR, 0);
    regs.write(CR, CR_ADVREGEN);
    let start = time.now_us();
    while time.now_us() - start < 25 {}
    (regs, time, shared)
}

/// ADC_SMPR1 with a sampling time of 92.5 cycles for channel 5, which is 4.6 µs at an ADC clock of
/// 20 MHz.
const SMPR1_CHANNEL_5_92_5: u32 = SMP_92_5 << (SMP_FIELD_BITS * 5);
/// ADC_SQR1 with a sequence of one conversion of channel 5.
const SQR1_CHANNEL_5: u32 = 5 << SQR1_SQ1_SHIFT;
/// ADC_SQR1 with a sequence of one conversion of channel 6.
const SQR1_CHANNEL_6: u32 = 6 << SQR1_SQ1_SHIFT;
/// ADC_SQR1 with a sequence of one conversion of channel 0, VREFINT.
const SQR1_CHANNEL_0: u32 = 0;
/// ADC_CCR with CKMODE = 0b11 and VREFEN = 0.
const CCR_WITHOUT_VREFEN: u32 = CCR_CKMODE_HCLK_DIV4;
/// A bit of ADC_CR that the manual reserves (section 16.7.3, bits 27:6).
const CR_RESERVED_BIT: u32 = 1 << 8;

/// The registers of a model whose ADC is enabled and ready.
fn enabled() -> (Regs, Time, Shared) {
    let (mut regs, mut time, shared) = regulator_on();
    regs.write(CCR, EXPECTED_CCR);
    regs.write(CR, CR_ADVREGEN | CR_ADCAL);
    while regs.read(CR) & CR_ADCAL != 0 {}
    let start = time.now_us();
    while time.now_us() - start < 40 {}
    regs.write(CR, CR_ADVREGEN | CR_ADEN);
    while regs.read(ISR) & 1 == 0 {}
    (regs, time, shared)
}

/// ADCAL with ADEN = 1 is refused (RM0394, section 16.4.10).
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "ADCAL set while ADEN = 1")]
fn model_refuses_adcal_with_aden_set() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(CR, CR_ADVREGEN | CR_ADCAL);
}

/// ADCAL before the regulator start-up time is refused (DS11453, table 66).
///
/// @relation(SPH-DRV-STM32L4-062, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "before the start-up time of the regulator")]
fn model_refuses_adcal_before_the_regulator_is_up() {
    let (mut regs, _time, _shared) = handles(Model::new());
    regs.write(CR, 0);
    regs.write(CR, CR_ADVREGEN);
    regs.write(CR, CR_ADVREGEN | CR_ADCAL);
}

/// ADCAL while the ADC is in deep power-down is refused (section 16.4.6).
///
/// @relation(SPH-DRV-STM32L4-061, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "while the regulator is off")]
fn model_refuses_adcal_in_deep_power_down() {
    let (mut regs, _time, _shared) = handles(Model::new());
    regs.write(CR, CR_DEEPPWD | CR_ADCAL);
}

/// ADEN within four ADC clock cycles after ADCAL is refused (ES0318, section 2.7.2).
///
/// @relation(SPH-DRV-STM32L4-063, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "within four ADC clock cycles after ADCAL")]
fn model_refuses_aden_right_after_the_calibration() {
    let (mut regs, _time, _shared) = regulator_on();
    regs.write(CCR, EXPECTED_CCR);
    regs.write(CR, CR_ADVREGEN | CR_ADCAL);
    while regs.read(CR) & CR_ADCAL != 0 {}
    regs.write(CR, CR_ADVREGEN | CR_ADEN);
}

/// A write to ADC_SQR1 while ADSTART = 1 is refused (section 16.4.10).
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "while ADEN = 0 or ADSTART = 1")]
fn model_refuses_sqr_while_adstart_is_set() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(SMPR1, SMPR1_CHANNEL_5_92_5);
    regs.write(SQR1, SQR1_CHANNEL_5);
    regs.write(CR, CR_ADVREGEN | CR_ADSTART);
    regs.write(SQR1, SQR1_CHANNEL_6);
}

/// A write to ADC_SMPR1 or ADC_SMPR2 while ADSTART = 1 is refused (section 16.4.10).
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "while ADEN = 0 or ADSTART = 1")]
fn model_refuses_smpr_while_adstart_is_set() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(SMPR1, SMPR1_CHANNEL_5_92_5);
    regs.write(SQR1, SQR1_CHANNEL_5);
    regs.write(CR, CR_ADVREGEN | CR_ADSTART);
    regs.write(SMPR2, 0);
}

/// A write to ADC_CFGR while ADEN = 0 is refused (section 16.4.10).
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "while ADEN = 0 or ADSTART = 1")]
fn model_refuses_cfgr_while_the_adc_is_disabled() {
    let (mut regs, _time, _shared) = regulator_on();
    regs.write(CFGR, 0x8000_0000);
}

/// A write to ADC_CCR or ADC_DIFSEL while ADEN = 1 is refused (section 16.4.10).
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "while ADEN = 1 or a command is pending")]
fn model_refuses_ccr_while_the_adc_is_enabled() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(CCR, EXPECTED_CCR);
}

/// A write to ADC_DIFSEL while ADEN = 1 is refused (section 16.4.10).
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "while ADEN = 1 or a command is pending")]
fn model_refuses_difsel_while_the_adc_is_enabled() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(DIFSEL, 0);
}

/// ADSTART while ADEN = 0 is refused (section 16.7.3).
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "ADSTART set while the ADC is not enabled and ready")]
fn model_refuses_adstart_while_the_adc_is_disabled() {
    let (mut regs, _time, _shared) = regulator_on();
    regs.write(CR, CR_ADVREGEN | CR_ADSTART);
}

/// ADSTART while EOC = 1 is refused (section 16.4.15).
///
/// @relation(SPH-DRV-STM32L4-074, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "ADSTART set while EOC is 1")]
fn model_refuses_adstart_while_eoc_is_set() {
    let (mut regs, _time, shared) = enabled();
    regs.write(SQR1, SQR1_CHANNEL_5);
    shared.borrow_mut().isr |= ISR_EOC;
    regs.write(CR, CR_ADVREGEN | CR_ADSTART);
}

/// A write of a command bit that clears ADVREGEN while the ADC is enabled is refused: ADVREGEN and
/// DEEPPWD change only while the ADC is disabled (section 16.7.3).
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "DEEPPWD or ADVREGEN written while the ADC is not disabled")]
fn model_refuses_a_write_that_clears_advregen_while_enabled() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(SQR1, SQR1_CHANNEL_5);
    regs.write(CR, CR_ADSTART);
}

/// ADSTP while ADSTART = 0 is refused (section 16.7.3).
///
/// @relation(SPH-DRV-STM32L4-075, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "ADSTP set while ADSTART = 0")]
fn model_refuses_adstp_while_adstart_is_clear() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(CR, CR_ADVREGEN | CR_ADSTP);
}

/// ADDIS while a conversion is ongoing is refused (section 16.7.3).
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "ADDIS set while ADEN = 0 or a conversion is ongoing")]
fn model_refuses_addis_while_converting() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(SMPR1, SMPR1_CHANNEL_5_92_5);
    regs.write(SQR1, SQR1_CHANNEL_5);
    regs.write(CR, CR_ADVREGEN | CR_ADSTART);
    regs.write(CR, CR_ADVREGEN | CR_ADDIS);
}

/// A VREFINT conversion with VREFEN = 0 is refused (section 16.4.34).
///
/// @relation(SPH-DRV-STM32L4-067, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "VREFINT converted while VREFEN = 0")]
fn model_refuses_vrefint_with_vrefen_clear() {
    let (mut regs, mut time, _shared) = regulator_on();
    regs.write(CCR, CCR_WITHOUT_VREFEN);
    regs.write(CR, CR_ADVREGEN | CR_ADCAL);
    while regs.read(CR) & CR_ADCAL != 0 {}
    let start = time.now_us();
    while time.now_us() - start < 40 {}
    regs.write(CR, CR_ADVREGEN | CR_ADEN);
    while regs.read(ISR) & 1 == 0 {}
    let start = time.now_us();
    while time.now_us() - start < 15 {}
    regs.write(SMPR1, 0b101);
    regs.write(SQR1, SQR1_CHANNEL_0);
    regs.write(CR, CR_ADVREGEN | CR_ADSTART);
}

/// A VREFINT conversion before the start time of its buffer is refused (DS11453, table 25).
///
/// @relation(SPH-DRV-STM32L4-068, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "before the start time of its buffer")]
fn model_refuses_vrefint_before_the_buffer_is_ready() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(SMPR1, 0b101);
    regs.write(SQR1, SQR1_CHANNEL_0);
    regs.write(CR, CR_ADVREGEN | CR_ADSTART);
}

/// A conversion with a sampling time that is too short for the source is refused (DS11453,
/// tables 25 and 67).
///
/// @relation(SPH-DRV-STM32L4-069, SPH-DRV-STM32L4-070, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "samples for")]
fn model_refuses_a_short_sampling_time() {
    let (mut regs, _time, _shared) = enabled();
    regs.write(SMPR1, 0);
    regs.write(SQR1, SQR1_CHANNEL_5);
    regs.write(CR, CR_ADVREGEN | CR_ADSTART);
}

/// CKMODE = 0b00 needs the RCC kernel clock, which the chip layer does not select (section 16.4.3).
///
/// @relation(SPH-DRV-STM32L4-066, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "CKMODE = 0b00 needs the kernel clock")]
fn model_refuses_the_asynchronous_clock() {
    let (mut regs, _time, shared) = regulator_on();
    regs.write(CCR, 0);
    regs.write(CR, CR_ADVREGEN | CR_ADCAL);
    let _ = shared.borrow().sampling_ns(0);
}

/// ADC_CR holds no reserved bit, and the model holds no injected conversion.
///
/// @relation(SPH-DRV-STM32L4-064, scope=function, role=Verifies)
#[test]
#[should_panic(expected = "reserved bits of ADC_CR")]
fn model_refuses_a_reserved_bit_of_adc_cr() {
    let (mut regs, _time, _shared) = regulator_on();
    regs.write(CR, CR_ADVREGEN | CR_RESERVED_BIT);
}

/// A powered-up ADC has CKMODE and VREFEN set, as the model holds them.
///
/// @relation(SPH-DRV-STM32L4-066, scope=function, role=Verifies)
#[test]
fn a_powered_up_adc_holds_the_clock_mode() {
    let (_adc, shared) = powered_up(Model::new());
    assert_eq!(shared.borrow().ccr, EXPECTED_CCR);
    assert_eq!(CR_ADDIS | CR_ADEN, 3);
}
